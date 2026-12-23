from __future__ import annotations

import json
import shutil
import tempfile
from datetime import date, datetime
from decimal import Decimal
from pathlib import Path
from typing import Any

import pytest

from app import db
from app.models import (
    Client,
    Contact,
    Expense,
    ExpenseCategory,
    HarvestImportMap,
    Invoice,
    Payment,
    Project,
    ProjectFee,
    RateOverride,
    ReminderPolicy,
    Settings,
    Task,
    TimeEntry,
    User,
    UserCostRate,
)
from app.services.harvest_move.cli import _print_summary
from app.services.harvest_move.load import HarvestLoadError, load_export
from app.services.invoice_time_service import InvoiceTimeService
from app.utils.invoice_time_entry_items import resolve_configured_entry_rate, resolve_entry_rate

FIXTURE_FOLDER = Path(__file__).parent / "fixtures" / "harvest_move"


@pytest.fixture
def export_tmp() -> Path:
    with tempfile.TemporaryDirectory(prefix="harvest_move_test_") as folder:
        yield Path(folder)


def _copy_export(export_tmp: Path) -> Path:
    destination = export_tmp / "export"
    shutil.copytree(FIXTURE_FOLDER, destination)
    return destination


def _read_json(path: Path) -> Any:
    return json.loads(path.read_text(encoding="utf-8"))


def _write_json(path: Path, payload: Any) -> None:
    with path.open("w", encoding="utf-8", newline="\n") as handle:
        json.dump(payload, handle, indent=2, ensure_ascii=False)
        handle.write("\n")


def _map(kind: str, harvest_id: str) -> HarvestImportMap:
    return HarvestImportMap.query.filter_by(kind=kind, harvest_id=harvest_id).one()


def _entry_for(harvest_id: str) -> TimeEntry:
    return db.session.get(TimeEntry, _map("time_entry", harvest_id).local_id)


def test_load_imports_supported_harvest_data_and_reports_warnings(app, admin_user):
    report = load_export(FIXTURE_FOLDER, admin_user.id)

    assert report["ok"] is True
    assert report["dry_run"] is False
    assert report["saved"] is True
    assert report["account_id"] == "acct-demo-001"
    assert (
        report["created_users_notice"]
        == '2 people were created; each must use "forgot password" or get a password from an admin. '
        "Email notices are off for new people until they turn them on."
    )
    assert report["created"] == {
        "users": 2,
        "clients": 2,
        "contacts": 2,
        "projects": 4,
        "tasks": 4,
        "rates": 3,
        "time_entries": 9,
        "expense_categories": 1,
        "expenses": 1,
        "invoices": 3,
        "payments": 1,
        "fees": 1,
    }
    assert report["already_there"] == {
        "users": 1,
        "clients": 0,
        "contacts": 0,
        "projects": 0,
        "tasks": 0,
        "rates": 0,
        "time_entries": 0,
        "expense_categories": 0,
        "expenses": 0,
        "invoices": 0,
        "payments": 0,
        "fees": 0,
    }
    assert report["skipped"] == {
        "users": 0,
        "clients": 0,
        "contacts": 0,
        "projects": 0,
        "tasks": 0,
        "rates": 0,
        "time_entries": 1,
        "expense_categories": 0,
        "expenses": 0,
        "invoices": 0,
        "payments": 0,
        "fees": 0,
    }

    assert User.query.count() == 3
    alice = User.query.filter_by(email="alice@example.com").one()
    bob = User.query.filter_by(email="bob@example.com").one()
    assert alice.username == "alice"
    assert alice.full_name == "Alice Active"
    assert alice.role == "user"
    assert alice.is_active is True
    assert alice.has_password is True
    assert bob.username == "bob"
    assert bob.role == "user"
    assert bob.is_active is False
    assert bob.has_password is True
    assert _map("user", "101").local_id == admin_user.id
    assert report["harvest_administrators"] == [
        {
            "id": 101,
            "email": "admin@example.com",
            "name": "Admin Person",
            "username": "admin",
        }
    ]

    clients = {harvest_id: db.session.get(Client, _map("client", harvest_id).local_id) for harvest_id in ("201", "202")}
    assert clients["201"].name == "Example Client"
    assert clients["202"].name == "Example Client (Harvest 202)"
    assert clients["201"].status == "active"
    assert clients["202"].status == "inactive"
    assert clients["201"].address == "1 Example Way\nExampletown"
    assert _map("client", "201").data == {"currency": "USD"}
    assert _map("client", "202").data == {"currency": "EUR"}

    contact_301 = db.session.get(Contact, _map("contact", "301").local_id)
    contact_302 = db.session.get(Contact, _map("contact", "302").local_id)
    assert contact_301.first_name == ""
    assert contact_301.last_name == ""
    assert contact_301.created_by == admin_user.id
    assert contact_301.email == "contact@example.com"
    assert contact_301.phone == "555-0100"
    assert contact_301.mobile == "555-0101"
    assert contact_301.department is None
    assert _map("contact", "301").data == {"fax": "555-0199"}
    assert contact_302.first_name == "Jamie"
    assert contact_302.last_name == "Example"
    assert contact_302.phone == "555-0200"
    assert contact_302.mobile is None
    assert contact_302.created_by == admin_user.id

    projects = {
        harvest_id: db.session.get(Project, _map("project", harvest_id).local_id)
        for harvest_id in ("401", "402", "403", "404")
    }
    assert projects["401"].code == "PRJ-001"
    assert projects["402"].code is None
    assert projects["401"].estimated_hours == 12.5
    assert projects["401"].budget_threshold_percent == 75
    assert projects["402"].budget_amount == Decimal("5000.00")
    assert projects["402"].budget_threshold_percent == 80
    assert projects["403"].billable is True
    assert projects["404"].billable is False
    assert projects["404"].status == "archived"
    assert projects["404"].estimated_hours == 10.0
    project_401_data = _map("project", "401").data
    for key in (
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
    ):
        assert key in project_401_data
    assert project_401_data["currency"] == "USD"
    assert project_401_data["starts_on"] == "2024-01-01"
    assert project_401_data["ends_on"] is None
    assert project_401_data["fee"] is None
    assert project_401_data["fee_schedule"] is None
    assert project_401_data["milestones"] == []
    assert project_401_data["budget_by"] == "project"
    assert project_401_data["budget"] == "12.50"
    assert project_401_data["cost_budget"] is None
    assert project_401_data["budget_is_monthly"] is False
    assert project_401_data["tags"] == ["consulting"]
    assert project_401_data["bill_by"] == "Project"
    assert project_401_data["notify_when_over_budget"] is True
    assert project_401_data["over_budget_notification_percentage"] == 75

    project_402_data = _map("project", "402").data
    assert project_402_data["code"] == "PRJ-001"
    assert project_402_data["currency"] == "USD"
    assert project_402_data["starts_on"] == "2025-01-01"
    assert project_402_data["ends_on"] == "2025-12-31"
    assert project_402_data["cost_budget"] == "5000.00"
    assert project_402_data["over_budget_notification_percentage"] == "80.4"
    assert project_402_data["tags"] == ["retainer"]
    assert project_402_data["user_budgets"] == [
        {"user_id": "102", "budget": "1000.00"},
        {"user_id": "101", "budget": "500.00"},
    ]

    fixed_fee_data = _map("project", "404").data
    assert fixed_fee_data["budget_is_monthly"] is True
    assert fixed_fee_data["is_fixed_fee"] is True
    assert fixed_fee_data["fee"] == "2500.00"
    assert fixed_fee_data["currency"] == "EUR"
    assert fixed_fee_data["milestones"] == [{"id": 801, "amount": "1250.00"}]

    tasks = {
        map_row.harvest_id: db.session.get(Task, map_row.local_id)
        for map_row in HarvestImportMap.query.filter_by(kind="project_task").all()
    }
    assert set(tasks) == {"403:701", "403:702", "401:704", "401:705"}
    assert tasks["403:701"].name == "Design"
    assert tasks["403:701"].status == "todo"
    assert tasks["403:701"].hourly_rate == Decimal("150.00")
    assert tasks["403:702"].name == "Review"
    assert tasks["403:702"].status == "done"
    assert tasks["403:702"].hourly_rate == Decimal("180.00")
    assert tasks["401:704"].name == "Internal Admin"
    assert tasks["401:704"].hourly_rate is None
    assert tasks["401:705"].name == "General Work"
    assert tasks["401:705"].hourly_rate is None

    assert RateOverride.query.count() == 3
    alice_data = _map("user", "102").data
    assert alice_data["weekly_capacity"] == "2400.00"
    assert alice_data["access_roles"] == ["member"]
    assert [row["amount"] for row in alice_data["billable_rates"]] == ["100.00", "125.00"]
    assert [row["amount"] for row in alice_data["cost_rates"]] == ["40.00"]
    assert all("billable_rate" not in row for row in alice_data["billable_rates"])
    assert all("cost_rate" not in row for row in alice_data["cost_rates"])

    warnings = report["warnings"]
    assert any("Harvest client 202" in warning and "(Harvest 202)" in warning for warning in warnings)
    assert any("already in use" in warning for warning in warnings)
    assert not any("does not import" in warning and "fee" in warning for warning in warnings)
    fee = ProjectFee.query.one()
    assert (fee.project.is_fixed_fee, fee.amount, fee.is_billed) == (True, Decimal("1250.00"), False)
    assert not any("bills by tasks" in warning or "per-task rates" in warning for warning in warnings)
    assert not any("rounded to 2 decimals" in warning for warning in warnings if "task" in warning)

    assert report["running_timers"] == [
        {
            "id": 10,
            "user_id": "102",
            "project_id": "401",
            "spent_date": "2025-06-15",
            "hours": Decimal("0.5"),
        }
    ]
    assert report["not_loaded"] == {
        "roles": 2,
        "estimates": 0,
        "pto_types": 1,
        "pto_balances": 2,
    }


@pytest.mark.parametrize("rounding_mode", ["user_15_minutes", "global_boundary"])
def test_exact_durations_survive_rounding(app, admin_user, rounding_mode):
    if rounding_mode == "user_15_minutes":
        alice = User(username="alice-local", email="alice@example.com", role="user")
        alice.is_active = True
        alice.time_rounding_enabled = True
        alice.time_rounding_minutes = 15
        alice.time_rounding_method = "nearest"
        alice.time_rounding_minimum_minutes = 15
        db.session.add(alice)
        settings = Settings.get_settings()
        settings.rounding_enforce_global = False
        settings.rounding_minutes = 1
        settings.rounding_method = "nearest"
        settings.rounding_minimum_minutes = 0
        db.session.commit()
    else:
        settings = Settings.get_settings()
        settings.rounding_minutes = 15
        settings.rounding_method = "boundary"
        settings.rounding_minimum_minutes = 15
        settings.rounding_enforce_global = True
        db.session.commit()

    report = load_export(FIXTURE_FOLDER, admin_user.id)
    assert report["ok"] is True

    expected_seconds = {
        "1": 4788,
        "2": 0,
        "3": 900,
        "4": 3600,
        "5": 7200,
        "6": 3600,
        "7": 90000,
        "8": 3600,
        "9": 7200,
    }
    for harvest_id, seconds in expected_seconds.items():
        assert _entry_for(harvest_id).duration_seconds == seconds

    entry_1 = _entry_for("1")
    assert entry_1.start_time == datetime(2024, 3, 4, 8, 0)
    assert entry_1.end_time == datetime(2024, 3, 4, 9, 19, 48)
    entry_3 = _entry_for("3")
    assert entry_3.start_time == datetime(2024, 9, 12, 13, 30)
    assert entry_3.end_time == datetime(2024, 9, 12, 13, 45)
    entry_7 = _entry_for("7")
    assert entry_7.start_time == datetime(2025, 4, 7, 0, 0)
    assert entry_7.end_time == datetime(2025, 4, 8, 1, 0)


def test_report_totals_uninvoiced_and_rate_differences(app, admin_user):
    report = load_export(FIXTURE_FOLDER, admin_user.id)

    assert report["hours_by_year"] == {
        "file": {2024: Decimal("1.58"), 2025: Decimal("32.0")},
        "database": {2024: Decimal("1.58"), 2025: Decimal("32")},
        "ok": True,
    }
    assert report["billable_amount_by_year"]["file"] == {
        2024: Decimal("146.30"),
        2025: Decimal("4435.00"),
    }
    assert report["billable_amount_by_year"]["database"] == {
        2024: Decimal("146.30"),
        2025: Decimal("4435.00"),
    }
    assert report["billable_amount_by_year"]["ok"] is True
    assert report["uninvoiced_billable_hours"] == {
        "file": Decimal("28.0"),
        "database": Decimal("28"),
        "ok": True,
    }
    assert report["ok"] is True

    differences = report["rate_differences"]
    assert differences["count"] == 0
    assert differences["money_difference"] == Decimal("0")
    assert differences["examples"] == []
    assert resolve_entry_rate(_entry_for("8")).rate == Decimal("150.00")
    assert resolve_entry_rate(_entry_for("9")).rate == Decimal("180.00")

    entry_8_data = _map("time_entry", "8").data
    entry_9_data = _map("time_entry", "9").data
    assert entry_8_data["billable_rate"] == "150.00"
    assert entry_8_data["cost_rate"] == "50.00"
    assert entry_8_data["rounded_hours"] == "1.0"
    assert entry_8_data["approval_status"] == "approved"
    assert entry_8_data["is_locked"] is False
    assert entry_8_data["invoice_id"] is None
    assert entry_8_data["started_time"] is None
    assert entry_8_data["ended_time"] is None
    assert entry_9_data["billable_rate"] == "180.00"
    assert entry_9_data["cost_rate"] == "60.00"
    assert entry_9_data["invoice_id"] == 902
    assert entry_9_data["is_locked"] is True

    task_project_data = _map("project", "403").data
    assert task_project_data["bill_by"] == "Tasks"
    assert [rate["hourly_rate"] for rate in task_project_data["task_rates"]] == ["150.00", "180.00"]
    assert all("cost_rate" not in rate for rate in task_project_data["task_rates"])


def test_second_run_is_idempotent_and_new_entry_loads_alone(app, admin_user, export_tmp):
    export_folder = _copy_export(export_tmp)
    first = load_export(export_folder, admin_user.id)
    assert first["created"]["time_entries"] == 9

    maps_before = {(row.kind, row.harvest_id): (row.id, row.local_id, row.data) for row in HarvestImportMap.query.all()}
    client_201 = db.session.get(Client, _map("client", "201").local_id)
    client_201.name = "Locally Renamed Client"
    db.session.commit()

    second = load_export(export_folder, admin_user.id)
    assert all(count == 0 for count in second["created"].values())
    assert second["already_there"] == {
        "users": 3,
        "clients": 2,
        "contacts": 2,
        "projects": 4,
        "tasks": 4,
        "rates": 3,
        "time_entries": 9,
        "expense_categories": 1,
        "expenses": 1,
        "invoices": 3,
        "payments": 1,
        "fees": 1,
    }
    assert second["skipped"]["time_entries"] == 1
    assert second["warnings"] == []
    assert second["ok"] is True

    maps_after = {(row.kind, row.harvest_id): (row.id, row.local_id, row.data) for row in HarvestImportMap.query.all()}
    assert maps_after == maps_before
    assert db.session.get(Client, client_201.id).name == "Locally Renamed Client"
    assert User.query.count() == 3
    assert Client.query.count() == 2
    assert Contact.query.count() == 2
    assert Project.query.count() == 4
    assert Task.query.count() == 4
    assert RateOverride.query.count() == 3
    assert TimeEntry.query.count() == 9

    entries_path = export_folder / "time_entries.json"
    entries = _read_json(entries_path)
    entries.append(
        {
            "id": 11,
            "spent_date": "2025-09-01",
            "user": {"id": 102, "name": "Alice Active"},
            "client": {"id": 201, "name": "Example Client"},
            "project": {"id": 401, "name": "Project Billing"},
            "task": {"id": 705, "name": "General Work"},
            "hours": 0.5,
            "rounded_hours": 0.5,
            "billable": True,
            "billable_rate": 110.0,
            "cost_rate": 40.0,
            "is_billed": False,
            "invoice": None,
            "is_running": False,
            "started_time": None,
            "ended_time": None,
            "approval_status": "approved",
            "is_locked": False,
            "notes": "Added later",
        }
    )
    _write_json(entries_path, entries)
    manifest_path = export_folder / "manifest.json"
    manifest = _read_json(manifest_path)
    manifest["resources"]["time_entries"]["count"] = 11
    _write_json(manifest_path, manifest)

    third = load_export(export_folder, admin_user.id)
    assert sum(third["created"].values()) == 1
    assert third["created"]["time_entries"] == 1
    assert third["already_there"]["time_entries"] == 9
    assert third["skipped"]["time_entries"] == 1
    assert third["ok"] is True
    assert third["hours_by_year"]["file"][2025] == Decimal("32.5")
    assert third["hours_by_year"]["database"][2025] == Decimal("32.5")
    assert TimeEntry.query.count() == 10
    entry_11 = _entry_for("11")
    assert entry_11.duration_seconds == 1800
    assert entry_11.notes == "Added later"


def test_unbilled_query_matches_harvest_unbilled_finished_entries(app, admin_user):
    load_export(FIXTURE_FOLDER, admin_user.id)

    entries = InvoiceTimeService.unbilled_query().all()
    harvest_ids = {
        HarvestImportMap.query.filter_by(kind="time_entry", local_id=entry.id).one().harvest_id for entry in entries
    }
    assert harvest_ids == {"2", "4", "6", "7", "8"}
    assert len(entries) == 5

    assert _entry_for("1").paid is True
    assert _entry_for("1").invoice_number == "INV-100"
    assert _entry_for("5").paid is True
    assert _entry_for("5").invoice_number == "INV-101"
    assert _entry_for("9").paid is True
    assert _entry_for("9").invoice_number == "INV-101"
    assert HarvestImportMap.query.filter_by(kind="time_entry", harvest_id="10").first() is None


def test_billed_entry_without_invoice_number_uses_harvest(app, admin_user, export_tmp):
    export_folder = _copy_export(export_tmp)
    entries_path = export_folder / "time_entries.json"
    entries = _read_json(entries_path)
    entries[0]["invoice"] = {"id": 901}
    entries[0].pop("invoice_number", None)
    _write_json(entries_path, entries)

    report = load_export(export_folder, admin_user.id)
    assert report["ok"] is True
    entry_1 = _entry_for("1")
    assert entry_1.paid is True
    assert entry_1.invoice_number == "Harvest"
    assert _map("time_entry", "1").data["invoice_id"] == 901
    assert entry_1.id not in {entry.id for entry in InvoiceTimeService.unbilled_query().all()}


def test_rate_windows_and_custom_assignment_rate(app, admin_user):
    load_export(FIXTURE_FOLDER, admin_user.id)

    project = db.session.get(Project, _map("project", "402").local_id)
    alice = User.query.filter_by(email="alice@example.com").one()
    local_admin = db.session.get(User, _map("user", "101").local_id)

    assert RateOverride.resolve_rate_with_source(project, alice.id, date(2024, 1, 1)) == (
        Decimal("100.00"),
        "user_override",
    )
    assert RateOverride.resolve_rate_with_source(project, alice.id, date(2025, 6, 30)) == (
        Decimal("100.00"),
        "user_override",
    )
    assert RateOverride.resolve_rate_with_source(project, alice.id, date(2025, 7, 1)) == (
        Decimal("125.00"),
        "user_override",
    )
    assert RateOverride.resolve_rate_with_source(project, alice.id, date(2025, 8, 22)) == (
        Decimal("125.00"),
        "user_override",
    )
    assert RateOverride.resolve_rate_with_source(project, local_admin.id, date(2025, 4, 7)) == (
        Decimal("140.00"),
        "user_override",
    )

    alice_windows = (
        RateOverride.query.filter_by(project_id=project.id, user_id=alice.id)
        .order_by(RateOverride.effective_from.asc())
        .all()
    )
    assert [(window.effective_from, window.effective_to) for window in alice_windows] == [
        (date(2024, 1, 1), date(2025, 6, 30)),
        (date(2025, 7, 1), None),
    ]
    for index, first in enumerate(alice_windows):
        for second in alice_windows[index + 1 :]:
            assert not RateOverride._ranges_overlap(
                first.effective_from,
                first.effective_to,
                second.effective_from,
                second.effective_to,
            )


def test_load_error_rolls_back_everything(app, admin_user, export_tmp):
    export_folder = _copy_export(export_tmp)
    entries_path = export_folder / "time_entries.json"
    entries = _read_json(entries_path)
    entries.append(
        {
            "id": 11,
            "spent_date": "2025-09-01",
            "user": {"id": 102},
            "client": {"id": 201},
            "project": {"id": 401},
            "task": {"id": 704, "name": "Internal Admin"},
            "hours": 1.0,
            "billable": True,
            "billable_rate": 110.0,
            "cost_rate": 40.0,
            "is_billed": False,
            "is_running": False,
            "started_time": "quarter past noon",
        }
    )
    _write_json(entries_path, entries)
    manifest_path = export_folder / "manifest.json"
    manifest = _read_json(manifest_path)
    manifest["resources"]["time_entries"]["count"] = 11
    _write_json(manifest_path, manifest)

    with pytest.raises(HarvestLoadError):
        load_export(export_folder, admin_user.id)

    assert User.query.count() == 1
    assert Client.query.count() == 0
    assert Contact.query.count() == 0
    assert Project.query.count() == 0
    assert Task.query.count() == 0
    assert RateOverride.query.count() == 0
    assert TimeEntry.query.count() == 0
    assert HarvestImportMap.query.count() == 0


def test_dry_run_returns_report_and_writes_nothing(app, admin_user):
    report = load_export(FIXTURE_FOLDER, admin_user.id, dry_run=True)

    assert report["dry_run"] is True
    assert report["ok"] is True
    assert report["saved"] is False
    assert report["created"]["time_entries"] == 9
    assert report["hours_by_year"]["file"][2024] == Decimal("1.58")
    assert report["hours_by_year"]["database"][2024] == Decimal("1.58")
    assert User.query.count() == 1
    assert Client.query.count() == 0
    assert Contact.query.count() == 0
    assert Project.query.count() == 0
    assert Task.query.count() == 0
    assert RateOverride.query.count() == 0
    assert TimeEntry.query.count() == 0
    assert HarvestImportMap.query.count() == 0


@pytest.mark.parametrize(
    ("field", "value", "message"),
    [
        ("complete", False, "incomplete"),
        ("format", 2, "Unsupported Harvest export format"),
        ("format", True, "Unsupported Harvest export format"),
    ],
)
def test_manifest_must_be_complete_and_supported(app, admin_user, export_tmp, field, value, message):
    export_folder = _copy_export(export_tmp)
    manifest_path = export_folder / "manifest.json"
    manifest = _read_json(manifest_path)
    manifest[field] = value
    _write_json(manifest_path, manifest)

    with pytest.raises(HarvestLoadError, match=message):
        load_export(export_folder, admin_user.id)
    assert HarvestImportMap.query.count() == 0


def test_cli_fetch_errors_without_environment(runner, export_tmp, monkeypatch):
    monkeypatch.delenv("HARVEST_ACCOUNT_ID", raising=False)
    monkeypatch.delenv("HARVEST_TOKEN", raising=False)
    destination = export_tmp / "fetch"

    result = runner.invoke(args=["harvest-fetch", "--out", str(destination)])

    assert result.exit_code != 0
    assert "HARVEST_ACCOUNT_ID" in result.output
    assert "HARVEST_TOKEN" in result.output
    assert not destination.exists()


def test_cli_load_dry_run_writes_report_and_rolls_back(app, admin_user, runner, export_tmp):
    report_path = export_tmp / "report.json"

    result = runner.invoke(
        args=[
            "harvest-load",
            "--from",
            str(FIXTURE_FOLDER),
            "--admin",
            "admin",
            "--dry-run",
            "--report",
            str(report_path),
        ]
    )

    assert result.exit_code == 0, result.output
    assert "Harvest dry run: ok" in result.output
    assert (
        '2 people were created; each must use "forgot password" or get a password from an admin. '
        "Email notices are off for new people until they turn them on."
    ) in result.output
    assert report_path.exists()
    serialized = _read_json(report_path)
    assert serialized["dry_run"] is True
    assert serialized["ok"] is True
    assert serialized["created"]["time_entries"] == 9
    assert HarvestImportMap.query.count() == 0
    assert TimeEntry.query.count() == 0


def test_cli_load_exits_one_when_report_is_not_ok(app, admin_user, runner, export_tmp):
    export_folder = _copy_export(export_tmp)
    users_path = export_folder / "users.json"
    users = _read_json(users_path)
    users = [row for row in users if row["id"] != 102]
    _write_json(users_path, users)
    manifest_path = export_folder / "manifest.json"
    manifest = _read_json(manifest_path)
    manifest["resources"]["users"]["count"] = len(users)
    _write_json(manifest_path, manifest)
    report_path = export_tmp / "not-ok.json"

    result = runner.invoke(
        args=[
            "harvest-load",
            "--from",
            str(export_folder),
            "--admin",
            "admin",
            "--dry-run",
            "--report",
            str(report_path),
        ]
    )

    assert result.exit_code == 1
    assert "Harvest dry run: not ok" in result.output
    serialized = _read_json(report_path)
    assert serialized["ok"] is False
    assert serialized["saved"] is False
    assert "Nothing was saved." in result.output
    assert TimeEntry.query.count() == 0
    assert HarvestImportMap.query.count() == 0


def test_rates_use_amount_and_dates_and_default_fallback(app, admin_user, export_tmp):
    export_folder = _copy_export(export_tmp)
    rates_path = export_folder / "billable_rates.json"
    rates = _read_json(rates_path)
    alice_rate = next(row for row in rates if row["id"] == 1001)
    alice_rate["amount"] = 99.25
    alice_rate.pop("start_date")
    admin_rate = next(row for row in rates if row["id"] == 1003)
    admin_rate["start_date"] = None
    admin_rate["end_date"] = None
    rates = [row for row in rates if row["id"] != 1004]
    _write_json(rates_path, rates)

    manifest_path = export_folder / "manifest.json"
    manifest = _read_json(manifest_path)
    manifest["resources"]["billable_rates"]["count"] = len(rates)

    assignments_path = export_folder / "user_assignments.json"
    assignments = _read_json(assignments_path)
    admin_assignment = next(row for row in assignments if row["id"] == 502)
    admin_assignment["use_default_rates"] = True
    admin_assignment["hourly_rate"] = None
    assignments.append(
        {
            "id": 503,
            "project": {"id": 402, "name": "People Billing"},
            "user": {"id": 103, "name": "Bob Inactive"},
            "is_active": True,
            "is_project_manager": False,
            "use_default_rates": True,
            "hourly_rate": None,
            "budget": 250.00,
        }
    )
    _write_json(assignments_path, assignments)
    manifest["resources"]["user_assignments"]["count"] = len(assignments)
    _write_json(manifest_path, manifest)

    report = load_export(export_folder, admin_user.id)
    assert report["ok"] is True
    assert report["saved"] is True

    project = db.session.get(Project, _map("project", "402").local_id)
    alice = User.query.filter_by(email="alice@example.com").one()
    local_admin = db.session.get(User, _map("user", "101").local_id)
    bob = User.query.filter_by(email="bob@example.com").one()

    assert RateOverride.resolve_rate_with_source(project, alice.id, date(1900, 1, 1)) == (
        Decimal("99.25"),
        "user_override",
    )
    assert RateOverride.resolve_rate_with_source(project, local_admin.id, date(1900, 1, 1)) == (
        Decimal("150.00"),
        "user_override",
    )
    assert RateOverride.resolve_rate_with_source(project, bob.id, date(1900, 1, 1)) == (
        Decimal("75.00"),
        "user_override",
    )

    alice_override = RateOverride.query.filter_by(
        project_id=project.id,
        user_id=alice.id,
        hourly_rate=Decimal("99.25"),
    ).one()
    assert alice_override.effective_from is None
    assert alice_override.effective_to == date(2025, 6, 30)

    admin_override = RateOverride.query.filter_by(
        project_id=project.id,
        user_id=local_admin.id,
        hourly_rate=Decimal("150.00"),
    ).one()
    assert admin_override.effective_from is None
    assert admin_override.effective_to is None

    bob_override = RateOverride.query.filter_by(
        project_id=project.id,
        user_id=bob.id,
        hourly_rate=Decimal("75.00"),
    ).one()
    assert bob_override.effective_from is None
    assert bob_override.effective_to is None

    assert _map("rate_override", "402:102:1001").data == {
        "amount": "99.25",
        "start_date": None,
        "end_date": "2025-06-30",
    }
    assert _map("rate_override", "402:103:default").data == {
        "amount": "75.00",
        "start_date": None,
        "end_date": None,
    }


def test_created_users_cannot_set_initial_password_at_login(app, admin_user, client):
    admin_hash = admin_user.password_hash
    report = load_export(FIXTURE_FOLDER, admin_user.id)
    assert report["saved"] is True

    alice = User.query.filter_by(email="alice@example.com").one()
    assert alice.has_password is True
    hash_before = alice.password_hash

    db.session.expire_all()
    local_admin = db.session.get(User, admin_user.id)
    assert local_admin.password_hash == admin_hash
    assert local_admin.check_password("password123")

    response = client.post(
        "/login",
        data={"username": alice.username, "password": "new-password-123"},
    )
    assert response.status_code == 200
    assert "Invalid username or password" in response.get_data(as_text=True)

    db.session.expire_all()
    alice = db.session.get(User, alice.id)
    assert alice.password_hash == hash_before
    assert not alice.check_password("new-password-123")
    with client.session_transaction() as session:
        assert "_user_id" not in session
    assert "new-password-123" not in str(report)


def test_rate_differences_read_database_rounding(app, admin_user, export_tmp):
    export_folder = _copy_export(export_tmp)
    rates_path = export_folder / "billable_rates.json"
    rates = _read_json(rates_path)
    next(row for row in rates if row["id"] == 1001)["amount"] = 99.995
    _write_json(rates_path, rates)

    entries_path = export_folder / "time_entries.json"
    entries = _read_json(entries_path)
    next(row for row in entries if row["id"] == 4)["billable_rate"] = 120.00
    _write_json(entries_path, entries)

    first = load_export(export_folder, admin_user.id)
    assert first["ok"] is True
    entry_4 = _entry_for("4")
    db.session.query(TimeEntry).filter(TimeEntry.id == entry_4.id).update(
        {"billable_rate": None}, synchronize_session=False
    )
    db.session.commit()
    db.session.expire_all()

    report = load_export(export_folder, admin_user.id)
    assert report["ok"] is True

    alice = User.query.filter_by(email="alice@example.com").one()
    project = db.session.get(Project, _map("project", "402").local_id)
    stored = RateOverride.query.filter_by(
        project_id=project.id,
        user_id=alice.id,
        effective_from=date(2024, 1, 1),
    ).one()
    assert stored.hourly_rate == Decimal("100.00")

    example = next(item for item in report["rate_differences"]["examples"] if item["harvest_entry_id"] == 4)
    assert example["hours"] == Decimal("1.0")
    assert example["harvest_rate"] == Decimal("120.00")
    assert example["local_rate"] == Decimal("100.00")
    assert example["rate_difference"] == Decimal("-20.00")
    assert example["money_difference"] == Decimal("-20.00")
    assert all(item["local_rate"] != Decimal("99.995") for item in report["rate_differences"]["examples"])


def test_harvest_rates_are_saved_and_missing_rates_stay_null(app, admin_user, export_tmp, capsys):
    export_folder = _copy_export(export_tmp)
    entries_path = export_folder / "time_entries.json"
    entries = _read_json(entries_path)
    next(row for row in entries if row["id"] == 4)["billable_rate"] = None
    _write_json(entries_path, entries)

    report = load_export(export_folder, admin_user.id)
    assert report["ok"] is True

    expected_rates = {
        "1": Decimal("110.00"),
        "2": Decimal("110.00"),
        "5": Decimal("100.00"),
        "6": Decimal("125.00"),
        "7": Decimal("140.00"),
        "8": Decimal("150.00"),
        "9": Decimal("180.00"),
    }
    for harvest_id, expected in expected_rates.items():
        stored = _entry_for(harvest_id).billable_rate
        assert isinstance(stored, Decimal)
        assert stored == expected

    entry_4 = _entry_for("4")
    assert entry_4.billable_rate is None
    assert _entry_for("3").billable_rate is None
    assert _map("time_entry", "4").data["billable_rate"] is None
    live_rate = resolve_entry_rate(entry_4)
    assert live_rate.found is True
    assert live_rate.rate == Decimal("100.00")
    assert report["unbilled_at_wrong_rate"] == [
        {
            "name": "People Billing",
            "hours": Decimal("1.0"),
            "harvest_value": Decimal("0"),
            "local_value": Decimal("100.00"),
        }
    ]

    _print_summary(report)
    lines = capsys.readouterr().out.splitlines()
    assert "CHECK BEFORE YOU BILL:" in lines
    start = lines.index("CHECK BEFORE YOU BILL:")
    end = next(index for index, line in enumerate(lines) if index > start and line.startswith("Total difference:"))
    check_lines = lines[start + 1 : end]
    assert any("People Billing" in line and "Harvest 0.00" in line and "here 100.00" in line for line in check_lines)
    assert all("Task Billing" not in line for line in check_lines)


def test_more_than_four_decimal_harvest_rate_keeps_full_value_in_map_and_warns(app, admin_user, export_tmp):
    export_folder = _copy_export(export_tmp)
    entries_path = export_folder / "time_entries.json"
    entries = _read_json(entries_path)
    next(row for row in entries if row["id"] == 8)["billable_rate"] = 150.12345
    _write_json(entries_path, entries)

    report = load_export(export_folder, admin_user.id)
    assert report["ok"] is True

    entry_8 = _entry_for("8")
    assert isinstance(entry_8.billable_rate, Decimal)
    assert entry_8.billable_rate == Decimal("150.1235")
    assert _map("time_entry", "8").data["billable_rate"] == "150.12345"
    assert resolve_entry_rate(entry_8).rate == Decimal("150.12")

    precision_warnings = [warning for warning in report["warnings"] if "more than 4 decimals" in warning]
    assert len(precision_warnings) == 1
    assert "1 Harvest time entry" in precision_warnings[0]
    assert "First Harvest ids: 8." in precision_warnings[0]
    assert report["unbilled_at_wrong_rate"] == [
        {
            "name": "Task Billing",
            "hours": Decimal("1.0"),
            "harvest_value": Decimal("150.12345"),
            "local_value": Decimal("150.12"),
        }
    ]


def test_two_entries_with_more_than_four_decimal_rates_give_one_warning(app, admin_user, export_tmp):
    export_folder = _copy_export(export_tmp)
    entries_path = export_folder / "time_entries.json"
    entries = _read_json(entries_path)
    next(row for row in entries if row["id"] == 8)["billable_rate"] = 150.12345
    next(row for row in entries if row["id"] == 9)["billable_rate"] = 180.98765
    _write_json(entries_path, entries)

    report = load_export(export_folder, admin_user.id)
    assert report["ok"] is True

    assert _entry_for("8").billable_rate == Decimal("150.1235")
    assert _entry_for("9").billable_rate == Decimal("180.9877")
    assert _map("time_entry", "8").data["billable_rate"] == "150.12345"
    assert _map("time_entry", "9").data["billable_rate"] == "180.98765"

    precision_warnings = [warning for warning in report["warnings"] if "more than 4 decimals" in warning]
    assert len(precision_warnings) == 1
    assert "2 Harvest time entries" in precision_warnings[0]
    assert "First Harvest ids: 8, 9." in precision_warnings[0]


def test_rounded_hours_warning_is_one_per_account_and_loads_exact_hours(app, admin_user, export_tmp):
    export_folder = _copy_export(export_tmp)
    entries_path = export_folder / "time_entries.json"
    entries = _read_json(entries_path)
    for entry_id, hours in ((4, 0.2501), (6, 0.2502)):
        entry = next(row for row in entries if row["id"] == entry_id)
        entry["hours"] = hours
        entry["hours_without_timer"] = hours
        entry["rounded_hours"] = 0.25
    next(row for row in entries if row["id"] == 1)["rounded_hours"] = 0.0
    next(row for row in entries if row["id"] == 3)["rounded_hours"] = 0.0
    _write_json(entries_path, entries)

    report = load_export(export_folder, admin_user.id)
    assert report["ok"] is True
    assert _entry_for("4").duration_seconds == 900
    assert _entry_for("6").duration_seconds == 901

    rounded_warnings = [warning for warning in report["warnings"] if "rounded hours" in warning]
    assert len(rounded_warnings) == 1
    warning = rounded_warnings[0]
    assert "2 billable, unbilled time entries" in warning
    assert "exact total 0.5003 hours" in warning
    assert "rounded total 0.5 hours" in warning
    assert "a new bill here uses the unrounded hours" in warning


def test_second_load_of_pre_change_export_leaves_existing_entries_alone(app, admin_user, export_tmp):
    export_folder = _copy_export(export_tmp)
    first = load_export(export_folder, admin_user.id)
    assert first["saved"] is True

    db.session.query(TimeEntry).update({"billable_rate": None}, synchronize_session=False)
    db.session.commit()
    db.session.expire_all()
    entry_4_before = _entry_for("4")
    assert entry_4_before.billable_rate is None
    assert entry_4_before.duration_seconds == 3600
    assert entry_4_before.notes == "Work before the mid-year rate change"

    entries_path = export_folder / "time_entries.json"
    entries = _read_json(entries_path)
    entry_4_row = next(row for row in entries if row["id"] == 4)
    entry_4_row["billable_rate"] = 999.00
    entry_4_row["notes"] = "Changed in Harvest after the first load"
    new_entry = dict(entry_4_row)
    new_entry.update(
        {
            "id": 11,
            "spent_date": "2025-09-01",
            "hours": 0.5,
            "hours_without_timer": 0.5,
            "rounded_hours": 0.5,
            "billable_rate": 140.00,
            "notes": "Added after the first load",
            "is_billed": False,
            "invoice": None,
            "is_running": False,
            "started_time": None,
            "ended_time": None,
        }
    )
    entries.append(new_entry)
    _write_json(entries_path, entries)
    manifest_path = export_folder / "manifest.json"
    manifest = _read_json(manifest_path)
    manifest["resources"]["time_entries"]["count"] = len(entries)
    _write_json(manifest_path, manifest)

    second = load_export(export_folder, admin_user.id)
    assert second["ok"] is True
    assert second["created"]["time_entries"] == 1
    assert second["already_there"]["time_entries"] == 9
    entry_4_after = _entry_for("4")
    assert entry_4_after.billable_rate is None
    assert entry_4_after.duration_seconds == 3600
    assert entry_4_after.notes == "Work before the mid-year rate change"
    assert _map("time_entry", "4").data["billable_rate"] == "100.00"
    assert _entry_for("11").billable_rate == Decimal("140.00")


def test_hours_tolerance_is_per_entry_and_not_more_than_half_a_second(app, admin_user, export_tmp):
    export_folder = _copy_export(export_tmp)
    entries_path = export_folder / "time_entries.json"
    entries = _read_json(entries_path)
    for entry_id in (4, 6):
        entry = next(row for row in entries if row["id"] == entry_id)
        entry["hours"] = 0.2501
        entry["hours_without_timer"] = 0.2501
        entry["rounded_hours"] = 0.25
    _write_json(entries_path, entries)

    report = load_export(export_folder, admin_user.id)
    assert report["ok"] is True
    assert report["saved"] is True
    assert report["hours_by_year"]["file"][2025] == Decimal("30.5002")
    assert report["hours_by_year"]["database"][2025] == Decimal("30.5")
    assert report["hours_differing_years"] == []
    assert _entry_for("4").duration_seconds == 900
    assert _entry_for("6").duration_seconds == 900

    entry_4 = _entry_for("4")
    entry_4.duration_seconds = 899
    db.session.commit()

    second = load_export(export_folder, admin_user.id)
    assert second["ok"] is False
    assert second["saved"] is False
    assert second["hours_by_year"]["ok"] is False
    assert second["hours_differing_years"] == [2025]


def test_changed_hours_roll_back_new_rows_and_cli_explains(app, admin_user, runner, export_tmp):
    export_folder = _copy_export(export_tmp)
    first = load_export(export_folder, admin_user.id)
    assert first["saved"] is True

    entries_path = export_folder / "time_entries.json"
    entries = _read_json(entries_path)
    entry_4 = next(row for row in entries if row["id"] == 4)
    entry_4["hours"] = 2.0
    new_entry = dict(entry_4)
    new_entry.update(
        {
            "id": 11,
            "spent_date": "2025-09-01",
            "hours": 0.5,
            "hours_without_timer": 0.5,
            "rounded_hours": 0.5,
            "notes": "Added after earlier load",
            "is_billed": False,
            "invoice": None,
            "is_running": False,
            "started_time": None,
            "ended_time": None,
        }
    )
    entries.append(new_entry)
    _write_json(entries_path, entries)

    manifest_path = export_folder / "manifest.json"
    manifest = _read_json(manifest_path)
    manifest["resources"]["time_entries"]["count"] = len(entries)
    _write_json(manifest_path, manifest)

    report_path = export_tmp / "changed-hours-report.json"
    result = runner.invoke(
        args=[
            "harvest-load",
            "--from",
            str(export_folder),
            "--admin",
            "admin",
            "--report",
            str(report_path),
        ]
    )

    assert result.exit_code == 1
    assert "Harvest load: not ok" in result.output
    assert "Nothing was saved." in result.output
    assert "Hours differ for 2025." in result.output
    assert "Hours were billed or changed in Harvest after an earlier load, so load into an empty copy." in result.output

    serialized = _read_json(report_path)
    assert serialized["ok"] is False
    assert serialized["saved"] is False
    assert serialized["hours_differing_years"] == [2025]
    assert serialized["created"]["time_entries"] == 1
    assert TimeEntry.query.count() == 9
    assert HarvestImportMap.query.filter_by(kind="time_entry", harvest_id="11").first() is None
    assert _entry_for("4").duration_seconds == 3600


def test_skipped_non_running_entry_fails_report_and_rolls_back(app, admin_user, export_tmp):
    export_folder = _copy_export(export_tmp)
    entries_path = export_folder / "time_entries.json"
    entries = _read_json(entries_path)
    skipped_entry = dict(next(row for row in entries if row["id"] == 4))
    skipped_entry.update(
        {
            "id": 11,
            "spent_date": "2025-09-01",
            "user": {"id": 999, "name": "Missing Person"},
            "user_assignment": None,
            "hours": 0.0,
            "hours_without_timer": 0.0,
            "rounded_hours": 0.0,
            "notes": "Missing user",
            "is_billed": False,
            "invoice": None,
            "is_running": False,
            "billable": False,
            "billable_rate": None,
            "cost_rate": None,
            "started_time": None,
            "ended_time": None,
        }
    )
    entries.append(skipped_entry)
    _write_json(entries_path, entries)

    manifest_path = export_folder / "manifest.json"
    manifest = _read_json(manifest_path)
    manifest["resources"]["time_entries"]["count"] = len(entries)
    _write_json(manifest_path, manifest)

    report = load_export(export_folder, admin_user.id)
    assert report["ok"] is False
    assert report["saved"] is False
    assert report["hours_by_year"]["ok"] is True
    assert report["uninvoiced_billable_hours"]["ok"] is True
    assert report["skipped"]["time_entries"] == 2
    assert len(report["running_timers"]) == 1
    assert User.query.count() == 1
    assert TimeEntry.query.count() == 0
    assert HarvestImportMap.query.count() == 0


def test_cli_load_rejects_non_admin_flag_user(app, admin_user, user, runner):
    result = runner.invoke(
        args=[
            "harvest-load",
            "--from",
            str(FIXTURE_FOLDER),
            "--admin",
            "testuser",
        ]
    )

    assert result.exit_code != 0
    assert "is not an admin" in result.output
    assert User.query.count() == 2
    assert TimeEntry.query.count() == 0
    assert HarvestImportMap.query.count() == 0


def test_skipped_rates_and_contacts_are_warnings_only(app, admin_user, export_tmp):
    export_folder = _copy_export(export_tmp)
    contacts_path = export_folder / "contacts.json"
    contacts = _read_json(contacts_path)
    next(row for row in contacts if row["id"] == 302)["client"] = {"id": 999, "name": "Missing Client"}
    _write_json(contacts_path, contacts)

    assignments_path = export_folder / "user_assignments.json"
    assignments = _read_json(assignments_path)
    assignments.append(
        {
            "id": 503,
            "project": {"id": 402, "name": "People Billing"},
            "user": {"id": 999, "name": "Missing Person"},
            "is_active": True,
            "is_project_manager": False,
            "use_default_rates": False,
            "hourly_rate": 100.00,
            "budget": 0.00,
        }
    )
    _write_json(assignments_path, assignments)

    manifest_path = export_folder / "manifest.json"
    manifest = _read_json(manifest_path)
    manifest["resources"]["user_assignments"]["count"] = len(assignments)
    _write_json(manifest_path, manifest)

    report = load_export(export_folder, admin_user.id)
    assert report["ok"] is True
    assert report["saved"] is True
    assert report["skipped"]["contacts"] == 1
    assert report["skipped"]["rates"] == 1
    assert any("contact 302" in warning for warning in report["warnings"])
    assert any("project 402" in warning for warning in report["warnings"])
    assert TimeEntry.query.count() == 9


def test_dry_run_without_settings_does_not_commit_imported_rows(app, admin_user):
    Settings.query.delete()
    db.session.commit()
    assert Settings.query.count() == 0

    report = load_export(FIXTURE_FOLDER, admin_user.id, dry_run=True)

    assert report["ok"] is True
    assert Settings.query.count() == 1
    assert User.query.count() == 1
    for model in (
        Client,
        Contact,
        Project,
        Task,
        RateOverride,
        TimeEntry,
        ExpenseCategory,
        Expense,
        Invoice,
        Payment,
        ReminderPolicy,
        HarvestImportMap,
    ):
        assert model.query.count() == 0


def test_commit_inside_step_raises_harvest_load_error(app, admin_user, monkeypatch):
    from app.services.harvest_move import load as load_module

    def committing_step(context):
        db.session.add(Client(name="Must not be saved"))
        db.session.flush()
        db.session.commit()

    monkeypatch.setattr(load_module, "_load_users", committing_step)

    with pytest.raises(HarvestLoadError, match="tried to save"):
        load_export(FIXTURE_FOLDER, admin_user.id, dry_run=True)
    assert Client.query.filter_by(name="Must not be saved").count() == 0


def test_harvest_task_prices_are_saved_and_money_report_agrees_with_harvest(app, admin_user, capsys):
    report = load_export(FIXTURE_FOLDER, admin_user.id)

    assert report["ok"] is True
    assert report["rate_differences"]["count"] == 0
    assert report["rate_differences"]["examples"] == []
    assert report["unbilled_at_wrong_rate"] == []
    assert not any("bills by tasks" in warning or "per-task rates" in warning for warning in report["warnings"])
    entry_8 = _entry_for("8")
    entry_9 = _entry_for("9")
    assert resolve_configured_entry_rate(entry_8).found is True
    assert resolve_configured_entry_rate(entry_8).rate == Decimal("150.00")
    assert resolve_configured_entry_rate(entry_9).found is True
    assert resolve_configured_entry_rate(entry_9).rate == Decimal("180.00")
    assert resolve_entry_rate(entry_8).rate == Decimal("150.00")
    assert resolve_entry_rate(entry_9).rate == Decimal("180.00")
    assert db.session.get(Task, entry_8.task_id).hourly_rate == Decimal("150.00")
    assert db.session.get(Task, entry_9.task_id).hourly_rate == Decimal("180.00")

    _print_summary(report)
    output = capsys.readouterr().out
    assert "CHECK BEFORE YOU BILL:" not in output
    assert "Rate differences: 0" in output
    assert "bills by tasks in Harvest" not in output
    assert "per-task rates" not in output


def test_started_time_accepts_24_hour_and_single_digit_hours(app, admin_user, export_tmp):
    export_folder = _copy_export(export_tmp)
    entries_path = export_folder / "time_entries.json"
    entries = _read_json(entries_path)
    next(row for row in entries if row["id"] == 1)["started_time"] = "13:00"
    next(row for row in entries if row["id"] == 3)["started_time"] = "9:05"
    _write_json(entries_path, entries)

    report = load_export(export_folder, admin_user.id)

    assert report["ok"] is True
    assert _entry_for("1").start_time == datetime(2024, 3, 4, 13, 0)
    assert _entry_for("3").start_time == datetime(2024, 9, 12, 9, 5)


def test_cli_good_load_reports_bill_pdfs_and_keep_folder(app, admin_user, runner, export_tmp):
    export_folder = _copy_export(export_tmp)
    pdf_path = export_folder / "files" / "invoices" / "903.pdf"
    pdf_path.parent.mkdir(parents=True, exist_ok=True)
    pdf_path.write_bytes(b"%PDF-1.4")
    _write_json(
        export_folder / "files.json",
        {
            "invoice_pdfs": {"903": {"path": "files/invoices/903.pdf", "error": None}},
            "receipts": {},
            "complete": True,
        },
    )

    result = runner.invoke(
        args=[
            "harvest-load",
            "--from",
            str(export_folder),
            "--admin",
            "admin",
        ]
    )

    assert result.exit_code == 0, result.output
    assert "Bill PDFs in export folder: 1." in result.output
    assert "Keep that folder in a safe, private place" in result.output
    assert "the old bill PDFs are only there" in result.output


def test_later_run_omits_created_users_notice_and_cli_shows_already_there(app, admin_user, runner, export_tmp):
    export_folder = _copy_export(export_tmp)
    first = load_export(export_folder, admin_user.id)
    assert first["created_users_notice"]

    second = load_export(export_folder, admin_user.id)
    assert "created_users_notice" not in second

    result = runner.invoke(
        args=[
            "harvest-load",
            "--from",
            str(export_folder),
            "--admin",
            "admin",
        ]
    )

    assert result.exit_code == 0, result.output
    assert "Already there: users 3" in result.output
    assert "people were created" not in result.output


def test_harvest_move_guide_documents_scope_files_and_export_folder():
    guide = (Path(__file__).parents[1] / "docs" / "IMPORT_EXPORT_GUIDE.md").read_text(encoding="utf-8")
    section = guide.split("### Harvest Move-In", 1)[1].split("\n---", 1)[0]
    for phrase in (
        "Moved:** people, clients, contacts, projects, tasks, rates, hours, bills, payments, expenses and receipts",
        "Task prices for Harvest projects that bill by task are saved on each task",
        "Not moved:** time off, estimates, retainer balances, monthly budgets",
        "harvest-fetch --files-only",
        "Do not edit an old bill",
        "Keep the export folder in a safe, private place",
        "old bill PDFs are only there",
        "nothing already loaded is updated",
        "Moved hours keep Harvest's price even if the project price changes later",
        "The same holds when a task's price changes",
        "New hours still use this app's price settings",
        "person override for the date, task price, project override for the date, project price, then client price",
        "Harvest task prices are rounded to 2 decimals; if that changes a price, the load adds one warning with the count",
        "loads the exact hours",
        "uses the unrounded hours",
        "more than 2 decimals",
    ):
        assert phrase in section


def test_harvest_load_saves_task_rates_only_for_by_task_projects(app, admin_user, export_tmp):
    export_folder = _copy_export(export_tmp)
    assignments_path = export_folder / "task_assignments.json"
    assignments = _read_json(assignments_path)
    assignments.extend(
        [
            {
                "id": 603,
                "project": {"id": 401, "name": "Project Billing"},
                "task": {"id": 704, "name": "Internal Admin"},
                "is_active": True,
                "billable": True,
                "hourly_rate": 88.88,
                "budget": None,
            },
            {
                "id": 604,
                "project": {"id": 402, "name": "People Billing"},
                "task": {"id": 701, "name": "Design"},
                "is_active": True,
                "billable": True,
                "hourly_rate": 77.77,
                "budget": None,
            },
        ]
    )
    _write_json(assignments_path, assignments)
    manifest_path = export_folder / "manifest.json"
    manifest = _read_json(manifest_path)
    manifest["resources"]["task_assignments"]["count"] = len(assignments)
    _write_json(manifest_path, manifest)

    report = load_export(export_folder, admin_user.id)

    assert report["ok"] is True
    assert report["rate_differences"]["count"] == 0
    tasks = {
        map_row.harvest_id: db.session.get(Task, map_row.local_id)
        for map_row in HarvestImportMap.query.filter_by(kind="project_task").all()
    }
    assert tasks["403:701"].hourly_rate == Decimal("150.00")
    assert tasks["403:702"].hourly_rate == Decimal("180.00")
    assert tasks["401:704"].hourly_rate is None
    assert tasks["401:705"].hourly_rate is None
    assert tasks["402:701"].hourly_rate is None
    assert _map("project", "401").data["bill_by"] == "Project"
    assert _map("project", "402").data["bill_by"] == "People"
    assert _map("project", "403").data["bill_by"] == "Tasks"


def test_harvest_task_rate_rounding_warns_once_with_count(app, admin_user, export_tmp):
    export_folder = _copy_export(export_tmp)
    assignments_path = export_folder / "task_assignments.json"
    assignments = _read_json(assignments_path)
    next(row for row in assignments if row["id"] == 601)["hourly_rate"] = 150.005
    next(row for row in assignments if row["id"] == 602)["hourly_rate"] = 180.004
    _write_json(assignments_path, assignments)

    report = load_export(export_folder, admin_user.id)

    assert report["ok"] is True
    assert report["rate_differences"]["count"] == 0
    assert report["billable_amount_by_year"]["ok"] is True
    tasks = {
        map_row.harvest_id: db.session.get(Task, map_row.local_id)
        for map_row in HarvestImportMap.query.filter_by(kind="project_task").all()
    }
    assert tasks["403:701"].hourly_rate == Decimal("150.01")
    assert tasks["403:702"].hourly_rate == Decimal("180.00")
    rounding_warnings = [w for w in report["warnings"] if "task assignment hourly rates were rounded" in w]
    assert len(rounding_warnings) == 1
    assert rounding_warnings[0].startswith("2 Harvest task assignment hourly rates were rounded to 2 decimals")


def test_harvest_later_load_does_not_update_loaded_task_rates(app, admin_user, export_tmp):
    export_folder = _copy_export(export_tmp)
    first = load_export(export_folder, admin_user.id)
    assert first["ok"] is True
    task_id = _map("project_task", "403:701").local_id
    assert db.session.get(Task, task_id).hourly_rate == Decimal("150.00")

    assignments_path = export_folder / "task_assignments.json"
    assignments = _read_json(assignments_path)
    next(row for row in assignments if row["id"] == 601)["hourly_rate"] = 200.00
    _write_json(assignments_path, assignments)

    second = load_export(export_folder, admin_user.id)

    assert second["ok"] is True
    assert second["created"]["tasks"] == 0
    assert second["already_there"]["tasks"] == 4
    assert second["warnings"] == []
    assert db.session.get(Task, task_id).hourly_rate == Decimal("150.00")


def test_harvest_load_fills_cost_rates_and_keeps_entry_costs(app, admin_user, export_tmp):
    export_folder = _copy_export(export_tmp)
    entries_path = export_folder / "time_entries.json"
    entries = _read_json(entries_path)
    next(row for row in entries if row["id"] == 3)["cost_rate"] = None
    next(row for row in entries if row["id"] == 7)["cost_rate"] = 50.12345
    _write_json(entries_path, entries)

    first = load_export(export_folder, admin_user.id)
    assert first["ok"] is True
    assert first["saved"] is True

    alice_id = _map("user", "102").local_id
    bob_id = _map("user", "103").local_id
    rows = UserCostRate.query.order_by(UserCostRate.user_id).all()
    assert len(rows) == 3
    assert {(row.user_id, row.start_date, row.cost_rate) for row in rows} == {
        (alice_id, date(2024, 1, 1), Decimal("40.0000")),
        (bob_id, date(2024, 1, 1), Decimal("30.0000")),
        (_map("user", "101").local_id, date(2024, 1, 1), Decimal("50.0000")),
    }
    assert _entry_for("4").cost_rate == Decimal("40.0000")
    assert _entry_for("3").cost_rate is None
    assert _entry_for("7").cost_rate == Decimal("50.1235")

    second = load_export(export_folder, admin_user.id)
    assert second["ok"] is True
    assert second["created"]["time_entries"] == 0
    assert UserCostRate.query.count() == 3
