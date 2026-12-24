"""Tests for loading Harvest fixed fee projects and their fees."""

from __future__ import annotations

import json
from datetime import date
from decimal import Decimal
from pathlib import Path
from typing import Any

from app import db
from app.models import HarvestImportMap, Invoice, Project, ProjectFee, Settings
from app.services.harvest_move.load import load_export

LOAD_DAY = date(2026, 5, 10)


def _write_json(path: Path, payload: Any) -> None:
    path.write_text(json.dumps(payload, indent=2, ensure_ascii=False) + "\n", encoding="utf-8", newline="\n")


def _client(harvest_id: int, name: str, currency: str = "USD") -> dict[str, Any]:
    return {
        "id": harvest_id,
        "name": name,
        "currency": currency,
        "address": None,
        "is_active": True,
    }


def _project(harvest_id: int, name: str, client_id: int, **overrides: Any) -> dict[str, Any]:
    row = {
        "id": harvest_id,
        "client": {"id": client_id},
        "name": name,
        "code": None,
        "currency": "USD",
        "is_active": True,
        "is_billable": True,
        "is_fixed_fee": True,
        "bill_by": "none",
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


def _invoice(
    harvest_id: int,
    number: str,
    client_id: int,
    project_id: int,
    *,
    state: str = "open",
) -> dict[str, Any]:
    return {
        "id": harvest_id,
        "client": {"id": client_id, "name": "Example Client"},
        "line_items": [
            {
                "id": harvest_id * 10,
                "kind": "Service",
                "description": f"Fixed fee work {harvest_id}",
                "quantity": 1,
                "unit_price": 100.0,
                "amount": 100.0,
                "taxed": False,
                "taxed2": False,
                "project": {"id": project_id, "name": "Fixed Project", "code": None},
            }
        ],
        "estimate": None,
        "retainer": None,
        "creator": {"id": 101},
        "client_key": f"private-key-{harvest_id}",
        "number": number,
        "purchase_order": None,
        "amount": 100.0,
        "due_amount": 0.0 if state == "paid" else 100.0,
        "tax": 0,
        "tax_amount": 0.0,
        "tax2": None,
        "tax2_amount": 0.0,
        "discount": None,
        "discount_amount": 0.0,
        "subject": "Fixed fee work",
        "notes": None,
        "currency": "USD",
        "state": state,
        "period_start": None,
        "period_end": None,
        "issue_date": "2025-03-01",
        "due_date": "2025-04-01",
        "payment_term": "net 30",
        "sent_at": None,
        "paid_at": None,
        "paid_date": None,
        "closed_at": None,
        "recurring_invoice_id": None,
    }


def _company() -> dict[str, Any]:
    return {
        "id": 9001,
        "name": "Fee Test Studio",
        "base_uri": "https://example.harvestapp.com",
        "expense_feature": True,
        "invoice_feature": True,
        "approval_feature": False,
    }


def _write_export(folder: Path, resources: dict[str, Any]) -> Path:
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
    company = _company()
    _write_json(folder / "company.json", company)
    manifest_resources["company"] = {"file": "company.json", "count": 1, "available": True, "error": None}
    manifest = {
        "format": 1,
        "account_id": "acct-fee-test",
        "company": company["name"],
        "fetched_at": "2026-05-10T12:00:00Z",
        "complete": True,
        "resources": manifest_resources,
    }
    _write_json(folder / "manifest.json", manifest)
    return folder


def _local_id(kind: str, harvest_id: Any) -> int:
    return HarvestImportMap.query.filter_by(kind=kind, harvest_id=str(harvest_id)).one().local_id


def _project_for(harvest_id: Any) -> Project:
    return db.session.get(Project, _local_id("project", harvest_id))


def _fees_for(harvest_id: Any) -> list[ProjectFee]:
    project = _project_for(harvest_id)
    return sorted(project.fees.all(), key=lambda fee: (fee.fee_date, fee.id))


def _fixed_day(monkeypatch) -> None:
    monkeypatch.setattr(
        "app.services.harvest_move.load._today_from_settings",
        lambda _settings: LOAD_DAY,
    )


def test_single_fixed_fee_uses_project_start_date_or_load_day(app, admin_user, tmp_path, monkeypatch):
    _fixed_day(monkeypatch)
    projects = [
        _project(401, "Started Fixed", 201, fee=1200.0, fee_schedule="single", starts_on="2025-02-01"),
        _project(402, "Undated Fixed", 201, fee=300.0, fee_schedule="single"),
        _project(403, "Hourly Project", 201, is_fixed_fee=False, bill_by="Project", hourly_rate=100.0),
    ]
    folder = _write_export(
        tmp_path / "single",
        resources={"clients": [_client(201, "Example Client")], "projects": projects},
    )

    report = load_export(folder, admin_user.id)

    assert report["ok"] is True
    assert report["saved"] is True
    assert report["created"]["fees"] == 2
    assert report["fees"]["ok"] is True
    started = _project_for(401)
    undated = _project_for(402)
    hourly = _project_for(403)
    assert started.is_fixed_fee is True
    assert undated.is_fixed_fee is True
    assert hourly.is_fixed_fee is False

    started_fees = _fees_for(401)
    assert len(started_fees) == 1
    fee = started_fees[0]
    assert fee.name == "Fixed fee"
    assert fee.fee_date == date(2025, 2, 1)
    assert fee.amount == Decimal("1200.00")
    assert fee.created_by == admin_user.id
    assert fee.invoice_id is None
    assert fee.invoice_item_id is None
    assert fee.is_billed is False

    undated_fees = _fees_for(402)
    assert len(undated_fees) == 1
    assert undated_fees[0].name == "Fixed fee"
    assert undated_fees[0].fee_date == LOAD_DAY
    assert undated_fees[0].amount == Decimal("300.00")
    assert _fees_for(403) == []
    assert not any("does not import fixed fee billing" in warning for warning in report["warnings"])
    assert HarvestImportMap.query.filter_by(kind="project_fee").count() == 2


def test_milestone_fixed_fee_rows_and_date_fallbacks(app, admin_user, tmp_path, monkeypatch):
    _fixed_day(monkeypatch)
    projects = [
        _project(
            401,
            "Milestone Project",
            201,
            fee=4500.0,
            fee_schedule="milestone",
            starts_on="2024-03-15",
            milestones=[
                {"id": 11, "name": "Design", "date": "2024-04-01", "amount": 1500.0},
                {"id": 12, "name": "Build", "amount": 2500.0},
                {"id": 13, "amount": 500.0},
            ],
        ),
        _project(
            402,
            "Undated Milestones",
            201,
            fee_schedule="milestone",
            milestones=[{"name": "Kickoff", "amount": 100.0}],
        ),
    ]
    folder = _write_export(
        tmp_path / "milestones",
        resources={"clients": [_client(201, "Example Client")], "projects": projects},
    )

    report = load_export(folder, admin_user.id)

    assert report["ok"] is True
    assert report["created"]["fees"] == 4
    rows = _fees_for(401)
    assert [(fee.name, fee.fee_date, fee.amount) for fee in rows] == [
        ("Build", date(2024, 3, 15), Decimal("2500.00")),
        ("Milestone 3", date(2024, 3, 15), Decimal("500.00")),
        ("Design", date(2024, 4, 1), Decimal("1500.00")),
    ]
    undated = _fees_for(402)
    assert [(fee.name, fee.fee_date, fee.amount) for fee in undated] == [
        ("Kickoff", LOAD_DAY, Decimal("100.00")),
    ]
    assert all(not fee.is_billed for fee in rows + undated)
    assert not any("does not import milestone fees" in warning for warning in report["warnings"])
    assert not any("milestone fees" in warning for warning in report["warnings"])
    assert sorted(row.harvest_id for row in HarvestImportMap.query.filter_by(kind="project_fee").all()) == [
        "401:milestone:11",
        "401:milestone:12",
        "401:milestone:13",
        "402:milestone:1",
    ]


def test_monthly_fees_use_given_rows_and_warn_when_none_are_given(app, admin_user, tmp_path, monkeypatch):
    _fixed_day(monkeypatch)
    projects = [
        _project(
            401,
            "Monthly With Rows",
            201,
            fee_schedule="monthly",
            starts_on="2025-01-20",
            milestones=[
                {"id": 21, "name": "January", "date": "2025-01-20", "amount": 500.0},
                {"id": 22, "name": "February", "date": "2025-02-20", "amount": 500.0},
            ],
        ),
        _project(
            402,
            "Monthly Without Rows",
            201,
            fee=900.0,
            fee_schedule="monthly",
            starts_on="2025-01-20",
            milestones=[],
        ),
    ]
    folder = _write_export(
        tmp_path / "monthly",
        resources={"clients": [_client(201, "Example Client")], "projects": projects},
    )

    report = load_export(folder, admin_user.id)

    assert report["ok"] is True
    assert report["created"]["fees"] == 2
    assert [(fee.name, fee.fee_date, fee.amount) for fee in _fees_for(401)] == [
        ("January", date(2025, 1, 20), Decimal("500.00")),
        ("February", date(2025, 2, 20), Decimal("500.00")),
    ]
    assert _fees_for(402) == []
    monthly_warnings = [warning for warning in report["warnings"] if "Monthly Without Rows" in warning]
    assert len(monthly_warnings) == 1
    assert "monthly fees" in monthly_warnings[0]
    assert "no fees were made" in monthly_warnings[0]
    assert not any("Monthly With Rows" in warning for warning in report["warnings"])


def test_fixed_fee_with_a_bill_warns_once_and_no_fee_is_marked_billed(app, admin_user, tmp_path, monkeypatch):
    _fixed_day(monkeypatch)
    projects = [
        _project(401, "Billed Fixed Project", 201, fee=800.0, fee_schedule="single", starts_on="2025-01-01"),
        _project(402, "Unbilled Fixed Project", 201, fee=400.0, fee_schedule="single", starts_on="2025-01-01"),
    ]
    invoices = [
        _invoice(901, "INV-901", 201, 401, state="paid"),
        _invoice(902, "INV-902", 201, 401, state="draft"),
    ]
    folder = _write_export(
        tmp_path / "billed",
        resources={
            "clients": [_client(201, "Example Client")],
            "projects": projects,
            "invoices": invoices,
        },
    )

    report = load_export(folder, admin_user.id)

    assert report["ok"] is True
    assert Invoice.query.count() == 2
    for harvest_id in (401, 402):
        fee = _fees_for(harvest_id)[0]
        assert fee.invoice_id is None
        assert fee.invoice_item_id is None
        assert fee.is_billed is False
    bill_warnings = [warning for warning in report["warnings"] if "check which fees are already billed" in warning]
    assert bill_warnings == [
        "Project 'Billed Fixed Project' is a fixed fee project with at least one bill in the Harvest export: "
        "no fee was marked as billed, so check which fees are already billed."
    ]
    assert report["fees"]["database"]["unbilled"] == 2


def test_second_load_adds_no_fee_rows_and_keeps_manual_changes(app, admin_user, tmp_path, monkeypatch):
    _fixed_day(monkeypatch)
    projects = [
        _project(401, "Fixed Project", 201, fee=1200.0, fee_schedule="single", starts_on="2025-02-01"),
    ]
    folder = _write_export(
        tmp_path / "repeat",
        resources={"clients": [_client(201, "Example Client")], "projects": projects},
    )

    first = load_export(folder, admin_user.id)
    assert first["ok"] is True
    assert first["created"]["fees"] == 1
    fee = _fees_for(401)[0]
    fee.name = "Changed by hand"
    fee.amount = Decimal("777.00")
    fee.fee_date = date(2025, 7, 1)
    db.session.commit()
    map_count = HarvestImportMap.query.count()

    second = load_export(folder, admin_user.id)

    assert second["ok"] is True
    assert second["saved"] is True
    assert second["created"]["fees"] == 0
    assert second["already_there"]["fees"] == 1
    assert second["fees"]["ok"] is True
    assert ProjectFee.query.count() == 1
    assert HarvestImportMap.query.count() == map_count
    kept = _fees_for(401)[0]
    assert kept.name == "Changed by hand"
    assert kept.amount == Decimal("777.00")
    assert kept.fee_date == date(2025, 7, 1)


def test_dry_run_reports_fees_and_rolls_them_back(app, admin_user, tmp_path, monkeypatch):
    _fixed_day(monkeypatch)
    projects = [
        _project(
            401,
            "Fixed Project",
            201,
            fee_schedule="milestone",
            starts_on="2025-02-01",
            milestones=[
                {"id": 1, "name": "Part One", "date": "2025-02-01", "amount": 100.0},
                {"id": 2, "name": "Part Two", "date": "2025-03-01", "amount": 200.0},
            ],
        ),
    ]
    folder = _write_export(
        tmp_path / "dry-run",
        resources={"clients": [_client(201, "Example Client")], "projects": projects},
    )

    dry = load_export(folder, admin_user.id, dry_run=True)

    assert dry["ok"] is True
    assert dry["dry_run"] is True
    assert dry["saved"] is False
    assert dry["created"]["fees"] == 2
    assert dry["fees"] == {
        "file": {"count": 2, "total": Decimal("300.00")},
        "database": {"count": 2, "total": Decimal("300.00"), "unbilled": 2},
        "ok": True,
    }
    assert ProjectFee.query.count() == 0
    assert Project.query.count() == 0

    saved = load_export(folder, admin_user.id)

    assert saved["ok"] is True
    assert saved["saved"] is True
    assert saved["created"]["fees"] == 2
    assert ProjectFee.query.count() == 2


def test_missing_fixed_fee_amount_warns_but_does_not_refuse_the_load(app, admin_user, tmp_path, monkeypatch):
    _fixed_day(monkeypatch)
    projects = [
        _project(401, "No Fee Given", 201, fee=None, fee_schedule="single"),
        _project(402, "Empty Fee Given", 201, fee="", fee_schedule="single"),
        _project(
            403,
            "Milestone Without Amount",
            201,
            fee_schedule="milestone",
            milestones=[
                {"id": 1, "name": "Part With Amount", "date": "2025-02-01", "amount": 100.0},
                {"id": 2, "name": "Part Without Amount", "date": "2025-03-01", "amount": None},
                {"id": 3, "name": "Part With Blank Amount", "date": "2025-04-01", "amount": ""},
            ],
        ),
        _project(404, "Hourly With Fee", 201, is_fixed_fee=False, fee=50),
    ]
    folder = _write_export(
        tmp_path / "missing-fee",
        resources={"clients": [_client(201, "Example Client")], "projects": projects},
    )

    report = load_export(folder, admin_user.id)

    assert report["ok"] is True
    assert report["saved"] is True
    assert report["skipped"]["fees"] == 0
    assert report["fees"]["ok"] is True
    assert report["created"]["fees"] == 1
    assert any("does not import fixed fee billing" in warning for warning in report["warnings"]) is False
    assert sum("fee 'Fixed fee' was not imported" in warning for warning in report["warnings"]) == 2
    assert sum("fee 'Part Without Amount' was not imported" in warning for warning in report["warnings"]) == 1
    assert sum("fee 'Part With Blank Amount' was not imported" in warning for warning in report["warnings"]) == 1
    assert any(
        "Harvest budget settings that Time Will Bill did not apply: fee 50" in warning for warning in report["warnings"]
    )
    assert [fee.name for fee in _fees_for(403)] == ["Part With Amount"]


def test_wrong_fixed_fee_amount_still_refuses_the_load(app, admin_user, tmp_path, monkeypatch):
    _fixed_day(monkeypatch)
    projects = [
        _project(401, "Text Fee", 201, fee="not a number", fee_schedule="single"),
        _project(
            402,
            "Negative Milestone",
            201,
            fee_schedule="milestone",
            milestones=[{"id": 1, "name": "Owed", "date": "2025-02-01", "amount": -5}],
        ),
    ]
    folder = _write_export(
        tmp_path / "wrong-fee",
        resources={"clients": [_client(201, "Example Client")], "projects": projects},
    )

    report = load_export(folder, admin_user.id)

    assert report["ok"] is False
    assert report["saved"] is False
    assert report["skipped"]["fees"] == 2
    assert any("fee 'Fixed fee' was not imported" in warning for warning in report["warnings"])
    assert any("fee 'Owed' was not imported" in warning for warning in report["warnings"])
    assert ProjectFee.query.count() == 0
    assert Project.query.count() == 0


def test_deleted_loaded_fee_is_not_made_again_and_does_not_fail_the_load(app, admin_user, tmp_path, monkeypatch):
    _fixed_day(monkeypatch)
    projects = [
        _project(
            401,
            "Fixed Project",
            201,
            fee_schedule="milestone",
            starts_on="2025-02-01",
            milestones=[
                {"id": 1, "name": "Part One", "date": "2025-02-01", "amount": 100.0},
                {"id": 2, "name": "Part Two", "date": "2025-03-01", "amount": 200.0},
            ],
        ),
    ]
    folder = _write_export(
        tmp_path / "deleted-fee",
        resources={"clients": [_client(201, "Example Client")], "projects": projects},
    )

    first = load_export(folder, admin_user.id)
    assert first["ok"] is True
    fees = _fees_for(401)
    assert [fee.name for fee in fees] == ["Part One", "Part Two"]
    db.session.delete(fees[0])
    db.session.commit()
    assert ProjectFee.query.count() == 1

    second = load_export(folder, admin_user.id)

    assert second["ok"] is True
    assert second["saved"] is True
    assert second["created"]["fees"] == 0
    assert second["already_there"]["fees"] == 1
    assert second["fees"]["file"]["count"] == 1
    assert second["fees"]["database"]["count"] == 1
    assert second["fees"]["ok"] is True
    assert [fee.name for fee in _fees_for(401)] == ["Part Two"]
    deleted_warnings = [warning for warning in second["warnings"] if "Part One" in warning]
    assert len(deleted_warnings) == 1
    assert "deleted" in deleted_warnings[0]
    assert "Fixed Project" in deleted_warnings[0]

    third = load_export(folder, admin_user.id)
    assert third["ok"] is True
    assert third["fees"]["ok"] is True
    assert ProjectFee.query.count() == 1


def test_second_load_warns_when_the_project_is_hourly_here(app, admin_user, tmp_path, monkeypatch):
    _fixed_day(monkeypatch)
    folder = _write_export(
        tmp_path / "hourly-here",
        resources={
            "clients": [_client(201, "Example Client")],
            "projects": [_project(401, "Fixed Project", 201, fee_schedule="single", fee=100.0)],
        },
    )
    assert load_export(folder, admin_user.id)["ok"] is True
    for fee in _fees_for(401):
        db.session.delete(fee)
    HarvestImportMap.query.filter_by(kind="project_fee").delete()
    _project_for(401).is_fixed_fee = False
    db.session.commit()

    second = load_export(folder, admin_user.id)

    assert second["ok"] is True
    assert ProjectFee.query.count() == 0
    assert any("billed by the hour here" in warning for warning in second["warnings"])
