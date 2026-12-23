"""Tests for loading Harvest invoices, payments, expenses, and receipts."""

from __future__ import annotations

import importlib
import json
import re
import shutil
from datetime import date, datetime, timedelta
from decimal import Decimal
from pathlib import Path
from typing import Any

import pytest
from PIL import Image
from sqlalchemy import String, inspect

from app import db
from app.models import (
    BudgetAlert,
    Client,
    Contact,
    Expense,
    ExpenseCategory,
    HarvestImportMap,
    Invoice,
    InvoiceEmail,
    InvoiceItem,
    InvoiceReminderSchedule,
    InvoiceTimeLink,
    Payment,
    Project,
    ProjectFee,
    RateOverride,
    ReminderPolicy,
    ReminderPolicyLevel,
    Settings,
    Task,
    TimeEntry,
    User,
)
from app.services.client_notification_service import ClientNotificationService
from app.services.harvest_move import load_money
from app.services.harvest_move.cli import _print_summary
from app.services.harvest_move.load import load_export
from app.services.invoice_costs_service import InvoiceCostsService
from app.services.invoice_reminder_service import _process_invoice, process_due_reminders, resolve_policy
from app.services.invoice_service import InvoiceService
from app.services.invoice_step_one_service import PERIOD_ALL, BillingPeriod, InvoiceStepOneService, StepOneSelection
from app.models.time_entry import local_now
from app.utils.timezone import now_in_app_timezone

FIXTURE_FOLDER = Path(__file__).parent / "fixtures" / "harvest_move"
NO_REMINDER_POLICY_NAME = "Harvest bills: no reminders"


def _read_json(path: Path) -> Any:
    return json.loads(path.read_text(encoding="utf-8"), parse_float=Decimal)


def _write_json(path: Path, payload: Any) -> None:
    path.write_text(json.dumps(payload, indent=2, ensure_ascii=False) + "\n", encoding="utf-8", newline="\n")


def _edit_json(path: Path) -> Any:
    return json.loads(path.read_text(encoding="utf-8"))


def _map(kind: str, harvest_id: Any) -> HarvestImportMap:
    return HarvestImportMap.query.filter_by(kind=kind, harvest_id=str(harvest_id)).one()


def _local_id(kind: str, harvest_id: Any) -> int:
    return _map(kind, harvest_id).local_id


def _invoice_for(harvest_id: Any) -> Invoice:
    return db.session.get(Invoice, _local_id("invoice", harvest_id))


def _items_for(invoice: Invoice) -> list[InvoiceItem]:
    return sorted(invoice.items.all(), key=lambda item: item.position)


def _expense_for(harvest_id: Any) -> Expense:
    return db.session.get(Expense, _local_id("expense", harvest_id))


def _client(harvest_id: int, name: str, currency: str = "USD", address: str | None = None) -> dict[str, Any]:
    return {
        "id": harvest_id,
        "name": name,
        "currency": currency,
        "address": address,
        "is_active": True,
    }


def _user(harvest_id: int, first_name: str, last_name: str, email: str, *, admin: bool = False) -> dict[str, Any]:
    return {
        "id": harvest_id,
        "first_name": first_name,
        "last_name": last_name,
        "email": email,
        "is_active": True,
        "access_roles": ["administrator", "manager"] if admin else ["member"],
        "weekly_capacity": 2400.0,
        "default_hourly_rate": 100.0,
        "cost_rate": 0.0,
    }


def _project(harvest_id: int, name: str, client_id: int, currency: str = "USD", **overrides: Any) -> dict[str, Any]:
    row = {
        "id": harvest_id,
        "client": {"id": client_id},
        "name": name,
        "code": None,
        "currency": currency,
        "is_active": True,
        "is_billable": True,
        "is_fixed_fee": False,
        "bill_by": "Project",
        "hourly_rate": None,
        "budget_by": "none",
        "budget": None,
        "budget_is_monthly": False,
        "cost_budget": None,
        "cost_budget_include_expenses": False,
        "notify_when_over_budget": False,
        "over_budget_notification_percentage": None,
        "fee": None,
        "fee_schedule": None,
        "milestones": [],
        "notes": None,
        "starts_on": None,
        "ends_on": None,
        "tags": [],
    }
    row.update(overrides)
    return row


def _line(
    line_id: int,
    description: str,
    quantity: Any,
    unit_price: Any,
    amount: Any,
    *,
    taxed: bool = False,
    taxed2: bool = False,
    project_id: int | None = None,
    project_name: str | None = None,
    kind: str = "Service",
) -> dict[str, Any]:
    project = None
    if project_id is not None:
        project = {"id": project_id, "name": project_name or f"Project {project_id}", "code": None}
    return {
        "id": line_id,
        "kind": kind,
        "description": description,
        "quantity": quantity,
        "unit_price": unit_price,
        "amount": amount,
        "taxed": taxed,
        "taxed2": taxed2,
        "project": project,
    }


def _invoice(
    harvest_id: int,
    number: str,
    client_id: int,
    client_name: str,
    line_items: list[dict[str, Any]],
    *,
    amount: Any,
    due_amount: Any,
    state: str = "open",
    currency: str = "USD",
    issue_date: str = "2024-01-01",
    due_date: str = "2024-02-01",
    tax: Any = None,
    tax_amount: Any = None,
    tax2: Any = None,
    tax2_amount: Any = None,
    discount: Any = None,
    discount_amount: Any = 0,
    notes: str | None = None,
    subject: str | None = None,
    purchase_order: str | None = None,
    creator_id: int | None = None,
    estimate: dict[str, Any] | None = None,
    retainer: dict[str, Any] | None = None,
    client_key: str | None = None,
    **extra: Any,
) -> dict[str, Any]:
    row = {
        "id": harvest_id,
        "client": {"id": client_id, "name": client_name},
        "line_items": line_items,
        "estimate": estimate,
        "retainer": retainer,
        "creator": {"id": creator_id} if creator_id is not None else None,
        "client_key": client_key,
        "number": number,
        "purchase_order": purchase_order,
        "amount": amount,
        "due_amount": due_amount,
        "tax": tax,
        "tax_amount": tax_amount,
        "tax2": tax2,
        "tax2_amount": tax2_amount,
        "discount": discount,
        "discount_amount": discount_amount,
        "subject": subject,
        "notes": notes,
        "currency": currency,
        "state": state,
        "period_start": None,
        "period_end": None,
        "issue_date": issue_date,
        "due_date": due_date,
        "payment_term": "net 30",
        "sent_at": None,
        "paid_at": None,
        "paid_date": None,
        "closed_at": None,
        "recurring_invoice_id": None,
    }
    row.update(extra)
    return row


def _payment(
    payment_id: int,
    invoice_id: int,
    amount: Any,
    *,
    paid_date: str | None = "2024-01-15",
    transaction_id: str | None = None,
    gateway: str | None = None,
    notes: str | None = None,
) -> dict[str, Any]:
    return {
        "id": payment_id,
        "_invoice_id": invoice_id,
        "amount": amount,
        "paid_at": f"{paid_date}T12:00:00Z" if paid_date else None,
        "paid_date": paid_date,
        "recorded_by": "Someone",
        "recorded_by_email": "someone@example.com",
        "notes": notes,
        "transaction_id": transaction_id,
        "payment_gateway": {"id": 1, "name": gateway} if gateway else {"id": None, "name": None},
    }


def _expense_row(
    harvest_id: int,
    *,
    category_id: int,
    category_name: str,
    client_id: int,
    client_name: str,
    project_id: int | None,
    project_name: str | None,
    notes: str | None,
    total_cost: Any,
    billable: bool,
    approval_status: str,
    is_billed: bool = False,
    invoice: dict[str, Any] | None = None,
    units: Any = 1,
    is_locked: bool = False,
    locked_reason: str | None = None,
    spent_date: str = "2025-01-10",
    receipt: dict[str, Any] | None = None,
    user_id: int = 102,
) -> dict[str, Any]:
    return {
        "id": harvest_id,
        "client": {"id": client_id, "name": client_name},
        "project": {"id": project_id, "name": project_name} if project_id is not None else None,
        "expense_category": {
            "id": category_id,
            "name": category_name,
            "unit_name": "unit",
            "unit_price": 0.0,
        },
        "user": {"id": user_id, "name": "Alice Active"},
        "user_assignment": None,
        "receipt": receipt,
        "invoice": invoice,
        "notes": notes,
        "units": units,
        "total_cost": total_cost,
        "billable": billable,
        "approval_status": approval_status,
        "is_locked": is_locked,
        "is_billed": is_billed,
        "locked_reason": locked_reason,
        "spent_date": spent_date,
    }


def _write_export(
    folder: Path,
    *,
    company: dict[str, Any],
    resources: dict[str, Any],
    files: dict[str, Any] | None = None,
) -> Path:
    folder.mkdir(parents=True, exist_ok=True)
    manifest_resources: dict[str, Any] = {}
    for name, payload in resources.items():
        file_name = f"{name}.json"
        _write_json(folder / file_name, payload)
        manifest_resources[name] = {
            "file": file_name,
            "count": len(payload) if isinstance(payload, list) else 1,
            "available": True,
            "error": None,
        }
    _write_json(folder / "company.json", company)
    manifest_resources["company"] = {"file": "company.json", "count": 1, "available": True, "error": None}
    manifest = {
        "format": 1,
        "account_id": "acct-money-test",
        "company": company.get("name"),
        "fetched_at": "2026-01-15T12:00:00Z",
        "complete": True,
        "resources": manifest_resources,
    }
    _write_json(folder / "manifest.json", manifest)
    if files is not None:
        _write_json(folder / "files.json", files)
    return folder


def _company(*, approval_feature: bool = True) -> dict[str, Any]:
    return {
        "id": 9001,
        "name": "Money Test Studio",
        "base_uri": "https://example.harvestapp.com",
        "expense_feature": True,
        "invoice_feature": True,
        "approval_feature": approval_feature,
    }


def _copy_fixture(tmp_path: Path) -> Path:
    destination = tmp_path / "export"
    shutil.copytree(FIXTURE_FOLDER, destination)
    return destination


def _prototype_resources() -> dict[str, Any]:
    clients = [
        _client(5735776, "123 Industries", "USD", "1 Industry Way"),
        _client(77, "Hudson Deli", "USD", "77 Market St"),
        _client(78, "Gone Bust LLC", "USD", "78 Closed Ave"),
    ]
    projects = [
        _project(14308069, "Online Store - Phase 1", 5735776, "USD"),
        _project(41, "Menu", 77, "USD"),
        _project(42, "Rescue", 78, "USD"),
        _project(43, "Sign", 77, "USD"),
    ]
    users = [
        _user(101, "Admin", "Person", "admin@example.com", admin=True),
        _user(102, "Pat", "Person", "pat@example.com"),
    ]
    invoices = [
        _invoice(
            13150403,
            "1001",
            5735776,
            "123 Industries",
            [
                _line(
                    1,
                    "Planning meetings",
                    2,
                    100,
                    200,
                    taxed=True,
                    taxed2=True,
                    project_id=14308069,
                    project_name="Online Store - Phase 1",
                ),
                _line(
                    2,
                    "Importing products",
                    1,
                    100,
                    100,
                    taxed=True,
                    taxed2=True,
                    project_id=14308069,
                    project_name="Online Store - Phase 1",
                ),
            ],
            amount=288.90,
            due_amount=288.90,
            tax=5,
            tax_amount=13.50,
            tax2=2,
            tax2_amount=5.40,
            discount=10,
            discount_amount=30.00,
            notes="Some notes about the invoice.",
            subject="Online Store - Phase 1",
            purchase_order="",
            currency="EUR",
            issue_date="2017-04-01",
            due_date="2017-04-01",
            sent_at="2017-08-23T22:25:59Z",
            creator_id=101,
            client_key="k1",
        ),
        _invoice(
            13150378,
            "1000",
            5735776,
            "123 Industries",
            [
                _line(
                    3,
                    "50% of Phase 1 of the Online Store",
                    100.0,
                    100.0,
                    10000.0,
                    taxed=True,
                    taxed2=True,
                    project_id=14308069,
                    project_name="Online Store - Phase 1",
                )
            ],
            amount=10700.0,
            due_amount=0.0,
            state="paid",
            tax=5.0,
            tax_amount=500.0,
            tax2=2.0,
            tax2_amount=200.0,
            discount_amount=0.0,
            notes="Some notes about the invoice.",
            subject="Online Store - Phase 1",
            purchase_order="1234",
            currency="USD",
            issue_date="2017-02-01",
            due_date="2017-03-03",
            paid_at="2017-02-21T00:00:00Z",
            paid_date="2017-02-21",
            sent_at="2017-02-01T07:00:00Z",
            creator_id=102,
            client_key="k2",
        ),
        _invoice(
            3003,
            "INV-2025-007",
            77,
            "Hudson Deli",
            [
                _line(4, "Design", 20, 100, 2000, taxed=True, project_id=41, project_name="Menu"),
                _line(5, "Postage (not taxed)", 1, 100, 100, kind="Product", project_id=41, project_name="Menu"),
            ],
            amount=2277.5,
            due_amount=1277.5,
            tax=8.875,
            tax_amount=177.5,
            discount_amount=0,
            subject="November work",
            purchase_order="PO-9",
            currency="USD",
            issue_date="2025-12-01",
            due_date="2025-12-31",
            sent_at="2025-12-01T15:00:00Z",
            creator_id=101,
            client_key="k3",
        ),
        _invoice(
            3004,
            "1002",
            77,
            "Hudson Deli",
            [_line(6, "Login page", 3, 150, 450, project_id=41, project_name="Menu")],
            amount=450.0,
            due_amount=450.0,
            state="draft",
            discount_amount=0,
            currency="USD",
            issue_date="2026-12-15",
            due_date="2099-01-14",
            creator_id=101,
            client_key="k4",
        ),
        _invoice(
            3005,
            "0950",
            78,
            "Gone Bust LLC",
            [_line(7, "Consulting", 8, 100, 800, project_id=42, project_name="Rescue")],
            amount=800.0,
            due_amount=800.0,
            state="closed",
            discount_amount=0,
            subject="Never paid",
            currency="USD",
            issue_date="2019-05-01",
            due_date="2019-05-31",
            sent_at="2019-05-01T12:00:00Z",
            closed_at="2020-01-15T12:00:00Z",
            creator_id=101,
            client_key="k5",
        ),
        _invoice(
            3006,
            "1003",
            77,
            "Hudson Deli",
            [
                _line(8, "Short call", 0.333, 150, 49.95),
                _line(9, "Mileage", 100, 0.655, 65.50, kind="Product"),
            ],
            amount=115.45,
            due_amount=0.0,
            state="paid",
            discount_amount=0,
            subject="Mileage and a short call",
            currency="USD",
            issue_date="2024-06-03",
            due_date="2024-07-03",
            sent_at="2024-06-03T12:00:00Z",
            paid_at="2024-06-20T00:00:00Z",
            paid_date="2024-06-20",
            creator_id=101,
            client_key="k6",
        ),
        _invoice(
            3007,
            "1004",
            77,
            "Hudson Deli",
            [
                _line(10, "Job one", 9, 100, 900, taxed=True, taxed2=True, project_id=41, project_name="Menu"),
                _line(11, "Job two", 1, 100, 100, project_id=43, project_name="Sign"),
                _line(12, "Goodwill credit", 1, -100, -100, project_id=43, project_name="Sign"),
            ],
            amount=1035.0,
            due_amount=1035.0,
            tax=5,
            tax_amount=45.0,
            tax2=10,
            tax2_amount=90.0,
            discount_amount=0,
            subject="Two jobs",
            notes="Line one\nLine two & <b>odd</b> \u00e9",
            currency="USD",
            issue_date="2026-12-10",
            due_date="2099-01-09",
            sent_at="2026-12-10T12:00:00Z",
            creator_id=101,
            client_key="k7",
            retainer={"id": 555},
        ),
        _invoice(
            3008,
            "1005",
            77,
            "Hudson Deli",
            [_line(13, "Paid without rows", 1, 123.45, 123.45, project_id=41, project_name="Menu")],
            amount=123.45,
            due_amount=0.0,
            state="paid",
            discount_amount=0,
            subject="Paid elsewhere",
            currency="USD",
            issue_date="2024-08-01",
            due_date="2024-09-01",
            sent_at="2024-08-01T12:00:00Z",
            paid_at="2024-08-15T00:00:00Z",
            paid_date="2024-08-15",
            creator_id=101,
            client_key="k8",
        ),
    ]
    payments = [
        _payment(901, 13150378, 10700.0, paid_date="2017-02-21", notes="Check 5521"),
        _payment(902, 3003, 600.0, paid_date="2025-12-10", transaction_id="ch_123", gateway="Stripe", notes=""),
        _payment(903, 3003, 400.0, paid_date="2025-12-20", notes="cash"),
        _payment(904, 3006, 115.45, paid_date="2024-06-20"),
    ]
    return {
        "clients": clients,
        "projects": projects,
        "users": users,
        "invoices": invoices,
        "invoice_payments": payments,
    }


def _set_expense_receipt_metadata(folder: Path, expense_id: int, *, file_name: str = "receipt.png") -> None:
    path = folder / "expenses.json"
    rows = _edit_json(path)
    for row in rows:
        if str(row.get("id")) == str(expense_id):
            row["receipt"] = {
                "url": f"https://files.example/receipts/{expense_id}",
                "file_name": file_name,
                "file_size": 12,
                "content_type": "image/png",
            }
    _write_json(path, rows)


def _save_receipt_file(
    folder: Path,
    expense_id: int,
    *,
    file_name: str = "receipt.png",
    relative_path: str | None = None,
    data: bytes = b"receipt-bytes",
) -> Path | None:
    relative = relative_path or f"files/receipts/{expense_id}.png"
    saved_path: Path | None = None
    if relative_path is None:
        saved_path = folder / relative
        saved_path.parent.mkdir(parents=True, exist_ok=True)
        saved_path.write_bytes(data)
    files_path = folder / "files.json"
    files = _edit_json(files_path) if files_path.exists() else {}
    files.setdefault("invoice_pdfs", {})
    files.setdefault("receipts", {})[str(expense_id)] = {
        "path": relative,
        "error": None,
        "original_name": file_name,
    }
    files["complete"] = True
    _write_json(files_path, files)
    return saved_path


def test_prototype_bills_keep_harvest_figures_and_statuses(app, admin_user, tmp_path):
    folder = _write_export(tmp_path / "prototype", company=_company(), resources=_prototype_resources())

    report = load_export(folder, admin_user.id)

    assert report["ok"] is True
    assert report["saved"] is True
    assert report["invoices"]["ok"] is True
    assert report["invoices"]["file"] == report["invoices"]["database"]
    assert report["closed"]["ok"] is True
    assert report["closed"]["file"] == {"count": 1, "owed": Decimal("800")}
    assert report["closed"]["database"] == {"count": 1, "owed": Decimal("800")}
    assert report["expenses"]["file"] == {}
    assert report["expenses"]["database"] == {}
    assert report["retainers"] == {
        "count": 1,
        "note": "Retainer balances must be entered by hand.",
    }
    assert report["receipts"]["copied"] == 0
    assert report["receipts"]["missing"] == 0

    warnings = report["warnings"]
    assert not any("13150403" in warning for warning in warnings)
    assert not any("13150378" in warning for warning in warnings)
    assert not any("3007" in warning for warning in warnings)
    assert not any("3003" in warning and "cannot reproduce" in warning for warning in warnings)
    assert any("3006 line 1" in warning and "rounded" in warning for warning in warnings)
    assert any("3006 line 2" in warning and "rounded" in warning for warning in warnings)
    assert any("3008" in warning and "no payment rows" in warning for warning in warnings)

    # A: two taxes, discount, overdue open bill
    a = _invoice_for(13150403)
    assert a.status == "overdue"
    assert a.currency_code == "EUR"
    assert a.subtotal == Decimal("270.00")
    assert a.tax_amount == Decimal("18.90")
    assert a.total_amount == Decimal("288.90")
    assert a.tax_rate == Decimal("5")
    assert a.tax2_rate == Decimal("2")
    assert a.tax2_compound is False
    assert a.tax2_amount == Decimal("5.40")
    assert a.first_tax_amount == Decimal("13.50")
    assert a.amount_paid == Decimal("0")
    assert a.payment_status == "unpaid"
    assert a.outstanding_amount == Decimal("288.90")
    assert a.buyer_reference is None
    assert a.notes == "Some notes about the invoice."
    a_items = _items_for(a)
    assert [item.tax_rate for item in a_items] == [Decimal("5"), Decimal("5")]
    assert [item.tax2_applies for item in a_items] == [True, True]
    assert [item.total_amount for item in a_items] == [Decimal("200.00"), Decimal("100.00")]
    assert a.reminder_policy_id is not None
    a.calculate_totals()
    assert a.subtotal == Decimal("270.00")
    assert a.tax_amount == Decimal("18.90")
    assert a.tax2_amount == Decimal("5.40")
    assert a.total_amount == Decimal("288.90")
    assert sum((line["amount"] for line in a.tax_lines()), Decimal("0.00")) == Decimal("18.90")

    # B: paid in full, mapped creator, other payment method
    b = _invoice_for(13150378)
    assert b.status == "paid"
    assert b.subtotal == Decimal("10000.00")
    assert b.tax_rate == Decimal("5")
    assert b.tax2_rate == Decimal("2")
    assert b.tax2_compound is False
    assert b.tax2_amount == Decimal("200.00")
    assert b.tax_amount == Decimal("700.00")
    assert b.total_amount == Decimal("10700.00")
    assert b.amount_paid == Decimal("10700.00")
    assert b.payment_status == "fully_paid"
    assert b.outstanding_amount == Decimal("0")
    assert b.client_name == "123 Industries"
    assert b.client_address == "1 Industry Way"
    assert b.buyer_reference == "1234"
    assert b.created_by == _local_id("user", 102)
    assert b.created_by != admin_user.id
    assert b.created_at == datetime(2017, 2, 1, 0, 0)
    assert b.payment_date == date(2017, 2, 21)
    b_payments = b.sorted_payments
    assert len(b_payments) == 1
    assert b_payments[0].amount == Decimal("10700.00")
    assert b_payments[0].payment_date == date(2017, 2, 21)
    assert b_payments[0].method == "other"
    assert b_payments[0].reference is None
    assert b_payments[0].gateway_transaction_id is None
    assert b_payments[0].notes == "Check 5521"
    assert b_payments[0].received_by is None

    # C: 8.875% tax, untaxed line, two partial payments, notes and warning
    c = _invoice_for(3003)
    assert c.status == "overdue"
    assert c.subtotal == Decimal("2100.00")
    assert c.tax_amount == Decimal("177.50")
    assert c.total_amount == Decimal("2277.50")
    assert c.tax_rate == Decimal("8.875")
    assert c.tax2_rate is None
    assert c.tax2_amount == Decimal("0.00")
    assert c.amount_paid == Decimal("1000.00")
    assert c.payment_status == "partially_paid"
    assert c.outstanding_amount == Decimal("1277.50")
    assert c.payment_date == date(2025, 12, 20)
    assert c.notes is None
    c_items = _items_for(c)
    assert [item.tax_rate for item in c_items] == [Decimal("8.875"), Decimal("0.00")]
    c.calculate_totals()
    assert c.tax_amount == Decimal("177.50")
    assert c.tax2_amount == Decimal("0.00")
    assert c.total_amount == Decimal("2277.50")
    assert [item.total_amount for item in c_items] == [Decimal("2000.00"), Decimal("100.00")]
    c_payments = c.sorted_payments
    assert [p.amount for p in c_payments] == [Decimal("400.00"), Decimal("600.00")]
    assert [p.payment_date for p in c_payments] == [date(2025, 12, 20), date(2025, 12, 10)]
    assert [p.method for p in c_payments] == ["other", "stripe"]
    assert [p.reference for p in c_payments] == [None, "ch_123"]
    assert [p.gateway_transaction_id for p in c_payments] == [None, "ch_123"]
    assert [p.notes for p in c_payments] == ["cash", None]
    assert all(p.received_by is None for p in c_payments)

    # D: draft never sent, no reminder policy
    d = _invoice_for(3004)
    assert d.status == "draft"
    assert d.subtotal == Decimal("450.00")
    assert d.tax_amount == Decimal("0")
    assert d.total_amount == Decimal("450.00")
    assert d.amount_paid == Decimal("0")
    assert d.payment_status == "unpaid"
    assert d.outstanding_amount == Decimal("450.00")
    assert d.reminder_policy_id is None
    assert d.payments.count() == 0

    # E: closed bill keeps what was owed
    e = _invoice_for(3005)
    assert e.status == "cancelled"
    assert e.total_amount == Decimal("800.00")
    assert e.tax_amount == Decimal("0")
    assert e.amount_paid == Decimal("0")
    assert e.outstanding_amount == Decimal("800.00")
    assert e.payments.count() == 0

    # F: no project on any line, the bill has no project, rounded lines
    f = _invoice_for(3006)
    assert f.project_id is None
    assert HarvestImportMap.query.filter_by(kind="bill_project").count() == 0
    assert f.status == "paid"
    assert f.subtotal == Decimal("115.45")
    assert f.total_amount == Decimal("115.45")
    assert f.amount_paid == Decimal("115.45")
    assert f.payment_status == "fully_paid"
    assert f.outstanding_amount == Decimal("0")
    f_items = _items_for(f)
    assert [item.description for item in f_items] == [
        "Short call (0.333 x 150)",
        "Mileage (100 x 0.655)",
    ]
    assert [item.total_amount for item in f_items] == [Decimal("49.95"), Decimal("65.50")]

    # G: first line with a project wins, only the first line is taxed, sent when due in future
    g = _invoice_for(3007)
    assert g.project_id == _local_id("project", 41)
    assert g.status == "sent"
    assert g.subtotal == Decimal("900.00")
    assert g.tax_amount == Decimal("135.00")
    assert g.total_amount == Decimal("1035.00")
    assert g.tax_rate == Decimal("5")
    assert g.tax2_rate == Decimal("10")
    assert g.tax2_compound is False
    assert g.tax2_amount == Decimal("90.00")
    assert g.amount_paid == Decimal("0")
    assert g.outstanding_amount == Decimal("1035.00")
    assert g.notes == "Line one\nLine two & <b>odd</b> \u00e9"
    g_items = _items_for(g)
    assert [item.tax_rate for item in g_items] == [Decimal("5"), Decimal("0.00"), Decimal("0.00")]
    assert [item.tax2_applies for item in g_items] == [True, False, False]
    assert [item.total_amount for item in g_items] == [Decimal("900.00"), Decimal("100.00"), Decimal("-100.00")]
    g.calculate_totals()
    assert g.subtotal == Decimal("900.00")
    assert g.tax_amount == Decimal("135.00")
    assert g.tax2_amount == Decimal("90.00")
    assert g.total_amount == Decimal("1035.00")
    metadata = g.integration_metadata["harvest"]
    assert metadata["id"] == 3007
    assert metadata["state"] == "open"
    assert metadata["subject"] == "Two jobs"
    assert metadata["retainer_id"] == 555
    assert metadata["estimate_id"] is None
    assert "client_key" not in metadata
    assert "k7" not in json.dumps(g.integration_metadata)

    # H: paid bill with no payment rows
    h = _invoice_for(3008)
    assert h.status == "paid"
    assert h.amount_paid == Decimal("123.45")
    assert h.payment_status == "fully_paid"
    assert h.outstanding_amount == Decimal("0")
    assert h.payment_date == date(2024, 8, 15)

    policy = ReminderPolicy.query.filter_by(name=NO_REMINDER_POLICY_NAME).one()
    assert policy.active is True
    assert policy.is_default is False
    assert policy.levels.count() == 0
    for harvest_id in (13150403, 13150378, 3003, 3005, 3006, 3007, 3008):
        assert _invoice_for(harvest_id).reminder_policy_id == policy.id

    usd = report["invoices"]["file"]["USD"]
    assert usd["paid"] == {
        "count": 3,
        "total": Decimal("10938.90"),
        "tax": Decimal("700.00"),
        "paid": Decimal("10938.90"),
        "owed": Decimal("0"),
    }
    assert "sent" not in usd and "overdue" not in usd
    assert usd["open"] == {
        "count": 2,
        "total": Decimal("3312.50"),
        "tax": Decimal("312.50"),
        "paid": Decimal("1000.00"),
        "owed": Decimal("2312.50"),
    }
    assert usd["cancelled"]["owed"] == Decimal("800.00")
    assert usd["draft"]["owed"] == Decimal("450.00")
    eur = report["invoices"]["file"]["EUR"]
    assert "overdue" not in eur
    assert eur["open"] == {
        "count": 1,
        "total": Decimal("288.90"),
        "tax": Decimal("18.90"),
        "paid": Decimal("0"),
        "owed": Decimal("288.90"),
    }


def test_shared_fixture_loads_invoices_payments_expenses_and_compound_tax(app, admin_user, tmp_path):
    folder = _copy_fixture(tmp_path)

    report = load_export(folder, admin_user.id)

    assert report["ok"] is True
    assert report["saved"] is True
    assert report["invoices"]["ok"] is True
    assert report["invoices"]["file"] == report["invoices"]["database"]
    assert report["expenses"]["ok"] is True
    assert report["expenses"]["file"] == {"USD": {"count": 1, "total": Decimal("42.50")}}
    assert report["expenses"]["database"] == report["expenses"]["file"]
    uninvoiced = report["expenses"]["uninvoiced_billable"]
    assert uninvoiced["ok"] is True
    assert uninvoiced["file"] == {"count": 1, "total": Decimal("42.50")}
    assert uninvoiced["database"] == uninvoiced["file"]
    assert report["closed"]["ok"] is True
    assert report["closed"]["file"] == {"count": 0, "owed": Decimal("0")}
    assert report["receipts"]["copied"] == 0
    assert report["receipts"]["missing"] == 0
    assert report["retainers"] == {
        "count": 1,
        "note": "Retainer balances must be entered by hand.",
    }
    assert report["invoices"]["file"]["USD"]["paid"] == {
        "count": 2,
        "total": Decimal("706.30"),
        "tax": Decimal("0"),
        "paid": Decimal("706.30"),
        "owed": Decimal("0"),
    }
    usd_groups = report["invoices"]["file"]["USD"]
    assert "sent" not in usd_groups and "overdue" not in usd_groups
    assert usd_groups["open"] == {
        "count": 1,
        "total": Decimal("115.50"),
        "tax": Decimal("15.50"),
        "paid": Decimal("0"),
        "owed": Decimal("115.50"),
    }

    paid = _invoice_for(901)
    assert paid.status == "paid"
    assert paid.total_amount == Decimal("146.30")
    assert paid.amount_paid == Decimal("146.30")
    assert paid.payment_status == "fully_paid"
    assert paid.outstanding_amount == Decimal("0")
    payment = paid.sorted_payments[0]
    assert payment.amount == Decimal("146.30")
    assert payment.payment_date == date(2024, 4, 15)
    assert payment.method == "stripe"
    assert payment.reference == "txn-1201"
    assert payment.gateway_transaction_id == "txn-1201"
    assert payment.notes == "Check 1001"
    assert payment.received_by is None
    assert _map("invoice_payment", 1201).local_id == payment.id

    paid_without_rows = _invoice_for(902)
    assert paid_without_rows.status == "paid"
    assert paid_without_rows.total_amount == Decimal("560.00")
    assert paid_without_rows.amount_paid == Decimal("560.00")
    assert paid_without_rows.payment_status == "fully_paid"
    assert paid_without_rows.outstanding_amount == Decimal("0")
    assert paid_without_rows.payment_date == date(2025, 5, 1)
    assert paid_without_rows.payments.count() == 0

    compound = _invoice_for(903)
    assert compound.status == "overdue"
    assert compound.subtotal == Decimal("100.00")
    assert compound.tax_rate == Decimal("5")
    assert compound.tax2_rate == Decimal("10")
    assert compound.tax2_compound is True
    assert compound.tax_amount == Decimal("15.50")
    assert compound.tax2_amount == Decimal("10.50")
    assert compound.first_tax_amount == Decimal("5.00")
    assert compound.total_amount == Decimal("115.50")
    assert compound.amount_paid == Decimal("0")
    assert compound.outstanding_amount == Decimal("115.50")
    assert compound.notes == "Compound tax applies."
    compound_lines = _items_for(compound)
    assert len(compound_lines) == 1
    assert compound_lines[0].tax_rate == Decimal("5")
    assert compound_lines[0].tax2_applies is True
    assert compound_lines[0].total_amount == Decimal("100.00")
    metadata = compound.integration_metadata["harvest"]
    assert set(metadata) == {
        "id",
        "state",
        "subject",
        "tax",
        "tax_amount",
        "tax2",
        "tax2_amount",
        "discount",
        "sent_at",
        "paid_at",
        "closed_at",
        "retainer_id",
        "estimate_id",
    }
    assert metadata["id"] == 903
    assert metadata["state"] == "open"
    assert metadata["subject"] == "Compound tax sample"
    assert metadata["tax"] == 5
    assert metadata["tax_amount"] == "5.00"
    assert metadata["tax2"] == 10
    assert metadata["tax2_amount"] == "10.50"
    assert metadata["discount"] is None
    assert metadata["retainer_id"] == 7001
    assert metadata["estimate_id"] == 8001
    assert "client_key" not in json.dumps(compound.integration_metadata)
    assert "private-key-903" not in json.dumps(compound.integration_metadata)
    compound.calculate_totals()
    assert compound.subtotal == Decimal("100.00")
    assert compound.tax_amount == Decimal("15.50")
    assert compound.tax2_amount == Decimal("10.50")
    assert compound.total_amount == Decimal("115.50")
    assert sum((line["amount"] for line in compound.tax_lines()), Decimal("0.00")) == Decimal("15.50")

    expense = _expense_for(1101)
    assert expense.title == "Travel Made-up rail fare"
    assert expense.category == "Travel"
    assert expense.amount == Decimal("42.50")
    assert expense.currency_code == "USD"
    assert expense.expense_date == date(2025, 3, 18)
    assert expense.project_id == _local_id("project", 402)
    assert expense.client_id == _local_id("client", 201)
    assert expense.user_id == _local_id("user", 102)
    assert expense.billable is True
    assert expense.reimbursable is False
    assert expense.status == "approved"
    assert expense.invoiced is False
    assert expense.invoice_id is None
    assert expense.receipt_path is None
    expense_map_data = _map("expense", 1101).data
    assert expense_map_data == {
        "units": "1.00",
        "receipt_file_name": None,
        "is_locked": False,
        "locked_reason": None,
        "approval_status": "approved",
        "is_billed": False,
    }
    assert _map("expense_category", 1001).data == {"unit_price": "0.00"}

    policy = ReminderPolicy.query.filter_by(name=NO_REMINDER_POLICY_NAME).one()
    assert policy.active is True
    assert policy.is_default is False
    assert policy.levels.count() == 0
    for harvest_id in (901, 902, 903):
        assert _invoice_for(harvest_id).reminder_policy_id == policy.id

    billed_entries = TimeEntry.query.filter(TimeEntry.invoice_number.isnot(None)).all()
    assert len(billed_entries) == 3
    assert all(entry.paid is True for entry in billed_entries)
    assert all(entry.paid is False for entry in TimeEntry.query.filter(TimeEntry.invoice_number.is_(None)).all())
    assert InvoiceTimeLink.query.count() == 0

    warnings = report["warnings"]
    assert any("902" in warning and "no payment rows" in warning for warning in warnings)
    assert not any("903" in warning and "cannot reproduce" in warning for warning in warnings)
    assert not any("901" in warning for warning in warnings)


def test_second_run_adds_nothing(app, admin_user, tmp_path):
    folder = _copy_fixture(tmp_path)
    first = load_export(folder, admin_user.id)
    assert first["ok"] is True

    counts = {
        model.__name__: model.query.count()
        for model in (Invoice, InvoiceItem, Payment, Expense, ExpenseCategory, ReminderPolicy, HarvestImportMap)
    }
    maps = sorted((row.kind, row.harvest_id, row.local_id) for row in HarvestImportMap.query.all())

    second = load_export(folder, admin_user.id)

    assert second["ok"] is True
    assert second["saved"] is True
    assert all(count == 0 for count in second["created"].values())
    assert second["warnings"] == []
    assert second["receipts"]["copied"] == 0
    for name, count in counts.items():
        model = {
            "Invoice": Invoice,
            "InvoiceItem": InvoiceItem,
            "Payment": Payment,
            "Expense": Expense,
            "ExpenseCategory": ExpenseCategory,
            "ReminderPolicy": ReminderPolicy,
            "HarvestImportMap": HarvestImportMap,
        }[name]
        assert model.query.count() == count
    assert sorted((row.kind, row.harvest_id, row.local_id) for row in HarvestImportMap.query.all()) == maps


def test_dry_run_saves_nothing_and_copies_no_receipts(app, admin_user, tmp_path):
    folder = _copy_fixture(tmp_path)
    app.config["UPLOAD_FOLDER"] = str(tmp_path / "uploads")
    _set_expense_receipt_metadata(folder, 1101)
    saved_receipt = _save_receipt_file(folder, 1101, file_name="train.png", data=b"train")

    report = load_export(folder, admin_user.id, dry_run=True)

    assert report["ok"] is True
    assert report["saved"] is False
    assert report["dry_run"] is True
    assert report["receipts"]["copied"] == 0
    assert report["receipts"]["copied_ids"] == []
    assert report["receipts"]["missing"] == 0
    assert HarvestImportMap.query.count() == 0
    assert Invoice.query.count() == 0
    assert InvoiceItem.query.count() == 0
    assert Payment.query.count() == 0
    assert Expense.query.count() == 0
    assert ExpenseCategory.query.count() == 0
    assert ReminderPolicy.query.count() == 0
    upload_dir = tmp_path / "uploads" / "receipts"
    assert not upload_dir.exists() or list(upload_dir.iterdir()) == []
    assert saved_receipt is not None and saved_receipt.exists()


def test_duplicate_empty_and_long_invoice_numbers(app, admin_user, tmp_path):
    client = Client(name="Existing Client", created_by=admin_user.id)
    db.session.add(client)
    db.session.flush()
    project = Project(name="Existing Project", client_id=client.id, created_by=admin_user.id, billable=True)
    db.session.add(project)
    db.session.flush()
    existing = Invoice(
        invoice_number="TAKEN-1",
        project_id=project.id,
        client_name=client.name,
        due_date=date(2030, 1, 1),
        created_by=admin_user.id,
        client_id=client.id,
        issue_date=date(2024, 1, 1),
        subtotal=Decimal("0"),
        tax_rate=Decimal("0"),
        tax_amount=Decimal("0"),
        total_amount=Decimal("0"),
        currency_code="USD",
    )
    db.session.add(existing)
    db.session.commit()

    long_number = "N" * 60
    clients = [_client(501, "Number Client", "USD")]
    invoices = [
        _invoice(
            701,
            "TAKEN-1",
            501,
            "Number Client",
            [_line(1, "Taken work", 1, 100, 100)],
            amount=100,
            due_amount=100,
            issue_date="2024-01-01",
            due_date="2099-01-01",
        ),
        _invoice(
            702,
            "DUP-1",
            501,
            "Number Client",
            [_line(2, "First duplicate", 1, 100, 100)],
            amount=100,
            due_amount=100,
            issue_date="2024-01-01",
            due_date="2099-01-01",
        ),
        _invoice(
            703,
            "DUP-1",
            501,
            "Number Client",
            [_line(3, "Second duplicate", 1, 100, 100)],
            amount=100,
            due_amount=100,
            issue_date="2024-01-01",
            due_date="2099-01-01",
        ),
        _invoice(
            704,
            "",
            501,
            "Number Client",
            [_line(4, "Empty number", 1, 100, 100)],
            amount=100,
            due_amount=100,
            issue_date="2024-01-01",
            due_date="2099-01-01",
        ),
        _invoice(
            705,
            long_number,
            501,
            "Number Client",
            [_line(5, "Long number", 1, 100, 100)],
            amount=100,
            due_amount=100,
            issue_date="2024-01-01",
            due_date="2099-01-01",
        ),
    ]
    folder = _write_export(
        tmp_path / "numbers",
        company=_company(),
        resources={"clients": clients, "invoices": invoices},
    )

    report = load_export(folder, admin_user.id)

    assert report["ok"] is True
    taken = _invoice_for(701)
    assert taken.invoice_number == "TAKEN-1-H701"
    assert taken.printed_number == "TAKEN-1"
    first_duplicate = _invoice_for(702)
    assert first_duplicate.invoice_number == "DUP-1"
    assert first_duplicate.printed_number is None
    second_duplicate = _invoice_for(703)
    assert second_duplicate.invoice_number == "DUP-1-H703"
    assert second_duplicate.printed_number == "DUP-1"
    empty = _invoice_for(704)
    assert empty.invoice_number == "-H704"
    assert empty.printed_number is None
    long_row = _invoice_for(705)
    assert long_row.invoice_number == "N" * 45 + "-H705"
    assert len(long_row.invoice_number) == 50
    assert long_row.printed_number == "N" * 50

    numbers = [row.invoice_number for row in Invoice.query.all()]
    assert len(numbers) == len(set(numbers))
    assert max(len(number) for number in numbers) <= 50
    warnings = report["warnings"]
    assert any("701" in warning and "already in use" in warning for warning in warnings)
    assert not any("702" in warning for warning in warnings)
    assert any("703" in warning and "already in use" in warning for warning in warnings)
    assert any("704" in warning and "empty" in warning for warning in warnings)
    assert any("705" in warning and "longer than 50" in warning for warning in warnings)

    for harvest_id in (701, 702, 703, 704, 705):
        assert _invoice_for(harvest_id).project_id is None


def test_new_bill_through_invoice_service_does_not_collide(app, admin_user, tmp_path, monkeypatch):
    clients = [_client(501, "Number Client", "USD")]
    invoices = [
        _invoice(
            801,
            "INV-1000",
            501,
            "Number Client",
            [_line(1, "Loaded invoice", 1, 100, 100)],
            amount=100,
            due_amount=100,
            issue_date="2024-01-01",
            due_date="2099-01-01",
        )
    ]
    folder = _write_export(
        tmp_path / "next-number",
        company=_company(),
        resources={"clients": clients, "invoices": invoices},
    )
    settings = Settings.get_settings()
    settings.invoice_prefix = "INV"
    settings.invoice_number_pattern = "{PREFIX}-{SEQ}"
    settings.invoice_start_number = 1000
    db.session.commit()

    report = load_export(folder, admin_user.id)
    assert report["ok"] is True
    loaded = _invoice_for(801)
    monkeypatch.setattr(ClientNotificationService, "notify_invoice_created", lambda self, invoice_id, client_id: None)

    result = InvoiceService().create_invoice(
        project_id=loaded.project_id,
        client_id=loaded.client_id,
        client_name=loaded.client_name,
        due_date=date(2030, 1, 1),
        created_by=admin_user.id,
    )

    assert result["success"] is True
    new_invoice = result["invoice"]
    assert new_invoice.invoice_number == "INV-1001"
    assert new_invoice.invoice_number != loaded.invoice_number
    assert Invoice.query.filter_by(invoice_number=new_invoice.invoice_number).count() == 1


@pytest.mark.parametrize("approval_feature", [True, False])
def test_expense_statuses_and_app_billable_offers(app, admin_user, tmp_path, approval_feature):
    existing_category = ExpenseCategory(name="Travel", is_active=True)
    db.session.add(existing_category)
    db.session.commit()

    long_category = "L" * 120
    users = [
        _user(101, "Admin", "Person", "admin@example.com", admin=True),
        _user(102, "Alice", "Active", "alice@example.com"),
    ]
    clients = [_client(201, "Example Client", "USD", "1 Example Way")]
    projects = [_project(401, "Project Billing", 201, "USD")]
    categories = [
        {"id": 1001, "name": "travel", "unit_name": "mile", "unit_price": 12.34, "is_active": True},
        {"id": 1002, "name": long_category, "unit_name": "unit", "unit_price": 99.99, "is_active": True},
    ]
    invoices = [
        _invoice(
            881,
            "BILL-881",
            201,
            "Example Client",
            [_line(1, "Billed expense invoice", 1, 40, 40, project_id=401, project_name="Project Billing")],
            amount=40,
            due_amount=40,
            issue_date="2024-01-01",
            due_date="2099-01-01",
        )
    ]
    expenses = [
        _expense_row(
            2001,
            category_id=1001,
            category_name="travel",
            client_id=201,
            client_name="Example Client",
            project_id=401,
            project_name="Project Billing",
            notes="short",
            total_cost=10,
            billable=True,
            approval_status="approved",
            spent_date="2025-01-01",
            units=1,
        ),
        _expense_row(
            2002,
            category_id=1001,
            category_name="travel",
            client_id=201,
            client_name="Example Client",
            project_id=401,
            project_name="Project Billing",
            notes="submitted",
            total_cost=20,
            billable=True,
            approval_status="submitted",
            spent_date="2025-01-02",
            units=2,
        ),
        _expense_row(
            2003,
            category_id=1001,
            category_name="travel",
            client_id=201,
            client_name="Example Client",
            project_id=401,
            project_name="Project Billing",
            notes="unsubmitted",
            total_cost=30,
            billable=True,
            approval_status="unsubmitted",
            spent_date="2025-01-03",
            units=3,
        ),
        _expense_row(
            2004,
            category_id=1002,
            category_name=long_category,
            client_id=201,
            client_name="Example Client",
            project_id=401,
            project_name="Project Billing",
            notes="Long cat note",
            total_cost=40,
            billable=True,
            approval_status="approved",
            is_billed=True,
            invoice={"id": 881, "number": "BILL-881"},
            units=2.5,
            is_locked=True,
            locked_reason="Billed in Harvest",
            spent_date="2025-01-05",
        ),
        _expense_row(
            2005,
            category_id=1001,
            category_name="travel",
            client_id=201,
            client_name="Example Client",
            project_id=401,
            project_name="Project Billing",
            notes="X" * 150,
            total_cost=50,
            billable=True,
            approval_status="approved",
            spent_date="2025-01-06",
            units=5,
        ),
    ]
    folder = _write_export(
        tmp_path / f"expenses-{approval_feature}",
        company=_company(approval_feature=approval_feature),
        resources={
            "users": users,
            "clients": clients,
            "projects": projects,
            "expense_categories": categories,
            "expenses": expenses,
            "invoices": invoices,
        },
    )

    report = load_export(folder, admin_user.id)

    assert report["ok"] is True
    assert report["expenses"]["file"] == {"USD": {"count": 5, "total": Decimal("150.00")}}
    assert report["expenses"]["database"] == report["expenses"]["file"]
    assert report["expenses"]["uninvoiced_billable"]["file"] == {"count": 4, "total": Decimal("110.00")}
    assert report["expenses"]["uninvoiced_billable"]["database"] == report["expenses"]["uninvoiced_billable"]["file"]

    assert ExpenseCategory.query.filter_by(name="Travel").count() == 1
    category_map = _map("expense_category", 1001)
    assert category_map.local_id == existing_category.id
    assert category_map.data == {"unit_price": "12.34"}
    long_map = _map("expense_category", 1002)
    long_category_row = db.session.get(ExpenseCategory, long_map.local_id)
    assert long_category_row.name == "L" * 100
    assert long_map.data == {"unit_price": "99.99"}
    assert any("1002" in warning and "shortened to 100" in warning for warning in report["warnings"])

    expected_status = "pending" if approval_feature else "approved"
    assert _expense_for(2001).status == "approved"
    assert _expense_for(2002).status == expected_status
    assert _expense_for(2003).status == expected_status
    assert _expense_for(2004).status == "approved"
    assert _expense_for(2005).status == "approved"

    billed = _expense_for(2004)
    assert billed.title == "L" * 100 + " Long cat note"
    assert billed.category == "L" * 50
    assert billed.amount == Decimal("40.00")
    assert billed.currency_code == "USD"
    assert billed.project_id == _local_id("project", 401)
    assert billed.client_id == _local_id("client", 201)
    assert billed.billable is True
    assert billed.reimbursable is False
    assert billed.invoiced is True
    assert billed.invoice_id == _local_id("invoice", 881)
    assert _map("expense", 2004).data == {
        "units": "2.5",
        "receipt_file_name": None,
        "is_locked": True,
        "locked_reason": "Billed in Harvest",
        "approval_status": "approved",
        "is_billed": True,
    }
    assert any("2004" in warning and "50 characters" in warning for warning in report["warnings"])

    long_notes = _expense_for(2005)
    assert long_notes.title == "Travel " + "X" * 100
    assert len(long_notes.title) == 107

    client = db.session.get(Client, _local_id("client", 201))
    project = db.session.get(Project, _local_id("project", 401))
    expected_ids = {_expense_for(harvest_id).id for harvest_id in (2001, 2002, 2003, 2005)}
    costs = InvoiceCostsService()
    assert {expense.id for expense in costs.period_expenses(client.id, [project.id], None, None)} == expected_ids
    selection = StepOneSelection(client=client, project_ids=[project.id], period=BillingPeriod(PERIOD_ALL))
    extra = InvoiceStepOneService().expenses_and_costs(selection)
    assert {expense.id for expense in extra.expenses} == expected_ids
    assert {expense.id for expense in extra.chosen_expenses} == expected_ids


def test_fee_schedule_warnings_for_fixed_fee_projects_and_monthly_budget(app, admin_user, tmp_path):
    projects = [
        _project(401, "Single Empty", 201, fee_schedule="single", milestones=[]),
        _project(402, "Single With Milestones", 201, fee_schedule="single", milestones=[{"id": 1}]),
        _project(403, "Monthly Only", 201, is_fixed_fee=True, fee=500, fee_schedule="monthly", milestones=[]),
        _project(404, "Milestone Schedule", 201, is_fixed_fee=True, fee_schedule="milestone", milestones=[]),
        _project(405, "Milestone List", 201, is_fixed_fee=True, milestones=[{"id": 2, "amount": 25}]),
        _project(406, "No Schedule", 201, fee_schedule=None, milestones=[]),
        _project(407, "Monthly And Milestones", 201, fee_schedule="monthly", milestones=[{"id": 3}]),
        _project(408, "Monthly Budget", 201, budget_is_monthly=True, fee_schedule=None, milestones=[]),
    ]
    folder = _write_export(
        tmp_path / "schedules",
        company=_company(),
        resources={"clients": [_client(201, "Example Client", "USD")], "projects": projects},
    )

    report = load_export(folder, admin_user.id)

    assert report["ok"] is True
    warnings = report["warnings"]
    assert not any("does not import" in warning and "fees" in warning for warning in warnings)
    monthly_projects = {
        name
        for name in {project["name"] for project in projects}
        if any(f"Project '{name}'" in warning and "no monthly fee rows" in warning for warning in warnings)
    }
    milestone_projects = {
        name
        for name in {project["name"] for project in projects}
        if any(f"Project '{name}'" in warning and "no milestone fee rows" in warning for warning in warnings)
    }
    budget_projects = {
        name
        for name in {project["name"] for project in projects}
        if any(f"Project '{name}'" in warning and "budget_is_monthly" in warning for warning in warnings)
    }
    assert monthly_projects == {"Monthly Only"}
    assert milestone_projects == {"Milestone Schedule"}
    assert budget_projects == {"Monthly Budget"}
    for name in ("Single Empty", "Single With Milestones", "Milestone List", "No Schedule", "Monthly And Milestones"):
        assert not any(f"Project '{name}'" in warning for warning in warnings)
    budget_warning = next(warning for warning in warnings if "Project 'Monthly Budget'" in warning)
    assert "budget starts again each month" in budget_warning
    assert "does not mean monthly fees" in budget_warning
    assert "fee_schedule 'monthly'" not in budget_warning
    assert report["created"]["fees"] == 1
    for harvest_id in (403, 404, 407):
        assert ProjectFee.query.filter_by(project_id=_local_id("project", harvest_id)).count() == 0
    assert ProjectFee.query.filter_by(project_id=_local_id("project", 405)).count() == 1


def test_receipt_copied_and_pdf_path_kept_in_map_data(app, admin_user, tmp_path):
    folder = _copy_fixture(tmp_path)
    app.config["UPLOAD_FOLDER"] = str(tmp_path / "uploads")
    _set_expense_receipt_metadata(folder, 1101, file_name="train.png")
    receipt_source = _save_receipt_file(folder, 1101, file_name="train.png", data=b"train-png")
    pdf_source = folder / "files" / "invoices" / "903.pdf"
    pdf_source.parent.mkdir(parents=True, exist_ok=True)
    pdf_source.write_bytes(b"%PDF-1.4")
    files_path = folder / "files.json"
    files = _edit_json(files_path)
    files.setdefault("invoice_pdfs", {})["903"] = {"path": "files/invoices/903.pdf", "error": None}
    _write_json(files_path, files)

    report = load_export(folder, admin_user.id)

    assert report["ok"] is True
    assert report["saved"] is True
    assert report["receipts"]["copied"] == 1
    assert report["receipts"]["copied_ids"] == ["1101"]
    assert report["receipts"]["missing"] == 0
    upload_dir = tmp_path / "uploads" / "receipts"
    uploaded = list(upload_dir.iterdir())
    assert len(uploaded) == 1
    stored = uploaded[0]
    assert re.fullmatch(r"[0-9a-f]{32}\.png", stored.name)
    expense = _expense_for(1101)
    assert expense.receipt_path is not None
    assert re.fullmatch(r"uploads/receipts/[0-9a-f]{32}\.png", expense.receipt_path)
    assert stored.name == Path(expense.receipt_path).name
    assert stored.read_bytes() == b"train-png"
    assert _map("expense", 1101).data["receipt_file_name"] == "train.png"
    assert receipt_source is not None and receipt_source.exists()

    assert _map("invoice", 903).data == {"pdf_path": "files/invoices/903.pdf"}
    assert pdf_source.exists()
    assert stored != pdf_source

    second = load_export(folder, admin_user.id)

    assert second["ok"] is True
    assert second["receipts"]["copied"] == 0
    assert second["receipts"]["copied_ids"] == []
    assert second["receipts"]["missing"] == 0
    assert list(upload_dir.iterdir()) == [stored]


@pytest.mark.parametrize("escape_kind", ["relative", "absolute"])
def test_receipt_path_escape_is_refused(app, admin_user, tmp_path, escape_kind):
    folder = _copy_fixture(tmp_path)
    app.config["UPLOAD_FOLDER"] = str(tmp_path / "uploads")
    outside = tmp_path / "outside.png"
    outside.write_bytes(b"outside")
    _set_expense_receipt_metadata(folder, 1101, file_name="outside.png")
    relative = "../outside.png" if escape_kind == "relative" else str(outside)
    _save_receipt_file(folder, 1101, file_name="outside.png", relative_path=relative)

    report = load_export(folder, admin_user.id)

    assert report["ok"] is True
    assert report["saved"] is True
    assert report["receipts"]["copied"] == 0
    assert report["receipts"]["missing"] == 1
    assert report["receipts"]["missing_ids"] == ["1101"]
    assert _expense_for(1101).receipt_path is None
    assert any("1101" in warning and "receipt was not copied" in warning for warning in report["warnings"])
    upload_dir = tmp_path / "uploads" / "receipts"
    assert not upload_dir.exists() or list(upload_dir.iterdir()) == []
    assert outside.exists()


def test_receipt_copies_removed_when_copy_fails(app, admin_user, tmp_path, monkeypatch):
    folder = _copy_fixture(tmp_path)
    app.config["UPLOAD_FOLDER"] = str(tmp_path / "uploads")
    expenses_path = folder / "expenses.json"
    expenses = _edit_json(expenses_path)
    second = dict(expenses[0])
    second["id"] = 1102
    second["notes"] = "Second receipt"
    second["spent_date"] = "2025-03-19"
    expenses.append(second)
    _write_json(expenses_path, expenses)
    _set_expense_receipt_metadata(folder, 1101, file_name="first.png")
    _set_expense_receipt_metadata(folder, 1102, file_name="second.png")
    first_source = _save_receipt_file(folder, 1101, file_name="first.png", data=b"first")
    second_source = _save_receipt_file(folder, 1102, file_name="second.png", data=b"second")

    original_copy = load_money.shutil.copyfile
    calls: list[str] = []

    def failing_copy(source, destination):
        calls.append(Path(destination).name)
        if len(calls) == 1:
            return original_copy(source, destination)
        raise OSError("disk full")

    monkeypatch.setattr(load_money.shutil, "copyfile", failing_copy)

    with pytest.raises(OSError, match="disk full"):
        load_export(folder, admin_user.id)

    assert len(calls) == 2
    upload_dir = tmp_path / "uploads" / "receipts"
    assert upload_dir.exists()
    assert list(upload_dir.iterdir()) == []
    assert first_source is not None and first_source.exists()
    assert second_source is not None and second_source.exists()


def test_no_receipt_copies_when_commit_fails(app, admin_user, tmp_path, monkeypatch):
    folder = _copy_fixture(tmp_path)
    app.config["UPLOAD_FOLDER"] = str(tmp_path / "uploads")
    _set_expense_receipt_metadata(folder, 1101, file_name="receipt.png")
    saved_receipt = _save_receipt_file(folder, 1101, file_name="receipt.png", data=b"receipt")

    upload_dir = tmp_path / "uploads" / "receipts"
    copied_at_commit: list[list[str]] = []

    def failing_commit():
        copied_at_commit.append(sorted(path.name for path in upload_dir.iterdir()))
        raise RuntimeError("commit failed")

    with monkeypatch.context() as patch:
        patch.setattr(db.session, "commit", failing_commit)
        with pytest.raises(RuntimeError, match="commit failed"):
            load_export(folder, admin_user.id)

    assert HarvestImportMap.query.count() == 0
    assert Invoice.query.count() == 0
    assert InvoiceItem.query.count() == 0
    assert Payment.query.count() == 0
    assert Expense.query.count() == 0
    assert ExpenseCategory.query.count() == 0
    assert ReminderPolicy.query.count() == 0
    assert len(copied_at_commit) == 1
    assert len(copied_at_commit[0]) == 1
    assert re.fullmatch(r"[0-9a-f]{32}\.png", copied_at_commit[0][0])
    assert list(upload_dir.iterdir()) == []
    assert saved_receipt is not None and saved_receipt.exists()


def test_reminder_policy_prevents_old_bill_notifications(app, admin_user, tmp_path, monkeypatch):
    clients = [_client(201, "Reminder Client", "USD", "2 Reminder Way")]
    invoices = [
        _invoice(
            701,
            "OLD-OPEN",
            201,
            "Reminder Client",
            [_line(1, "Old open work", 1, 100, 100)],
            amount=100,
            due_amount=100,
            state="open",
            issue_date="2024-01-01",
            due_date="2024-01-02",
        ),
        _invoice(
            702,
            "FUTURE-OPEN",
            201,
            "Reminder Client",
            [_line(2, "Future work", 1, 100, 100)],
            amount=100,
            due_amount=100,
            state="open",
            issue_date="2024-01-01",
            due_date="2099-01-02",
        ),
        _invoice(
            703,
            "LOCAL-DRAFT",
            201,
            "Reminder Client",
            [_line(3, "Draft work", 1, 100, 100)],
            amount=100,
            due_amount=100,
            state="draft",
            issue_date="2024-01-01",
            due_date="2024-01-02",
        ),
    ]
    folder = _write_export(
        tmp_path / "reminders",
        company=_company(),
        resources={"clients": clients, "invoices": invoices},
    )

    report = load_export(folder, admin_user.id)

    assert report["ok"] is True
    old = _invoice_for(701)
    future = _invoice_for(702)
    draft = _invoice_for(703)
    assert old.status == "overdue"
    assert future.status == "sent"
    assert draft.status == "draft"

    default_policy = ReminderPolicy(name="Default reminders", active=True, is_default=True)
    db.session.add(default_policy)
    db.session.flush()
    db.session.add(
        ReminderPolicyLevel(
            policy_id=default_policy.id,
            days_offset=0,
            template_name="email/invoice_reminder.html",
            sort_order=0,
            active=True,
        )
    )
    for user in User.query.all():
        user.email_notifications = True
        user.notification_overdue_invoices = True
    db.session.commit()

    scheduled_tasks = importlib.import_module("app.utils.scheduled_tasks")
    invoice_reminder_service = importlib.import_module("app.services.invoice_reminder_service")
    email_utils = importlib.import_module("app.utils.email")
    sends: list[str] = []
    monkeypatch.setattr(
        scheduled_tasks,
        "send_overdue_invoice_notification",
        lambda invoice, user: sends.append("scheduled"),
    )
    monkeypatch.setattr(
        ClientNotificationService,
        "notify_invoice_overdue",
        lambda self, **kwargs: sends.append("client-overdue"),
    )
    monkeypatch.setattr(
        ClientNotificationService,
        "_send_email_notification",
        lambda self, notification: sends.append("client-email"),
    )
    monkeypatch.setattr(
        ClientNotificationService,
        "create_notification",
        lambda self, **kwargs: sends.append("client-create"),
    )
    monkeypatch.setattr(
        invoice_reminder_service, "_send_reminder_email", lambda invoice, level: sends.append("reminder")
    )
    monkeypatch.setattr(
        email_utils,
        "send_invoice_email",
        lambda *args, **kwargs: (sends.append("invoice-email"), (True, None, ""))[1],
    )
    monkeypatch.setattr(email_utils, "send_template_email", lambda *args, **kwargs: sends.append("template-email"))
    monkeypatch.setattr(email_utils, "send_email", lambda *args, **kwargs: sends.append("email"))

    no_policy = ReminderPolicy.query.filter_by(name=NO_REMINDER_POLICY_NAME).one()
    assert no_policy.active is True
    assert no_policy.is_default is False
    assert no_policy.levels.count() == 0
    assert old.reminder_policy_id == no_policy.id
    assert future.reminder_policy_id == no_policy.id
    assert draft.reminder_policy_id is None
    assert resolve_policy(old).id == no_policy.id
    assert resolve_policy(future).id == no_policy.id
    assert resolve_policy(draft).id == default_policy.id
    today = now_in_app_timezone().date()
    assert _process_invoice(old, today, db, InvoiceReminderSchedule, InvoiceEmail) == 0

    assert scheduled_tasks.check_overdue_invoices() == 0
    assert process_due_reminders(today=today) == 0
    assert sends == []
    assert InvoiceReminderSchedule.query.count() == 0
    assert InvoiceEmail.query.count() == 0


def test_cli_summary_lists_warnings_money_and_dry_run(capsys):
    paid = {
        "count": 1,
        "total": Decimal("100.00"),
        "tax": Decimal("5.00"),
        "paid": Decimal("100.00"),
        "owed": Decimal("0"),
    }
    report = {
        "ok": True,
        "dry_run": True,
        "created": {},
        "created_users_notice": "No people were created.",
        "skipped": {},
        "hours_by_year": {"file": {}, "database": {}, "ok": True},
        "uninvoiced_billable_hours": {"file": Decimal("0"), "database": Decimal("0"), "ok": True},
        "rate_differences": {"count": 0, "money_difference": Decimal("0")},
        "invoices": {"file": {"USD": {"paid": paid}}, "database": {"USD": {"paid": paid}}, "ok": True},
        "closed": {
            "file": {"count": 1, "owed": Decimal("25.00")},
            "database": {"count": 1, "owed": Decimal("25.00")},
            "ok": True,
        },
        "expenses": {
            "file": {"USD": {"count": 1, "total": Decimal("42.50")}},
            "database": {"USD": {"count": 1, "total": Decimal("42.50")}},
            "uninvoiced_billable": {
                "file": {"count": 1, "total": Decimal("42.50")},
                "database": {"count": 1, "total": Decimal("42.50")},
                "ok": True,
            },
            "ok": True,
        },
        "receipts": {"copied": 1, "missing": 2},
        "retainers": {"count": 1, "note": "Retainer balances must be entered by hand."},
        "different": {
            "invoices": [
                {
                    "harvest_id": 900 + index,
                    "bill_number": f"B-{index}",
                    "field": "total",
                    "harvest_value": Decimal("100.00"),
                    "stored_value": Decimal("101.00"),
                }
                for index in range(12)
            ],
            "expenses": [
                {
                    "harvest_id": 1100 + index,
                    "bill_number": None,
                    "field": "amount",
                    "harvest_value": Decimal("42.50"),
                    "stored_value": Decimal("43.50"),
                }
                for index in range(10)
            ],
        },
        "warnings": [f"warning {index}" for index in range(22)],
    }

    _print_summary(report)

    output = capsys.readouterr().out
    lines = output.splitlines()
    assert "Harvest dry run: ok" in lines
    assert "Dry run: nothing was saved" in lines
    assert "Warnings: 22" in lines
    assert "- warning 0" in lines
    assert "- warning 19" in lines
    assert "- warning 20" not in lines
    assert "... and 2 more warnings" in lines
    assert any(line.startswith("Invoices (file): USD paid: count 1") for line in lines)
    assert any(line.startswith("Invoices (database): USD paid: count 1") for line in lines)
    assert "Closed bills (file): count 1, owed 25.00" in lines
    assert "Expenses (file): USD: count 1, total 42.50" in lines
    assert "Uninvoiced billable expenses (database): count 1, total 42.50" in lines
    assert "Receipts: copied 1, missing 2" in lines
    assert "Retainers: 1 bill(s) name a retainer." in lines
    assert "Retainer balances must be entered by hand." in lines
    assert "Different: 22" in lines
    assert "- invoice 900 (bill B-0) total: Harvest 100.00, stored 101.00" in lines
    assert "- expense 1100 (bill none) amount: Harvest 42.50, stored 43.50" in lines
    assert "- expense 1107 (bill none) amount: Harvest 42.50, stored 43.50" in lines
    assert "- expense 1108 (bill none) amount: Harvest 42.50, stored 43.50" not in lines
    assert "... and 2 more differences" in lines

    bad = dict(report)
    bad.update(
        {
            "ok": False,
            "dry_run": False,
            "warnings": [],
            "invoices": {"file": {"USD": {"paid": paid}}, "database": {}, "ok": False},
            "expenses": {
                "file": {"USD": {"count": 1, "total": Decimal("42.50")}},
                "database": {},
                "ok": False,
                "uninvoiced_billable": {"file": {"count": 1, "total": Decimal("42.50")}, "database": {}, "ok": False},
            },
            "closed": {
                "file": {"count": 1, "owed": Decimal("25.00")},
                "database": {"count": 0, "owed": Decimal("0")},
                "ok": False,
            },
        }
    )
    _print_summary(bad)
    bad_output = capsys.readouterr().out
    bad_lines = bad_output.splitlines()
    assert "Nothing was saved." in bad_lines
    assert "Dry run: nothing was saved" not in bad_lines
    assert "Invoice totals differ between Harvest and the database." in bad_lines
    assert "Expense totals differ between Harvest and the database." in bad_lines
    assert "Uninvoiced billable expenses differ between Harvest and the database." in bad_lines
    assert "Closed bills differ between Harvest and the database." in bad_lines


def test_harvest_fetch_runs_files_unless_no_files(tmp_path, runner, monkeypatch):
    fetch = importlib.import_module("app.services.harvest_move.fetch")
    files = importlib.import_module("app.services.harvest_move.files")
    monkeypatch.setenv("HARVEST_ACCOUNT_ID", "acct-test")
    monkeypatch.setenv("HARVEST_TOKEN", "token-test")
    calls: list[tuple[str, Path]] = []

    def fake_fetch_all(account_id, token, out_dir, progress=None):
        calls.append(("fetch", Path(out_dir)))
        return {"resources": {"users": {"count": 2}}}

    def fake_fetch_files(out_dir, progress=None):
        calls.append(("files", Path(out_dir)))
        return {"invoice_pdfs": {"saved": 1, "failed": 2}, "receipts": {"saved": 2, "failed": 3}}

    monkeypatch.setattr(fetch, "fetch_all", fake_fetch_all)
    monkeypatch.setattr(files, "fetch_files", fake_fetch_files)

    normal = tmp_path / "normal"
    result = runner.invoke(args=["harvest-fetch", "--out", str(normal)])
    assert result.exit_code == 0, result.output
    assert calls == [("fetch", normal), ("files", normal)]
    assert "Harvest export saved" in result.output
    assert "Harvest files saved: invoice PDFs 1, receipts 2." in result.output
    assert (
        f"Harvest files failed: invoice PDFs 2, receipts 3. "
        f"Running `harvest-fetch --files-only --out {normal}` again retries only the failed files."
    ) in result.output

    calls.clear()
    no_files = tmp_path / "no-files"
    result = runner.invoke(args=["harvest-fetch", "--out", str(no_files), "--no-files"])
    assert result.exit_code == 0, result.output
    assert calls == [("fetch", no_files)]
    assert "Harvest files saved" not in result.output

    def failed_fetch(account_id, token, out_dir, progress=None):
        calls.append(("fetch", Path(out_dir)))
        raise RuntimeError("fetch boom")

    calls.clear()
    monkeypatch.setattr(fetch, "fetch_all", failed_fetch)
    result = runner.invoke(args=["harvest-fetch", "--out", str(tmp_path / "fetch-fail")])
    assert result.exit_code != 0
    assert calls == [("fetch", tmp_path / "fetch-fail")]
    assert "fetch boom" in result.output

    def failed_files(out_dir, progress=None):
        calls.append(("files", Path(out_dir)))
        raise RuntimeError("files boom")

    calls.clear()
    monkeypatch.setattr(fetch, "fetch_all", fake_fetch_all)
    monkeypatch.setattr(files, "fetch_files", failed_files)
    result = runner.invoke(args=["harvest-fetch", "--out", str(tmp_path / "files-fail")])
    assert result.exit_code != 0
    assert calls == [("fetch", tmp_path / "files-fail"), ("files", tmp_path / "files-fail")]
    assert "files boom" in result.output


def test_manually_billed_expense_without_bill_is_not_offered_again(app, admin_user, tmp_path):
    users = [
        _user(101, "Admin", "Person", "admin@example.com", admin=True),
        _user(102, "Alice", "Active", "alice@example.com"),
    ]
    clients = [_client(201, "Example Client", "USD")]
    projects = [_project(401, "Project Billing", 201, "USD")]
    categories = [{"id": 1001, "name": "Travel", "unit_name": "mile", "unit_price": 0.0, "is_active": True}]
    expenses = [
        _expense_row(
            2001,
            category_id=1001,
            category_name="Travel",
            client_id=201,
            client_name="Example Client",
            project_id=401,
            project_name="Project Billing",
            notes="Billed without a bill",
            total_cost=25.0,
            billable=True,
            approval_status="approved",
            is_billed=True,
            invoice=None,
        )
    ]
    folder = _write_export(
        tmp_path / "manual-billed",
        company=_company(),
        resources={
            "users": users,
            "clients": clients,
            "projects": projects,
            "expense_categories": categories,
            "expenses": expenses,
        },
    )

    report = load_export(folder, admin_user.id)

    assert report["ok"] is True
    assert report["saved"] is True
    expense = _expense_for(2001)
    assert expense.billable is True
    assert expense.invoiced is True
    assert expense.invoice_id is None
    uninvoiced = report["expenses"]["uninvoiced_billable"]
    assert uninvoiced["ok"] is True
    assert uninvoiced["file"] == {"count": 0, "total": Decimal("0")}
    assert uninvoiced["database"] == uninvoiced["file"]
    costs = InvoiceCostsService()
    client_id = _local_id("client", 201)
    project_ids = [_local_id("project", 401)]
    assert costs.period_expenses(client_id, project_ids, None, None) == []


def test_expense_of_deleted_invoice_is_offered_again(app, admin_user, tmp_path):
    folder = _copy_fixture(tmp_path)
    expenses_path = folder / "expenses.json"
    expenses = _edit_json(expenses_path)
    billed_expense = dict(expenses[0])
    billed_expense.update(
        {
            "id": 1102,
            "project": {"id": 401, "name": "Project Billing"},
            "notes": "Billed on bill 903",
            "total_cost": 30.0,
            "is_billed": True,
            "invoice": {"id": 903, "number": "INV-102"},
        }
    )
    expenses.append(billed_expense)
    _write_json(expenses_path, expenses)

    report = load_export(folder, admin_user.id)

    assert report["ok"] is True
    billed = _expense_for(1102)
    invoice = _invoice_for(903)
    assert billed.invoiced is True
    assert billed.invoice_id == invoice.id
    costs = InvoiceCostsService()
    client_id = _local_id("client", 201)
    project_ids = [_local_id("project", 401)]
    assert costs.period_expenses(client_id, project_ids, None, None) == []

    invoice.release_invoiced_costs_and_expenses()
    db.session.commit()

    released = _expense_for(1102)
    assert released.invoiced is False
    assert released.invoice_id is None
    assert released.id in {expense.id for expense in costs.period_expenses(client_id, project_ids, None, None)}


def test_created_people_and_clients_get_no_daily_job_mail(app, admin_user, tmp_path, monkeypatch):
    today = local_now().date()
    users = [
        _user(101, "Admin", "Person", "admin@example.com", admin=True),
        _user(102, "New", "Person", "new-person@example.com"),
    ]
    clients = [_client(201, "New Client", "USD")]
    contacts = [
        {
            "id": 301,
            "client": {"id": 201, "name": "New Client"},
            "first_name": "Client",
            "last_name": "Contact",
            "email": "client-contact@example.com",
            "phone_office": None,
            "phone_mobile": None,
            "title": "Owner",
        }
    ]
    projects = [
        _project(
            401,
            "Over Budget",
            201,
            "USD",
            hourly_rate=100.0,
            budget_by="project_cost",
            cost_budget=100.0,
            notify_when_over_budget=True,
        )
    ]
    time_entries = [
        {
            "id": 501,
            "spent_date": today.isoformat(),
            "user": {"id": 102, "name": "New Person"},
            "client": {"id": 201, "name": "New Client"},
            "project": {"id": 401, "name": "Over Budget"},
            "task": None,
            "hours": 14.0,
            "rounded_hours": 14.0,
            "billable": True,
            "billable_rate": 100.0,
            "cost_rate": 0.0,
            "is_billed": False,
            "invoice": None,
            "is_running": False,
            "started_time": "8:00am",
            "ended_time": "10:00pm",
            "approval_status": "approved",
            "is_locked": False,
            "notes": "Long day",
        }
    ]
    invoices = [
        _invoice(
            601,
            "INV-601",
            201,
            "New Client",
            [_line(1, "Work", 1, 100, 100, project_id=401, project_name="Over Budget")],
            amount=100,
            due_amount=100,
            state="open",
            issue_date=(today - timedelta(days=5)).isoformat(),
            due_date=(today + timedelta(days=5)).isoformat(),
            creator_id=102,
        )
    ]
    folder = _write_export(
        tmp_path / "daily-jobs",
        company=_company(),
        resources={
            "users": users,
            "clients": clients,
            "contacts": contacts,
            "projects": projects,
            "time_entries": time_entries,
            "invoices": invoices,
        },
    )

    report = load_export(folder, admin_user.id)

    assert report["ok"] is True
    created_user = User.query.filter_by(email="new-person@example.com").one()
    admin = db.session.get(User, admin_user.id)
    assert created_user.email_notifications is False
    assert admin.email_notifications is True
    created_user.notification_weekly_summary = True
    created_user.notification_overdue_invoices = True
    entry = TimeEntry.query.filter_by(user_id=created_user.id).one()
    assert entry.duration_seconds == 14 * 3600
    invoice = _invoice_for(601)
    invoice.due_date = today - timedelta(days=1)
    invoice.status = "sent"
    db.session.commit()

    scheduled_tasks = importlib.import_module("app.utils.scheduled_tasks")
    email_utils = importlib.import_module("app.utils.email")
    client_notification_module = importlib.import_module("app.services.client_notification_service")
    sends: list[tuple[str, str]] = []

    def record_email(subject, recipients, text_body, html_body=None, sender=None, attachments=None):
        for recipient in recipients:
            sends.append(("email", recipient))

    def record_template(to, subject, template, **context):
        sends.append(("template", to))

    def record_invoice_email(invoice, to, *args, **kwargs):
        sends.append(("invoice-email", to))
        return True, None, ""

    monkeypatch.setattr(email_utils, "send_email", record_email)
    monkeypatch.setattr(email_utils, "send_template_email", record_template)
    monkeypatch.setattr(email_utils, "send_invoice_email", record_invoice_email)
    monkeypatch.setattr(
        email_utils,
        "send_overdue_invoice_notification",
        lambda invoice, user: sends.append(("overdue", user.email)),
    )
    monkeypatch.setattr(
        email_utils,
        "send_weekly_summary",
        lambda user, *args, **kwargs: sends.append(("weekly", user.email)),
    )
    monkeypatch.setattr(
        email_utils,
        "send_working_time_limit_exceeded_email",
        lambda user, violation: sends.append(("limit", user.email)),
    )
    monkeypatch.setattr(
        scheduled_tasks,
        "send_overdue_invoice_notification",
        lambda invoice, user: sends.append(("overdue", user.email)),
    )
    monkeypatch.setattr(
        scheduled_tasks,
        "send_weekly_summary",
        lambda user, *args, **kwargs: sends.append(("weekly", user.email)),
    )
    monkeypatch.setattr(
        client_notification_module,
        "send_template_email",
        lambda to, subject, template, **context: sends.append(("client-template", to)),
    )

    assert scheduled_tasks.check_working_time_limits() == 0
    assert scheduled_tasks.check_project_budget_alerts() >= 1
    assert scheduled_tasks.send_weekly_summaries() == 0
    assert scheduled_tasks.check_overdue_invoices() == 1

    project = db.session.get(Project, _local_id("project", 401))
    assert BudgetAlert.query.filter_by(project_id=project.id, alert_type="over_budget").count() == 1
    assert ("overdue", "admin@example.com") in sends
    recipients = {recipient for _, recipient in sends}
    assert "new-person@example.com" not in recipients
    assert "client-contact@example.com" not in recipients
    assert not any(kind in {"limit", "weekly", "client-template"} for kind, _ in sends)


def test_report_lists_invoice_and_expense_differences(app, admin_user, tmp_path):
    folder = _copy_fixture(tmp_path)
    first = load_export(folder, admin_user.id)
    assert first["ok"] is True

    invoice = _invoice_for(901)
    invoice.total_amount = Decimal("147.30")
    expense = _expense_for(1101)
    expense.amount = Decimal("43.50")
    db.session.commit()

    report = load_export(folder, admin_user.id)

    assert report["ok"] is False
    assert report["saved"] is False
    total_row = next(
        row for row in report["different"]["invoices"] if row["harvest_id"] == "901" and row["field"] == "total"
    )
    assert total_row == {
        "harvest_id": "901",
        "bill_number": "INV-100",
        "field": "total",
        "harvest_value": Decimal("146.30"),
        "stored_value": Decimal("147.30"),
    }
    amount_row = next(
        row for row in report["different"]["expenses"] if row["harvest_id"] == "1101" and row["field"] == "amount"
    )
    assert amount_row == {
        "harvest_id": "1101",
        "bill_number": None,
        "field": "amount",
        "harvest_value": Decimal("42.50"),
        "stored_value": Decimal("43.50"),
    }


def test_report_lists_skipped_invoice_and_expense_as_missing(app, admin_user, tmp_path):
    clients = [_client(201, "Example Client", "USD")]
    projects = [_project(401, "Project Billing", 201, "USD")]
    invoices = [
        _invoice(
            701,
            "SKIP-701",
            999,
            "Missing Client",
            [_line(1, "Skipped work", 1, 100, 100)],
            amount=100,
            due_amount=100,
        )
    ]
    expenses = [
        _expense_row(
            2001,
            category_id=1001,
            category_name="Travel",
            client_id=201,
            client_name="Example Client",
            project_id=401,
            project_name="Project Billing",
            notes="Bad date",
            total_cost=12.50,
            billable=True,
            approval_status="approved",
            spent_date="not-a-date",
        )
    ]
    folder = _write_export(
        tmp_path / "skipped",
        company=_company(),
        resources={"clients": clients, "projects": projects, "expenses": expenses, "invoices": invoices},
    )

    report = load_export(folder, admin_user.id)

    assert report["ok"] is False
    assert report["saved"] is False
    assert report["skipped"]["invoices"] == 1
    assert report["skipped"]["expenses"] == 1
    assert report["different"]["invoices"] == [
        {
            "harvest_id": "701",
            "bill_number": "SKIP-701",
            "field": "missing",
            "harvest_value": Decimal("100"),
            "stored_value": None,
        }
    ]
    assert report["different"]["expenses"] == [
        {
            "harvest_id": "2001",
            "bill_number": None,
            "field": "missing",
            "harvest_value": Decimal("12.50"),
            "stored_value": None,
        }
    ]


def test_overdue_status_change_between_runs_is_not_a_difference(app, admin_user, tmp_path):
    clients = [_client(201, "Example Client", "USD")]
    invoices = [
        _invoice(
            701,
            "INV-701",
            201,
            "Example Client",
            [_line(1, "Future work", 1, 100, 100)],
            amount=100,
            due_amount=100,
            state="open",
            issue_date="2026-12-01",
            due_date="2099-01-01",
        )
    ]
    folder = _write_export(
        tmp_path / "open-bill",
        company=_company(),
        resources={"clients": clients, "invoices": invoices},
    )

    first = load_export(folder, admin_user.id)

    assert first["ok"] is True
    assert first["invoices"]["file"]["USD"] == {
        "open": {
            "count": 1,
            "total": Decimal("100"),
            "tax": Decimal("0"),
            "paid": Decimal("0"),
            "owed": Decimal("100"),
        }
    }
    invoice = _invoice_for(701)
    assert invoice.status == "sent"
    invoice.status = "overdue"
    db.session.commit()

    second = load_export(folder, admin_user.id)

    assert second["ok"] is True
    assert second["saved"] is True
    assert second["already_there"]["invoices"] == 1
    assert second["invoices"]["file"] == second["invoices"]["database"]
    assert "open" in second["invoices"]["database"]["USD"]
    assert second["different"] == {"invoices": [], "expenses": []}


def test_missing_currency_uses_settings_currency_and_warns(app, admin_user, tmp_path):
    settings = Settings.get_settings()
    settings.currency = "GBP"
    db.session.commit()

    clients = [_client(201, "No Currency Client", "")]
    projects = [_project(401, "No Currency Project", 201, "")]
    invoices = [
        _invoice(
            701,
            "INV-701",
            201,
            "No Currency Client",
            [_line(1, "Work", 1, 100, 100, project_id=401, project_name="No Currency Project")],
            amount=100,
            due_amount=100,
            currency="",
        )
    ]
    expenses = [
        _expense_row(
            2001,
            category_id=1001,
            category_name="Travel",
            client_id=201,
            client_name="No Currency Client",
            project_id=401,
            project_name="No Currency Project",
            notes="First",
            total_cost=10,
            billable=True,
            approval_status="approved",
            spent_date="2025-01-10",
        ),
        _expense_row(
            2002,
            category_id=1001,
            category_name="Travel",
            client_id=201,
            client_name="No Currency Client",
            project_id=401,
            project_name="No Currency Project",
            notes="Second",
            total_cost=20,
            billable=True,
            approval_status="approved",
            spent_date="2025-01-11",
        ),
    ]
    folder = _write_export(
        tmp_path / "currency-fallback",
        company=_company(),
        resources={"clients": clients, "projects": projects, "invoices": invoices, "expenses": expenses},
    )

    report = load_export(folder, admin_user.id)

    assert report["ok"] is True
    assert report["saved"] is True
    assert _invoice_for(701).currency_code == "GBP"
    assert _expense_for(2001).currency_code == "GBP"
    assert _expense_for(2002).currency_code == "GBP"
    warnings = report["warnings"]
    invoice_warnings = [warning for warning in warnings if "701" in warning and "no currency was given" in warning]
    expense_warnings = [
        warning for warning in warnings if "its project and client have no currency" in warning and "GBP" in warning
    ]
    assert len(invoice_warnings) == 1
    assert len(expense_warnings) == 2
    assert sum("2001" in warning for warning in expense_warnings) == 1
    assert sum("2002" in warning for warning in expense_warnings) == 1


def test_money_counts_include_categories_expenses_invoices_and_payments(app, admin_user, tmp_path):
    users = [
        _user(101, "Admin", "Person", "admin@example.com", admin=True),
        _user(102, "Alice", "Active", "alice@example.com"),
    ]
    clients = [_client(201, "Example Client", "USD")]
    projects = [_project(401, "Project Billing", 201, "USD")]
    categories = [{"id": 1001, "name": "Travel", "unit_name": "mile", "unit_price": 0.0, "is_active": True}]
    invoices = [
        _invoice(
            701,
            "INV-701",
            201,
            "Example Client",
            [_line(1, "Work", 1, 100, 100, project_id=401, project_name="Project Billing")],
            amount=100,
            due_amount=0,
            state="paid",
            issue_date="2024-01-01",
            due_date="2024-02-01",
        )
    ]
    payments = [_payment(901, 701, 100, paid_date="2024-01-15")]
    expenses = [
        _expense_row(
            2001,
            category_id=1001,
            category_name="Travel",
            client_id=201,
            client_name="Example Client",
            project_id=401,
            project_name="Project Billing",
            notes="Valid",
            total_cost=10,
            billable=True,
            approval_status="approved",
            spent_date="2025-01-10",
        )
    ]
    folder = _write_export(
        tmp_path / "counts",
        company=_company(),
        resources={
            "users": users,
            "clients": clients,
            "projects": projects,
            "expense_categories": categories,
            "expenses": expenses,
            "invoices": invoices,
            "invoice_payments": payments,
        },
    )

    first = load_export(folder, admin_user.id)

    assert first["ok"] is True
    assert first["created"]["expense_categories"] == 1
    assert first["created"]["expenses"] == 1
    assert first["created"]["invoices"] == 1
    assert first["created"]["payments"] == 1

    second = load_export(folder, admin_user.id)

    assert second["ok"] is True
    assert second["created"]["expense_categories"] == 0
    assert second["created"]["expenses"] == 0
    assert second["created"]["invoices"] == 0
    assert second["created"]["payments"] == 0
    assert second["already_there"]["expense_categories"] == 1
    assert second["already_there"]["expenses"] == 1
    assert second["already_there"]["invoices"] == 1
    assert second["already_there"]["payments"] == 1
    assert second["skipped"]["expense_categories"] == 0
    assert second["skipped"]["expenses"] == 0
    assert second["skipped"]["invoices"] == 0
    assert second["skipped"]["payments"] == 0


def test_skipped_invoices_payments_and_expenses_fail_report(app, admin_user, tmp_path):
    clients = [_client(201, "Example Client", "USD")]
    projects = [_project(401, "Project Billing", 201, "USD")]
    invoices = [
        _invoice(
            701,
            "SKIP-701",
            999,
            "Missing Client",
            [_line(1, "Skipped work", 1, 100, 100)],
            amount=100,
            due_amount=100,
        )
    ]
    payments = [_payment(901, 701, 50)]
    expenses = [
        _expense_row(
            2001,
            category_id=1001,
            category_name="Travel",
            client_id=201,
            client_name="Example Client",
            project_id=401,
            project_name="Project Billing",
            notes="Bad date",
            total_cost=10,
            billable=True,
            approval_status="approved",
            spent_date="not-a-date",
        )
    ]
    folder = _write_export(
        tmp_path / "skipped-money",
        company=_company(),
        resources={
            "clients": clients,
            "projects": projects,
            "expenses": expenses,
            "invoices": invoices,
            "invoice_payments": payments,
        },
    )

    report = load_export(folder, admin_user.id)

    assert report["ok"] is False
    assert report["saved"] is False
    assert report["skipped"]["invoices"] == 1
    assert report["skipped"]["payments"] == 1
    assert report["skipped"]["expenses"] == 1
    assert Invoice.query.count() == 0
    assert Payment.query.count() == 0
    assert Expense.query.count() == 0


def test_unavailable_invoices_warns_once_when_items_name_bills(app, admin_user, tmp_path):
    users = [
        _user(101, "Admin", "Person", "admin@example.com", admin=True),
        _user(102, "Alice", "Active", "alice@example.com"),
    ]
    clients = [_client(201, "Example Client", "USD")]
    projects = [_project(401, "Project Billing", 201, "USD")]
    categories = [{"id": 1001, "name": "Travel", "unit_name": "mile", "unit_price": 0.0, "is_active": True}]
    time_entries = [
        {
            "id": 501,
            "spent_date": "2025-01-10",
            "user": {"id": 102},
            "client": {"id": 201},
            "project": {"id": 401},
            "task": None,
            "hours": 1.0,
            "rounded_hours": 1.0,
            "billable": True,
            "billable_rate": 100.0,
            "cost_rate": 0.0,
            "is_billed": True,
            "invoice": {"id": 901, "number": "INV-100"},
            "is_running": False,
            "started_time": "9:00am",
            "ended_time": "10:00am",
            "approval_status": "approved",
            "is_locked": False,
        }
    ]
    expenses = [
        _expense_row(
            2001,
            category_id=1001,
            category_name="Travel",
            client_id=201,
            client_name="Example Client",
            project_id=401,
            project_name="Project Billing",
            notes="Billed elsewhere",
            total_cost=10,
            billable=True,
            approval_status="approved",
            is_billed=True,
            invoice={"id": 901, "number": "INV-100"},
        ),
        _expense_row(
            2002,
            category_id=1001,
            category_name="Travel",
            client_id=201,
            client_name="Example Client",
            project_id=401,
            project_name="Project Billing",
            notes="Billed elsewhere too",
            total_cost=20,
            billable=True,
            approval_status="approved",
            is_billed=True,
            invoice={"id": 902, "number": "INV-101"},
        ),
    ]
    folder = _write_export(
        tmp_path / "no-invoices",
        company=_company(),
        resources={
            "users": users,
            "clients": clients,
            "projects": projects,
            "expense_categories": categories,
            "time_entries": time_entries,
            "expenses": expenses,
        },
    )
    manifest_path = folder / "manifest.json"
    manifest = _edit_json(manifest_path)
    manifest["resources"]["invoices"] = {
        "file": "invoices.json",
        "count": 0,
        "available": False,
        "error": "HTTP 403 returned for invoices",
    }
    _write_json(manifest_path, manifest)

    report = load_export(folder, admin_user.id)

    plain_warnings = [
        warning
        for warning in report["warnings"]
        if "Harvest bills were not available" in warning and "time entries or expenses still name bills" in warning
    ]
    assert len(plain_warnings) == 1


def test_harvest_fetch_files_only_needs_no_token(tmp_path, runner, monkeypatch):
    fetch = importlib.import_module("app.services.harvest_move.fetch")
    files = importlib.import_module("app.services.harvest_move.files")
    monkeypatch.delenv("HARVEST_ACCOUNT_ID", raising=False)
    monkeypatch.delenv("HARVEST_TOKEN", raising=False)
    calls: list[Path] = []

    def fail_fetch_all(account_id, token, out_dir, progress=None):
        raise AssertionError("fetch_all must not run for --files-only")

    def fake_fetch_files(out_dir, progress=None):
        calls.append(Path(out_dir))
        return {"invoice_pdfs": {"saved": 0, "failed": 1}, "receipts": {"saved": 0, "failed": 0}}

    monkeypatch.setattr(fetch, "fetch_all", fail_fetch_all)
    monkeypatch.setattr(files, "fetch_files", fake_fetch_files)
    folder = tmp_path / "existing-export"
    folder.mkdir()

    result = runner.invoke(args=["harvest-fetch", "--out", str(folder), "--files-only"])

    assert result.exit_code == 0, result.output
    assert calls == [folder]
    assert "Harvest export saved" not in result.output
    assert "Harvest files failed: invoice PDFs 1, receipts 0." in result.output
    assert "retries only the failed files" in result.output

    conflict = runner.invoke(args=["harvest-fetch", "--out", str(folder), "--files-only", "--no-files"])
    assert conflict.exit_code != 0
    assert "--no-files and --files-only cannot be used together" in conflict.output


def _long_text_export(tmp_path: Path) -> tuple[Path, dict[str, str]]:
    folder = _copy_fixture(tmp_path)
    expected = {
        "user_email": "u" * 240 + "@example.com",
        "user_first_name": "F" * 180,
        "user_last_name": "L" * 60,
        "contact_first_name": "C" * 140,
        "contact_last_name": "N" * 140,
        "contact_email": "m" * 240 + "@example.com",
        "contact_phone": "P" * 80,
        "contact_mobile": "M" * 80,
        "contact_title": "T" * 140,
        "buyer_reference": "R" * 240,
        "gateway_name": "G" * 80,
        "transaction_id": "X" * 300,
    }
    expected["user_full_name"] = f"{expected['user_first_name']} {expected['user_last_name']}"
    expected["gateway_method"] = expected["gateway_name"].lower()

    users_path = folder / "users.json"
    users = _edit_json(users_path)
    user = next(row for row in users if row["id"] == 102)
    user["email"] = expected["user_email"]
    user["first_name"] = expected["user_first_name"]
    user["last_name"] = expected["user_last_name"]
    _write_json(users_path, users)

    contacts_path = folder / "contacts.json"
    contacts = _edit_json(contacts_path)
    contact = next(row for row in contacts if row["id"] == 301)
    contact["first_name"] = expected["contact_first_name"]
    contact["last_name"] = expected["contact_last_name"]
    contact["email"] = expected["contact_email"]
    contact["phone_office"] = expected["contact_phone"]
    contact["phone_mobile"] = expected["contact_mobile"]
    contact["title"] = expected["contact_title"]
    _write_json(contacts_path, contacts)

    invoices_path = folder / "invoices.json"
    invoices = _edit_json(invoices_path)
    next(row for row in invoices if row["id"] == 901)["purchase_order"] = expected["buyer_reference"]
    _write_json(invoices_path, invoices)

    payments_path = folder / "invoice_payments.json"
    payments = _edit_json(payments_path)
    payment = next(row for row in payments if row["id"] == 1201)
    payment["transaction_id"] = expected["transaction_id"]
    payment["payment_gateway"] = {"id": 1, "name": expected["gateway_name"]}
    _write_json(payments_path, payments)
    return folder, expected


def test_long_text_fields_fit_columns_and_keep_full_values_in_maps(app, admin_user, tmp_path):
    folder, expected = _long_text_export(tmp_path)

    report = load_export(folder, admin_user.id)

    assert report["ok"] is True
    assert report["saved"] is True

    user = db.session.get(User, _local_id("user", 102))
    assert user.email is None
    assert user.full_name == expected["user_full_name"][:200]
    user_map_data = _map("user", 102).data
    assert user_map_data["email"] == expected["user_email"]
    assert user_map_data["full_name"] == expected["user_full_name"]

    contact = db.session.get(Contact, _local_id("contact", 301))
    assert contact.first_name == expected["contact_first_name"][:100]
    assert contact.last_name == expected["contact_last_name"][:100]
    assert contact.email is None
    assert contact.phone == expected["contact_phone"][:50]
    assert contact.mobile == expected["contact_mobile"][:50]
    assert contact.title == expected["contact_title"][:100]
    contact_map_data = _map("contact", 301).data
    assert contact_map_data["first_name"] == expected["contact_first_name"]
    assert contact_map_data["last_name"] == expected["contact_last_name"]
    assert contact_map_data["email"] == expected["contact_email"]
    assert contact_map_data["phone"] == expected["contact_phone"]
    assert contact_map_data["mobile"] == expected["contact_mobile"]
    assert contact_map_data["title"] == expected["contact_title"]

    invoice = _invoice_for(901)
    assert invoice.buyer_reference == expected["buyer_reference"][:200]
    assert _map("invoice", 901).data["buyer_reference"] == expected["buyer_reference"]

    payment = db.session.get(Payment, _local_id("invoice_payment", 1201))
    assert payment.method == expected["gateway_method"][:50]
    assert payment.reference == expected["transaction_id"][:100]
    assert payment.gateway_transaction_id == expected["transaction_id"][:255]
    payment_map_data = _map("invoice_payment", 1201).data
    assert payment_map_data["method"] == expected["gateway_method"]
    assert payment_map_data["reference"] == expected["transaction_id"]
    assert payment_map_data["gateway_transaction_id"] == expected["transaction_id"]

    expected_warning_fields = (
        ("user 102", "email"),
        ("user 102", "full_name"),
        ("contact 301", "first_name"),
        ("contact 301", "last_name"),
        ("contact 301", "email"),
        ("contact 301", "phone"),
        ("contact 301", "mobile"),
        ("contact 301", "title"),
        ("invoice 901", "buyer_reference"),
        ("payment 1201", "method"),
        ("payment 1201", "reference"),
        ("payment 1201", "gateway_transaction_id"),
    )
    long_values = [value for value in expected.values() if len(value) > 30]
    for record, field in expected_warning_fields:
        matches = [warning for warning in report["warnings"] if record in warning and f": {field} " in warning]
        assert matches, (record, field)
        for warning in matches:
            assert all(value not in warning for value in long_values)


def test_created_rows_never_exceed_string_column_limits(app, admin_user, tmp_path):
    folder, _ = _long_text_export(tmp_path)
    report = load_export(folder, admin_user.id)
    assert report["ok"] is True

    models = (
        User,
        Client,
        Contact,
        Project,
        Task,
        RateOverride,
        TimeEntry,
        ExpenseCategory,
        Expense,
        Invoice,
        InvoiceItem,
        Payment,
        ReminderPolicy,
        HarvestImportMap,
    )
    checked = 0
    for model in models:
        string_columns = [
            column
            for column in inspect(model).columns
            if isinstance(column.type, String) and column.type.length is not None
        ]
        for row in model.query.all():
            for column in string_columns:
                value = getattr(row, column.key)
                if value is None:
                    continue
                assert len(value) <= column.type.length, f"{model.__name__}.{column.key}"
                checked += 1
    assert checked > 0


def test_webp_receipt_is_copied_and_readable_by_invoice_receipts(app, admin_user, tmp_path):
    folder = _copy_fixture(tmp_path)
    app.config["UPLOAD_FOLDER"] = str(tmp_path / "uploads")
    _set_expense_receipt_metadata(folder, 1101, file_name="receipt.webp")
    source = folder / "files" / "receipts" / "1101.webp"
    source.parent.mkdir(parents=True, exist_ok=True)
    Image.new("RGB", (8, 8), (20, 40, 60)).save(source, format="WEBP")
    _write_json(
        folder / "files.json",
        {
            "invoice_pdfs": {},
            "receipts": {
                "1101": {
                    "path": "files/receipts/1101.webp",
                    "error": None,
                    "original_name": "receipt.webp",
                }
            },
            "complete": True,
        },
    )

    report = load_export(folder, admin_user.id)

    assert report["ok"] is True
    assert report["receipts"]["copied"] == 1
    assert report["receipts"]["copied_ids"] == ["1101"]
    expense = _expense_for(1101)
    assert expense.receipt_path is not None
    assert expense.receipt_path.endswith(".webp")
    stored = tmp_path / "uploads" / "receipts" / Path(expense.receipt_path).name
    assert stored.read_bytes() == source.read_bytes()

    from app.utils.invoice_receipts import _file_as_pdf

    pdf_source = _file_as_pdf(str(stored))
    try:
        assert len(pdf_source.pages) == 1
    finally:
        pdf_source.close()


def test_receipt_missing_at_first_load_is_attached_on_a_later_run(app, admin_user, tmp_path):
    folder = _copy_fixture(tmp_path)
    app.config["UPLOAD_FOLDER"] = str(tmp_path / "uploads")
    _set_expense_receipt_metadata(folder, 1101, file_name="late.png")
    _write_json(
        folder / "files.json",
        {
            "invoice_pdfs": {},
            "receipts": {
                "1101": {
                    "path": None,
                    "error": "Download failed",
                    "original_name": "late.png",
                }
            },
            "complete": False,
        },
    )

    first = load_export(folder, admin_user.id)
    assert first["ok"] is True
    assert first["receipts"]["missing"] == 1
    assert _expense_for(1101).receipt_path is None

    saved_receipt = _save_receipt_file(folder, 1101, file_name="late.png", data=b"late-receipt")
    assert saved_receipt is not None and saved_receipt.exists()

    second = load_export(folder, admin_user.id)

    assert second["ok"] is True
    assert second["saved"] is True
    assert second["receipts"]["copied"] == 1
    assert second["receipts"]["copied_ids"] == ["1101"]
    assert second["receipts"]["missing"] == 0
    expense = _expense_for(1101)
    assert expense.receipt_path is not None
    assert re.fullmatch(r"uploads/receipts/[0-9a-f]{32}\.png", expense.receipt_path)
    stored = tmp_path / "uploads" / "receipts" / Path(expense.receipt_path).name
    assert stored.read_bytes() == b"late-receipt"
    assert _map("expense", 1101).data["receipt_file_name"] == "late.png"

    third = load_export(folder, admin_user.id)
    assert third["ok"] is True
    assert third["receipts"]["copied"] == 0
    assert third["receipts"]["copied_ids"] == []
