#!/usr/bin/env python3
"""Run test scenarios on the OLD Python program and save the money check results.

Usage:
  <old-venv-python> old.py scenarios/rate_basic.json [--out results/old]
  <old-venv-python> old.py --all [--jobs 6] [--out results/old]

Every scenario runs in its own fresh temporary SQLite database and temporary data
folder. The old program folder is never written to (PYTHONDONTWRITEBYTECODE=1).

The old program is the reference. This script uses its services and models; it
does not run SQL that goes around their rules. The clock is frozen to the
scenario's `clock`, so two runs give the same result.
"""

from __future__ import annotations

import argparse
import concurrent.futures
import json
import os
import shutil
import subprocess
import sys
import tempfile
import traceback
from datetime import date, datetime, time, timedelta
from decimal import Decimal, ROUND_HALF_UP

HERE = os.path.dirname(os.path.abspath(__file__))
SCEN_DIR = os.path.join(HERE, "scenarios")
DEFAULT_OUT = os.path.join(HERE, "results", "old")
OLD_ROOT = os.environ.get("OLD_APP_ROOT", "C:/dev/time-and-billing")

CENT = Decimal("0.01")


# ---------------------------------------------------------------------------
# number helpers: money always to the cent; rates and hours trimmed
# ---------------------------------------------------------------------------
def D(value, default=None):
    if value is None or value == "":
        return default
    return Decimal(str(value))


def money(value) -> str:
    if value is None:
        return "0.00"
    return format(Decimal(str(value)).quantize(CENT, rounding=ROUND_HALF_UP), "f")


def exact(value) -> str:
    """A rate / quantity / hours value, without needless trailing zeros."""
    if value is None:
        return None
    number = Decimal(str(value))
    if number == 0:
        return "0"
    text = format(number.normalize(), "f")
    return text


def q2(value) -> Decimal:
    return Decimal(str(value)).quantize(CENT, rounding=ROUND_HALF_UP)


def parse_dt(text):
    return datetime.fromisoformat(text)


def parse_date(text):
    if text is None:
        return None
    if isinstance(text, date) and not isinstance(text, datetime):
        return text
    return date.fromisoformat(str(text))


def require(result, what):
    if isinstance(result, dict) and result.get("success") is False:
        raise RuntimeError(f"{what} failed: {result.get('error')} {result.get('message')}")
    return result


# ---------------------------------------------------------------------------
# run one scenario
# ---------------------------------------------------------------------------
def run_scenario(scenario_path: str, out_dir: str) -> dict:
    with open(scenario_path, encoding="utf-8") as handle:
        sc = json.load(handle)
    name = sc["name"]
    expected = os.path.splitext(os.path.basename(scenario_path))[0]
    if name != expected:
        raise ValueError(f"scenario name {name!r} must equal file name {expected!r}")

    tmp = tempfile.mkdtemp(prefix="twb_compare_")
    os.environ.update(
        {
            "DATABASE_URL": f"sqlite:///{tmp}/scenario.db",
            "SECRET_KEY": "x" * 40,
            "FLASK_ENV": "development",
            "DATA_DIR": tmp,
            "UPLOAD_FOLDER": f"{tmp}/uploads",
            "LOG_FILE": f"{tmp}/app.log",
            "TESTING": "1",
            "REDIS_ENABLED": "false",
            "PYTHONDONTWRITEBYTECODE": "1",
            "TZ": (sc.get("office", {}) or {}).get("timezone", "UTC"),
        }
    )
    if OLD_ROOT not in sys.path:
        sys.path.insert(0, OLD_ROOT)
    sys.dont_write_bytecode = True

    real_out, real_err = sys.stdout, sys.stderr
    sink = open(os.devnull, "w", encoding="utf-8")
    sys.stdout = sink
    sys.stderr = sink
    try:
        from freezegun import freeze_time

        from app import create_app, db

        app = create_app(
            {
                "TESTING": True,
                "SQLALCHEMY_DATABASE_URI": os.environ["DATABASE_URL"],
                "WTF_CSRF_ENABLED": False,
                "RATELIMIT_ENABLED": False,
            }
        )
        with app.app_context():
            clock = sc.get("clock") or "2026-01-15T10:00:00"
            with freeze_time(parse_dt(clock)):
                db.create_all()
                results = _run_scenario(db, sc)
    finally:
        sys.stdout = real_out
        sys.stderr = real_err
        try:
            sink.close()
        except Exception:
            pass
        shutil.rmtree(tmp, ignore_errors=True)

    os.makedirs(out_dir, exist_ok=True)
    out_path = os.path.join(out_dir, f"{name}.json")
    tmp_out = out_path + ".tmp"
    with open(tmp_out, "w", encoding="utf-8", newline="\n") as handle:
        json.dump(results, handle, indent=2, sort_keys=True, ensure_ascii=False)
        handle.write("\n")
    os.replace(tmp_out, out_path)
    return results


# ---------------------------------------------------------------------------
# the scenario itself
# ---------------------------------------------------------------------------
def _run_scenario(db, sc: dict) -> dict:
    from sqlalchemy import or_

    from app.models import (
        Client,
        ClientPrepaidConsumption,
        Currency,
        Expense,
        Invoice,
        InvoiceItem,
        InvoiceTimeLink,
        Milestone,
        Mileage,
        PerDiem,
        Project,
        ProjectCost,
        ProjectFee,
        RateOverride,
        RecurringInvoice,
        Settings,
        Task,
        TaxRule,
        TimeEntry,
        User,
        UserCostRate,
    )
    from app.services import InvoiceService, PaymentService, TimeTrackingService
    from app.services import project_fee_service
    from app.services.credit_note_service import CreditNoteService
    from app.services.entry_cost_service import labor_cost, resolve_entry_cost
    from app.services.entry_money_service import billable_money
    from app.services.expense_service import ExpenseService
    from app.services.invoice_costs_service import InvoiceCostsService
    from app.services.invoice_step_one_service import BillingPeriod, InvoiceStepOneService, StepOneSelection
    from app.services.project_fee_service import FeeError, fees_total_by_project
    from app.services.recurring_invoice_service import RecurringInvoiceService
    from app.utils.prepaid_hours import PrepaidHoursAllocator
    from app.utils.invoice_time_entry_items import resolve_entry_rate, round_quantity

    office = sc.get("office") or {}
    events: list = []

    # ---- office settings -------------------------------------------------
    settings = Settings.get_settings()
    if office.get("timezone"):
        settings.timezone = office["timezone"]
    if office.get("currency"):
        settings.currency = office["currency"]
    if office.get("date_format"):
        settings.date_format = office["date_format"]
    if office.get("time_format"):
        settings.time_format = office["time_format"]
    if "invoice_group_time_entries" in office:
        settings.invoice_group_time_entries = bool(office["invoice_group_time_entries"])
    if office.get("invoice_prefix") is not None:
        settings.invoice_prefix = office["invoice_prefix"]
    if office.get("invoice_start_number") is not None:
        settings.invoice_start_number = int(office["invoice_start_number"])
    rounding = office.get("rounding") or {}
    settings.rounding_minutes = int(rounding.get("minutes", 1))
    settings.rounding_method = rounding.get("method", "nearest")
    settings.rounding_minimum_minutes = int(rounding.get("minimum_minutes", 0))
    settings.rounding_enforce_global = bool(rounding.get("enforce_global", False))
    db.session.commit()

    # ---- currencies ------------------------------------------------------
    currency_map = {}
    for row in sc.get("currencies") or []:
        cur = db.session.get(Currency, row["code"])
        if cur is None:
            cur = Currency(code=row["code"])
            db.session.add(cur)
        cur.name = row.get("name", row["code"])
        cur.symbol = row.get("symbol")
        cur.decimal_places = int(row.get("decimal_places", 2))
        cur.is_active = bool(row.get("is_active", True))
        currency_map[row["code"]] = cur
    db.session.commit()

    # ---- users -----------------------------------------------------------
    users = {}
    for spec in sc.get("users") or []:
        user = User(
            username=spec["name"],
            role=spec.get("role", "user"),
            email=spec.get("email"),
            full_name=spec.get("full_name"),
        )
        user.is_active = True
        rnd = spec.get("rounding") or {}
        if rnd:
            user.time_rounding_enabled = bool(rnd.get("enabled", True))
            user.time_rounding_minutes = int(rnd.get("minutes", 1))
            user.time_rounding_method = rnd.get("method", "nearest")
            user.time_rounding_minimum_minutes = int(rnd.get("minimum_minutes", 0))
        db.session.add(user)
        db.session.flush()
        users[spec["key"]] = user
        for cr in spec.get("cost_rates") or []:
            db.session.add(
                UserCostRate(
                    user_id=user.id,
                    cost_rate=D(cr["rate"]),
                    start_date=parse_date(cr.get("from")),
                )
            )
    db.session.commit()
    actor = next((u for u in users.values() if u.role == "admin"), None)
    if actor is None:
        actor = next(iter(users.values()))
    actor_id = actor.id

    # ---- clients ---------------------------------------------------------
    clients = {}
    for spec in sc.get("clients") or []:
        custom = {}
        if spec.get("currency"):
            custom["currency"] = spec["currency"]
        if spec.get("tax_rate") is not None:
            custom["default_tax_rate"] = str(spec["tax_rate"])
        client = Client(
            name=spec["name"],
            default_hourly_rate=D(spec.get("default_hourly_rate")),
            billable=bool(spec.get("billable", True)),
            prepaid_hours_monthly=spec.get("prepaid_hours_monthly"),
            prepaid_reset_day=spec.get("prepaid_reset_day", 1),
            custom_fields=custom or None,
            created_by=actor_id,
        )
        db.session.add(client)
        db.session.flush()
        clients[spec["key"]] = client
    db.session.commit()

    # ---- projects --------------------------------------------------------
    projects = {}
    for spec in sc.get("projects") or []:
        project = Project(
            name=spec["name"],
            client_id=clients[spec["client"]].id,
            hourly_rate=D(spec.get("hourly_rate")),
            billable=bool(spec.get("billable", True)),
            budget_amount=D(spec.get("budget_amount")),
            budget_threshold_percent=spec.get("budget_threshold_percent", 80),
            created_by=actor_id,
            status=spec.get("status", "active"),
        )
        project.is_fixed_fee = bool(spec.get("is_fixed_fee", False))
        if spec.get("estimated_hours") is not None:
            project.estimated_hours = float(spec["estimated_hours"])
        db.session.add(project)
        db.session.flush()
        projects[spec["key"]] = project
    db.session.commit()

    # ---- rate overrides --------------------------------------------------
    for spec in sc.get("rate_overrides") or []:
        db.session.add(
            RateOverride(
                project_id=projects[spec["project"]].id,
                user_id=users[spec["user"]].id if spec.get("user") else None,
                hourly_rate=D(spec["rate"]),
                effective_from=parse_date(spec.get("from")),
                effective_to=parse_date(spec.get("to")),
            )
        )
    db.session.commit()

    # ---- tax rules -------------------------------------------------------
    for spec in sc.get("tax_rules") or []:
        db.session.add(
            TaxRule(
                name=spec["name"],
                client_id=clients[spec["client"]].id if spec.get("client") else None,
                project_id=projects[spec["project"]].id if spec.get("project") else None,
                country=spec.get("country"),
                rate_percent=D(spec["rate"]),
                compound=bool(spec.get("compound", False)),
                inclusive=bool(spec.get("inclusive", False)),
                start_date=parse_date(spec.get("from")),
                end_date=parse_date(spec.get("to")),
                active=bool(spec.get("active", True)),
            )
        )
    db.session.commit()

    # ---- milestones (before tasks so a task can point at one) -----------
    milestones = {}
    for spec in sc.get("milestones") or []:
        ms = Milestone(
            project_id=projects[spec["project"]].id,
            name=spec["name"],
            created_by=actor_id,
            description=spec.get("description"),
            due_date=parse_date(spec.get("due_date")),
            status=spec.get("status", "upcoming"),
        )
        db.session.add(ms)
        db.session.flush()
        milestones[spec["key"]] = ms
    db.session.commit()

    # ---- tasks -----------------------------------------------------------
    tasks = {}
    for spec in sc.get("tasks") or []:
        task = Task(
            project_id=projects[spec["project"]].id,
            name=spec["name"],
            hourly_rate=D(spec.get("hourly_rate")),
            created_by=actor_id,
            status=spec.get("status", "todo"),
        )
        if spec.get("milestone"):
            task.milestone_id = milestones[spec["milestone"]].id
        db.session.add(task)
        db.session.flush()
        tasks[spec["key"]] = task
    db.session.commit()

    # ---- time entries ----------------------------------------------------
    entries = {}
    entry_order = []
    tracking = TimeTrackingService()
    for spec in sc.get("time_entries") or []:
        user = users[spec["user"]]
        project = projects[spec["project"]] if spec.get("project") else None
        client = clients[spec["client"]] if spec.get("client") else None
        task = tasks[spec["task"]] if spec.get("task") else None
        result = tracking.create_manual_entry(
            user_id=user.id,
            project_id=project.id if project else None,
            client_id=client.id if client else None,
            start_time=parse_dt(spec["start"]),
            end_time=parse_dt(spec["end"]),
            duration_seconds=spec.get("duration_seconds"),
            break_seconds=spec.get("break_seconds"),
            task_id=task.id if task else None,
            notes=spec.get("notes"),
            tags=spec.get("tags"),
            billable=bool(spec.get("billable", True)),
            paid=bool(spec.get("paid", False)),
            invoice_number=spec.get("invoice_number"),
            skip_entry_requirements=True,
        )
        require(result, f"time entry {spec['key']}")
        entry = db.session.get(TimeEntry, result["entry"].id)
        if spec.get("saved_rate") is not None:
            entry.billable_rate = D(spec["saved_rate"])
        if "cost_rate" in spec and spec.get("cost_rate") is not None:
            entry.cost_rate = D(spec["cost_rate"])
        db.session.commit()
        entries[spec["key"]] = entry.id
        entry_order.append(spec["key"])

    # ---- expenses --------------------------------------------------------
    expenses = {}
    expense_service = ExpenseService()
    for spec in sc.get("expenses") or []:
        result = expense_service.create_expense(
            amount=D(spec["amount"]),
            expense_date=parse_date(spec["date"]),
            created_by=users[spec["user"]].id,
            title=spec["title"],
            description=spec.get("description"),
            project_id=projects[spec["project"]].id if spec.get("project") else None,
            client_id=clients[spec["client"]].id if spec.get("client") else None,
            category=spec.get("category", "other"),
            billable=bool(spec.get("billable", False)),
            reimbursable=bool(spec.get("reimbursable", True)),
            currency_code=spec.get("currency"),
            tax_amount=D(spec.get("tax_amount"), Decimal("0")),
            tax_rate=D(spec.get("tax_rate"), Decimal("0")),
            payment_method=spec.get("payment_method"),
            payment_date=parse_date(spec.get("payment_date")),
            tags=spec.get("tags"),
        )
        if not result.get("success"):
            raise RuntimeError(f"expense {spec['key']} failed: {result}")
        expense = db.session.get(Expense, result["expense"].id)
        if spec.get("status"):
            expense.status = spec["status"]
            db.session.commit()
        expenses[spec["key"]] = expense.id

    # ---- mileage ---------------------------------------------------------
    mileage_rows = []
    for spec in sc.get("mileage") or []:
        row = Mileage(
            users[spec["user"]].id,
            parse_date(spec["date"]),
            spec["purpose"],
            spec["start_location"],
            spec["end_location"],
            D(spec["distance_km"]),
            D(spec["rate_per_km"]),
            project_id=projects[spec["project"]].id if spec.get("project") else None,
            client_id=clients[spec["client"]].id if spec.get("client") else None,
            currency_code=spec.get("currency", "EUR"),
            is_round_trip=bool(spec.get("is_round_trip", False)),
            status=spec.get("status", "pending"),
        )
        db.session.add(row)
        db.session.flush()
        expense_id = None
        if spec.get("create_expense"):
            exp = row.create_expense()
            db.session.add(exp)
            db.session.flush()
            expense_id = exp.id
        db.session.commit()
        mileage_rows.append((spec, row.id, expense_id))

    # ---- per diem --------------------------------------------------------
    per_diem_rows = []
    for spec in sc.get("per_diems") or []:
        row = PerDiem(
            users[spec["user"]].id,
            spec["purpose"],
            parse_date(spec["start"]),
            parse_date(spec["end"]),
            spec["country"],
            D(spec["full_day_rate"]),
            D(spec["half_day_rate"]),
            city=spec.get("city"),
            project_id=projects[spec["project"]].id if spec.get("project") else None,
            client_id=clients[spec["client"]].id if spec.get("client") else None,
            full_days=int(spec.get("full_days", 0)),
            half_days=int(spec.get("half_days", 0)),
            breakfast_provided=int(spec.get("breakfast_provided", 0)),
            lunch_provided=int(spec.get("lunch_provided", 0)),
            dinner_provided=int(spec.get("dinner_provided", 0)),
            breakfast_deduction=D(spec.get("breakfast_deduction"), Decimal("0")),
            lunch_deduction=D(spec.get("lunch_deduction"), Decimal("0")),
            dinner_deduction=D(spec.get("dinner_deduction"), Decimal("0")),
            currency_code=spec.get("currency", "EUR"),
            status=spec.get("status", "pending"),
        )
        db.session.add(row)
        db.session.flush()
        expense_id = None
        if spec.get("create_expense"):
            exp = row.create_expense()
            db.session.add(exp)
            db.session.flush()
            expense_id = exp.id
        db.session.commit()
        per_diem_rows.append((spec, row.id, expense_id))

    # ---- project costs ---------------------------------------------------
    cost_ids = {}
    for spec in sc.get("project_costs") or []:
        cost = ProjectCost(
            project_id=projects[spec["project"]].id,
            user_id=users[spec["user"]].id,
            description=spec["description"],
            category=spec.get("category", "other"),
            amount=D(spec["amount"]),
            cost_date=parse_date(spec["date"]),
            billable=bool(spec.get("billable", True)),
            currency_code=spec.get("currency", "EUR"),
        )
        db.session.add(cost)
        db.session.flush()
        cost_ids[spec["key"]] = cost.id
        db.session.commit()

    # ---- fixed fees ------------------------------------------------------
    fee_ids = {}
    for spec in sc.get("fees") or []:
        fee = project_fee_service.create_fee(
            projects[spec["project"]],
            spec["name"],
            parse_date(spec["date"]),
            D(spec["amount"]),
            actor_id,
        )
        db.session.commit()
        fee_ids[spec["key"]] = fee.id
    for spec in sc.get("monthly_fees") or []:
        fees = project_fee_service.create_monthly_fees(
            projects[spec["project"]],
            spec["name"],
            D(spec["amount"]),
            parse_date(spec["first_date"]),
            int(spec["months"]),
            actor_id,
        )
        db.session.commit()
        fee_ids[spec["key"]] = [f.id for f in fees]

    # ---- maps for output -------------------------------------------------
    user_key = {u.id: k for k, u in users.items()}
    client_key = {c.id: k for k, c in clients.items()}
    project_key = {p.id: k for k, p in projects.items()}
    task_key = {t.id: k for k, t in tasks.items()}
    entry_key = {v: k for k, v in entries.items()}
    bill_key = {}
    bill_order = []

    # ---- bills -----------------------------------------------------------
    def next_position(invoice):
        positions = [it.position or 0 for it in invoice.items.all()]
        return max(positions) + 1 if positions else 0

    for spec in sc.get("bills") or []:
        client = clients[spec["client"]]
        project = projects[spec["project"]] if spec.get("project") else None
        issue_date = parse_date(spec.get("issue_date")) or date.today()
        due_date = parse_date(spec.get("due_date")) or (issue_date + timedelta(days=30))
        currency = (
            spec.get("currency")
            or ((client.custom_fields or {}).get("currency") if client.custom_fields else None)
            or settings.currency
        )
        result = InvoiceService().create_invoice(
            project_id=project.id if project else None,
            client_id=client.id,
            client_name=client.name,
            due_date=due_date,
            created_by=actor_id,
            tax_rate=spec.get("tax_rate"),
            tax2_rate=spec.get("tax2_rate"),
            tax2_compound=bool(spec.get("tax2_compound", False)),
            currency_code=currency,
            issue_date=issue_date,
        )
        if not result.get("success"):
            raise RuntimeError(f"bill {spec['key']}: {result}")
        inv_id = result["invoice"].id
        bill_key[inv_id] = spec["key"]
        bill_order.append(spec["key"])
        db.session.expire_all()
        inv = db.session.get(Invoice, inv_id)
        if spec.get("discount_percent") is not None:
            inv.discount_percent = D(spec["discount_percent"])
        if spec.get("discount_amount") is not None:
            inv.discount_amount = D(spec["discount_amount"])
        db.session.commit()
        db.session.expire_all()
        inv = db.session.get(Invoice, inv_id)

        warnings = []
        hours_cfg = spec.get("hours")
        if hours_cfg:
            sel_projects = hours_cfg.get("projects")
            if sel_projects is None:
                sel_projects = [spec["project"]] if spec.get("project") else []
            selected = [projects[k] for k in sel_projects]
            period_cfg = hours_cfg.get("period") or {}
            p_start = parse_date(period_cfg.get("start"))
            p_end = parse_date(period_cfg.get("end"))
            period = BillingPeriod("custom" if (p_start or p_end) else "all", p_start, p_end)
            selection = StepOneSelection(
                client=db.session.get(Client, client.id),
                project_ids=[p.id for p in selected],
                period=period,
                layout=hours_cfg.get("layout"),
                template=hours_cfg.get("template"),
                client_entries=bool(hours_cfg.get("client_entries", not spec.get("project"))),
                no_project=not bool(spec.get("project")),
                invoice=inv,
                primary_project_id=project.id if project else None,
            )
            step_projects = list(selected) if selected else ([project] if project else [])
            lines = InvoiceStepOneService().add_hours(inv, selection, step_projects, actor_id)
            if lines is not None:
                warnings.extend(lines.warnings)
            db.session.commit()
            db.session.expire_all()
            inv = db.session.get(Invoice, inv_id)

        # manual lines typed in (including minus lines, per-line tax, discounts)
        for line in spec.get("lines") or []:
            item = InvoiceItem(
                invoice_id=inv_id,
                description=line["description"],
                quantity=D(line["quantity"]),
                unit_price=D(line["unit_price"]),
                tax_rate=D(line.get("tax_rate")) if line.get("tax_rate") is not None else None,
                tax2_applies=bool(line.get("tax2_applies", True)),
                vat_category=line.get("vat_category"),
                discount_percent=D(line.get("discount_percent")) if line.get("discount_percent") is not None else None,
                discount_amount=D(line.get("discount_amount")) if line.get("discount_amount") is not None else None,
                position=line.get("position", next_position(inv)),
            )
            item.kind = line.get("kind", "manual_hours" if line.get("hours") else "manual")
            db.session.add(item)
            db.session.flush()
        if spec.get("lines"):
            db.session.commit()
            db.session.expire_all()
            inv = db.session.get(Invoice, inv_id)

        # fixed fees
        fee_spec = spec.get("fees")
        if fee_spec:
            names = None if (fee_spec == "*" or fee_spec == ["*"]) else list(fee_spec)
            unbilled = project_fee_service.unbilled_fees(
                [project.id] if project else [], include_invoice=inv_id
            )
            chosen = [f.id for f in unbilled if names is None or f.name in names]
            if chosen:
                project_fee_service.add_fees_to_invoice(inv, chosen)
                db.session.commit()
                db.session.expire_all()
                inv = db.session.get(Invoice, inv_id)

        # expenses and project costs
        exp_spec = spec.get("expenses")
        cost_spec = spec.get("costs")
        if exp_spec or cost_spec:
            chosen_expenses = []
            if exp_spec:
                titles = None if exp_spec == "*" else list(exp_spec)
                q = Expense.query.filter(Expense.invoice_id.is_(None), Expense.status != "rejected")
                chosen_expenses = [e for e in q.order_by(Expense.id.asc()).all() if titles is None or e.title in titles]
            chosen_costs = []
            layout = "cost"
            if cost_spec:
                if isinstance(cost_spec, dict):
                    layout = cost_spec.get("layout") or "cost"
                    items = cost_spec.get("items", "*")
                else:
                    items = cost_spec
                descriptions = None if items == "*" else list(items)
                pids = [project.id] if project else []
                q = ProjectCost.query.filter(ProjectCost.invoice_id.is_(None))
                if pids:
                    q = q.filter(ProjectCost.project_id.in_(pids))
                else:
                    q = q.filter(ProjectCost.project_id.in_([p.id for p in projects.values()]))
                chosen_costs = [
                    c for c in q.order_by(ProjectCost.id.asc()).all()
                    if descriptions is None or c.description in descriptions
                ]
            InvoiceCostsService().add_to_draft(inv, chosen_expenses, chosen_costs, layout if cost_spec else None)
            db.session.commit()
            db.session.expire_all()
            inv = db.session.get(Invoice, inv_id)

        inv = db.session.get(Invoice, inv_id)
        inv.calculate_totals()
        db.session.commit()
        db.session.expire_all()
        inv = db.session.get(Invoice, inv_id)

        status = spec.get("status", "draft")
        if status and status != "draft":
            res = InvoiceService().transition_status(inv, status, actor_id=actor_id)
            if not res.get("success"):
                raise RuntimeError(f"bill {spec['key']} status {status}: {res}")
            db.session.commit()
            db.session.expire_all()
            inv = db.session.get(Invoice, inv_id)

        for payment in spec.get("payments") or []:
            res = PaymentService().create_payment(
                invoice_id=inv_id,
                amount=D(payment["amount"]),
                payment_date=parse_date(payment.get("date")) or date.today(),
                received_by=actor_id,
                method=payment.get("method"),
                reference=payment.get("reference"),
                notes=payment.get("notes"),
                status=payment.get("status", "completed"),
                gateway_fee=D(payment.get("gateway_fee")),
            )
            events.append(
                {
                    "action": "payment",
                    "bill": spec["key"],
                    "ok": bool(res.get("success")),
                    "error": res.get("error"),
                }
            )
            db.session.expire_all()
            inv = db.session.get(Invoice, inv_id)

        for credit in spec.get("credits") or []:
            kind = credit.get("kind", "full")
            if kind == "full":
                cn = CreditNoteService.create_full_credit(
                    db.session.get(Invoice, inv_id),
                    actor_id,
                    reason=credit.get("reason"),
                    auto_issue=bool(credit.get("auto_issue", True)),
                )
            elif kind == "partial":
                lines_now = sorted(
                    db.session.get(Invoice, inv_id).items.all(), key=lambda i: (i.position or 0, i.id or 0)
                )
                specs = []
                for wanted in credit.get("items") or []:
                    target = wanted.get("line")
                    if isinstance(target, str):
                        item = next((i for i in lines_now if i.description == target), None)
                    else:
                        item = lines_now[int(target)]
                    spec_item = {"invoice_item_id": item.id}
                    if wanted.get("quantity") is not None:
                        spec_item["quantity"] = wanted["quantity"]
                    specs.append(spec_item)
                cn = CreditNoteService.create_partial_credit(
                    db.session.get(Invoice, inv_id),
                    actor_id,
                    specs,
                    reason=credit.get("reason"),
                    auto_issue=bool(credit.get("auto_issue", False)),
                )
            elif kind == "amount":
                cn = CreditNoteService.create_amount_credit(
                    db.session.get(Invoice, inv_id),
                    actor_id,
                    D(credit["amount"]),
                    reason=credit.get("reason"),
                    description=credit.get("description"),
                    auto_issue=bool(credit.get("auto_issue", False)),
                )
            else:
                raise ValueError(f"unknown credit kind {kind}")
            events.append({"action": "credit", "bill": spec["key"], "ok": True, "error": None, "credit": cn.id})
            db.session.expire_all()
            inv = db.session.get(Invoice, inv_id)

        if warnings:
            events.append({"action": "warnings", "bill": spec["key"], "warnings": warnings})

    # ---- recurring bills -------------------------------------------------
    recurring_out = []
    recurring_by_ri_id = {}
    for spec in sc.get("recurring_bills") or []:
        client = clients[spec["client"]]
        project = projects[spec["project"]] if spec.get("project") else None
        ri = RecurringInvoice(
            spec["name"],
            project.id if project else None,
            client.id,
            spec["frequency"],
            parse_date(spec["next_run_date"]),
            actor_id,
            interval=int(spec.get("interval", 1)),
            start_date=parse_date(spec.get("start_date")),
            end_date=parse_date(spec.get("end_date")),
            client_name=client.name,
            due_date_days=int(spec.get("due_date_days", 30)),
            tax_rate=D(spec.get("tax_rate"), Decimal("0")),
            tax2_rate=D(spec.get("tax2_rate")) if spec.get("tax2_rate") is not None else None,
            tax2_compound=bool(spec.get("tax2_compound", False)),
            currency_code=spec.get("currency") or settings.currency,
            auto_include_time_entries=bool(spec.get("auto_include_time_entries", True)),
            is_active=bool(spec.get("is_active", True)),
        )
        db.session.add(ri)
        db.session.commit()
        ri_id = ri.id
        recurring_by_ri_id[ri_id] = spec["key"]
        generated = []
        for index, gen in enumerate(spec.get("generations") or [{"force": True}], start=1):
            ri_now = db.session.get(RecurringInvoice, ri_id)
            inv = RecurringInvoiceService().generate_invoice(ri_now, force=bool(gen.get("force", True)))
            db.session.commit()
            if inv is not None:
                gkey = f"{spec['key']}#{index}"
                bill_key[inv.id] = gkey
                bill_order.append(gkey)
                generated.append(gkey)
            else:
                events.append(
                    {"action": "recurring_skipped", "recurring": spec["key"], "generation": index}
                )
        db.session.expire_all()
        ri_now = db.session.get(RecurringInvoice, ri_id)
        recurring_out.append(
            {
                "key": spec["key"],
                "frequency": ri_now.frequency,
                "interval": ri_now.interval,
                "next_run_date": ri_now.next_run_date.isoformat() if ri_now.next_run_date else None,
                "start_date": ri_now.start_date.isoformat() if ri_now.start_date else None,
                "generated": generated,
                "tax_rate": exact(ri_now.tax_rate),
                "tax2_rate": exact(ri_now.tax2_rate) if ri_now.tax2_rate is not None else None,
                "tax2_compound": bool(ri_now.tax2_compound),
            }
        )

    # ---- fee checks (a billed fee cannot change or be deleted) -----------
    fee_checks = []
    for check in sc.get("fee_checks") or []:
        fee = ProjectFee.query.filter_by(name=check["fee"]).order_by(ProjectFee.id.asc()).first()
        if fee is None:
            fee_checks.append({"check": check.get("key"), "ok": False, "code": "not_found"})
            continue
        try:
            if check.get("action", "update") == "update":
                project_fee_service.update_fee(
                    fee,
                    check.get("name", fee.name),
                    parse_date(check["date"]) if check.get("date") else fee.fee_date,
                    D(check.get("amount", fee.amount)),
                )
            else:
                project_fee_service.delete_fee(fee)
            db.session.commit()
            fee_checks.append({"check": check.get("key"), "ok": True, "code": None})
        except FeeError as exc:
            db.session.rollback()
            fee_checks.append({"check": check.get("key"), "ok": False, "code": exc.code})

    # ---- collect outputs (always from the database, never from stale objects)
    db.session.expire_all()
    now_today = date.today()

    def invoice_out(inv_id: int, key: str) -> dict:
        db.session.expire_all()
        inv = db.session.get(Invoice, inv_id)
        lines = sorted(inv.items.all(), key=lambda i: (i.position or 0, i.id or 0))
        line_rows = []
        for item in lines:
            links = (
                InvoiceTimeLink.query.filter(
                    InvoiceTimeLink.invoice_item_id == item.id, InvoiceTimeLink.released_at.is_(None)
                )
                .order_by(InvoiceTimeLink.id.asc())
                .all()
            )
            line_rows.append(
                {
                    "position": int(item.position or 0),
                    "kind": item.kind,
                    "description": item.description,
                    "quantity": money(item.quantity),
                    "unit_price": money(item.unit_price),
                    "total_amount": money(item.total_amount),
                    "line_net": money(item.line_net),
                    "tax_rate": exact(item.tax_rate) if item.tax_rate is not None else None,
                    "tax2_applies": bool(item.tax2_applies),
                    "vat_category": item.vat_category,
                    "discount_percent": money(item.discount_percent or 0),
                    "discount_amount": money(item.discount_amount or 0),
                    "time_entries": [
                        entry_key.get(link.time_entry_id, f"?{link.time_entry_id}") for link in links
                    ],
                }
            )
        prepaid_links = [
            {
                "entry": entry_key.get(link.time_entry_id, f"?{link.time_entry_id}"),
                "hours": exact(link.hours),
            }
            for link in InvoiceTimeLink.query.filter(
                InvoiceTimeLink.invoice_id == inv.id,
                InvoiceTimeLink.invoice_item_id.is_(None),
                InvoiceTimeLink.released_at.is_(None),
            )
            .order_by(InvoiceTimeLink.id.asc())
            .all()
        ]
        tax_lines = [
            {
                "kind": row["kind"],
                "rate": exact(row["rate"]),
                "compound": bool(row["compound"]),
                "taxable": money(row["taxable"]),
                "amount": money(row["amount"]),
            }
            for row in inv.tax_lines()
        ]
        tax_breakdown = [
            {
                "category": row["category"],
                "rate": exact(row["rate"]),
                "taxable": money(row["taxable"]),
                "tax": money(row["tax"]),
            }
            for row in inv.tax_breakdown()
        ]
        tax_rows = [
            {
                "kind": row["kind"],
                "rate": exact(row["rate"]),
                "compound": bool(row.get("compound", False)),
                "amount": money(row["amount"]),
            }
            for row in inv.tax_rows()
        ]
        payments = [
            {
                "amount": money(p.amount),
                "date": p.payment_date.isoformat() if p.payment_date else None,
                "method": p.method,
                "status": p.status,
            }
            for p in sorted(inv.payments.all(), key=lambda p: p.id)
        ]
        credits = []
        for cn in sorted(inv.credits.all(), key=lambda c: c.id):
            cn_items = sorted(cn.items.all(), key=lambda i: (i.position or 0, i.id or 0))
            credits.append(
                {
                    "credit_number": cn.credit_number,
                    "status": cn.status,
                    "issue_date": cn.issue_date.isoformat() if cn.issue_date else None,
                    "subtotal": money(cn.subtotal or 0),
                    "tax_rate": exact(cn.tax_rate) if cn.tax_rate is not None else None,
                    "tax_amount": money(cn.tax_amount or 0),
                    "tax2_rate": exact(cn.tax2_rate) if cn.tax2_rate is not None else None,
                    "tax2_compound": bool(cn.tax2_compound),
                    "tax2_amount": money(cn.tax2_amount or 0),
                    "total_amount": money(cn.total_amount or 0),
                    "amount": money(cn.amount or 0),
                    "lines": [
                        {
                            "position": int(i.position or 0),
                            "description": i.description,
                            "quantity": money(i.quantity),
                            "unit_price": money(i.unit_price),
                            "total_amount": money(i.total_amount),
                            "tax_rate": exact(i.tax_rate) if i.tax_rate is not None else None,
                            "tax2_applies": bool(i.tax2_applies),
                            "discount_amount": money(i.discount_amount or 0),
                        }
                        for i in cn_items
                    ],
                    "tax_lines": [
                        {
                            "kind": row["kind"],
                            "rate": exact(row["rate"]),
                            "compound": bool(row["compound"]),
                            "taxable": money(row["taxable"]),
                            "amount": money(row["amount"]),
                        }
                        for row in cn.tax_lines()
                    ],
                }
            )
        billed_expenses = [
            {
                "title": e.title,
                "amount": money(e.amount),
                "tax_amount": money(e.tax_amount or 0),
                "total_amount": money(e.total_amount),
                "status": e.status,
            }
            for e in sorted(inv.expenses.all(), key=lambda e: e.id)
        ]
        return {
            "key": key,
            "invoice_number": inv.invoice_number,
            "status": inv.status,
            "payment_status": inv.payment_status,
            "issue_date": inv.issue_date.isoformat() if inv.issue_date else None,
            "due_date": inv.due_date.isoformat() if inv.due_date else None,
            "currency": inv.currency_code,
            "client": client_key.get(inv.client_id),
            "project": project_key.get(inv.project_id) if inv.project_id else None,
            "recurring_invoice": recurring_by_ri_id.get(inv.recurring_invoice_id)
            if inv.recurring_invoice_id
            else None,
            "subtotal": money(inv.subtotal),
            "discount_percent": money(inv.discount_percent or 0),
            "discount_amount": money(inv.discount_amount or 0),
            "tax_rate": exact(inv.tax_rate),
            "tax_amount": money(inv.tax_amount),
            "tax2_rate": exact(inv.tax2_rate) if inv.tax2_rate is not None else None,
            "tax2_compound": bool(inv.tax2_compound),
            "tax2_amount": money(inv.tax2_amount or 0),
            "first_tax_amount": money(inv.first_tax_amount),
            "total_amount": money(inv.total_amount),
            "amount_paid": money(inv.amount_paid or 0),
            "outstanding_amount": money(inv.outstanding_amount),
            "late_fee_amount": money(inv.late_fee_amount or 0),
            "is_overdue": bool(inv.is_overdue),
            "lines": line_rows,
            "prepaid_links": prepaid_links,
            "tax_lines": tax_lines,
            "tax_breakdown": tax_breakdown,
            "tax_rows": tax_rows,
            "payments": payments,
            "credits": credits,
            "expenses": billed_expenses,
        }

    bills_out = []
    for key in bill_order:
        inv_id = next(i for i, k in bill_key.items() if k == key)
        bills_out.append(invoice_out(inv_id, key))

    # hours
    hours_out = []
    for key in sorted(entries.keys()):
        db.session.expire_all()
        entry = db.session.get(TimeEntry, entries[key])
        er = resolve_entry_rate(entry)
        hours = round_quantity(Decimal(str(entry.duration_seconds or 0)) / Decimal("3600"))
        prepaid_seconds = sum(
            int(row.seconds_consumed or 0)
            for row in ClientPrepaidConsumption.query.filter_by(time_entry_id=entry.id).all()
        )
        cost = resolve_entry_cost(entry)
        hours_out.append(
            {
                "key": key,
                "user": user_key.get(entry.user_id),
                "project": project_key.get(entry.project_id) if entry.project_id else None,
                "client": client_key.get(entry.client_id) if entry.client_id else None,
                "task": task_key.get(entry.task_id) if entry.task_id else None,
                "start": entry.start_time.isoformat() if entry.start_time else None,
                "end": entry.end_time.isoformat() if entry.end_time else None,
                "duration_seconds": int(entry.duration_seconds or 0),
                "break_seconds": int(entry.break_seconds or 0),
                "hours": money(hours),
                "billable": bool(entry.billable),
                "paid": bool(entry.paid),
                "invoice_number": entry.invoice_number,
                "saved_rate": exact(entry.billable_rate) if entry.billable_rate is not None else None,
                "rate": exact(er.rate),
                "rate_found": bool(er.found),
                "amount": money(hours * er.rate),
                "cost_rate": exact(cost) if cost is not None else None,
                "cost_amount": money(hours * cost) if cost is not None else "0.00",
                "prepaid_hours": money(Decimal(prepaid_seconds) / Decimal("3600")),
            }
        )

    # weekly sums (old billable_money for each ISO week of the entry's local start date)
    finished = TimeEntry.query.filter(TimeEntry.end_time.isnot(None)).all()
    weeks = {}
    for entry in finished:
        if not entry.start_time:
            continue
        iso = entry.start_time.date().isocalendar()
        weeks.setdefault((iso[0], iso[1]), []).append(entry)
    weekly_out = []
    for (iso_year, iso_week) in sorted(weeks.keys()):
        monday = date.fromisocalendar(iso_year, iso_week, 1)
        start_dt = datetime.combine(monday, time.min)
        end_dt = start_dt + timedelta(days=7)
        window = TimeEntry.query.filter(TimeEntry.start_time >= start_dt, TimeEntry.start_time < end_dt)
        window_finished = window.filter(TimeEntry.end_time.isnot(None)).all()
        tracked = sum(int(e.duration_seconds or 0) for e in window_finished)
        billable_seconds = sum(int(e.duration_seconds or 0) for e in window_finished if e.billable)
        money_week = billable_money(window)
        weekly_out.append(
            {
                "week": f"{iso_year}-W{iso_week:02d}",
                "start": monday.isoformat(),
                "end": (monday + timedelta(days=6)).isoformat(),
                "tracked_seconds": tracked,
                "tracked_hours": money(Decimal(tracked) / Decimal("3600")),
                "billable_seconds": billable_seconds,
                "billable_hours": money(Decimal(billable_seconds) / Decimal("3600")),
                "billable_money": money(money_week),
            }
        )

    # reports
    all_finished_q = TimeEntry.query.filter(TimeEntry.end_time.isnot(None))
    billable_total = billable_money(all_finished_q)
    budget_total = billable_money(all_finished_q, budget=True)
    lab = labor_cost(TimeEntry.query)

    projects_out = []
    for key in sorted(projects.keys()):
        db.session.expire_all()
        project = db.session.get(Project, projects[key].id)
        projects_out.append(
            {
                "key": key,
                "hourly_rate": exact(project.hourly_rate) if project.hourly_rate is not None else None,
                "is_fixed_fee": bool(project.is_fixed_fee),
                "estimated_cost": money(Decimal(str(project.estimated_cost))),
                "budget_consumed_amount": money(Decimal(str(project.budget_consumed_amount))),
                "budget_amount": money(project.budget_amount) if project.budget_amount is not None else None,
                "budget_threshold_percent": int(project.budget_threshold_percent or 80),
                "budget_threshold_exceeded": bool(project.budget_threshold_exceeded),
                "total_project_value": money(Decimal(str(project.total_project_value))),
                "total_hours": money(Decimal(str(project.total_hours))),
                "total_billable_hours": money(Decimal(str(project.total_billable_hours))),
                "total_billable_costs": money(Decimal(str(project.total_billable_costs))),
            }
        )

    clients_out = []
    for key in sorted(clients.keys()):
        db.session.expire_all()
        client = db.session.get(Client, clients[key].id)
        clients_out.append(
            {
                "key": key,
                "default_hourly_rate": exact(client.default_hourly_rate)
                if client.default_hourly_rate is not None
                else None,
                "billable": bool(client.billable),
                "estimated_total_cost": money(Decimal(str(client.estimated_total_cost))),
                "prepaid_hours_monthly": exact(client.prepaid_hours_monthly)
                if client.prepaid_hours_monthly is not None
                else None,
                "prepaid_reset_day": int(client.prepaid_reset_day or 1),
            }
        )

    prepaid_out = []
    for row in ClientPrepaidConsumption.query.order_by(ClientPrepaidConsumption.id.asc()).all():
        inv = db.session.get(Invoice, row.invoice_id) if row.invoice_id else None
        prepaid_out.append(
            {
                "client": client_key.get(row.client_id),
                "entry": entry_key.get(row.time_entry_id, f"?{row.time_entry_id}"),
                "month": row.allocation_month.isoformat() if row.allocation_month else None,
                "seconds": int(row.seconds_consumed or 0),
                "hours": money(Decimal(row.seconds_consumed or 0) / Decimal("3600")),
                "invoice": bill_key.get(row.invoice_id) if row.invoice_id else None,
                "invoice_number": inv.invoice_number if inv else None,
            }
        )
    prepaid_summaries = []
    for key in sorted(clients.keys()):
        db.session.expire_all()
        client = db.session.get(Client, clients[key].id)
        if not client.prepaid_plan_enabled:
            continue
        pids = [p.id for p in Project.query.filter_by(client_id=client.id).all()]
        conditions = [TimeEntry.client_id == client.id]
        if pids:
            conditions.append(TimeEntry.project_id.in_(pids))
        client_entries = TimeEntry.query.filter(or_(*conditions)).order_by(TimeEntry.start_time.asc()).all()
        for summary in PrepaidHoursAllocator(client=client).build_summary(client_entries):
            prepaid_summaries.append(
                {
                    "client": key,
                    "month": summary.allocation_month.isoformat(),
                    "plan_hours": exact(summary.plan_hours),
                    "consumed_hours": exact(summary.consumed_hours),
                    "remaining_hours": exact(summary.remaining_hours),
                }
            )

    expenses_out = []
    for spec in sc.get("expenses") or []:
        db.session.expire_all()
        exp = db.session.get(Expense, expenses[spec["key"]])
        expenses_out.append(
            {
                "key": spec["key"],
                "title": exp.title,
                "amount": money(exp.amount),
                "tax_amount": money(exp.tax_amount or 0),
                "tax_rate": exact(exp.tax_rate or 0),
                "total_amount": money(exp.total_amount),
                "status": exp.status,
                "invoiced": bool(exp.invoiced),
                "invoice": bill_key.get(exp.invoice_id) if exp.invoice_id else None,
            }
        )

    mileage_out = []
    for spec, row_id, expense_id in mileage_rows:
        db.session.expire_all()
        row = db.session.get(Mileage, row_id)
        exp = db.session.get(Expense, expense_id) if expense_id else None
        mileage_out.append(
            {
                "key": spec.get("key"),
                "calculated_amount": money(row.calculated_amount),
                "total_amount": money(str(row.total_amount)),
                "total_distance_km": money(str(row.total_distance_km)),
                "distance_miles": exact(Decimal(str(row.distance_miles))) if row.distance_miles else None,
                "is_round_trip": bool(row.is_round_trip),
                "expense_title": exp.title if exp else None,
                "expense_amount": money(exp.amount) if exp else None,
                "expense_total": money(exp.total_amount) if exp else None,
            }
        )

    per_diem_out = []
    for spec, row_id, expense_id in per_diem_rows:
        db.session.expire_all()
        row = db.session.get(PerDiem, row_id)
        exp = db.session.get(Expense, expense_id) if expense_id else None
        per_diem_out.append(
            {
                "key": spec.get("key"),
                "full_days": int(row.full_days or 0),
                "half_days": int(row.half_days or 0),
                "total_days": exact(Decimal(str(row.total_days))),
                "calculated_amount": money(row.calculated_amount),
                "expense_title": exp.title if exp else None,
                "expense_amount": money(exp.amount) if exp else None,
            }
        )

    fees_out = []
    for fee in ProjectFee.query.order_by(ProjectFee.id.asc()).all():
        fees_out.append(
            {
                "project": project_key.get(fee.project_id),
                "name": fee.name,
                "date": fee.fee_date.isoformat(),
                "amount": money(fee.amount),
                "billed": bool(fee.is_billed),
                "invoice": bill_key.get(fee.invoice_id) if fee.invoice_id else None,
            }
        )
    fee_totals = {}
    if projects:
        totals = fees_total_by_project(
            date.min, date.max, [p.id for p in projects.values()]
        )
        fee_totals = {project_key.get(pid): money(amount) for pid, amount in totals.items()}

    milestones_out = []
    for key in sorted(milestones.keys()):
        db.session.expire_all()
        ms = db.session.get(Milestone, milestones[key].id)
        milestones_out.append(
            {
                "key": key,
                "name": ms.name,
                "status": ms.status,
                "due_date": ms.due_date.isoformat() if ms.due_date else None,
                "task_count": ms.task_count,
                "completed_task_count": ms.completed_task_count,
                "progress_percentage": ms.progress_percentage,
                "is_overdue": bool(ms.is_overdue),
            }
        )

    currencies_out = [
        {"code": c.code, "decimal_places": int(c.decimal_places)}
        for c in Currency.query.order_by(Currency.code.asc()).all()
    ]

    return {
        "scenario": sc["name"],
        "clock": sc.get("clock"),
        "events": events,
        "hours": hours_out,
        "bills": bills_out,
        "recurring": recurring_out,
        "fee_checks": fee_checks,
        "report": {
            "hours_total_seconds": sum(int(e.duration_seconds or 0) for e in finished),
            "billable_money": money(billable_total),
            "budget_money": money(budget_total),
            "labor_cost": {
                "cost": money(lab.cost),
                "hours": money(lab.hours),
                "unknown_hours": money(lab.unknown_hours),
            },
            "weekly": weekly_out,
            "projects": projects_out,
            "clients": clients_out,
            "prepaid": prepaid_out,
            "prepaid_summaries": prepaid_summaries,
            "expenses": expenses_out,
            "mileage": mileage_out,
            "per_diems": per_diem_out,
            "fees": fees_out,
            "fee_totals": fee_totals,
            "milestones": milestones_out,
            "currencies": currencies_out,
            "today": now_today.isoformat(),
        },
    }


# ---------------------------------------------------------------------------
# command line
# ---------------------------------------------------------------------------
def _all_scenarios():
    if not os.path.isdir(SCEN_DIR):
        return []
    return sorted(
        os.path.join(SCEN_DIR, f) for f in os.listdir(SCEN_DIR) if f.endswith(".json")
    )


def _spawn(paths, out_dir, jobs):
    env = dict(os.environ)
    env["PYTHONDONTWRITEBYTECODE"] = "1"
    create_no_window = getattr(subprocess, "CREATE_NO_WINDOW", 0)

    def run_one_child(path):
        return subprocess.run(
            [sys.executable, os.path.abspath(__file__), path, "--out", out_dir],
            env=env,
            creationflags=create_no_window,
        )

    failed = []
    with concurrent.futures.ThreadPoolExecutor(max_workers=jobs) as pool:
        futures = {pool.submit(run_one_child, p): p for p in paths}
        for future in concurrent.futures.as_completed(futures):
            path = futures[future]
            code = future.result().returncode
            if code != 0:
                failed.append((path, code))
    return failed


def main(argv=None) -> int:
    parser = argparse.ArgumentParser(description="Run compare scenarios on the old Python program.")
    parser.add_argument("scenario", nargs="?", help="path to a scenario json")
    parser.add_argument("--all", action="store_true", help="run every scenario in scenarios/")
    parser.add_argument("--jobs", type=int, default=10, help="processes for --all (default 10)")
    parser.add_argument("--out", default=DEFAULT_OUT, help="folder for <scenario>.json")
    args = parser.parse_args(argv)

    if args.all:
        paths = _all_scenarios()
        if not paths:
            print("no scenarios found in", SCEN_DIR)
            return 1
        failed = _spawn(paths, args.out, max(1, args.jobs))
        if failed:
            print(f"FAILED {len(failed)} of {len(paths)}:", ", ".join(os.path.basename(p) for p, _ in failed))
            return 1
        print(f"ok: {len(paths)} scenarios -> {os.path.abspath(args.out)}")
        return 0
    if not args.scenario:
        parser.print_help()
        return 2
    try:
        result = run_scenario(args.scenario, args.out)
    except Exception:
        traceback.print_exc()
        return 1
    print(
        f"ok {result['scenario']}: {len(result['hours'])} hours, {len(result['bills'])} bills, "
        f"{len(result['events'])} events"
    )
    return 0


if __name__ == "__main__":
    sys.exit(main())
