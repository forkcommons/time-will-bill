"""Import a fetched Harvest account export into TimeTracker.

The loader covers people, clients, contacts, projects, tasks, rates, hours, invoices,
payments and expenses. Time off is reported as not loaded yet.
"""

from __future__ import annotations

import json
import os
import secrets
from collections import defaultdict
from dataclasses import dataclass, field
from datetime import date, datetime, time, timedelta
from datetime import timezone as datetime_timezone
from decimal import ROUND_HALF_UP, Decimal, InvalidOperation
from pathlib import Path
from typing import Any, Callable
from zoneinfo import ZoneInfo, ZoneInfoNotFoundError

from sqlalchemy import event
from sqlalchemy.orm import joinedload

from app import db
from app.models import (
    Client,
    Contact,
    HarvestImportMap,
    Project,
    RateOverride,
    Settings,
    Task,
    TimeEntry,
    User,
    UserCostRate,
)

HANDLED_RESOURCES = frozenset(
    {
        "users",
        "billable_rates",
        "cost_rates",
        "clients",
        "contacts",
        "projects",
        "user_assignments",
        "task_assignments",
        "tasks",
        "time_entries",
    }
)
REPORT_KINDS = (
    "users",
    "clients",
    "contacts",
    "projects",
    "tasks",
    "rates",
    "time_entries",
    "expense_categories",
    "expenses",
    "invoices",
    "payments",
)
MONEY_HANDLED_RESOURCES = frozenset({"expense_categories", "expenses", "invoices", "invoice_payments"})
READ_ONLY_RESOURCES = frozenset({"company"})
NOT_LOADED_SKIP_RESOURCES = HANDLED_RESOURCES | MONEY_HANDLED_RESOURCES | READ_ONLY_RESOURCES
SKIPPED_KINDS_THAT_FAIL = ("users", "clients", "projects", "tasks", "expenses", "invoices", "payments")
PROJECT_FACT_KEYS = (
    "currency",
    "starts_on",
    "ends_on",
    "fee",
    "fee_schedule",
    "milestones",
    "budget_by",
    "budget",
    "cost_budget",
    "budget_is_monthly",
    "tags",
    "bill_by",
    "notify_when_over_budget",
    "over_budget_notification_percentage",
)
BATCH_SIZE = 1000
RATE_DIFFERENCE_EXAMPLES = 50
RATE_ROUNDING_TOLERANCE_SECONDS = Decimal("0.5")
RATE_STORAGE_STEP = Decimal("0.0001")


class HarvestLoadError(ValueError):
    """A Harvest export cannot be loaded as requested."""


@dataclass
class HarvestLoadContext:
    """Shared state for the ordered import steps and the final report."""

    folder: Path
    account_id: str
    admin_user_id: int
    resources: dict[str, Any]
    raw: dict[str, list[Any]]
    map_lookup: dict[tuple[str, str], HarvestImportMap]
    warnings: list[str]
    today: date
    default_currency: str
    created: dict[str, int] = field(default_factory=lambda: {kind: 0 for kind in REPORT_KINDS})
    already_there: dict[str, int] = field(default_factory=lambda: {kind: 0 for kind in REPORT_KINDS})
    skipped: dict[str, int] = field(default_factory=lambda: {kind: 0 for kind in REPORT_KINDS})
    running_timers: list[dict[str, Any]] = field(default_factory=list)
    harvest_administrators: list[dict[str, Any]] = field(default_factory=list)
    approval_feature: bool = False
    money_files_index: dict[str, Any] = field(default_factory=dict)
    money_raw: dict[str, Any] = field(default_factory=dict)
    receipt_copy_tasks: list[Any] = field(default_factory=list)
    receipt_missing_ids: list[str] = field(default_factory=list)


LoadStep = Callable[[HarvestLoadContext], None]


def load_export(folder: Path, admin_user_id: int, *, dry_run: bool = False) -> dict[str, Any]:
    """Load a fetched Harvest export in one database transaction and return a report.

    Decimal values in the returned report are exact Decimal instances. A dry run performs the
    same checks and calculations, then rolls the transaction back.
    """
    folder = Path(folder)
    copied_receipts: list[str] = []
    committed = False
    try:
        manifest, resources, raw, warnings = _prepare_export(folder)
        account_id = str(manifest["account_id"])
        admin_user = db.session.get(User, admin_user_id)
        if admin_user is None:
            raise HarvestLoadError(f"Admin user {admin_user_id} was not found")

        settings = Settings.get_settings()
        today = _today_from_settings(settings)
        default_currency = str(getattr(settings, "currency", "") or "").strip()[:3]

        context = HarvestLoadContext(
            folder=folder,
            account_id=account_id,
            admin_user_id=admin_user_id,
            resources=resources,
            raw=raw,
            map_lookup=_load_maps(account_id),
            warnings=warnings,
            today=today,
            default_currency=default_currency,
        )

        import_steps: tuple[LoadStep, ...] = (
            _load_users,
            _load_cost_rates,
            _load_clients,
            _load_contacts,
            _load_projects,
            _load_tasks,
            _load_rates,
            _load_time_entries,
        )
        session = db.session()

        def fail_on_unexpected_commit(_session: Any) -> None:
            raise HarvestLoadError(
                "Something tried to save during the Harvest load steps or report, so the load was stopped."
            )

        event.listen(session, "before_commit", fail_on_unexpected_commit)
        try:
            for step in import_steps:
                step(context)

            from app.services.harvest_move import load_money

            load_money.run_money_steps(context)

            db.session.flush()
            local_ids = _plain_local_ids(context.map_lookup)
            db.session.expire_all()
            report = _build_report(context, local_ids=local_ids, dry_run=dry_run)
        finally:
            event.remove(session, "before_commit", fail_on_unexpected_commit)

        if not report["ok"]:
            db.session.rollback()
            report["saved"] = False
        elif dry_run:
            db.session.rollback()
            report["saved"] = False
        else:
            if context.receipt_copy_tasks:
                copied_receipts = load_money.copy_receipts(context.receipt_copy_tasks)
            db.session.commit()
            committed = True
            if copied_receipts:
                report["receipts"]["copied"] = len(copied_receipts)
                report["receipts"]["copied_ids"] = copied_receipts
            report["saved"] = True
        return report
    except Exception:
        if copied_receipts and not committed:
            try:
                from app.services.harvest_move import load_money as money

                money.remove_receipts(context.receipt_copy_tasks)
            except Exception:
                pass
        try:
            db.session.rollback()
        except Exception:
            db.session.close()
        raise


def _flush_maps(
    context: HarvestLoadContext,
    pending: list[tuple[Any, str, dict[str, Any] | None]],
    kind: str,
) -> None:
    if not pending:
        return
    db.session.flush()
    maps = [
        _make_map(context.account_id, context.map_lookup, kind, harvest_id, obj.id, data)
        for obj, harvest_id, data in pending
    ]
    db.session.add_all(maps)
    db.session.flush()


def _load_users(context: HarvestLoadContext) -> None:
    raw_users = _raw_rows(context.raw.get("users"))
    billable_rates_by_user = _rows_by_user(context.raw.get("billable_rates"))
    cost_rates_by_user = _rows_by_user(context.raw.get("cost_rates"))

    users_by_id = {user.id: user for user in User.query.all()}
    users_by_email: dict[str, list[User]] = defaultdict(list)
    used_usernames: set[str] = set()
    for user in users_by_id.values():
        if user.username:
            used_usernames.add(user.username.casefold())
        if user.email and user.email.strip():
            users_by_email[user.email.strip().casefold()].append(user)

    pending: list[tuple[User, str, dict[str, Any] | None]] = []
    for row in raw_users:
        harvest_id = _id_str(row.get("id"))
        if harvest_id is None:
            context.skipped["users"] += 1
            context.warnings.append("Skipped a Harvest user without an id")
            continue
        raw_email = str(row.get("email") or "").strip()
        email, email_too_long = _fit_text(
            context,
            User,
            "email",
            raw_email,
            record=f"user {harvest_id}",
            drop_if_too_long=True,
        )
        raw_full_name = _full_name(row)
        full_name, full_name_too_long = _fit_text(
            context,
            User,
            "full_name",
            raw_full_name,
            record=f"user {harvest_id}",
        )
        user_data = {
            "weekly_capacity": row.get("weekly_capacity"),
            "access_roles": row.get("access_roles") or [],
            "cost_rates": cost_rates_by_user.get(harvest_id, []),
            "billable_rates": billable_rates_by_user.get(harvest_id, []),
        }
        if email_too_long:
            user_data["email"] = raw_email
        if full_name_too_long:
            user_data["full_name"] = raw_full_name
        existing_map = context.map_lookup.get(("user", harvest_id))
        local_user: User | None = None
        if existing_map is not None:
            local_user = users_by_id.get(existing_map.local_id)
            context.already_there["users"] += 1
        else:
            matches = users_by_email.get(raw_email.casefold(), []) if raw_email else []
            if len(matches) == 1:
                local_user = matches[0]
                pending.append((local_user, harvest_id, user_data))
                context.already_there["users"] += 1
            else:
                username = _unique_username(raw_email, harvest_id, used_usernames)
                local_user = User(
                    username=username,
                    role="user",
                    email=email or None,
                    full_name=full_name,
                )
                local_user.is_active = bool(row.get("is_active", True))
                local_user.email_notifications = False
                local_user.set_password(secrets.token_urlsafe(32))
                db.session.add(local_user)
                used_usernames.add(username.casefold())
                pending.append((local_user, harvest_id, user_data))
                context.created["users"] += 1
                if len(matches) > 1:
                    context.warnings.append(
                        f"Harvest user {harvest_id} has email '{raw_email}', which matches multiple local users; "
                        "a new regular user was created instead."
                    )
        if _is_harvest_admin(row):
            context.harvest_administrators.append(
                {
                    "id": row.get("id"),
                    "email": raw_email or None,
                    "name": full_name,
                    "username": local_user.username if local_user is not None else None,
                }
            )
    _flush_maps(context, pending, "user")


def _load_cost_rates(context: HarvestLoadContext) -> None:
    raw_cost_rates = _raw_rows(context.raw.get("cost_rates"))
    existing_keys = {
        (user_id, start_date)
        for user_id, start_date in UserCostRate.query.with_entities(
            UserCostRate.user_id, UserCostRate.start_date
        ).all()
    }
    for row in raw_cost_rates:
        user_harvest_id = _id_str(row.get("_user_id"))
        user_map = context.map_lookup.get(("user", user_harvest_id)) if user_harvest_id is not None else None
        user_id = user_map.local_id if user_map is not None else None
        if user_id is None:
            continue
        amount = _to_decimal(row.get("amount"))
        if amount is None or amount < 0:
            continue
        if _has_more_than_four_decimals(amount):
            amount = amount.quantize(RATE_STORAGE_STEP, rounding=ROUND_HALF_UP)
        try:
            start_date = _parse_date(row.get("start_date"))
        except ValueError:
            continue
        key = (user_id, start_date)
        if key in existing_keys:
            continue
        db.session.add(UserCostRate(user_id=user_id, cost_rate=amount, start_date=start_date))
        existing_keys.add(key)


def _load_clients(context: HarvestLoadContext) -> None:
    raw_clients = _raw_rows(context.raw.get("clients"))
    client_names = {name.casefold() for (name,) in Client.query.with_entities(Client.name).all() if name}
    pending: list[tuple[Client, str, dict[str, Any] | None]] = []

    for row in raw_clients:
        harvest_id = _id_str(row.get("id"))
        if harvest_id is None:
            context.skipped["clients"] += 1
            context.warnings.append("Skipped a Harvest client without an id")
            continue
        if ("client", harvest_id) in context.map_lookup:
            context.already_there["clients"] += 1
            continue
        base_name = str(row.get("name") or f"Harvest Client {harvest_id}").strip()[:200].rstrip()
        if not base_name:
            base_name = f"Harvest Client {harvest_id}"
        final_name = base_name
        if base_name.casefold() in client_names:
            final_name = _unique_client_name(base_name, harvest_id, client_names)
            context.warnings.append(
                f"Client '{base_name}' already exists; Harvest client {harvest_id} was imported as '{final_name}'."
            )
        client = Client(
            name=final_name,
            address=_address_text(row.get("address")),
            created_by=context.admin_user_id,
        )
        client.status = "active" if row.get("is_active", True) else "inactive"
        db.session.add(client)
        client_names.add(final_name.casefold())
        pending.append((client, harvest_id, {"currency": row.get("currency")}))
        context.created["clients"] += 1
    _flush_maps(context, pending, "client")


def _load_contacts(context: HarvestLoadContext) -> None:
    raw_contacts = _raw_rows(context.raw.get("contacts"))
    local_client_ids = {row[0] for row in Client.query.with_entities(Client.id).all()}
    pending: list[tuple[Contact, str, dict[str, Any] | None]] = []

    for row in raw_contacts:
        harvest_id = _id_str(row.get("id"))
        if harvest_id is None:
            context.skipped["contacts"] += 1
            context.warnings.append("Skipped a Harvest contact without an id")
            continue
        if ("contact", harvest_id) in context.map_lookup:
            context.already_there["contacts"] += 1
            continue
        client_harvest_id = _linked_id(row, "client")
        client_map = context.map_lookup.get(("client", client_harvest_id)) if client_harvest_id is not None else None
        client_id = client_map.local_id if client_map is not None else None
        if client_id is None or client_id not in local_client_ids:
            context.skipped["contacts"] += 1
            context.warnings.append(f"Skipped Harvest contact {harvest_id}: its client is not in the import.")
            continue
        first_name_source = str(row.get("first_name") or "").strip()
        last_name_source = str(row.get("last_name") or "").strip()
        email_source = str(row.get("email") or "").strip()
        first_name, first_name_cut = _fit_text(
            context, Contact, "first_name", first_name_source, record=f"contact {harvest_id}"
        )
        last_name, last_name_cut = _fit_text(
            context, Contact, "last_name", last_name_source, record=f"contact {harvest_id}"
        )
        email, email_cut = _fit_text(
            context,
            Contact,
            "email",
            email_source,
            record=f"contact {harvest_id}",
            drop_if_too_long=True,
        )
        phone, phone_cut = _fit_text(context, Contact, "phone", row.get("phone_office"), record=f"contact {harvest_id}")
        mobile, mobile_cut = _fit_text(
            context, Contact, "mobile", row.get("phone_mobile"), record=f"contact {harvest_id}"
        )
        title, title_cut = _fit_text(context, Contact, "title", row.get("title"), record=f"contact {harvest_id}")
        contact = Contact(
            client_id=client_id,
            first_name=first_name or "",
            last_name=last_name or "",
            created_by=context.admin_user_id,
            email=email or None,
            phone=phone,
            mobile=mobile,
            title=title,
        )
        db.session.add(contact)
        extras: dict[str, Any] = {}
        if first_name_cut:
            extras["first_name"] = first_name_source
        if last_name_cut:
            extras["last_name"] = last_name_source
        if email_cut:
            extras["email"] = email_source
        if phone_cut:
            extras["phone"] = str(row.get("phone_office")).strip()
        if mobile_cut:
            extras["mobile"] = str(row.get("phone_mobile")).strip()
        if title_cut:
            extras["title"] = str(row.get("title")).strip()
        if row.get("fax") not in (None, ""):
            extras["fax"] = row.get("fax")
        pending.append((contact, harvest_id, extras or None))
        context.created["contacts"] += 1
    _flush_maps(context, pending, "contact")


def _load_projects(context: HarvestLoadContext) -> None:
    raw_projects = _raw_rows(context.raw.get("projects"))
    raw_task_assignments = _raw_rows(context.raw.get("task_assignments"))
    raw_user_assignments = _raw_rows(context.raw.get("user_assignments"))
    raw_tasks = _raw_rows(context.raw.get("tasks"))

    local_client_ids = {row[0] for row in Client.query.with_entities(Client.id).all()}
    project_codes = {
        code.casefold()
        for (code,) in Project.query.with_entities(Project.code).filter(Project.code.isnot(None)).all()
        if code
    }
    tasks_by_id = {hid: row for row in raw_tasks if (hid := _id_str(row.get("id"))) is not None}
    task_assignments_by_project: dict[str, list[dict[str, Any]]] = defaultdict(list)
    for row in raw_task_assignments:
        project_id = _linked_id(row, "project")
        if project_id is not None:
            task_assignments_by_project[project_id].append(row)
    user_assignments_by_project: dict[str, list[dict[str, Any]]] = defaultdict(list)
    for row in raw_user_assignments:
        project_id = _linked_id(row, "project")
        if project_id is not None:
            user_assignments_by_project[project_id].append(row)

    pending: list[tuple[Project, str, dict[str, Any] | None]] = []
    for row in raw_projects:
        harvest_id = _id_str(row.get("id"))
        if harvest_id is None:
            context.skipped["projects"] += 1
            context.warnings.append("Skipped a Harvest project without an id")
            continue
        client_harvest_id = _linked_id(row, "client")
        client_map = context.map_lookup.get(("client", client_harvest_id)) if client_harvest_id is not None else None
        client_id = client_map.local_id if client_map is not None else None
        existing_map = context.map_lookup.get(("project", harvest_id))
        if existing_map is not None:
            context.already_there["projects"] += 1
            continue

        name = str(row.get("name") or f"Harvest Project {harvest_id}").strip()[:200].rstrip()
        if not name:
            name = f"Harvest Project {harvest_id}"
        bill_by = str(row.get("bill_by") or "").strip()
        if client_id is None or client_id not in local_client_ids:
            context.skipped["projects"] += 1
            context.warnings.append(
                f"Skipped Harvest project {harvest_id} ('{name}'): its client is not in the import."
            )
            continue

        project_data, project_warnings = _project_extra_data(
            row,
            harvest_id,
            bill_by,
            task_assignments_by_project,
            tasks_by_id,
            user_assignments_by_project,
        )
        context.warnings.extend(project_warnings)

        raw_code = str(row.get("code") or "").strip()
        final_code: str | None = None
        if raw_code:
            if len(raw_code) > 20:
                project_data["code"] = raw_code
                context.warnings.append(
                    f"Project '{name}': code '{raw_code}' was not imported because it is longer than 20 characters."
                )
            elif raw_code.casefold() in project_codes:
                project_data["code"] = raw_code
                context.warnings.append(
                    f"Project '{name}': code '{raw_code}' was not imported because it is already in use."
                )
            else:
                final_code = raw_code
                project_codes.add(raw_code.casefold())

        project = Project(
            name=name,
            client_id=client_id,
            description=row.get("notes"),
            billable=bool(row.get("is_billable", True)),
            code=final_code,
            created_by=context.admin_user_id,
            status="active" if row.get("is_active", True) else "archived",
        )

        budget_by = str(row.get("budget_by") or "").strip().casefold()
        if budget_by == "project":
            estimated_hours = _to_decimal(row.get("budget"))
            if estimated_hours is not None:
                project.estimated_hours = float(estimated_hours)
        elif budget_by == "project_cost":
            budget_amount = _to_decimal(row.get("cost_budget"))
            if budget_amount is not None:
                project.budget_amount = budget_amount
        percentage = _to_decimal(row.get("over_budget_notification_percentage"))
        if percentage is not None:
            whole = int(percentage.quantize(Decimal("1"), rounding=ROUND_HALF_UP))
            project.budget_threshold_percent = max(1, min(100, whole))

        if bill_by.casefold() == "project":
            hourly_rate = _to_decimal(row.get("hourly_rate"))
            if hourly_rate is not None:
                project.hourly_rate = hourly_rate
        else:
            project.hourly_rate = None

        db.session.add(project)
        pending.append((project, harvest_id, project_data or None))
        context.created["projects"] += 1
    _flush_maps(context, pending, "project")


def _load_tasks(context: HarvestLoadContext) -> None:
    raw_task_assignments = _raw_rows(context.raw.get("task_assignments"))
    raw_tasks = _raw_rows(context.raw.get("tasks"))
    raw_time_entries = _raw_rows(context.raw.get("time_entries"))
    raw_projects = _raw_rows(context.raw.get("projects"))

    local_project_ids = {row[0] for row in Project.query.with_entities(Project.id).all()}
    tasks_by_id = {hid: row for row in raw_tasks if (hid := _id_str(row.get("id"))) is not None}
    project_bill_by = {
        hid: str(row.get("bill_by") or "").strip().casefold()
        for row in raw_projects
        if (hid := _id_str(row.get("id"))) is not None
    }

    pair_meta: dict[tuple[str, str], dict[str, Any]] = {}
    for row in raw_task_assignments:
        project_id = _linked_id(row, "project")
        task_id = _linked_id(row, "task")
        if project_id is None or task_id is None:
            continue
        task_global = tasks_by_id.get(task_id, {})
        pair_meta[(project_id, task_id)] = {
            "assignment": row,
            "task_global": task_global,
            "task_name": _task_name(row, task_global, task_id),
        }
    for row in raw_time_entries:
        project_id = _linked_id(row, "project")
        task_id = _linked_id(row, "task")
        if project_id is None or task_id is None or (project_id, task_id) in pair_meta:
            continue
        task_global = tasks_by_id.get(task_id, {})
        pair_meta[(project_id, task_id)] = {
            "assignment": None,
            "task_global": task_global,
            "task_name": _task_name(row, task_global, task_id),
        }

    pending: list[tuple[Task, str, dict[str, Any] | None]] = []
    rounded_task_rate_count = 0
    for (project_harvest_id, task_harvest_id), meta in pair_meta.items():
        map_harvest_id = f"{project_harvest_id}:{task_harvest_id}"
        if ("project_task", map_harvest_id) in context.map_lookup:
            context.already_there["tasks"] += 1
            continue
        project_map = context.map_lookup.get(("project", project_harvest_id))
        project_id = project_map.local_id if project_map is not None else None
        if project_id is None or project_id not in local_project_ids:
            context.skipped["tasks"] += 1
            context.warnings.append(f"Skipped Harvest task {map_harvest_id}: its project is not in the import.")
            continue
        assignment = meta["assignment"]
        task_global = meta["task_global"]
        assignment_is_active = assignment.get("is_active") if isinstance(assignment, dict) else None
        is_active = task_global.get("is_active", True) if assignment_is_active is None else assignment_is_active
        task_name = meta["task_name"][:200].rstrip() or f"Task {task_harvest_id}"
        task_hourly_rate = None
        if project_bill_by.get(project_harvest_id) == "tasks" and isinstance(assignment, dict):
            raw_rate = _to_decimal(assignment.get("hourly_rate"))
            if raw_rate is not None:
                task_hourly_rate = raw_rate.quantize(Decimal("0.01"), rounding=ROUND_HALF_UP)
                if task_hourly_rate != raw_rate:
                    rounded_task_rate_count += 1
        task = Task(
            project_id=project_id,
            name=task_name,
            created_by=context.admin_user_id,
            status="done" if not is_active else "todo",
            hourly_rate=task_hourly_rate,
        )
        db.session.add(task)
        if isinstance(assignment, dict):
            task_data = {
                "hourly_rate": assignment.get("hourly_rate"),
                "budget": assignment.get("budget"),
                "billable": assignment.get("billable"),
                "is_active": assignment.get("is_active"),
            }
        else:
            task_data = {
                "is_active": task_global.get("is_active"),
                "billable_by_default": task_global.get("billable_by_default"),
                "default_hourly_rate": task_global.get("default_hourly_rate"),
            }
        pending.append((task, map_harvest_id, task_data))
        context.created["tasks"] += 1
    _flush_maps(context, pending, "project_task")
    if rounded_task_rate_count:
        if rounded_task_rate_count == 1:
            context.warnings.append("1 Harvest task assignment hourly rate was rounded to 2 decimals on the task.")
        else:
            context.warnings.append(
                f"{rounded_task_rate_count} Harvest task assignment hourly rates were rounded to 2 decimals on the tasks."
            )


def _load_rates(context: HarvestLoadContext) -> None:
    raw_projects = _raw_rows(context.raw.get("projects"))
    raw_user_assignments = _raw_rows(context.raw.get("user_assignments"))
    raw_users = _raw_rows(context.raw.get("users"))
    billable_rates_by_user = _rows_by_user(context.raw.get("billable_rates"))

    local_project_ids = {row[0] for row in Project.query.with_entities(Project.id).all()}
    user_ids = {row[0] for row in User.query.with_entities(User.id).all()}
    users_by_harvest_id = {hid: row for row in raw_users if (hid := _id_str(row.get("id"))) is not None}
    user_assignments_by_project: dict[str, list[dict[str, Any]]] = defaultdict(list)
    for row in raw_user_assignments:
        project_id = _linked_id(row, "project")
        if project_id is not None:
            user_assignments_by_project[project_id].append(row)

    existing_rate_windows: dict[tuple[int, int], list[RateOverride]] = defaultdict(list)
    sorted_project_ids = sorted(local_project_ids)
    for start in range(0, len(sorted_project_ids), BATCH_SIZE):
        chunk = sorted_project_ids[start : start + BATCH_SIZE]
        for override in RateOverride.query.filter(RateOverride.project_id.in_(chunk)).all():
            existing_rate_windows[(override.project_id, override.user_id)].append(override)

    pending: list[tuple[RateOverride, str, dict[str, Any] | None]] = []
    seen_rate_map_ids: set[str] = set()
    for project_row in raw_projects:
        project_harvest_id = _id_str(project_row.get("id"))
        if project_harvest_id is None or str(project_row.get("bill_by") or "").strip().casefold() != "people":
            continue
        project_map = context.map_lookup.get(("project", project_harvest_id))
        project_id = project_map.local_id if project_map is not None else None
        if project_id is None or project_id not in local_project_ids:
            continue
        for assignment in user_assignments_by_project.get(project_harvest_id, []):
            user_harvest_id = _linked_id(assignment, "user")
            user_map = context.map_lookup.get(("user", user_harvest_id)) if user_harvest_id is not None else None
            user_id = user_map.local_id if user_map is not None else None
            if user_id is None or user_id not in user_ids:
                context.skipped["rates"] += 1
                context.warnings.append(
                    f"Skipped a Harvest rate for project {project_harvest_id}: its user is not in the import."
                )
                continue
            if bool(assignment.get("use_default_rates")):
                rate_rows = billable_rates_by_user.get(user_harvest_id, [])
                if rate_rows:
                    for window_index, (rate_row, effective_from, effective_to) in enumerate(
                        _non_overlapping_rate_windows(rate_rows)
                    ):
                        rate_harvest_id = _id_str(rate_row.get("id"))
                        source_id = rate_harvest_id if rate_harvest_id is not None else f"row-{window_index}"
                        map_harvest_id = f"{project_harvest_id}:{user_harvest_id}:{source_id}"
                        if (
                            "rate_override",
                            map_harvest_id,
                        ) in context.map_lookup or map_harvest_id in seen_rate_map_ids:
                            context.already_there["rates"] += 1
                            continue
                        rate_value = _to_decimal(rate_row.get("amount"))
                        if rate_value is None:
                            context.skipped["rates"] += 1
                            context.warnings.append(
                                f"Skipped Harvest billable rate {rate_harvest_id} for user {user_harvest_id}: "
                                "no rate value."
                            )
                            continue
                        if _overlaps_any(
                            effective_from,
                            effective_to,
                            existing_rate_windows.get((project_id, user_id), []),
                        ):
                            context.skipped["rates"] += 1
                            context.warnings.append(
                                f"Skipped overlapping Harvest billable rate {rate_harvest_id} for project "
                                f"{project_harvest_id} and user {user_harvest_id}."
                            )
                            continue
                        override = RateOverride(
                            project_id=project_id,
                            user_id=user_id,
                            hourly_rate=rate_value,
                            effective_from=effective_from,
                            effective_to=effective_to,
                        )
                        db.session.add(override)
                        existing_rate_windows[(project_id, user_id)].append(override)
                        rate_data = {
                            "amount": rate_row.get("amount"),
                            "start_date": rate_row.get("start_date"),
                            "end_date": rate_row.get("end_date"),
                        }
                        pending.append((override, map_harvest_id, rate_data))
                        seen_rate_map_ids.add(map_harvest_id)
                        context.created["rates"] += 1
                else:
                    map_harvest_id = f"{project_harvest_id}:{user_harvest_id}:default"
                    if ("rate_override", map_harvest_id) in context.map_lookup or map_harvest_id in seen_rate_map_ids:
                        context.already_there["rates"] += 1
                        continue
                    user_row = users_by_harvest_id.get(user_harvest_id, {})
                    default_rate = _to_decimal(user_row.get("default_hourly_rate"))
                    if default_rate is None:
                        context.skipped["rates"] += 1
                        context.warnings.append(
                            f"Skipped Harvest default rate for user {user_harvest_id} on project "
                            f"{project_harvest_id}: no default_hourly_rate."
                        )
                        continue
                    if _overlaps_any(None, None, existing_rate_windows.get((project_id, user_id), [])):
                        context.skipped["rates"] += 1
                        context.warnings.append(
                            f"Skipped overlapping Harvest default rate for project {project_harvest_id} and user "
                            f"{user_harvest_id}."
                        )
                        continue
                    override = RateOverride(
                        project_id=project_id,
                        user_id=user_id,
                        hourly_rate=default_rate,
                        effective_from=None,
                        effective_to=None,
                    )
                    db.session.add(override)
                    existing_rate_windows[(project_id, user_id)].append(override)
                    rate_data = {
                        "amount": user_row.get("default_hourly_rate"),
                        "start_date": None,
                        "end_date": None,
                    }
                    pending.append((override, map_harvest_id, rate_data))
                    seen_rate_map_ids.add(map_harvest_id)
                    context.created["rates"] += 1
            else:
                assignment_id = _id_str(assignment.get("id")) or "assignment"
                map_harvest_id = f"{project_harvest_id}:{user_harvest_id}:assignment:{assignment_id}"
                if ("rate_override", map_harvest_id) in context.map_lookup or map_harvest_id in seen_rate_map_ids:
                    context.already_there["rates"] += 1
                    continue
                rate_value = _to_decimal(assignment.get("hourly_rate"))
                if rate_value is None:
                    context.skipped["rates"] += 1
                    context.warnings.append(
                        f"Skipped Harvest assignment rate for project {project_harvest_id} and user "
                        f"{user_harvest_id}: no hourly_rate."
                    )
                    continue
                if _overlaps_any(None, None, existing_rate_windows.get((project_id, user_id), [])):
                    context.skipped["rates"] += 1
                    context.warnings.append(
                        f"Skipped overlapping Harvest assignment rate for project {project_harvest_id} and user "
                        f"{user_harvest_id}."
                    )
                    continue
                override = RateOverride(
                    project_id=project_id,
                    user_id=user_id,
                    hourly_rate=rate_value,
                    effective_from=None,
                    effective_to=None,
                )
                db.session.add(override)
                existing_rate_windows[(project_id, user_id)].append(override)
                rate_data = {
                    "hourly_rate": assignment.get("hourly_rate"),
                    "use_default_rates": False,
                }
                pending.append((override, map_harvest_id, rate_data))
                seen_rate_map_ids.add(map_harvest_id)
                context.created["rates"] += 1
    _flush_maps(context, pending, "rate_override")


def _load_time_entries(context: HarvestLoadContext) -> None:
    raw_time_entries = _raw_rows(context.raw.get("time_entries"))
    users_by_id = {row[0] for row in User.query.with_entities(User.id).all()}
    local_project_ids = {row[0] for row in Project.query.with_entities(Project.id).all()}
    local_client_ids = {row[0] for row in Client.query.with_entities(Client.id).all()}
    local_task_ids = {row[0] for row in Task.query.with_entities(Task.id).all()}
    pending: list[tuple[TimeEntry, str, dict[str, Any]]] = []
    rounded_hours_count = 0
    exact_hours_total = Decimal("0")
    rounded_hours_total = Decimal("0")
    precision_rate_ids: list[str] = []

    def flush_batch() -> None:
        if not pending:
            return
        db.session.add_all([item[0] for item in pending])
        db.session.flush()
        no_rate_entries = [entry for entry, _, entry_data in pending if entry_data.get("billable_rate") is None]
        if no_rate_entries:
            cleared = False
            for entry in no_rate_entries:
                if entry.billable_rate is not None:
                    entry.billable_rate = None
                    cleared = True
            if cleared:
                db.session.flush()
        new_maps = [
            _make_map(context.account_id, context.map_lookup, "time_entry", harvest_id, entry.id, entry_data)
            for entry, harvest_id, entry_data in pending
        ]
        db.session.add_all(new_maps)
        db.session.flush()
        pending.clear()

    for row in raw_time_entries:
        harvest_id = _id_str(row.get("id"))
        if harvest_id is None:
            context.skipped["time_entries"] += 1
            context.warnings.append("Skipped a Harvest time entry without an id")
            continue
        if ("time_entry", harvest_id) in context.map_lookup:
            context.already_there["time_entries"] += 1
            continue
        if bool(row.get("is_running")):
            context.skipped["time_entries"] += 1
            context.running_timers.append(
                {
                    "id": row.get("id"),
                    "user_id": _linked_id(row, "user"),
                    "project_id": _linked_id(row, "project"),
                    "spent_date": row.get("spent_date"),
                    "hours": _to_decimal(row.get("hours")) or Decimal("0"),
                }
            )
            continue

        user_harvest_id = _linked_id(row, "user")
        user_map = context.map_lookup.get(("user", user_harvest_id)) if user_harvest_id is not None else None
        user_id = user_map.local_id if user_map is not None else None
        if user_id is None or user_id not in users_by_id:
            context.skipped["time_entries"] += 1
            context.warnings.append(f"Skipped Harvest time entry {harvest_id}: its user is not in the import.")
            continue

        project_harvest_id = _linked_id(row, "project")
        project_map = (
            context.map_lookup.get(("project", project_harvest_id)) if project_harvest_id is not None else None
        )
        project_id = project_map.local_id if project_map is not None else None
        if project_id is not None and project_id not in local_project_ids:
            project_id = None
        client_id: int | None = None
        if project_id is None:
            client_harvest_id = _linked_id(row, "client")
            client_map = (
                context.map_lookup.get(("client", client_harvest_id)) if client_harvest_id is not None else None
            )
            client_id = client_map.local_id if client_map is not None else None
            if client_id is not None and client_id not in local_client_ids:
                client_id = None
        if project_id is None and client_id is None:
            context.skipped["time_entries"] += 1
            context.warnings.append(
                f"Skipped Harvest time entry {harvest_id}: its project or client is not in the import."
            )
            continue

        task_id: int | None = None
        task_harvest_id = _linked_id(row, "task")
        if project_id is not None and task_harvest_id is not None:
            task_map = context.map_lookup.get(("project_task", f"{project_harvest_id}:{task_harvest_id}"))
            if task_map is not None and task_map.local_id in local_task_ids:
                task_id = task_map.local_id

        try:
            spent_date = _parse_date(row.get("spent_date"))
            if spent_date is None:
                raise ValueError("spent_date is missing")
            hours = _to_decimal(row.get("hours")) or Decimal("0")
            if hours < 0:
                raise ValueError("hours is negative")
            duration_seconds = int((hours * Decimal("3600")).quantize(Decimal("1"), rounding=ROUND_HALF_UP))
            started_clock = _parse_clock(row.get("started_time"))
        except (ValueError, InvalidOperation) as exc:
            raise HarvestLoadError(f"Harvest time entry {harvest_id} has an invalid date or time: {exc}") from exc

        start_time = datetime.combine(spent_date, started_clock or time(9, 0))
        end_time = start_time + timedelta(seconds=duration_seconds)
        if started_clock is None and end_time.date() > spent_date:
            start_time = datetime.combine(spent_date, time(0, 0))
            end_time = start_time + timedelta(seconds=duration_seconds)

        raw_invoice = row.get("invoice")
        invoice = raw_invoice if isinstance(raw_invoice, dict) else None
        invoice_id = invoice.get("id") if invoice else None
        raw_invoice_number = invoice.get("number") if invoice else None
        is_billed = bool(row.get("is_billed", False))
        paid = is_billed
        invoice_number = None
        if is_billed:
            invoice_number = str(raw_invoice_number)[:100] if raw_invoice_number not in (None, "") else "Harvest"

        harvest_rate = _to_decimal(row.get("billable_rate"))
        stored_rate = harvest_rate
        if harvest_rate is not None and _has_more_than_four_decimals(harvest_rate):
            stored_rate = harvest_rate.quantize(RATE_STORAGE_STEP, rounding=ROUND_HALF_UP)
            precision_rate_ids.append(harvest_id)

        harvest_cost_rate = _to_decimal(row.get("cost_rate"))
        stored_cost_rate = harvest_cost_rate
        if harvest_cost_rate is not None and _has_more_than_four_decimals(harvest_cost_rate):
            stored_cost_rate = harvest_cost_rate.quantize(RATE_STORAGE_STEP, rounding=ROUND_HALF_UP)

        rounded_hours = _to_decimal(row.get("rounded_hours"))
        if bool(row.get("billable", False)) and not is_billed and rounded_hours is not None and rounded_hours != hours:
            rounded_hours_count += 1
            exact_hours_total += hours
            rounded_hours_total += rounded_hours

        entry_data = {
            "billable_rate": harvest_rate,
            "cost_rate": row.get("cost_rate"),
            "rounded_hours": row.get("rounded_hours"),
            "approval_status": row.get("approval_status"),
            "is_locked": bool(row.get("is_locked", False)),
            "invoice_id": invoice_id,
            "started_time": row.get("started_time"),
            "ended_time": row.get("ended_time"),
        }
        time_entry = TimeEntry(
            user_id=user_id,
            project_id=project_id,
            client_id=client_id if project_id is None else None,
            task_id=task_id,
            start_time=start_time,
            end_time=None,
            notes=row.get("notes"),
            source="harvest",
            billable=bool(row.get("billable", False)),
            billable_rate=stored_rate,
            cost_rate=stored_cost_rate,
            paid=paid,
            invoice_number=invoice_number,
        )
        time_entry.end_time = end_time
        time_entry.duration_seconds = duration_seconds
        time_entry.break_seconds = 0
        pending.append((time_entry, harvest_id, entry_data))
        context.created["time_entries"] += 1
        if len(pending) >= BATCH_SIZE:
            flush_batch()
    flush_batch()
    if precision_rate_ids:
        count = len(precision_rate_ids)
        first_ids = ", ".join(precision_rate_ids[:5])
        if count == 1:
            context.warnings.append(
                "1 Harvest time entry has a billable rate with more than 4 decimals; the rate was rounded to "
                "4 decimals and the full rate was kept in the import map. "
                f"First Harvest ids: {first_ids}."
            )
        else:
            context.warnings.append(
                f"{count} Harvest time entries have billable rates with more than 4 decimals; the rates were "
                "rounded to 4 decimals and the full rates were kept in the import map. "
                f"First Harvest ids: {first_ids}."
            )
    if rounded_hours_count:
        entry_word = "entry" if rounded_hours_count == 1 else "entries"
        context.warnings.append(
            f"Harvest rounded hours differ from exact hours for {rounded_hours_count} billable, unbilled time "
            f"{entry_word}: exact total {_format_plain_decimal(exact_hours_total)} hours, rounded total "
            f"{_format_plain_decimal(rounded_hours_total)} hours. TimeTracker loaded the exact hours; a new bill here "
            "uses the unrounded hours."
        )


def _prepare_export(
    folder: Path,
) -> tuple[dict[str, Any], dict[str, Any], dict[str, list[Any]], list[str]]:
    manifest = _read_json(folder / "manifest.json")
    if not isinstance(manifest, dict):
        raise HarvestLoadError("Harvest export manifest must be a JSON object")
    if manifest.get("complete") is not True:
        raise HarvestLoadError("Harvest export is incomplete; run harvest-fetch again")
    export_format = manifest.get("format")
    if isinstance(export_format, bool) or not isinstance(export_format, int) or export_format != 1:
        raise HarvestLoadError(f"Unsupported Harvest export format: {manifest.get('format')!r}")
    account_id = str(manifest.get("account_id") or "").strip()
    if not account_id:
        raise HarvestLoadError("Harvest export manifest has no account_id")
    manifest["account_id"] = account_id
    resources = manifest.get("resources") or {}
    if not isinstance(resources, dict):
        raise HarvestLoadError("Harvest export manifest resources must be a JSON object")
    manifest["resources"] = resources

    raw = _read_handled_resources(folder, resources)
    warnings: list[str] = []
    for name, meta in resources.items():
        if name not in HANDLED_RESOURCES or not isinstance(meta, dict):
            continue
        if meta.get("available") is False:
            reason = meta.get("error") or "not available"
            warnings.append(f"Harvest resource '{name}' was not available: {reason}")
    return manifest, resources, raw, warnings


def _read_handled_resources(folder: Path, resources: dict[str, Any]) -> dict[str, list[Any]]:
    result: dict[str, list[Any]] = {}
    for name in HANDLED_RESOURCES:
        meta = resources.get(name)
        meta = meta if isinstance(meta, dict) else {}
        if meta.get("available") is False:
            result[name] = []
            continue
        file_name = meta.get("file") or f"{name}.json"
        path = folder / file_name
        if not path.exists():
            if meta:
                raise FileNotFoundError(f"Harvest resource file is missing: {path}")
            result[name] = []
            continue
        payload = _read_json(path)
        if not isinstance(payload, list):
            raise HarvestLoadError(f"Harvest resource '{name}' must be a JSON list")
        result[name] = payload
    return result


def _read_json(path: Path) -> Any:
    with path.open("r", encoding="utf-8") as handle:
        return json.load(handle, parse_float=Decimal)


def _raw_rows(value: Any) -> list[dict[str, Any]]:
    if not isinstance(value, list):
        return []
    return [row for row in value if isinstance(row, dict)]


def _rows_by_user(value: Any) -> dict[str, list[dict[str, Any]]]:
    grouped: dict[str, list[dict[str, Any]]] = defaultdict(list)
    for row in _raw_rows(value):
        user_id = _id_str(row.get("_user_id"))
        if user_id is not None:
            grouped[user_id].append(row)
    return grouped


def _load_maps(account_id: str) -> dict[tuple[str, str], HarvestImportMap]:
    rows = HarvestImportMap.query.filter_by(account_id=account_id).all()
    return {(row.kind, row.harvest_id): row for row in rows}


def _plain_local_ids(map_lookup: dict[tuple[str, str], HarvestImportMap]) -> dict[str, dict[str, int]]:
    result: dict[str, dict[str, int]] = defaultdict(dict)
    for (kind, harvest_id), row in map_lookup.items():
        if row.local_id is not None:
            result[kind][harvest_id] = row.local_id
    return {kind: values for kind, values in result.items()}


def _make_map(
    account_id: str,
    map_lookup: dict[tuple[str, str], HarvestImportMap],
    kind: str,
    harvest_id: str,
    local_id: int,
    data: Any = None,
) -> HarvestImportMap:
    row = HarvestImportMap(
        account_id=account_id,
        kind=kind,
        harvest_id=str(harvest_id),
        local_id=local_id,
        data=_json_facts(data) if data is not None else None,
    )
    map_lookup[(kind, str(harvest_id))] = row
    return row


def _json_facts(value: Any) -> Any:
    if isinstance(value, Decimal):
        return str(value)
    if isinstance(value, dict):
        return {str(key): _json_facts(item) for key, item in value.items()}
    if isinstance(value, (list, tuple)):
        return [_json_facts(item) for item in value]
    if isinstance(value, (datetime, date)):
        return value.isoformat()
    return value


def _id_str(value: Any) -> str | None:
    if value is None or value == "":
        return None
    text = str(value).strip()
    return text or None


def _ref_id(value: Any) -> str | None:
    if not isinstance(value, dict):
        return None
    return _id_str(value.get("id"))


def _linked_id(row: dict[str, Any], key: str) -> str | None:
    return _ref_id(row.get(key))


def _full_name(row: dict[str, Any]) -> str | None:
    first = str(row.get("first_name") or "").strip()
    last = str(row.get("last_name") or "").strip()
    name = " ".join(part for part in (first, last) if part).strip()
    return name or None


def _unique_username(email: str, harvest_id: str, used: set[str]) -> str:
    raw = (email or "").strip().lower()
    base = raw.split("@", 1)[0].strip() if "@" in raw else raw
    base = base[:80] or f"harvest-user-{harvest_id}"[:80]
    candidate = base
    number = 2
    while candidate.casefold() in used:
        suffix = f"-{number}"
        candidate = base[: 80 - len(suffix)].rstrip("-") + suffix
        number += 1
    return candidate


def _unique_client_name(base: str, harvest_id: str, used: set[str]) -> str:
    suffix = f" (Harvest {harvest_id})"
    candidate = base[: max(1, 200 - len(suffix))].rstrip() + suffix
    number = 2
    while candidate.casefold() in used:
        extra = f" {number}"
        candidate = base[: max(1, 200 - len(suffix) - len(extra))].rstrip() + suffix + extra
        number += 1
    return candidate


def _address_text(value: Any) -> str | None:
    if not isinstance(value, str):
        return None
    return value.strip() or None


def _has_more_than_four_decimals(value: Decimal) -> bool:
    exponent = value.as_tuple().exponent
    return isinstance(exponent, int) and exponent < -4


def _format_plain_decimal(value: Decimal) -> str:
    return format(value.normalize(), "f")


def _to_decimal(value: Any) -> Decimal | None:
    if value is None or value == "":
        return None
    if isinstance(value, Decimal):
        return value
    try:
        return Decimal(str(value))
    except (InvalidOperation, ValueError):
        return None


def _fit_text(
    context: HarvestLoadContext,
    model: Any,
    field_name: str,
    value: Any,
    *,
    record: str,
    drop_if_too_long: bool = False,
) -> tuple[str | None, bool]:
    """Fit text into a model string column and warn when it cannot fit."""
    if value is None:
        return None, False
    text = str(value).strip()
    limit = model.__table__.c[field_name].type.length
    if limit is None or len(text) <= limit:
        return text, False
    if drop_if_too_long:
        context.warnings.append(
            f"Harvest {record}: {field_name} is longer than the {limit}-character limit and was left empty."
        )
        return None, True
    context.warnings.append(
        f"Harvest {record}: {field_name} is longer than the {limit}-character limit and was shortened."
    )
    return text[:limit], True


def _today_from_settings(settings: Any) -> date:
    timezone_name = str(getattr(settings, "timezone", None) or os.getenv("TZ", "Europe/Rome")).strip()
    try:
        tzinfo = ZoneInfo(timezone_name)
    except (ZoneInfoNotFoundError, KeyError, ValueError):
        tzinfo = datetime_timezone.utc
    return datetime.now(datetime_timezone.utc).astimezone(tzinfo).date()


def _is_harvest_admin(row: dict[str, Any]) -> bool:
    access_roles = row.get("access_roles")
    return isinstance(access_roles, list) and "administrator" in access_roles


def _task_name(container: dict[str, Any], task_global: dict[str, Any], task_id: str) -> str:
    task = container.get("task") if isinstance(container.get("task"), dict) else {}
    name = task.get("name") or task_global.get("name") or f"Task {task_id}"
    return str(name).strip()


def _project_extra_data(
    row: dict[str, Any],
    harvest_id: str,
    bill_by: str,
    task_assignments_by_project: dict[str, list[dict[str, Any]]],
    tasks_by_id: dict[str, dict[str, Any]],
    user_assignments_by_project: dict[str, list[dict[str, Any]]],
) -> tuple[dict[str, Any], list[str]]:
    data: dict[str, Any] = {}
    warnings: list[str] = []
    name = str(row.get("name") or f"Harvest Project {harvest_id}").strip()

    for key in PROJECT_FACT_KEYS:
        if key in row:
            data[key] = row[key]
    if "is_fixed_fee" in row:
        data["is_fixed_fee"] = row["is_fixed_fee"]

    user_budgets = []
    for assignment in user_assignments_by_project.get(harvest_id, []):
        if "budget" not in assignment:
            continue
        assigned_user_id = _linked_id(assignment, "user")
        if assigned_user_id is not None:
            user_budgets.append({"user_id": assigned_user_id, "budget": assignment.get("budget")})
    if user_budgets:
        data["user_budgets"] = user_budgets

    budget_by = str(row.get("budget_by") or "").strip()
    budget_by_key = budget_by.casefold()
    unsupported: list[str] = []
    if budget_by_key not in ("", "none", "project", "project_cost"):
        unsupported.append(f"budget type '{budget_by}'")

    fee = _to_decimal(row.get("fee"))
    if bool(row.get("is_fixed_fee")):
        warnings.append(
            f"Project '{name}' is a fixed fee project in Harvest; TimeTracker does not import fixed fee billing, "
            "so the fee is kept in the import map."
        )
    elif fee is not None and fee != 0:
        unsupported.append(f"fee {fee}")

    if bool(row.get("budget_is_monthly")):
        warnings.append(
            f"Project '{name}' has budget_is_monthly in Harvest: the budget starts again each month. "
            "That does not mean monthly fees; TimeTracker does not reset budgets monthly, so the setting "
            "is kept in the import map."
        )

    fee_schedule = str(row.get("fee_schedule") or "").strip().casefold()
    milestones = row.get("milestones")
    has_milestones = isinstance(milestones, list) and len(milestones) > 0
    if fee_schedule == "monthly":
        warnings.append(
            f"Project '{name}' has monthly fees in Harvest (fee_schedule 'monthly'); TimeTracker does not "
            "import monthly fees, so the schedule is kept in the import map."
        )
    if fee_schedule == "milestone" or (has_milestones and fee_schedule != "single"):
        warnings.append(
            f"Project '{name}' has milestone fees in Harvest; TimeTracker does not import milestone fees, "
            "so the schedule is kept in the import map."
        )

    if unsupported:
        warnings.append(
            f"Project '{name}' has Harvest budget settings that TimeTracker did not apply: "
            + ", ".join(unsupported)
            + "."
        )

    if bill_by.casefold() == "tasks":
        assignment_rows = task_assignments_by_project.get(harvest_id, [])
        task_rates = []
        for assignment in assignment_rows:
            task_id = _linked_id(assignment, "task")
            task_global = tasks_by_id.get(task_id or "", {})
            task = assignment.get("task") if isinstance(assignment.get("task"), dict) else {}
            task_rates.append(
                {
                    "task_id": task.get("id", task_id),
                    "task": task.get("name") or task_global.get("name"),
                    "hourly_rate": assignment.get("hourly_rate"),
                    "billable": assignment.get("billable"),
                    "is_active": assignment.get("is_active"),
                }
            )
        data["bill_by"] = "Tasks"
        data["task_rates"] = task_rates
    return data, warnings


def _non_overlapping_rate_windows(
    rows: list[dict[str, Any]],
) -> list[tuple[dict[str, Any], date | None, date | None]]:
    parsed: list[tuple[dict[str, Any], date | None, date | None]] = []
    for row in rows:
        try:
            start = _parse_date(row.get("start_date"))
            end = _parse_date(row.get("end_date"))
        except ValueError:
            continue
        if start is not None and end is not None and start > end:
            continue
        parsed.append((row, start, end))
    parsed.sort(key=lambda item: (item[1] or date.min, item[2] or date.max))

    windows: list[tuple[dict[str, Any], date | None, date | None]] = []
    for index, (row, start, end) in enumerate(parsed):
        current_start = start or date.min
        if index + 1 < len(parsed):
            next_start = parsed[index + 1][1]
            if next_start is None or next_start <= current_start:
                continue
            if end is None or end >= next_start:
                end = next_start - timedelta(days=1)
        if start is not None and end is not None and end < start:
            continue
        windows.append((row, start, end))
    return windows


def _overlaps_any(
    effective_from: date | None,
    effective_to: date | None,
    existing: list[RateOverride],
) -> bool:
    candidate_start = effective_from or date.min
    candidate_end = effective_to or date.max
    for override in existing:
        existing_start = override.effective_from or date.min
        existing_end = override.effective_to or date.max
        if candidate_start <= existing_end and existing_start <= candidate_end:
            return True
    return False


def _parse_date(value: Any) -> date | None:
    if value is None or value == "":
        return None
    text = str(value).strip()
    try:
        return date.fromisoformat(text[:10])
    except ValueError as exc:
        raise ValueError(f"'{value}' is not an ISO date") from exc


def _parse_clock(value: Any) -> time | None:
    if value is None or value == "":
        return None
    text = str(value).strip().lower().replace(" ", "")
    for time_format in ("%I:%M%p", "%H:%M"):
        try:
            return datetime.strptime(text, time_format).time()
        except ValueError:
            continue
    raise ValueError(f"'{value}' is not a recognized time")


def _hours_have_more_than_two_decimals(hours: Decimal) -> bool:
    return hours.as_tuple().exponent < -2


def _created_users_notice(count: int) -> str:
    verb = "person was" if count == 1 else "people were"
    return (
        f'{count} {verb} created; each must use "forgot password" or get a password from an admin. '
        "Email notices are off for new people until they turn them on."
    )


def _failed_skipped_counts(skipped: dict[str, int], running_timer_count: int) -> dict[str, int]:
    failed = {kind: skipped[kind] for kind in SKIPPED_KINDS_THAT_FAIL if skipped.get(kind)}
    time_entries_skipped = max(0, int(skipped.get("time_entries") or 0) - running_timer_count)
    if time_entries_skipped:
        failed["time_entries"] = time_entries_skipped
    return failed


def _build_report(
    context: HarvestLoadContext,
    *,
    local_ids: dict[str, dict[str, int]],
    dry_run: bool,
) -> dict[str, Any]:
    raw_time_entries = _raw_rows(context.raw.get("time_entries"))
    file_hours_by_year: dict[int, Decimal] = {}
    file_seconds_by_year: dict[int, Decimal] = {}
    file_tolerance_seconds_by_year: dict[int, Decimal] = {}
    file_amount_by_year: dict[int, Decimal] = {}
    file_uninvoiced = Decimal("0")
    file_uninvoiced_seconds = Decimal("0")
    file_uninvoiced_tolerance_seconds = Decimal("0")

    for row in raw_time_entries:
        if bool(row.get("is_running")):
            continue
        try:
            spent_date = _parse_date(row.get("spent_date"))
        except ValueError:
            continue
        if spent_date is None:
            continue
        year = spent_date.year
        hours = _to_decimal(row.get("hours")) or Decimal("0")
        billable = bool(row.get("billable", False))
        billable_rate = _to_decimal(row.get("billable_rate")) or Decimal("0")
        tolerance = RATE_ROUNDING_TOLERANCE_SECONDS if _hours_have_more_than_two_decimals(hours) else Decimal("0")
        file_hours_by_year[year] = file_hours_by_year.get(year, Decimal("0")) + hours
        file_seconds_by_year[year] = file_seconds_by_year.get(year, Decimal("0")) + hours * Decimal("3600")
        file_tolerance_seconds_by_year[year] = file_tolerance_seconds_by_year.get(year, Decimal("0")) + tolerance
        amount = hours * billable_rate if billable else Decimal("0")
        file_amount_by_year[year] = file_amount_by_year.get(year, Decimal("0")) + amount
        if billable and not bool(row.get("is_billed", False)):
            file_uninvoiced += hours
            file_uninvoiced_seconds += hours * Decimal("3600")
            file_uninvoiced_tolerance_seconds += tolerance

    time_entry_ids = local_ids.get("time_entry", {})
    db_entries: list[TimeEntry] = []
    db_ids = sorted(set(time_entry_ids.values()))
    for start in range(0, len(db_ids), BATCH_SIZE):
        chunk = db_ids[start : start + BATCH_SIZE]
        db_entries.extend(
            TimeEntry.query.filter(TimeEntry.id.in_(chunk))
            .options(
                joinedload(TimeEntry.project).joinedload(Project.client_obj),
                joinedload(TimeEntry.client),
                joinedload(TimeEntry.task),
            )
            .all()
        )
    db_entries_by_id = {entry.id: entry for entry in db_entries}

    from app.utils.invoice_time_entry_items import resolve_entry_rate

    local_rates: dict[int, Decimal] = {}

    def local_entry_rate(entry: TimeEntry) -> Decimal:
        if entry.id not in local_rates:
            local_rates[entry.id] = resolve_entry_rate(entry).rate
        return local_rates[entry.id]

    db_hours_by_year: dict[int, Decimal] = {}
    db_seconds_by_year: dict[int, Decimal] = {}
    db_amount_by_year: dict[int, Decimal] = {}
    db_uninvoiced = Decimal("0")
    db_uninvoiced_seconds = Decimal("0")
    for entry in db_entries:
        if entry.end_time is None or entry.start_time is None:
            continue
        year = entry.start_time.year
        duration_seconds = int(entry.duration_seconds or 0)
        hours = Decimal(duration_seconds) / Decimal("3600")
        db_hours_by_year[year] = db_hours_by_year.get(year, Decimal("0")) + hours
        db_seconds_by_year[year] = db_seconds_by_year.get(year, Decimal("0")) + Decimal(duration_seconds)
        if entry.billable:
            local_rate = local_entry_rate(entry)
            db_amount_by_year[year] = db_amount_by_year.get(year, Decimal("0")) + hours * local_rate
            if not entry.paid:
                db_uninvoiced += hours
                db_uninvoiced_seconds += Decimal(duration_seconds)

    rate_difference_count = 0
    rate_difference_money = Decimal("0")
    rate_difference_examples: list[dict[str, Any]] = []
    unbilled_rate_projects: dict[int, dict[str, Any]] = {}
    for row in raw_time_entries:
        if bool(row.get("is_running")) or not bool(row.get("billable", False)):
            continue
        harvest_id = _id_str(row.get("id"))
        if harvest_id is None:
            continue
        local_entry_id = time_entry_ids.get(harvest_id)
        entry = db_entries_by_id.get(local_entry_id) if local_entry_id is not None else None
        if entry is None:
            continue
        harvest_rate = _to_decimal(row.get("billable_rate")) or Decimal("0")
        local_rate = local_entry_rate(entry)
        if local_rate == harvest_rate:
            continue
        hours = _to_decimal(row.get("hours")) or Decimal("0")
        rate_difference = local_rate - harvest_rate
        money_difference = hours * rate_difference
        rate_difference_count += 1
        rate_difference_money += money_difference
        if len(rate_difference_examples) < RATE_DIFFERENCE_EXAMPLES:
            rate_difference_examples.append(
                {
                    "harvest_entry_id": row.get("id"),
                    "local_entry_id": entry.id,
                    "project_id": entry.project_id,
                    "user_id": entry.user_id,
                    "spent_date": row.get("spent_date"),
                    "hours": hours,
                    "harvest_rate": harvest_rate,
                    "local_rate": local_rate,
                    "rate_difference": rate_difference,
                    "money_difference": money_difference,
                }
            )
        if not bool(row.get("is_billed", False)) and entry.project_id is not None:
            bucket = unbilled_rate_projects.get(entry.project_id)
            if bucket is None:
                bucket = {
                    "name": entry.project.name if entry.project is not None else f"Project {entry.project_id}",
                    "hours": Decimal("0"),
                    "harvest_value": Decimal("0"),
                    "local_value": Decimal("0"),
                }
                unbilled_rate_projects[entry.project_id] = bucket
            bucket["hours"] += hours
            bucket["harvest_value"] += hours * harvest_rate
            bucket["local_value"] += hours * local_rate

    unbilled_at_wrong_rate = [
        unbilled_rate_projects[project_id]
        for project_id in sorted(
            unbilled_rate_projects,
            key=lambda project_id: (unbilled_rate_projects[project_id]["name"].casefold(), project_id),
        )
    ]

    years = sorted(set(file_hours_by_year) | set(db_hours_by_year))

    def annual_map(values: dict[int, Decimal]) -> dict[int, Decimal]:
        return {year: values.get(year, Decimal("0")) for year in years}

    hours_differing_years = [
        year
        for year in years
        if abs(file_seconds_by_year.get(year, Decimal("0")) - db_seconds_by_year.get(year, Decimal("0")))
        > file_tolerance_seconds_by_year.get(year, Decimal("0"))
    ]
    hours_side = {
        "file": annual_map(file_hours_by_year),
        "database": annual_map(db_hours_by_year),
        "ok": not hours_differing_years,
    }
    amount_side = {
        "file": annual_map(file_amount_by_year),
        "database": annual_map(db_amount_by_year),
        "ok": annual_map(file_amount_by_year) == annual_map(db_amount_by_year),
    }
    uninvoiced_ok = abs(file_uninvoiced_seconds - db_uninvoiced_seconds) <= file_uninvoiced_tolerance_seconds
    uninvoiced_side = {
        "file": file_uninvoiced,
        "database": db_uninvoiced,
        "ok": uninvoiced_ok,
    }
    failed_skipped = _failed_skipped_counts(context.skipped, len(context.running_timers))

    from app.services.harvest_move.load_money import build_money_report

    money_report = build_money_report(context, local_ids=local_ids)
    money_ok = bool(money_report.pop("ok"))

    report = {
        "ok": bool(hours_side["ok"] and uninvoiced_side["ok"] and not failed_skipped and money_ok),
        "saved": False,
        "dry_run": dry_run,
        "account_id": context.account_id,
        "created": context.created,
        "already_there": context.already_there,
        "skipped": context.skipped,
        "hours_by_year": hours_side,
        "hours_differing_years": hours_differing_years,
        "billable_amount_by_year": amount_side,
        "uninvoiced_billable_hours": uninvoiced_side,
        "unbilled_at_wrong_rate": unbilled_at_wrong_rate,
        "rate_differences": {
            "count": rate_difference_count,
            "money_difference": rate_difference_money,
            "examples": rate_difference_examples,
        },
        "warnings": context.warnings,
        "running_timers": context.running_timers,
        "harvest_administrators": context.harvest_administrators,
        "not_loaded": _not_loaded_resources(context.folder, context.resources),
    }
    if context.created["users"]:
        report["created_users_notice"] = _created_users_notice(context.created["users"])
    report.update(money_report)
    return report


def _not_loaded_resources(folder: Path, resources: dict[str, Any]) -> dict[str, int]:
    result: dict[str, int] = {}
    for name, meta in resources.items():
        if name in NOT_LOADED_SKIP_RESOURCES or not isinstance(meta, dict):
            continue
        file_name = meta.get("file") or f"{name}.json"
        path = folder / file_name
        if not path.exists():
            continue
        count = meta.get("count")
        if not isinstance(count, int) or isinstance(count, bool):
            payload = _read_json(path)
            count = len(payload) if isinstance(payload, list) else 1 if isinstance(payload, dict) else 0
        result[name] = int(count)
    for path in sorted(folder.glob("*.json")):
        name = path.stem
        if name in ("manifest", "files") or name in NOT_LOADED_SKIP_RESOURCES or name in result:
            continue
        payload = _read_json(path)
        result[name] = len(payload) if isinstance(payload, list) else 1 if isinstance(payload, dict) else 0
    return result
