"""Load Harvest expense categories, expenses, invoices, lines, and payments."""

from __future__ import annotations

import os
import secrets
import shutil
from collections import defaultdict
from dataclasses import dataclass
from datetime import date, datetime, time
from decimal import ROUND_HALF_UP, Decimal
from pathlib import Path
from typing import Any

from app import db
from app.models import (
    Client,
    CreditNote,
    Expense,
    ExpenseCategory,
    Invoice,
    InvoiceItem,
    Payment,
    Project,
    ProjectFee,
    ReminderPolicy,
    User,
)
from app.services.harvest_move.load import (
    BATCH_SIZE,
    HarvestLoadContext,
    HarvestLoadError,
    _fit_text,
    _flush_maps,
    _id_str,
    _json_facts,
    _linked_id,
    _make_map,
    _parse_date,
    _raw_rows,
    _read_json,
    _ref_id,
    _to_decimal,
)
from app.utils.paths import PathEscapeError, safe_path_under

NO_REMINDER_POLICY_NAME = "Harvest bills: no reminders"
ZERO = Decimal("0")
CENT = Decimal("0.01")
RATE_PLACES = Decimal("0.0001")
RECEIPT_EXTENSIONS = frozenset({"png", "jpg", "jpeg", "gif", "webp", "pdf"})
RECEIPT_STORED_PREFIX = "uploads/receipts"
INVOICE_DIFFERENCE_FIELDS = ("currency", "state", "total", "tax", "paid", "owed")
EXPENSE_DIFFERENCE_FIELDS = ("currency", "amount", "uninvoiced_billable")
FEE_SCHEDULE_SINGLE = "single"
FEE_SCHEDULE_MONTHLY = "monthly"
FEE_SCHEDULE_MILESTONE = "milestone"
SINGLE_FEE_NAME = "Fixed fee"
FEE_NAME_MAX_LENGTH = 200
FEE_AMOUNT_MAX = Decimal("9999999999.99")


@dataclass(frozen=True)
class ReceiptCopyTask:
    """A validated receipt copy to perform before the database commit."""

    harvest_id: str
    export_folder: Path
    source_relative: str
    stored_path: str


@dataclass
class _LoadedInvoice:
    harvest_id: str
    raw: dict[str, Any]
    raw_state: str
    invoice: Invoice


@dataclass(frozen=True)
class _FeeCandidate:
    map_id: str
    name: str
    fee_date: date
    raw_amount: Any


def run_money_steps(context: HarvestLoadContext) -> None:
    """Load the money resources into the transaction prepared by load.py."""

    _read_money_resources(context)
    _load_project_fees(context)
    existing_categories = _categories_by_name()
    _load_expense_categories(context, existing_categories)
    loaded_invoices = _load_invoices(context)
    payments_by_invoice = _load_payments(context)
    _finalize_invoices(context, loaded_invoices, payments_by_invoice)
    _load_expenses(context, existing_categories)
    db.session.flush()


def copy_receipts(tasks: list[ReceiptCopyTask]) -> list[str]:
    """Copy scheduled receipts to the app upload folder; remove partial copies on failure."""

    if not tasks:
        return []

    from app.routes.expenses import get_receipt_upload_folder

    upload_dir = get_receipt_upload_folder()
    created: list[str] = []
    copied_ids: list[str] = []
    for task in tasks:
        destination: str | None = None
        may_remove_destination = False
        try:
            source = _resolve_export_file(task.export_folder, task.source_relative)
            filename = Path(task.stored_path).name
            destination = safe_path_under(upload_dir, filename)
            if os.path.exists(destination):
                raise FileExistsError(f"Refusing to overwrite an existing receipt: {filename}")
            may_remove_destination = True
            shutil.copyfile(source, destination)
            created.append(destination)
            copied_ids.append(task.harvest_id)
        except Exception:
            for path in created:
                try:
                    os.unlink(path)
                except OSError:
                    pass
            if may_remove_destination and destination is not None and destination not in created:
                try:
                    os.unlink(destination)
                except OSError:
                    pass
            raise
    return copied_ids


def remove_receipts(tasks: list[ReceiptCopyTask]) -> None:
    """Remove receipt files copied for a transaction that could not be committed."""
    if not tasks:
        return
    from app.routes.expenses import get_receipt_upload_folder

    try:
        upload_dir = get_receipt_upload_folder()
    except Exception:
        return
    for task in tasks:
        try:
            destination = safe_path_under(upload_dir, Path(task.stored_path).name)
            os.unlink(destination)
        except (OSError, PathEscapeError):
            pass


def build_money_report(context: HarvestLoadContext, *, local_ids: dict[str, dict[str, int]]) -> dict[str, Any]:
    """Compare Harvest money data with the rows read back from the database."""

    today = context.today
    raw_invoices = context.money_raw.get("invoices") or []
    raw_payments = context.money_raw.get("invoice_payments") or []
    raw_expenses = context.money_raw.get("expenses") or []

    payments_by_invoice: dict[str, list[dict[str, Any]]] = defaultdict(list)
    for row in raw_payments:
        invoice_harvest_id = _id_str(row.get("_invoice_id"))
        if invoice_harvest_id is not None:
            payments_by_invoice[invoice_harvest_id].append(row)

    file_invoices: dict[str, dict[str, dict[str, Any]]] = {}
    file_invoice_checks: dict[str, dict[str, Any]] = {}
    file_closed = {"count": 0, "owed": ZERO}
    for index, row in enumerate(raw_invoices):
        invoice_harvest_id = _id_str(row.get("id")) or f"__missing_invoice_{index}"
        raw_state = str(row.get("state") or "").strip().lower()
        _, due_date = _invoice_dates(row, today)
        state = _report_invoice_state(_map_invoice_status(raw_state, due_date, today))
        total = _dec(row.get("amount"))
        tax = _dec(row.get("tax_amount")) + _dec(row.get("tax2_amount"))
        invoice_payments = payments_by_invoice.get(invoice_harvest_id, [])
        paid = sum((_dec(payment.get("amount")) for payment in invoice_payments), ZERO)
        if raw_state == "paid" and not invoice_payments:
            paid = total
        if raw_state == "closed":
            owed = total - paid
        else:
            due_amount = _to_decimal(row.get("due_amount"))
            owed = due_amount if due_amount is not None else total - paid
        currency = _currency_code(row.get("currency"), context.default_currency)
        _add_invoice_totals(file_invoices, currency, state, total, tax, paid, owed)
        file_invoice_checks[invoice_harvest_id] = {
            "currency": currency,
            "state": state,
            "total": total,
            "tax": tax,
            "paid": paid,
            "owed": owed,
        }
        if raw_state == "closed":
            file_closed["count"] += 1
            file_closed["owed"] += total - paid

    file_expenses: dict[str, dict[str, Any]] = {}
    file_expense_checks: dict[str, dict[str, Any]] = {}
    file_uninvoiced: dict[str, dict[str, Any]] = {}
    for index, row in enumerate(raw_expenses):
        expense_harvest_id = _id_str(row.get("id")) or f"__missing_expense_{index}"
        currency = _raw_expense_currency(context, row)
        amount = _dec(row.get("total_cost"))
        uninvoiced_billable = bool(row.get("billable")) and not bool(row.get("is_billed"))
        _add_expense_totals(file_expenses, currency, amount)
        file_expense_checks[expense_harvest_id] = {
            "currency": currency,
            "amount": amount,
            "uninvoiced_billable": uninvoiced_billable,
        }
        if uninvoiced_billable:
            _add_expense_totals(file_uninvoiced, currency, amount)

    invoice_ids = sorted(set((local_ids.get("invoice") or {}).values()))
    db_invoices = _query_by_ids(Invoice, invoice_ids)
    db_invoices_by_id = {invoice.id: invoice for invoice in db_invoices}
    credits_by_invoice = _credits_by_invoice(invoice_ids)
    database_invoices: dict[str, dict[str, dict[str, Any]]] = {}
    database_invoice_checks: dict[str, dict[str, Any]] = {}
    database_closed = {"count": 0, "owed": ZERO}
    for harvest_id, local_id in sorted((local_ids.get("invoice") or {}).items()):
        invoice = db_invoices_by_id.get(local_id)
        if invoice is None:
            continue
        total = _dec(invoice.total_amount)
        tax = _dec(invoice.tax_amount)
        paid = _dec(invoice.amount_paid)
        owed = total + _dec(invoice.late_fee_amount) - paid - credits_by_invoice.get(invoice.id, ZERO)
        currency = _currency_code(invoice.currency_code, context.default_currency)
        state = _report_invoice_state(invoice.status or "draft")
        _add_invoice_totals(database_invoices, currency, state, total, tax, paid, owed)
        database_invoice_checks[harvest_id] = {
            "currency": currency,
            "state": state,
            "total": total,
            "tax": tax,
            "paid": paid,
            "owed": owed,
        }
        if state == "cancelled":
            database_closed["count"] += 1
            database_closed["owed"] += owed

    expense_ids = sorted(set((local_ids.get("expense") or {}).values()))
    db_expenses = _query_by_ids(Expense, expense_ids)
    db_expenses_by_id = {expense.id: expense for expense in db_expenses}
    database_expenses: dict[str, dict[str, Any]] = {}
    database_expense_checks: dict[str, dict[str, Any]] = {}
    database_uninvoiced: dict[str, dict[str, Any]] = {}
    for harvest_id, local_id in sorted((local_ids.get("expense") or {}).items()):
        expense = db_expenses_by_id.get(local_id)
        if expense is None:
            continue
        currency = _currency_code(expense.currency_code, context.default_currency)
        amount = _dec(expense.amount)
        uninvoiced_billable = bool(
            expense.billable and not expense.invoiced and expense.invoice_id is None and expense.status != "rejected"
        )
        _add_expense_totals(database_expenses, currency, amount)
        database_expense_checks[harvest_id] = {
            "currency": currency,
            "amount": amount,
            "uninvoiced_billable": uninvoiced_billable,
        }
        if uninvoiced_billable:
            _add_expense_totals(database_uninvoiced, currency, amount)

    file_invoice_groups = _sorted_invoice_groups(file_invoices)
    database_invoice_groups = _sorted_invoice_groups(database_invoices)
    invoices_ok = file_invoice_groups == database_invoice_groups and file_invoice_checks == database_invoice_checks

    file_expense_groups = _sorted_expense_groups(file_expenses)
    database_expense_groups = _sorted_expense_groups(database_expenses)
    file_uninvoiced_groups = _sorted_expense_groups(file_uninvoiced)
    database_uninvoiced_groups = _sorted_expense_groups(database_uninvoiced)
    file_uninvoiced_flags = {key: value["uninvoiced_billable"] for key, value in file_expense_checks.items()}
    database_uninvoiced_flags = {key: value["uninvoiced_billable"] for key, value in database_expense_checks.items()}
    uninvoiced_ok = (
        file_uninvoiced_groups == database_uninvoiced_groups and file_uninvoiced_flags == database_uninvoiced_flags
    )
    expenses_ok = file_expense_groups == database_expense_groups and file_expense_checks == database_expense_checks

    closed_ok = file_closed == database_closed

    expected_fees: dict[str, _FeeCandidate] = {}
    for row in _raw_rows(context.raw.get("projects")):
        if not bool(row.get("is_fixed_fee")):
            continue
        harvest_id = _id_str(row.get("id"))
        if harvest_id is None:
            continue
        project_map = context.map_lookup.get(("project", harvest_id))
        if project_map is None or project_map.local_id is None:
            continue
        project = db.session.get(Project, project_map.local_id)
        if project is None or not project.is_fixed_fee:
            continue
        candidates, _warnings = _fee_candidates(row, harvest_id, _project_name(row, harvest_id), today)
        for candidate in candidates:
            if _valid_fee_amount(candidate.raw_amount) is None:
                continue
            map_row = context.map_lookup.get(("project_fee", candidate.map_id))
            if map_row is not None:
                local_fee = db.session.get(ProjectFee, map_row.local_id) if map_row.local_id is not None else None
                if local_fee is None:
                    context.warnings.append(
                        f"Project '{_project_name(row, harvest_id)}': fee '{candidate.name}' was loaded before and "
                        "was deleted in the app; it was not made again and is not counted."
                    )
                    continue
            expected_fees[candidate.map_id] = candidate
    file_fee_total = sum(
        (_valid_fee_amount(candidate.raw_amount) or ZERO for candidate in expected_fees.values()), ZERO
    )
    database_fee_count = 0
    database_fee_total = ZERO
    database_unbilled_fees = 0
    for map_id in expected_fees:
        map_row = context.map_lookup.get(("project_fee", map_id))
        fee = (
            db.session.get(ProjectFee, map_row.local_id)
            if map_row is not None and map_row.local_id is not None
            else None
        )
        if fee is None:
            continue
        database_fee_count += 1
        database_fee_total += _dec(fee.amount)
        if fee.invoice_item_id is None:
            database_unbilled_fees += 1
    fees_ok = database_fee_count == len(expected_fees)
    missing_ids = list(dict.fromkeys(context.receipt_missing_ids))
    retainer_count = sum(1 for row in raw_invoices if _reference_id_value(row.get("retainer")) is not None)
    invoice_by_harvest_id = {
        harvest_id: db_invoices_by_id[local_id]
        for harvest_id, local_id in (local_ids.get("invoice") or {}).items()
        if local_id in db_invoices_by_id
    }
    expense_by_harvest_id = {
        harvest_id: db_expenses_by_id[local_id]
        for harvest_id, local_id in (local_ids.get("expense") or {}).items()
        if local_id in db_expenses_by_id
    }
    different = {
        "invoices": _different_invoice_rows(
            raw_invoices,
            file_invoice_checks,
            database_invoice_checks,
            invoice_by_harvest_id,
        ),
        "expenses": _different_expense_rows(
            raw_expenses,
            file_expense_checks,
            database_expense_checks,
            expense_by_harvest_id,
            db_invoices_by_id,
            invoice_by_harvest_id,
        ),
    }

    return {
        "ok": invoices_ok and closed_ok and expenses_ok and uninvoiced_ok and fees_ok,
        "invoices": {
            "file": file_invoice_groups,
            "database": database_invoice_groups,
            "ok": invoices_ok,
        },
        "expenses": {
            "file": file_expense_groups,
            "database": database_expense_groups,
            "ok": expenses_ok,
            "uninvoiced_billable": {
                "file": _count_total(file_uninvoiced_groups),
                "database": _count_total(database_uninvoiced_groups),
                "by_currency": {
                    "file": file_uninvoiced_groups,
                    "database": database_uninvoiced_groups,
                },
                "ok": uninvoiced_ok,
            },
        },
        "closed": {
            "file": file_closed,
            "database": database_closed,
            "ok": closed_ok,
        },
        "receipts": {
            "copied": 0,
            "copied_ids": [],
            "missing": len(missing_ids),
            "missing_ids": missing_ids,
        },
        "retainers": {
            "count": retainer_count,
            "note": "Retainer balances must be entered by hand.",
        },
        "fees": {
            "file": {"count": len(expected_fees), "total": file_fee_total},
            "database": {
                "count": database_fee_count,
                "total": database_fee_total,
                "unbilled": database_unbilled_fees,
            },
            "ok": fees_ok,
        },
        "different": different,
    }


def _different_invoice_rows(
    raw_invoices: list[dict[str, Any]],
    file_checks: dict[str, dict[str, Any]],
    database_checks: dict[str, dict[str, Any]],
    db_by_harvest_id: dict[str, Invoice],
) -> list[dict[str, Any]]:
    raw_by_id = {_id_str(row.get("id")) or f"__missing_invoice_{index}": row for index, row in enumerate(raw_invoices)}
    rows: list[dict[str, Any]] = []
    for harvest_id in sorted(set(file_checks) | set(database_checks)):
        raw = raw_by_id.get(harvest_id) or {}
        stored_invoice = db_by_harvest_id.get(harvest_id)
        bill_number = _optional_text(raw.get("number"))
        if bill_number is None and stored_invoice is not None:
            bill_number = stored_invoice.invoice_number
        harvest_check = file_checks.get(harvest_id)
        stored_check = database_checks.get(harvest_id)
        if harvest_check is None:
            rows.append(
                {
                    "harvest_id": harvest_id,
                    "bill_number": bill_number,
                    "field": "missing",
                    "harvest_value": None,
                    "stored_value": stored_check.get("total") if stored_check is not None else None,
                }
            )
            continue
        if stored_check is None:
            rows.append(
                {
                    "harvest_id": harvest_id,
                    "bill_number": bill_number,
                    "field": "missing",
                    "harvest_value": harvest_check.get("total"),
                    "stored_value": None,
                }
            )
            continue
        for field in INVOICE_DIFFERENCE_FIELDS:
            harvest_value = harvest_check.get(field)
            stored_value = stored_check.get(field)
            if harvest_value != stored_value:
                rows.append(
                    {
                        "harvest_id": harvest_id,
                        "bill_number": bill_number,
                        "field": field,
                        "harvest_value": harvest_value,
                        "stored_value": stored_value,
                    }
                )
    return rows


def _different_expense_rows(
    raw_expenses: list[dict[str, Any]],
    file_checks: dict[str, dict[str, Any]],
    database_checks: dict[str, dict[str, Any]],
    db_by_harvest_id: dict[str, Expense],
    db_invoices_by_id: dict[int, Invoice],
    invoice_by_harvest_id: dict[str, Invoice],
) -> list[dict[str, Any]]:
    raw_by_id = {_id_str(row.get("id")) or f"__missing_expense_{index}": row for index, row in enumerate(raw_expenses)}
    rows: list[dict[str, Any]] = []
    for harvest_id in sorted(set(file_checks) | set(database_checks)):
        raw = raw_by_id.get(harvest_id) or {}
        expense = db_by_harvest_id.get(harvest_id)
        bill_number = _expense_bill_number(raw, expense, db_invoices_by_id, invoice_by_harvest_id)
        harvest_check = file_checks.get(harvest_id)
        stored_check = database_checks.get(harvest_id)
        if harvest_check is None:
            rows.append(
                {
                    "harvest_id": harvest_id,
                    "bill_number": bill_number,
                    "field": "missing",
                    "harvest_value": None,
                    "stored_value": stored_check.get("amount") if stored_check is not None else None,
                }
            )
            continue
        if stored_check is None:
            rows.append(
                {
                    "harvest_id": harvest_id,
                    "bill_number": bill_number,
                    "field": "missing",
                    "harvest_value": harvest_check.get("amount"),
                    "stored_value": None,
                }
            )
            continue
        for field in EXPENSE_DIFFERENCE_FIELDS:
            harvest_value = harvest_check.get(field)
            stored_value = stored_check.get(field)
            if harvest_value != stored_value:
                rows.append(
                    {
                        "harvest_id": harvest_id,
                        "bill_number": bill_number,
                        "field": field,
                        "harvest_value": harvest_value,
                        "stored_value": stored_value,
                    }
                )
    return rows


def _expense_bill_number(
    raw: dict[str, Any],
    expense: Expense | None,
    db_invoices_by_id: dict[int, Invoice],
    invoice_by_harvest_id: dict[str, Invoice],
) -> str | None:
    invoice_ref = raw.get("invoice") if isinstance(raw.get("invoice"), dict) else {}
    bill_number = _optional_text(invoice_ref.get("number"))
    if bill_number is not None:
        return bill_number
    invoice_harvest_id = _linked_id(raw, "invoice")
    if invoice_harvest_id is not None:
        invoice = invoice_by_harvest_id.get(invoice_harvest_id)
        if invoice is not None and invoice.invoice_number:
            return invoice.invoice_number
    if expense is not None and expense.invoice_id is not None:
        invoice = db_invoices_by_id.get(expense.invoice_id)
        if invoice is not None:
            return invoice.invoice_number
    return None


def _read_money_resources(context: HarvestLoadContext) -> None:
    company = _read_resource(context, "company", expect_object=True)
    categories = _read_resource(context, "expense_categories", expect_object=False)
    expenses = _read_resource(context, "expenses", expect_object=False)
    invoices = _read_resource(context, "invoices", expect_object=False)
    payments = _read_resource(context, "invoice_payments", expect_object=False)

    context.approval_feature = bool(company.get("approval_feature"))
    expense_rows = [row for row in expenses if isinstance(row, dict)]
    context.money_raw = {
        "company": company,
        "expense_categories": [row for row in categories if isinstance(row, dict)],
        "expenses": expense_rows,
        "invoices": [row for row in invoices if isinstance(row, dict)],
        "invoice_payments": [row for row in payments if isinstance(row, dict)],
    }
    _warn_missing_invoices_named_by_items(context, expense_rows)

    files_path = context.folder / "files.json"
    if files_path.exists():
        payload = _read_json(files_path)
        if not isinstance(payload, dict):
            raise HarvestLoadError("Harvest files.json must be a JSON object")
        context.money_files_index = payload
    else:
        context.money_files_index = {}


def _warn_missing_invoices_named_by_items(
    context: HarvestLoadContext,
    expenses: list[dict[str, Any]],
) -> None:
    invoices_meta = context.resources.get("invoices")
    if not isinstance(invoices_meta, dict) or invoices_meta.get("available") is not False:
        return
    time_entries = context.raw.get("time_entries") or []
    time_entry_names_bill = any(
        isinstance(row, dict) and _linked_id(row, "invoice") is not None for row in time_entries
    )
    expense_names_bill = any(_linked_id(row, "invoice") is not None for row in expenses)
    if time_entry_names_bill or expense_names_bill:
        context.warnings.append(
            "Harvest bills were not available, but time entries or expenses still name bills; "
            "those items were loaded without their bills."
        )


def _read_resource(context: HarvestLoadContext, name: str, *, expect_object: bool) -> Any:
    meta = context.resources.get(name)
    meta = meta if isinstance(meta, dict) else {}
    empty: Any = {} if expect_object else []
    if meta.get("available") is False:
        reason = meta.get("error") or "not available"
        context.warnings.append(f"Harvest resource '{name}' was not available: {reason}")
        return empty

    file_name = meta.get("file") or f"{name}.json"
    path = context.folder / file_name
    if not path.exists():
        if meta:
            raise HarvestLoadError(f"Harvest resource file is missing: {path}")
        return empty

    payload = _read_json(path)
    if expect_object and not isinstance(payload, dict):
        raise HarvestLoadError(f"Harvest resource '{name}' must be a JSON object")
    if not expect_object and not isinstance(payload, list):
        raise HarvestLoadError(f"Harvest resource '{name}' must be a JSON list")
    return payload


def _load_project_fees(context: HarvestLoadContext) -> None:
    """Create ProjectFee rows for each fixed fee project in the export, once per Harvest fee."""
    billed_project_ids = _billed_project_harvest_ids(context)
    for row in _raw_rows(context.raw.get("projects")):
        if not bool(row.get("is_fixed_fee")):
            continue
        harvest_id = _id_str(row.get("id"))
        if harvest_id is None:
            continue
        project_map = context.map_lookup.get(("project", harvest_id))
        if project_map is None or project_map.local_id is None:
            continue
        project = db.session.get(Project, project_map.local_id)
        if project is None:
            continue
        name = _project_name(row, harvest_id)
        if not project.is_fixed_fee:
            context.warnings.append(
                f"Project '{name}': fixed fee in Harvest but billed by the hour here, so its fees were not loaded."
            )
            continue
        candidates, warnings = _fee_candidates(row, harvest_id, name, context.today)
        context.warnings.extend(warnings)
        for candidate in candidates:
            existing_map = context.map_lookup.get(("project_fee", candidate.map_id))
            if existing_map is not None:
                existing_fee = (
                    db.session.get(ProjectFee, existing_map.local_id) if existing_map.local_id is not None else None
                )
                if existing_fee is not None:
                    context.already_there["fees"] += 1
                continue
            amount = _valid_fee_amount(candidate.raw_amount)
            if amount is None:
                if _fee_amount_missing(candidate.raw_amount):
                    context.warnings.append(
                        f"Project '{name}': fee '{candidate.name}' was not imported because no amount was given."
                    )
                else:
                    context.skipped["fees"] += 1
                    context.warnings.append(
                        f"Project '{name}': fee '{candidate.name}' was not imported because its amount is not a "
                        "valid non-negative amount."
                    )
                continue
            fee = ProjectFee(
                project_id=project.id,
                name=candidate.name,
                fee_date=candidate.fee_date,
                amount=amount,
                created_by=context.admin_user_id,
            )
            db.session.add(fee)
            db.session.flush()
            _add_map(
                context,
                "project_fee",
                candidate.map_id,
                fee.id,
                {
                    "project_harvest_id": harvest_id,
                    "name": candidate.name,
                    "fee_date": candidate.fee_date,
                    "amount": amount,
                },
            )
            context.created["fees"] += 1
        if harvest_id in billed_project_ids:
            context.warnings.append(
                f"Project '{name}' is a fixed fee project with at least one bill in the Harvest export: "
                "no fee was marked as billed, so check which fees are already billed."
            )


def _project_name(row: dict[str, Any], harvest_id: str) -> str:
    fallback = f"Harvest Project {harvest_id}"
    name = str(row.get("name") or fallback).strip()[:FEE_NAME_MAX_LENGTH].rstrip()
    return name or fallback


def _fee_candidates(
    row: dict[str, Any],
    harvest_id: str,
    project_name: str,
    today: date,
) -> tuple[list[_FeeCandidate], list[str]]:
    schedule = str(row.get("fee_schedule") or "").strip().casefold()
    raw_milestones = row.get("milestones")
    parts = (
        [(position, part) for position, part in enumerate(raw_milestones, start=1) if isinstance(part, dict)]
        if isinstance(raw_milestones, list)
        else []
    )
    fallback_date = _safe_date(row.get("starts_on")) or today

    if schedule == FEE_SCHEDULE_SINGLE:
        return [_single_fee_candidate(row, harvest_id, fallback_date)], []

    if schedule in (FEE_SCHEDULE_MONTHLY, FEE_SCHEDULE_MILESTONE) or parts:
        if not parts:
            if schedule == FEE_SCHEDULE_MONTHLY:
                return [], [
                    f"Project '{project_name}' has monthly fees in Harvest (fee_schedule 'monthly') but the "
                    "export gives no monthly fee rows; no fees were made for it."
                ]
            if schedule == FEE_SCHEDULE_MILESTONE:
                return [], [
                    f"Project '{project_name}' has milestone fees in Harvest (fee_schedule 'milestone') but the "
                    "export gives no milestone fee rows; no fees were made for it."
                ]
            return _no_fee_warning(project_name)
        label = "monthly" if schedule == FEE_SCHEDULE_MONTHLY else "milestone"
        name_prefix = "Monthly fee" if label == "monthly" else "Milestone"
        candidates: list[_FeeCandidate] = []
        for position, part in parts:
            part_key = _id_str(part.get("id")) or str(position)
            raw_name = str(part.get("name") or "").strip()
            name = (raw_name or f"{name_prefix} {position}")[:FEE_NAME_MAX_LENGTH].rstrip()
            candidates.append(
                _FeeCandidate(
                    map_id=f"{harvest_id}:{label}:{part_key}",
                    name=name or f"{name_prefix} {position}",
                    fee_date=_safe_date(part.get("date")) or fallback_date,
                    raw_amount=part.get("amount"),
                )
            )
        return candidates, []

    if _to_decimal(row.get("fee")) is not None:
        return [_single_fee_candidate(row, harvest_id, fallback_date)], []
    return _no_fee_warning(project_name)


def _single_fee_candidate(row: dict[str, Any], harvest_id: str, fee_date: date) -> _FeeCandidate:
    return _FeeCandidate(
        map_id=f"{harvest_id}:single",
        name=SINGLE_FEE_NAME,
        fee_date=fee_date,
        raw_amount=row.get("fee"),
    )


def _no_fee_warning(project_name: str) -> tuple[list[_FeeCandidate], list[str]]:
    return [], [
        f"Project '{project_name}' is a fixed fee project in Harvest, but the export gives no fee or fee schedule; "
        "no fees were made for it."
    ]


def _fee_amount_missing(value: Any) -> bool:
    if value is None:
        return True
    if isinstance(value, str):
        return not value.strip()
    return False


def _valid_fee_amount(value: Any) -> Decimal | None:
    amount = _to_decimal(value)
    if amount is None or not amount.is_finite():
        return None
    amount = amount.quantize(CENT, rounding=ROUND_HALF_UP)
    if amount < ZERO or amount > FEE_AMOUNT_MAX:
        return None
    return amount


def _billed_project_harvest_ids(context: HarvestLoadContext) -> set[str]:
    billed: set[str] = set()
    for row in context.money_raw.get("invoices") or []:
        if not isinstance(row, dict):
            continue
        for line in row.get("line_items") or []:
            if not isinstance(line, dict):
                continue
            project_id = _linked_id(line, "project")
            if project_id is not None:
                billed.add(project_id)
    return billed


def _categories_by_name() -> dict[str, ExpenseCategory]:
    return {category.name.strip().lower(): category for category in ExpenseCategory.query.all() if category.name}


def _load_expense_categories(
    context: HarvestLoadContext,
    existing_categories: dict[str, ExpenseCategory],
) -> None:
    for row in context.money_raw.get("expense_categories") or []:
        harvest_id = _id_str(row.get("id"))
        if harvest_id is None:
            context.skipped["expense_categories"] += 1
            context.warnings.append("Skipped a Harvest expense category without an id.")
            continue
        if ("expense_category", harvest_id) in context.map_lookup:
            context.already_there["expense_categories"] += 1
            continue
        _, created = _ensure_expense_category(context, row, existing_categories, harvest_id)
        if created:
            context.created["expense_categories"] += 1
        else:
            context.already_there["expense_categories"] += 1


def _ensure_expense_category(
    context: HarvestLoadContext,
    row: dict[str, Any],
    existing_categories: dict[str, ExpenseCategory],
    harvest_id: str,
) -> tuple[ExpenseCategory, bool]:
    existing_map = context.map_lookup.get(("expense_category", harvest_id))
    if existing_map is not None:
        local = db.session.get(ExpenseCategory, existing_map.local_id)
        if local is not None:
            return local, False

    raw_name = str(row.get("name") or "").strip()
    if not raw_name:
        raw_name = f"Harvest Expense Category {harvest_id}"
    if len(raw_name) > 100:
        context.warnings.append(f"Harvest expense category {harvest_id}: name was shortened to 100 characters.")
    name = raw_name[:100].strip()
    category = existing_categories.get(name.lower())
    created = category is None
    if category is None:
        category = ExpenseCategory(name=name, is_active=bool(row.get("is_active", True)))
        db.session.add(category)
        db.session.flush()
        existing_categories[name.lower()] = category

    _add_map(
        context,
        "expense_category",
        harvest_id,
        category.id,
        {"unit_price": row.get("unit_price")},
    )
    return category, created


def _load_invoices(context: HarvestLoadContext) -> list[_LoadedInvoice]:
    used_numbers = {
        str(number) for (number,) in Invoice.query.with_entities(Invoice.invoice_number).all() if number is not None
    }
    loaded: list[_LoadedInvoice] = []
    no_reminder_policy_id: int | None = None
    today = context.today

    for row in context.money_raw.get("invoices") or []:
        harvest_id = _id_str(row.get("id"))
        if harvest_id is None:
            context.skipped["invoices"] += 1
            context.warnings.append("Skipped a Harvest invoice without an id.")
            continue
        if ("invoice", harvest_id) in context.map_lookup:
            context.already_there["invoices"] += 1
            continue

        client_harvest_id = _linked_id(row, "client")
        client_map = context.map_lookup.get(("client", client_harvest_id)) if client_harvest_id else None
        client = db.session.get(Client, client_map.local_id) if client_map is not None else None
        if client is None:
            context.skipped["invoices"] += 1
            context.warnings.append(f"Skipped Harvest invoice {harvest_id}: its client is not in the import.")
            continue

        project = _invoice_project(context, row, client, client_harvest_id)
        creator_id = context.admin_user_id
        creator_harvest_id = _ref_id(row.get("creator"))
        creator_map = context.map_lookup.get(("user", creator_harvest_id)) if creator_harvest_id else None
        if creator_map is not None and creator_map.local_id is not None:
            creator = db.session.get(User, creator_map.local_id)
            if creator is not None:
                creator_id = creator.id

        issue_date, due_date = _invoice_dates(row, today)
        period_start = _safe_date(row.get("period_start"))
        period_end = _safe_date(row.get("period_end"))
        raw_state = str(row.get("state") or "").strip().lower()
        status = _map_invoice_status(raw_state, due_date, today)
        if raw_state not in ("draft", "open", "paid", "closed"):
            context.warnings.append(
                f"Harvest invoice {harvest_id}: unknown state '{raw_state or ''}'; loaded as draft."
            )

        raw_number = str(row.get("number") or "").strip()
        invoice_number, printed_number, used_fallback = _choose_invoice_number(raw_number, harvest_id, used_numbers)
        if used_fallback:
            context.warnings.append(_invoice_number_warning(harvest_id, raw_number, invoice_number))

        tax1 = _round4(_dec(row.get("tax")))
        has_tax2 = row.get("tax2") not in (None, "")
        tax2 = _round4(_dec(row.get("tax2"))) if has_tax2 else None
        tax_amount = _dec(row.get("tax_amount"))
        tax2_amount = _dec(row.get("tax2_amount"))
        discount_amount = _dec(row.get("discount_amount"))
        discount_percent = _dec(row.get("discount"))
        lines = [line for line in (row.get("line_items") or []) if isinstance(line, dict)]
        line_sum = sum((_dec(line.get("amount")) for line in lines), ZERO)
        subtotal = line_sum - discount_amount
        total_tax_amount = tax_amount + tax2_amount
        total_amount = _dec(row.get("amount"))
        needs_tax_notes, tax2_compound = _tax_reproduction_check(
            lines,
            discount_amount,
            tax1,
            tax2 if tax2 is not None else ZERO,
            tax_amount,
            tax2_amount,
        )
        invoice_notes = _invoice_notes(row, needs_tax_notes, tax1, tax_amount, tax2 or ZERO, tax2_amount)
        if needs_tax_notes:
            context.warnings.append(
                f"Harvest invoice {harvest_id}: the tax rates cannot reproduce the Harvest tax amount; "
                "the Harvest tax rates and amounts were kept in the invoice notes."
            )

        buyer_reference_source = _optional_text(row.get("purchase_order"))
        buyer_reference, buyer_reference_too_long = _fit_text(
            context,
            Invoice,
            "buyer_reference",
            buyer_reference_source,
            record=f"invoice {harvest_id}",
        )

        raw_currency = row.get("currency")
        currency = _currency_code(raw_currency, context.default_currency)
        if not str(raw_currency or "").strip():
            context.warnings.append(
                f"Harvest invoice {harvest_id}: no currency was given; used the app currency {currency}."
            )
        invoice = Invoice(
            invoice_number=invoice_number,
            project_id=project.id if project is not None else None,
            client_name=client.name,
            due_date=due_date,
            created_by=creator_id,
            client_id=client.id,
            client_address=client.address,
            buyer_reference=buyer_reference,
            issue_date=issue_date,
            notes=invoice_notes,
            tax_rate=tax1,
            tax2_rate=tax2,
            tax2_compound=tax2_compound,
            tax2_amount=tax2_amount,
            currency_code=currency,
            discount_percent=discount_percent,
            discount_amount=discount_amount,
            subtotal=subtotal,
            tax_amount=total_tax_amount,
            total_amount=total_amount,
            amount_paid=ZERO,
            payment_status="unpaid",
        )
        invoice.status = status
        invoice.period_start = period_start
        invoice.period_end = period_end
        if printed_number is not None:
            invoice.printed_number = printed_number
        invoice.created_at = datetime.combine(issue_date, time.min)
        invoice.integration_metadata = _json_facts(
            {
                "harvest": {
                    "id": row.get("id"),
                    "state": row.get("state"),
                    "subject": row.get("subject"),
                    "tax": row.get("tax"),
                    "tax_amount": row.get("tax_amount"),
                    "tax2": row.get("tax2"),
                    "tax2_amount": row.get("tax2_amount"),
                    "discount": row.get("discount"),
                    "sent_at": row.get("sent_at"),
                    "paid_at": row.get("paid_at"),
                    "closed_at": row.get("closed_at"),
                    "retainer_id": _reference_id_value(row.get("retainer")),
                    "estimate_id": _reference_id_value(row.get("estimate")),
                }
            }
        )
        db.session.add(invoice)
        db.session.flush()

        for position, line in enumerate(lines):
            quantity_value = line.get("quantity")
            quantity = Decimal("1") if quantity_value in (None, "") else _dec(quantity_value)
            unit_price = _dec(line.get("unit_price"))
            line_amount = _dec(line.get("amount"))
            taxed = bool(line.get("taxed"))
            taxed2 = bool(line.get("taxed2"))
            line_tax_rate = tax1 if taxed else ZERO
            description = str(line.get("description") or "")
            if _needs_rounding(quantity) or _needs_rounding(unit_price):
                description = f"{description} ({format(quantity, 'f')} x {format(unit_price, 'f')})"
                context.warnings.append(
                    f"Harvest invoice {harvest_id} line {position + 1}: quantity/unit_price was rounded "
                    f"in Time Will Bill ({format(quantity, 'f')} x {format(unit_price, 'f')})."
                )
            item = InvoiceItem(
                invoice_id=invoice.id,
                description=description,
                quantity=quantity,
                unit_price=unit_price,
                tax_rate=line_tax_rate,
                tax2_applies=taxed2,
                position=position,
            )
            item.total_amount = line_amount
            db.session.add(item)

        if status != "draft":
            if no_reminder_policy_id is None:
                no_reminder_policy_id = _no_reminder_policy_id()
            invoice.reminder_policy_id = no_reminder_policy_id

        invoice_map_data = _invoice_pdf_data(context, harvest_id) or {}
        if buyer_reference_too_long:
            invoice_map_data["buyer_reference"] = buyer_reference_source
        _add_map(context, "invoice", harvest_id, invoice.id, invoice_map_data or None)
        context.created["invoices"] += 1
        loaded.append(
            _LoadedInvoice(
                harvest_id=harvest_id,
                raw=row,
                raw_state=raw_state,
                invoice=invoice,
            )
        )

    return loaded


def _invoice_project(
    context: HarvestLoadContext,
    row: dict[str, Any],
    client: Client,
    client_harvest_id: str | None,
) -> Project | None:
    for line in row.get("line_items") or []:
        if not isinstance(line, dict):
            continue
        project_harvest_id = _linked_id(line, "project")
        if project_harvest_id is None:
            continue
        project_map = context.map_lookup.get(("project", project_harvest_id))
        if project_map is None or project_map.local_id is None:
            continue
        project = db.session.get(Project, project_map.local_id)
        if project is not None:
            return project
    return None


def _choose_invoice_number(
    raw_number: str,
    harvest_id: str,
    used: set[str],
) -> tuple[str, str | None, bool]:
    suffix = f"-H{harvest_id}"
    reserved = raw_number.upper().startswith("DRAFT-")
    fallback = not raw_number or len(raw_number) > 50 or reserved or raw_number in used
    if fallback:
        if reserved or not raw_number:
            base = ""
        else:
            base = raw_number
        max_base = max(0, 50 - len(suffix))
        candidate = ((base[:max_base].rstrip() if max_base else "") + suffix)[:50]
        printed_number = raw_number[:50] if raw_number else None
    else:
        candidate = raw_number
        printed_number = None

    if candidate in used:
        number = 2
        original = candidate
        while True:
            tail = f"-{number}"
            candidate = original[: max(0, 50 - len(tail))] + tail
            if candidate not in used:
                break
            number += 1
    used.add(candidate)
    return candidate, printed_number, fallback


def _invoice_number_warning(harvest_id: str, raw_number: str, stored_number: str) -> str:
    if not raw_number:
        return f"Harvest invoice {harvest_id}: invoice number is empty; stored as '{stored_number}'."
    if len(raw_number) > 50:
        return (
            f"Harvest invoice {harvest_id}: invoice number is longer than 50 characters; "
            f"stored as '{stored_number}'."
        )
    if raw_number.upper().startswith("DRAFT-"):
        return f"Harvest invoice {harvest_id}: invoice number starts with DRAFT-; " f"stored as '{stored_number}'."
    return (
        f"Harvest invoice {harvest_id}: invoice number '{raw_number}' is already in use; "
        f"stored as '{stored_number}'."
    )


def _tax_reproduction_check(
    lines: list[dict[str, Any]],
    discount_amount: Decimal,
    tax1: Decimal,
    tax2: Decimal,
    harvest_tax_amount: Decimal,
    harvest_tax2_amount: Decimal,
) -> tuple[bool, bool]:
    line_sum = sum((_dec(line.get("amount")) for line in lines), ZERO)
    subtotal = line_sum - discount_amount
    discount_ratio = Decimal("1")
    if discount_amount and line_sum:
        discount_ratio = subtotal / line_sum

    base1 = ZERO
    base2 = ZERO
    second_first_tax_raw = ZERO
    for line in lines:
        amount = _dec(line.get("amount")) * discount_ratio
        taxed = bool(line.get("taxed"))
        taxed2 = bool(line.get("taxed2"))
        if taxed:
            base1 += amount
        if taxed2:
            base2 += amount
            if taxed:
                second_first_tax_raw += amount * (tax1 / Decimal("100"))

    expected1 = (base1 * tax1 / Decimal("100")).quantize(CENT, rounding=ROUND_HALF_UP)
    expected2_simple = (base2 * tax2 / Decimal("100")).quantize(CENT, rounding=ROUND_HALF_UP)
    expected2_compound = ((base2 + second_first_tax_raw) * tax2 / Decimal("100")).quantize(CENT, rounding=ROUND_HALF_UP)

    first_matches = expected1 == _round2(harvest_tax_amount)
    simple_matches = expected2_simple == _round2(harvest_tax2_amount)
    compound_matches = expected2_compound == _round2(harvest_tax2_amount)
    compound = not simple_matches and compound_matches
    second_matches = compound_matches if compound else simple_matches
    rates_rounded = _needs_rate_rounding(tax1) or _needs_rate_rounding(tax2)
    return (not first_matches or not second_matches or rates_rounded), compound


def _invoice_notes(
    row: dict[str, Any],
    needs_tax_notes: bool,
    tax1: Decimal,
    tax_amount: Decimal,
    tax2: Decimal,
    tax2_amount: Decimal,
) -> str | None:
    original = row.get("notes")
    parts: list[str] = []
    if original not in (None, ""):
        parts.append(str(original))
    if needs_tax_notes:
        tax_parts = [f"Tax {format(tax1, 'f')}%: {format(_round2(tax_amount), 'f')}"]
        if row.get("tax2") is not None or row.get("tax2_amount") is not None or tax2:
            tax_parts.append(f"Tax {format(tax2, 'f')}%: {format(_round2(tax2_amount), 'f')}")
        parts.append("; ".join(tax_parts))
    return "\n".join(parts) if parts else None


def _invoice_pdf_data(context: HarvestLoadContext, harvest_id: str) -> dict[str, Any] | None:
    index = context.money_files_index.get("invoice_pdfs")
    if not isinstance(index, dict):
        return None
    entry = index.get(harvest_id)
    if not isinstance(entry, dict):
        return None
    relative = entry.get("path")
    if not isinstance(relative, str) or not relative.strip():
        return None
    try:
        source = _resolve_export_file(context.folder, relative)
    except (PathEscapeError, OSError, ValueError) as exc:
        context.warnings.append(f"Harvest invoice {harvest_id}: saved PDF path was refused ({exc}).")
        return None
    if Path(source).suffix.lower() != ".pdf":
        context.warnings.append(f"Harvest invoice {harvest_id}: saved PDF path is not a PDF file.")
        return None
    return {"pdf_path": _normalize_relative(relative)}


def _no_reminder_policy_id() -> int:
    policy = ReminderPolicy.query.filter_by(name=NO_REMINDER_POLICY_NAME).first()
    if policy is None:
        policy = ReminderPolicy(name=NO_REMINDER_POLICY_NAME, active=True, is_default=False)
        db.session.add(policy)
        db.session.flush()
        return policy.id
    changed = False
    if not policy.active:
        policy.active = True
        changed = True
    if policy.is_default:
        policy.is_default = False
        changed = True
    if changed:
        db.session.flush()
    return policy.id


def _load_payments(context: HarvestLoadContext) -> dict[int, list[Payment]]:
    payments_by_invoice: dict[int, list[Payment]] = defaultdict(list)
    pending_maps: list[tuple[Payment, str, dict[str, Any] | None]] = []

    for row in context.money_raw.get("invoice_payments") or []:
        harvest_id = _id_str(row.get("id"))
        if harvest_id is None:
            context.skipped["payments"] += 1
            context.warnings.append("Skipped a Harvest payment without an id.")
            continue
        if ("invoice_payment", harvest_id) in context.map_lookup:
            context.already_there["payments"] += 1
            continue

        invoice_harvest_id = _id_str(row.get("_invoice_id"))
        invoice_map = context.map_lookup.get(("invoice", invoice_harvest_id)) if invoice_harvest_id else None
        invoice = db.session.get(Invoice, invoice_map.local_id) if invoice_map is not None else None
        if invoice is None:
            context.skipped["payments"] += 1
            context.warnings.append(f"Skipped Harvest payment {harvest_id}: its invoice is not in the import.")
            continue

        amount = _dec(row.get("amount"))
        payment_date = (
            _safe_date(row.get("paid_date"))
            or _safe_date(row.get("paid_at"))
            or invoice.payment_date
            or invoice.issue_date
            or context.today
        )
        gateway = row.get("payment_gateway")
        gateway_name = ""
        if isinstance(gateway, dict):
            gateway_name = str(gateway.get("name") or "").strip().lower()
        method_source = gateway_name or "other"
        method, method_too_long = _fit_text(
            context,
            Payment,
            "method",
            method_source,
            record=f"payment {harvest_id}",
        )
        transaction_id = _optional_text(row.get("transaction_id"))
        reference, reference_too_long = _fit_text(
            context,
            Payment,
            "reference",
            transaction_id,
            record=f"payment {harvest_id}",
        )
        gateway_transaction_id, gateway_transaction_too_long = _fit_text(
            context,
            Payment,
            "gateway_transaction_id",
            transaction_id,
            record=f"payment {harvest_id}",
        )
        payment_data: dict[str, Any] = {}
        if method_too_long:
            payment_data["method"] = method_source
        if reference_too_long:
            payment_data["reference"] = transaction_id
        if gateway_transaction_too_long:
            payment_data["gateway_transaction_id"] = transaction_id
        payment = Payment(
            invoice_id=invoice.id,
            amount=amount,
            currency=_currency_code(row.get("currency") or invoice.currency_code, context.default_currency),
            payment_date=payment_date,
            method=method or "other",
            reference=reference,
            notes=_optional_text(row.get("notes")),
            status="completed",
            received_by=None,
            gateway_transaction_id=gateway_transaction_id,
            net_amount=amount,
        )
        db.session.add(payment)
        payments_by_invoice[invoice.id].append(payment)
        pending_maps.append((payment, harvest_id, payment_data or None))
        context.created["payments"] += 1

    _flush_maps(context, pending_maps, "invoice_payment")
    return payments_by_invoice


def _finalize_invoices(
    context: HarvestLoadContext,
    loaded_invoices: list[_LoadedInvoice],
    payments_by_invoice: dict[int, list[Payment]],
) -> None:
    loaded_by_invoice_id = {loaded.invoice.id: loaded for loaded in loaded_invoices}
    invoice_ids = sorted(set(loaded_by_invoice_id) | set(payments_by_invoice))
    all_payments: dict[int, list[Payment]] = defaultdict(list)
    for start in range(0, len(invoice_ids), BATCH_SIZE):
        chunk = invoice_ids[start : start + BATCH_SIZE]
        for payment in Payment.query.filter(Payment.invoice_id.in_(chunk)).all():
            all_payments[payment.invoice_id].append(payment)

    for invoice_id in invoice_ids:
        invoice = db.session.get(Invoice, invoice_id)
        if invoice is None:
            continue
        loaded = loaded_by_invoice_id.get(invoice_id)
        payments = all_payments.get(invoice_id, [])
        paid_total = sum((_dec(payment.amount) for payment in payments), ZERO)
        if loaded is not None and loaded.raw_state == "paid" and not payments:
            paid_total = _dec(invoice.total_amount)
            context.warnings.append(
                f"Harvest invoice {loaded.harvest_id} is paid but has no payment rows; "
                "amount_paid was set to the invoice total."
            )
        invoice.amount_paid = paid_total
        invoice.update_payment_status()
        raw = loaded.raw if loaded is not None else {}
        paid_date = _safe_date(raw.get("paid_date")) or _safe_date(raw.get("paid_at"))
        payment_dates = [payment.payment_date for payment in payments if payment.payment_date is not None]
        if paid_date is not None:
            invoice.payment_date = paid_date
        elif payment_dates:
            invoice.payment_date = max(payment_dates)


def _load_expenses(
    context: HarvestLoadContext,
    existing_categories: dict[str, ExpenseCategory],
) -> None:
    for row in context.money_raw.get("expenses") or []:
        harvest_id = _id_str(row.get("id"))
        if harvest_id is None:
            context.skipped["expenses"] += 1
            context.warnings.append("Skipped a Harvest expense without an id.")
            continue
        receipt_ref = row.get("receipt") if isinstance(row.get("receipt"), dict) else {}
        receipt_file_name = receipt_ref.get("file_name")
        has_receipt = any(
            receipt_ref.get(key) not in (None, "") for key in ("url", "file_name", "file_size", "content_type")
        )
        existing_map = context.map_lookup.get(("expense", harvest_id))
        if existing_map is not None:
            context.already_there["expenses"] += 1
            existing_expense = db.session.get(Expense, existing_map.local_id)
            if existing_expense is not None and not existing_expense.receipt_path:
                receipt_path, receipt_task = _prepare_receipt(context, harvest_id, has_receipt)
                if receipt_task is not None:
                    existing_expense.receipt_path = receipt_path
                    context.receipt_copy_tasks.append(receipt_task)
            continue

        expense_date = _safe_date(row.get("spent_date"))
        if expense_date is None:
            context.skipped["expenses"] += 1
            context.warnings.append(f"Skipped Harvest expense {harvest_id}: spent_date is missing or invalid.")
            continue

        category_ref = row.get("expense_category") if isinstance(row.get("expense_category"), dict) else {}
        category_harvest_id = _id_str(category_ref.get("id"))
        category_map = (
            context.map_lookup.get(("expense_category", category_harvest_id))
            if category_harvest_id is not None
            else None
        )
        category = db.session.get(ExpenseCategory, category_map.local_id) if category_map is not None else None
        if category is None and category_harvest_id is not None:
            category, category_created = _ensure_expense_category(
                context, category_ref, existing_categories, category_harvest_id
            )
            if category_created:
                context.created["expense_categories"] += 1
            else:
                context.already_there["expense_categories"] += 1
        category_name = category.name if category is not None else str(category_ref.get("name") or "Other").strip()
        category_name = category_name or "Other"
        category_text = category_name[:50]
        if len(category_name) > 50:
            context.warnings.append(
                f"Harvest expense {harvest_id}: category name is longer than 50 characters; "
                "the expense category text was shortened."
            )

        notes_text = str(row.get("notes") or "")
        title_parts = [category_name]
        if notes_text:
            title_parts.append(notes_text[:100])
        title = " ".join(title_parts).strip()[:200].rstrip()

        user_harvest_id = _linked_id(row, "user")
        user_map = context.map_lookup.get(("user", user_harvest_id)) if user_harvest_id else None
        user_id = context.admin_user_id
        if user_map is not None and user_map.local_id is not None:
            user = db.session.get(User, user_map.local_id)
            if user is not None:
                user_id = user.id

        project_harvest_id = _linked_id(row, "project")
        project_map = context.map_lookup.get(("project", project_harvest_id)) if project_harvest_id else None
        project = db.session.get(Project, project_map.local_id) if project_map is not None else None
        if project_harvest_id and project is None:
            context.warnings.append(
                f"Harvest expense {harvest_id}: project {project_harvest_id} is not in the import; "
                "the expense was loaded without a project."
            )
        project_id = project.id if project is not None else None

        client_harvest_id = _linked_id(row, "client")
        client_map = context.map_lookup.get(("client", client_harvest_id)) if client_harvest_id else None
        client = db.session.get(Client, client_map.local_id) if client_map is not None else None
        if client is None and project is not None:
            client = db.session.get(Client, project.client_id)
        client_id = client.id if client is not None else None

        currency = _raw_expense_currency(context, row, warn=True)
        is_billed = bool(row.get("is_billed", False))
        invoice_id: int | None = None
        if is_billed:
            invoice_harvest_id = _linked_id(row, "invoice")
            invoice_map = context.map_lookup.get(("invoice", invoice_harvest_id)) if invoice_harvest_id else None
            invoice = db.session.get(Invoice, invoice_map.local_id) if invoice_map is not None else None
            if invoice is not None:
                invoice_id = invoice.id
            elif invoice_harvest_id is not None:
                context.warnings.append(f"Harvest expense {harvest_id} is billed but its invoice is not in the import.")

        approval_status = str(row.get("approval_status") or "").strip().lower()
        if is_billed or not context.approval_feature or approval_status == "approved":
            status = "approved"
        else:
            status = "pending"

        receipt_path, receipt_task = _prepare_receipt(context, harvest_id, has_receipt)

        expense = Expense(
            user_id=user_id,
            title=title,
            category=category_text,
            amount=_dec(row.get("total_cost")),
            expense_date=expense_date,
            currency_code=currency,
            project_id=project_id,
            client_id=client_id,
            receipt_path=receipt_path,
            billable=bool(row.get("billable", False)),
            reimbursable=False,
            notes=_optional_text(row.get("notes")),
            status=status,
        )
        expense.invoiced = is_billed
        expense.invoice_id = invoice_id
        db.session.add(expense)
        db.session.flush()

        _add_map(
            context,
            "expense",
            harvest_id,
            expense.id,
            {
                "units": row.get("units"),
                "receipt_file_name": receipt_file_name,
                "is_locked": row.get("is_locked"),
                "locked_reason": row.get("locked_reason"),
                "approval_status": row.get("approval_status"),
                "is_billed": is_billed,
            },
        )
        if receipt_task is not None:
            context.receipt_copy_tasks.append(receipt_task)
        context.created["expenses"] += 1


def _prepare_receipt(
    context: HarvestLoadContext,
    harvest_id: str,
    has_receipt: bool,
) -> tuple[str | None, ReceiptCopyTask | None]:
    receipts_index = context.money_files_index.get("receipts")
    entry = receipts_index.get(harvest_id) if isinstance(receipts_index, dict) else None
    relative = entry.get("path") if isinstance(entry, dict) else None
    if isinstance(relative, str) and relative.strip():
        try:
            source = _resolve_export_file(context.folder, relative)
            extension = Path(source).suffix.lstrip(".").lower()
            if extension not in RECEIPT_EXTENSIONS:
                raise ValueError("receipt file type is not allowed")
            filename = f"{secrets.token_hex(16)}.{extension}"
            stored_path = f"{RECEIPT_STORED_PREFIX}/{filename}"
            task = ReceiptCopyTask(
                harvest_id=harvest_id,
                export_folder=context.folder,
                source_relative=_normalize_relative(relative),
                stored_path=stored_path,
            )
            return stored_path, task
        except (PathEscapeError, OSError, ValueError) as exc:
            context.receipt_missing_ids.append(harvest_id)
            context.warnings.append(f"Harvest expense {harvest_id}: receipt was not copied ({exc}).")
            return None, None

    if has_receipt:
        error = entry.get("error") if isinstance(entry, dict) else None
        context.receipt_missing_ids.append(harvest_id)
        detail = f" ({error})" if error else ""
        context.warnings.append(
            f"Harvest expense {harvest_id}: the receipt is in Harvest but was not saved in the export{detail}."
        )
    return None, None


def _raw_expense_currency(context: HarvestLoadContext, row: dict[str, Any], *, warn: bool = False) -> str:
    project_harvest_id = _linked_id(row, "project")
    project_map = context.map_lookup.get(("project", project_harvest_id)) if project_harvest_id else None
    if project_map is not None and isinstance(project_map.data, dict):
        project_currency = project_map.data.get("currency")
        if project_currency:
            return _currency_code(project_currency, context.default_currency)

    client_harvest_id = _linked_id(row, "client")
    client_map = context.map_lookup.get(("client", client_harvest_id)) if client_harvest_id else None
    if client_map is not None and isinstance(client_map.data, dict):
        client_currency = client_map.data.get("currency")
        if client_currency:
            return _currency_code(client_currency, context.default_currency)

    currency = _currency_code(None, context.default_currency)
    if warn:
        harvest_id = _id_str(row.get("id")) or "unknown"
        context.warnings.append(
            f"Harvest expense {harvest_id}: its project and client have no currency; "
            f"used the app currency {currency}."
        )
    return currency


def _invoice_dates(row: dict[str, Any], today: date) -> tuple[date, date]:
    issue_date = _safe_date(row.get("issue_date"))
    due_date = _safe_date(row.get("due_date"))
    if issue_date is None:
        issue_date = due_date or today
    if due_date is None:
        due_date = issue_date
    return issue_date, due_date


def _map_invoice_status(raw_state: str, due_date: date | None, today: date) -> str:
    if raw_state == "draft":
        return "draft"
    if raw_state == "paid":
        return "paid"
    if raw_state == "closed":
        return "cancelled"
    if raw_state == "open":
        return "overdue" if due_date is not None and due_date < today else "sent"
    return "draft"


def _report_invoice_state(status: str) -> str:
    state = str(status or "").strip().lower()
    return "open" if state in ("sent", "overdue") else state


def _safe_date(value: Any) -> date | None:
    try:
        return _parse_date(value)
    except (TypeError, ValueError):
        return None


def _dec(value: Any) -> Decimal:
    result = _to_decimal(value)
    return result if result is not None else ZERO


def _round4(value: Decimal) -> Decimal:
    return value.quantize(RATE_PLACES, rounding=ROUND_HALF_UP)


def _needs_rate_rounding(value: Decimal) -> bool:
    return _round4(value) != value


def _round2(value: Decimal) -> Decimal:
    return value.quantize(CENT, rounding=ROUND_HALF_UP)


def _needs_rounding(value: Decimal) -> bool:
    return _round2(value) != value


def _currency_code(value: Any, default_currency: str) -> str:
    text = str(value or "").strip()
    if not text:
        text = default_currency
    return text[:3]


def _optional_text(value: Any) -> str | None:
    if value is None:
        return None
    text = str(value).strip()
    return text or None


def _reference_id_value(value: Any) -> Any:
    if isinstance(value, dict):
        return value.get("id")
    if value in (None, ""):
        return None
    return value


def _normalize_relative(value: str) -> str:
    return value.replace("\\", "/")


def _resolve_export_file(export_folder: Path, relative_path: str) -> str:
    if not isinstance(relative_path, str) or not relative_path.strip():
        raise PathEscapeError("path is required")
    raw = relative_path.strip()
    if os.path.isabs(raw) or raw.startswith(("~", "\\\\", "//")):
        raise PathEscapeError("absolute paths are not allowed")
    parts = [part for part in raw.replace("\\", "/").split("/") if part and part != "."]
    if not parts or any(part == ".." for part in parts):
        raise PathEscapeError("path escapes export folder")
    resolved = safe_path_under(str(export_folder), *parts)
    if not os.path.isfile(resolved):
        raise FileNotFoundError(f"export file was not found: {_normalize_relative(raw)}")
    return resolved


def _add_map(
    context: HarvestLoadContext,
    kind: str,
    harvest_id: str,
    local_id: int,
    data: Any = None,
) -> None:
    map_row = _make_map(context.account_id, context.map_lookup, kind, str(harvest_id), local_id, data)
    db.session.add(map_row)


def _query_by_ids(model: Any, ids: list[int]) -> list[Any]:
    rows: list[Any] = []
    for start in range(0, len(ids), BATCH_SIZE):
        chunk = ids[start : start + BATCH_SIZE]
        rows.extend(model.query.filter(model.id.in_(chunk)).all())
    return rows


def _credits_by_invoice(ids: list[int]) -> dict[int, Decimal]:
    totals: dict[int, Decimal] = {}
    for start in range(0, len(ids), BATCH_SIZE):
        chunk = ids[start : start + BATCH_SIZE]
        rows = db.session.query(CreditNote.invoice_id, CreditNote.amount).filter(CreditNote.invoice_id.in_(chunk)).all()
        for invoice_id, amount in rows:
            totals[invoice_id] = totals.get(invoice_id, ZERO) + _dec(amount)
    return totals


def _empty_invoice_totals() -> dict[str, Any]:
    return {"count": 0, "total": ZERO, "tax": ZERO, "paid": ZERO, "owed": ZERO}


def _add_invoice_totals(
    groups: dict[str, dict[str, dict[str, Any]]],
    currency: str,
    state: str,
    total: Decimal,
    tax: Decimal,
    paid: Decimal,
    owed: Decimal,
) -> None:
    bucket = groups.setdefault(currency, {}).setdefault(state, _empty_invoice_totals())
    bucket["count"] += 1
    bucket["total"] += total
    bucket["tax"] += tax
    bucket["paid"] += paid
    bucket["owed"] += owed


def _add_expense_totals(
    groups: dict[str, dict[str, Any]],
    currency: str,
    amount: Decimal,
) -> None:
    bucket = groups.setdefault(currency, {"count": 0, "total": ZERO})
    bucket["count"] += 1
    bucket["total"] += amount


def _sorted_invoice_groups(
    groups: dict[str, dict[str, dict[str, Any]]],
) -> dict[str, dict[str, dict[str, Any]]]:
    return {
        currency: {state: groups[currency][state] for state in sorted(groups[currency])} for currency in sorted(groups)
    }


def _sorted_expense_groups(
    groups: dict[str, dict[str, Any]],
) -> dict[str, dict[str, Any]]:
    return {currency: groups[currency] for currency in sorted(groups)}


def _count_total(groups: dict[str, dict[str, Any]]) -> dict[str, Any]:
    return {
        "count": sum(int(bucket["count"]) for bucket in groups.values()),
        "total": sum((bucket["total"] for bucket in groups.values()), ZERO),
    }
