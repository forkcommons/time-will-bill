"""Saved billable rates on time entries.

Covers the session writer, the invoice reader, the owner actions, the task-move
path, the CLI and the migration.
"""

import glob
import importlib.util
import os
import tempfile
import uuid
from datetime import date, datetime, timedelta
from decimal import Decimal

import pytest
import sqlalchemy as sa
from alembic.migration import MigrationContext
from alembic.operations import Operations
from sqlalchemy import event

from app import db
from app.models import Client, Invoice, InvoiceTimeLink, Project, RateOverride, Task, TimeEntry, User
from app.routes.tasks import _move_task_time_entries
from app.services.entry_rate_service import fill_missing_rates, reprice_unbilled, save_rates_before_flush
from app.services.time_tracking_service import TimeTrackingService
from app.utils.invoice_time_entry_items import build_time_entry_lines, resolve_entry_rate

pytestmark = [pytest.mark.unit, pytest.mark.database]

START = datetime(2026, 3, 10, 9, 0)


def _project(client, user, name="Other Project", rate=Decimal("90.00")):
    project = Project(
        name=name,
        client_id=client.id,
        billable=True,
        hourly_rate=rate,
        created_by=user.id,
    )
    project.status = "active"
    db.session.add(project)
    db.session.flush()
    return project


def _entry(
    user,
    *,
    project=None,
    client=None,
    start=START,
    hours=1,
    billable=True,
    paid=False,
    billable_rate=None,
    task_id=None,
):
    entry = TimeEntry(
        user_id=user.id,
        project_id=project.id if project is not None else None,
        client_id=client.id if client is not None else None,
        task_id=task_id,
        start_time=start,
        end_time=start + timedelta(hours=hours) if hours is not None else None,
        billable=billable,
        paid=paid,
        billable_rate=billable_rate,
    )
    db.session.add(entry)
    return entry


def _draft_invoice(project, client, user):
    invoice = Invoice(
        invoice_number=f"DRAFT-{uuid.uuid4().hex[:8]}",
        project_id=project.id,
        client_name=client.name,
        due_date=date(2026, 4, 30),
        created_by=user.id,
        client_id=client.id,
        issue_date=date(2026, 3, 31),
    )
    invoice.status = "draft"
    db.session.add(invoice)
    db.session.flush()
    return invoice


def _clear_rates(*entries):
    for entry in entries:
        db.session.query(TimeEntry).filter(TimeEntry.id == entry.id).update(
            {"billable_rate": None}, synchronize_session=False
        )
    db.session.commit()
    db.session.expire_all()


def _fresh(entry):
    db.session.expire_all()
    return db.session.get(TimeEntry, entry.id)


def test_create_via_service_saves_configured_rate(app, user, project):
    result = TimeTrackingService().create_manual_entry(
        user_id=user.id,
        project_id=project.id,
        start_time=START,
        end_time=START + timedelta(hours=1),
        billable=True,
        skip_entry_requirements=True,
    )
    assert result["success"] is True
    entry = _fresh(result["entry"])
    assert entry.billable_rate == Decimal("75")
    assert resolve_entry_rate(entry).rate == Decimal("75.00")


def test_direct_time_entry_saves_configured_rate(app, user, project):
    entry = _entry(user, project=project)
    db.session.commit()
    entry = _fresh(entry)
    assert entry.billable_rate == Decimal("75")


def test_person_override_and_dated_override_are_saved(app, user, project):
    db.session.add(
        RateOverride(
            project_id=project.id,
            user_id=user.id,
            hourly_rate=Decimal("110.00"),
            effective_from=date(2026, 3, 1),
            effective_to=date(2026, 3, 15),
        )
    )
    db.session.add(
        RateOverride(
            project_id=project.id,
            user_id=None,
            hourly_rate=Decimal("95.00"),
            effective_from=date(2026, 3, 1),
        )
    )
    db.session.commit()

    person = _entry(user, project=project, start=datetime(2026, 3, 10, 9, 0))
    before = _entry(user, project=project, start=datetime(2026, 2, 28, 9, 0))
    after = _entry(user, project=project, start=datetime(2026, 3, 20, 9, 0))
    db.session.commit()

    assert _fresh(person).billable_rate == Decimal("110")
    assert _fresh(before).billable_rate == Decimal("75")
    assert _fresh(after).billable_rate == Decimal("95")


def test_project_override_applies_without_person_override(app, user, project):
    db.session.add(
        RateOverride(
            project_id=project.id,
            user_id=None,
            hourly_rate=Decimal("95.00"),
            effective_from=date(2026, 3, 1),
            effective_to=date(2026, 3, 15),
        )
    )
    db.session.commit()
    inside = _entry(user, project=project, start=datetime(2026, 3, 10, 9, 0))
    outside = _entry(user, project=project, start=datetime(2026, 3, 20, 9, 0))
    db.session.commit()
    assert _fresh(inside).billable_rate == Decimal("95")
    assert _fresh(outside).billable_rate == Decimal("75")


def test_client_only_entry_saves_client_default(app, user, test_client):
    entry = _entry(user, client=test_client)
    db.session.commit()
    assert _fresh(entry).billable_rate == Decimal("85")


def test_nothing_configured_stays_null_and_follows_a_later_price(app, user):
    client = Client(name="No Rate Client", default_hourly_rate=None)
    client.status = "active"
    db.session.add(client)
    db.session.flush()
    project = _project(client, user, name="No Rate Project", rate=None)
    entry = _entry(user, project=project)
    db.session.commit()

    entry = _fresh(entry)
    assert entry.billable_rate is None
    assert resolve_entry_rate(entry).found is False

    project = db.session.get(Project, project.id)
    project.hourly_rate = Decimal("88.00")
    db.session.commit()

    entry = _fresh(entry)
    assert entry.billable_rate is None
    assert resolve_entry_rate(entry).rate == Decimal("88.00")


def test_later_price_change_does_not_change_saved_entry(app, user, project):
    entry = _entry(user, project=project)
    db.session.commit()
    project = db.session.get(Project, project.id)
    project.hourly_rate = Decimal("120.00")
    db.session.commit()

    entry = _fresh(entry)
    assert entry.billable_rate == Decimal("75")
    assert resolve_entry_rate(entry).rate == Decimal("75.00")


def test_project_id_change_resaves_rate(app, user, project, test_client):
    other = _project(test_client, user, name="Second Project", rate=Decimal("90.00"))
    entry = _entry(user, project=project)
    db.session.commit()

    entry = _fresh(entry)
    entry.project_id = other.id
    db.session.commit()

    entry = _fresh(entry)
    assert entry.project_id == other.id
    assert entry.billable_rate == Decimal("90")


def test_project_relationship_change_resaves_rate(app, user, project, test_client):
    other = _project(test_client, user, name="Relationship Project", rate=Decimal("90.00"))
    entry = _entry(user, project=project)
    db.session.commit()

    entry = _fresh(entry)
    entry.project = other
    db.session.commit()

    entry = _fresh(entry)
    assert entry.project_id == other.id
    assert entry.billable_rate == Decimal("90")


def test_project_change_to_no_rate_clears_saved_rate(app, user, project):
    client = Client(name="No Rate Move Client", default_hourly_rate=None)
    client.status = "active"
    db.session.add(client)
    db.session.flush()
    no_rate_project = _project(client, user, name="No Rate Move Project", rate=None)
    entry = _entry(user, project=project)
    db.session.commit()
    assert _fresh(entry).billable_rate == Decimal("75")

    entry = _fresh(entry)
    entry.project_id = no_rate_project.id
    db.session.commit()
    assert _fresh(entry).billable_rate is None


def test_same_project_edit_keeps_saved_rate_when_nothing_is_configured(app, user):
    client = Client(name="No Rate Edit Client", default_hourly_rate=None)
    client.status = "active"
    db.session.add(client)
    db.session.flush()
    project = _project(client, user, name="No Rate Edit Project", rate=None)
    entry = _entry(user, project=project, billable_rate=Decimal("150"))
    db.session.commit()

    entry = _fresh(entry)
    entry.start_time = entry.start_time + timedelta(days=1)
    db.session.commit()
    assert _fresh(entry).billable_rate == Decimal("150")


def test_client_id_change_on_a_project_entry_keeps_saved_rate(app, user, project):
    entry = _entry(user, project=project, billable_rate=Decimal("150"))
    db.session.commit()

    entry = _fresh(entry)
    entry.client_id = project.client_id
    db.session.commit()
    assert _fresh(entry).billable_rate == Decimal("150")
    entry = _fresh(entry)
    entry.client_id = None
    db.session.commit()
    assert _fresh(entry).billable_rate == Decimal("150")


def test_client_id_change_resaves_rate(app, user):
    first = Client(name="Client Rate First", default_hourly_rate=Decimal("70.00"))
    second = Client(name="Client Rate Second", default_hourly_rate=Decimal("80.00"))
    first.status = "active"
    second.status = "active"
    db.session.add_all([first, second])
    db.session.flush()
    entry = _entry(user, client=first)
    db.session.commit()
    assert _fresh(entry).billable_rate == Decimal("70")

    entry = _fresh(entry)
    entry.client_id = second.id
    db.session.commit()
    assert _fresh(entry).billable_rate == Decimal("80")


def test_date_change_over_override_boundary_resaves_rate(app, user, project):
    db.session.add(
        RateOverride(
            project_id=project.id,
            user_id=None,
            hourly_rate=Decimal("120.00"),
            effective_from=date(2026, 3, 15),
        )
    )
    db.session.commit()

    entry = _entry(user, project=project, start=datetime(2026, 3, 10, 9, 0))
    db.session.commit()
    assert _fresh(entry).billable_rate == Decimal("75")

    entry = _fresh(entry)
    entry.start_time = datetime(2026, 3, 20, 9, 0)
    entry.end_time = datetime(2026, 3, 20, 10, 0)
    db.session.commit()
    assert _fresh(entry).billable_rate == Decimal("120")

    entry = _fresh(entry)
    entry.start_time = datetime(2026, 3, 10, 9, 0)
    entry.end_time = datetime(2026, 3, 10, 10, 0)
    db.session.commit()
    assert _fresh(entry).billable_rate == Decimal("75")


def test_notes_end_time_of_day_and_billable_changes_keep_saved_rate(app, user, project):
    entry = _entry(user, project=project, start=datetime(2026, 3, 10, 9, 0))
    db.session.commit()
    project = db.session.get(Project, project.id)
    project.hourly_rate = Decimal("120.00")
    db.session.commit()

    entry = _fresh(entry)
    entry.notes = "changed notes"
    entry.end_time = entry.start_time + timedelta(hours=2)
    entry.start_time = datetime(2026, 3, 10, 11, 0)
    entry.billable = False
    db.session.commit()

    assert _fresh(entry).billable_rate == Decimal("75")


def test_explicit_rate_is_kept(app, user, project, test_client):
    other = _project(test_client, user, name="Explicit Project", rate=Decimal("90.00"))
    created = _entry(user, project=project, billable_rate=Decimal("50.00"))
    db.session.commit()
    assert _fresh(created).billable_rate == Decimal("50")

    changed = _fresh(created)
    changed.project_id = other.id
    changed.billable_rate = Decimal("99.00")
    db.session.commit()
    assert _fresh(changed).billable_rate == Decimal("99")


def test_user_id_change_resaves_rate(app, user, project):
    other_user = User(username="otheruser", role="user", email="other@example.com")
    other_user.is_active = True
    db.session.add(other_user)
    db.session.flush()
    db.session.add(RateOverride(project_id=project.id, user_id=other_user.id, hourly_rate=Decimal("115.00")))
    db.session.commit()

    entry = _entry(user, project=project)
    db.session.commit()
    assert _fresh(entry).billable_rate == Decimal("75")

    entry = _fresh(entry)
    entry.user_id = other_user.id
    db.session.commit()
    assert _fresh(entry).billable_rate == Decimal("115")


def test_task_id_change_resaves_rate(app, user, project):
    task_one = Task(name="One", project_id=project.id, created_by=user.id)
    task_two = Task(name="Two", project_id=project.id, created_by=user.id)
    db.session.add_all([task_one, task_two])
    db.session.commit()

    entry = _entry(user, project=project, task_id=task_one.id)
    db.session.commit()
    project = db.session.get(Project, project.id)
    project.hourly_rate = Decimal("105.00")
    db.session.commit()
    assert _fresh(entry).billable_rate == Decimal("75")

    entry = _fresh(entry)
    entry.task_id = task_two.id
    db.session.commit()
    assert _fresh(entry).billable_rate == Decimal("105")


def test_billed_and_paid_entries_keep_rate_on_project_change(app, user, project, test_client):
    other = _project(test_client, user, name="Billed Move Project", rate=Decimal("90.00"))
    paid = _entry(user, project=project)
    on_draft = _entry(user, project=project)
    db.session.commit()
    assert _fresh(paid).billable_rate == Decimal("75")

    paid = _fresh(paid)
    paid.paid = True
    invoice = _draft_invoice(project, test_client, user)
    db.session.add(
        InvoiceTimeLink(
            time_entry_id=on_draft.id,
            invoice_id=invoice.id,
            hours=Decimal("1.0000"),
        )
    )
    db.session.commit()

    paid = _fresh(paid)
    paid.project_id = other.id
    on_draft = _fresh(on_draft)
    on_draft.project_id = other.id
    db.session.commit()

    assert _fresh(paid).billable_rate == Decimal("75")
    assert _fresh(on_draft).billable_rate == Decimal("75")


def test_task_move_reprices_moved_entries_and_keeps_billed_ones(app, user, project, test_client):
    other = _project(test_client, user, name="Moved Task Project", rate=Decimal("90.00"))
    task = Task(name="Movable", project_id=project.id, created_by=user.id)
    db.session.add(task)
    db.session.flush()

    moved = _entry(user, project=project, task_id=task.id)
    paid = _entry(user, project=project, task_id=task.id, paid=True)
    on_invoice = _entry(user, project=project, task_id=task.id)
    db.session.commit()
    invoice = _draft_invoice(project, test_client, user)
    db.session.add(InvoiceTimeLink(time_entry_id=on_invoice.id, invoice_id=invoice.id, hours=Decimal("1.0000")))
    db.session.commit()

    left = _move_task_time_entries(task, other.id)
    db.session.commit()

    assert left == 1
    assert _fresh(moved).project_id == other.id
    assert _fresh(moved).billable_rate == Decimal("90")
    assert _fresh(paid).project_id == other.id
    assert _fresh(paid).billable_rate == Decimal("75")
    assert _fresh(on_invoice).project_id == project.id
    assert _fresh(on_invoice).billable_rate == Decimal("75")


def test_fill_missing_rates_with_dry_run_and_project_filter(app, user, project, test_client):
    client_b = Client(name="No Rate Client", default_hourly_rate=None)
    client_b.status = "active"
    db.session.add(client_b)
    db.session.flush()
    project_b = _project(client_b, user, name="No Rate Project", rate=None)

    billable_one = _entry(user, project=project, hours=2)
    billable_two = _entry(user, project=project, hours=1)
    non_billable = _entry(user, project=project, hours=1, billable=False)
    paid = _entry(user, project=project, hours=1, paid=True)
    on_draft = _entry(user, project=project, hours=1)
    no_rate = _entry(user, project=project_b, hours=1)
    db.session.commit()
    invoice = _draft_invoice(project, test_client, user)
    db.session.add(InvoiceTimeLink(time_entry_id=on_draft.id, invoice_id=invoice.id, hours=Decimal("1.0000")))
    db.session.commit()
    _clear_rates(billable_one, billable_two, non_billable, paid, on_draft, no_rate)
    assert TimeEntry.query.filter(TimeEntry.billable_rate.isnot(None)).count() == 0

    dry = fill_missing_rates(dry_run=True)
    assert dry == {
        "checked": 6,
        "changed": 3,
        "no_rate": 1,
        "skipped_billed": 2,
        "old_amount": Decimal("225.00"),
        "new_amount": Decimal("225.00"),
    }
    assert TimeEntry.query.filter(TimeEntry.billable_rate.isnot(None)).count() == 0

    real = fill_missing_rates(dry_run=False, project_id=project.id)
    assert real["checked"] == 5
    assert real["changed"] == 3
    assert real["no_rate"] == 0
    assert real["skipped_billed"] == 2
    assert real["old_amount"] == Decimal("225.00")
    assert real["new_amount"] == Decimal("225.00")

    assert _fresh(billable_one).billable_rate == Decimal("75")
    assert _fresh(billable_two).billable_rate == Decimal("75")
    assert _fresh(non_billable).billable_rate == Decimal("75")
    assert _fresh(paid).billable_rate is None
    assert _fresh(on_draft).billable_rate is None
    assert _fresh(no_rate).billable_rate is None

    rest = fill_missing_rates(dry_run=False)
    assert rest["checked"] == 3
    assert rest["changed"] == 0
    assert rest["no_rate"] == 1
    assert rest["skipped_billed"] == 2


def test_reprice_unbilled_with_dry_run(app, user, project, test_client):
    other = _project(test_client, user, name="Untouched Project", rate=Decimal("90.00"))

    first = _entry(user, project=project, hours=2)
    second = _entry(user, project=project, hours=1)
    non_billable = _entry(user, project=project, hours=1, billable=False)
    paid = _entry(user, project=project, hours=1, paid=True)
    on_draft = _entry(user, project=project, hours=1)
    explicit = _entry(user, project=project, hours=1, billable_rate=Decimal("50.00"))
    other_entry = _entry(user, project=other, hours=1)
    db.session.commit()
    invoice = _draft_invoice(project, test_client, user)
    db.session.add(InvoiceTimeLink(time_entry_id=on_draft.id, invoice_id=invoice.id, hours=Decimal("1.0000")))
    db.session.commit()

    project = db.session.get(Project, project.id)
    project.hourly_rate = Decimal("100.00")
    db.session.commit()

    dry = reprice_unbilled(project.id, dry_run=True)
    assert dry == {
        "checked": 6,
        "changed": 4,
        "no_rate": 0,
        "skipped_billed": 2,
        "old_amount": Decimal("275.00"),
        "new_amount": Decimal("400.00"),
    }
    assert _fresh(first).billable_rate == Decimal("75")
    assert _fresh(explicit).billable_rate == Decimal("50")

    real = reprice_unbilled(project.id, dry_run=False)
    assert real == dry
    assert _fresh(first).billable_rate == Decimal("100")
    assert _fresh(second).billable_rate == Decimal("100")
    assert _fresh(non_billable).billable_rate == Decimal("100")
    assert _fresh(explicit).billable_rate == Decimal("100")
    assert _fresh(paid).billable_rate == Decimal("75")
    assert _fresh(on_draft).billable_rate == Decimal("75")
    assert _fresh(other_entry).billable_rate == Decimal("90")


def test_reprice_unbilled_uses_each_entry_date_for_dated_override(app, user, project):
    override = RateOverride(
        project_id=project.id,
        user_id=None,
        hourly_rate=Decimal("110.00"),
        effective_from=date(2026, 3, 15),
    )
    db.session.add(override)
    db.session.commit()
    before = _entry(user, project=project, start=datetime(2026, 3, 10, 9, 0))
    after = _entry(user, project=project, start=datetime(2026, 3, 20, 9, 0))
    db.session.commit()

    override = db.session.get(RateOverride, override.id)
    override.hourly_rate = Decimal("130.00")
    db.session.commit()
    project = db.session.get(Project, project.id)
    project.hourly_rate = Decimal("100.00")
    db.session.commit()

    result = reprice_unbilled(project.id, dry_run=False)
    assert result["checked"] == 2
    assert result["changed"] == 2
    assert _fresh(before).billable_rate == Decimal("100")
    assert _fresh(after).billable_rate == Decimal("130")


def test_reprice_unbilled_reports_no_rate_and_keeps_saved_rate(app, user):
    client = Client(name="Reprice No Rate Client", default_hourly_rate=None)
    client.status = "active"
    db.session.add(client)
    db.session.flush()
    project = _project(client, user, name="Reprice No Rate Project", rate=None)
    entry = _entry(user, project=project, billable_rate=Decimal("50.00"))
    db.session.commit()

    result = reprice_unbilled(project.id, dry_run=False)
    assert result["checked"] == 1
    assert result["changed"] == 0
    assert result["no_rate"] == 1
    assert result["skipped_billed"] == 0
    assert result["old_amount"] == Decimal("0.00")
    assert result["new_amount"] == Decimal("0.00")
    assert _fresh(entry).billable_rate == Decimal("50")


def test_cli_fill_entry_rates(app, runner, user, project, test_client):
    other = _project(test_client, user, name="CLI Other Project", rate=Decimal("90.00"))
    entry = _entry(user, project=project)
    other_entry = _entry(user, project=other)
    db.session.commit()
    _clear_rates(entry, other_entry)

    dry = runner.invoke(args=["fill-entry-rates", "--dry-run"])
    assert dry.exit_code == 0, dry.output
    assert "Dry run" in dry.output
    assert "Checked 2" in dry.output
    assert "Old amount: 165.00" in dry.output
    assert "New amount: 165.00" in dry.output
    assert _fresh(entry).billable_rate is None

    real = runner.invoke(args=["fill-entry-rates", "--project", str(project.id)])
    assert real.exit_code == 0, real.output
    assert "Filled in a saved rate on 1" in real.output
    assert "Old amount: 75.00" in real.output
    assert "New amount: 75.00" in real.output
    assert _fresh(entry).billable_rate == Decimal("75")
    assert _fresh(other_entry).billable_rate is None


def test_saved_rate_rounds_half_up_to_cents(app, user, project):
    entry = _entry(user, project=project, billable_rate=Decimal("33.335"))
    db.session.commit()
    entry = _fresh(entry)
    assert entry.billable_rate == Decimal("33.335")
    assert resolve_entry_rate(entry).rate == Decimal("33.34")

    lines = build_time_entry_lines(None, [entry], layout="detailed")
    assert lines.items[0].unit_price == Decimal("33.34")


def test_to_dict_and_api_v1_omit_billable_rate(app, client_with_token, user, project):
    entry = _entry(user, project=project, billable_rate=Decimal("50.00"))
    db.session.commit()
    assert "billable_rate" not in _fresh(entry).to_dict()

    payload = {
        "project_id": project.id,
        "start_time": "2026-03-11T09:00:00",
        "end_time": "2026-03-11T10:00:00",
    }
    resp = client_with_token.post("/api/v1/time-entries", json=payload)
    assert resp.status_code == 201, resp.get_json()
    created = resp.get_json()["time_entry"]
    assert "billable_rate" not in created

    got = client_with_token.get(f"/api/v1/time-entries/{created['id']}")
    assert got.status_code == 200
    assert "billable_rate" not in got.get_json()["time_entry"]


def test_admin_backup_keeps_the_saved_rate_and_own_export_does_not(app, user, admin_user, project):
    import json

    from app.utils.data_export import create_backup, export_user_data_gdpr

    _entry(user, project=project, billable_rate=Decimal("77.77"))
    db.session.commit()

    with open(create_backup(admin_user.id)["filepath"], encoding="utf-8") as handle:
        assert Decimal(json.load(handle)["time_entries"][0]["billable_rate"]) == Decimal("77.77")
    with open(export_user_data_gdpr(user.id)["filepath"], encoding="utf-8") as handle:
        assert "billable_rate" not in handle.read()


def test_task_move_to_no_price_clears_rate_that_belonged_to_old_task(app, user):
    client = Client(name="Old Task Rate Client", default_hourly_rate=None)
    client.status = "active"
    db.session.add(client)
    db.session.flush()
    project = _project(client, user, name="Old Task Rate Project", rate=None)
    task_a = Task(name="Priced Task A", project_id=project.id, created_by=user.id, hourly_rate=Decimal("150.00"))
    task_b = Task(name="Unpriced Task B", project_id=project.id, created_by=user.id)
    db.session.add_all([task_a, task_b])
    db.session.commit()

    to_task = _entry(user, project=project, task_id=task_a.id)
    to_none = _entry(user, project=project, task_id=task_a.id)
    db.session.commit()
    assert _fresh(to_task).billable_rate == Decimal("150")
    assert _fresh(to_none).billable_rate == Decimal("150")

    to_task = _fresh(to_task)
    to_task.task_id = task_b.id
    db.session.commit()
    assert _fresh(to_task).billable_rate is None

    to_none = _fresh(to_none)
    to_none.task_id = None
    db.session.commit()
    assert _fresh(to_none).billable_rate is None


def test_task_move_keeps_saved_rate_that_was_not_the_old_task_price(app, user):
    client = Client(name="Manual Rate Client", default_hourly_rate=None)
    client.status = "active"
    db.session.add(client)
    db.session.flush()
    project = _project(client, user, name="Manual Rate Project", rate=None)
    task_a = Task(name="Priced Task A", project_id=project.id, created_by=user.id, hourly_rate=Decimal("150.00"))
    task_b = Task(name="Unpriced Task B", project_id=project.id, created_by=user.id)
    db.session.add_all([task_a, task_b])
    db.session.commit()

    entry = _entry(user, project=project, task_id=task_a.id, billable_rate=Decimal("175.00"))
    db.session.commit()
    assert _fresh(entry).billable_rate == Decimal("175")

    entry = _fresh(entry)
    entry.task_id = task_b.id
    db.session.commit()
    assert _fresh(entry).billable_rate == Decimal("175")


def test_string_task_id_saves_task_price_on_create_and_move(app, user, project):
    task_a = Task(name="String Price A", project_id=project.id, created_by=user.id, hourly_rate=Decimal("123.45"))
    task_b = Task(name="String Price B", project_id=project.id, created_by=user.id, hourly_rate=Decimal("145.67"))
    db.session.add_all([task_a, task_b])
    db.session.commit()

    created = _entry(user, project=project, task_id=str(task_a.id))
    db.session.commit()
    assert _fresh(created).billable_rate == Decimal("123.45")

    moved = _fresh(created)
    moved.task_id = str(task_b.id)
    db.session.commit()
    refreshed = _fresh(moved)
    assert refreshed.task_id == task_b.id
    assert refreshed.billable_rate == Decimal("145.67")


def test_admin_backup_keeps_task_price_and_own_export_does_not(app, user, admin_user, project):
    import json

    from app.utils.data_export import create_backup, export_user_data_gdpr

    task = Task(
        project_id=project.id,
        name="Backup Priced Task",
        created_by=user.id,
        hourly_rate=Decimal("66.66"),
    )
    db.session.add(task)
    db.session.flush()
    task.set_assignees([user.id])
    db.session.commit()

    with open(create_backup(admin_user.id)["filepath"], encoding="utf-8") as handle:
        backup_task = next(t for t in json.load(handle)["tasks"] if t["id"] == task.id)
    assert Decimal(backup_task["hourly_rate"]) == Decimal("66.66")

    with open(export_user_data_gdpr(user.id)["filepath"], encoding="utf-8") as handle:
        own_task = next(t for t in json.load(handle)["tasks"] if t["id"] == task.id)
    assert "hourly_rate" not in own_task


def test_new_project_and_client_in_same_flush_are_seen(app, user):
    with db.session.no_autoflush:
        client = Client(name="Same Flush Client", default_hourly_rate=Decimal("60.00"))
        client.status = "active"
        project = Project(
            name="Same Flush Project",
            billable=True,
            hourly_rate=None,
            created_by=user.id,
        )
        project.client_obj = client
        db.session.add_all([client, project])
        entry = TimeEntry(
            user_id=user.id,
            source="auto",
            start_time=START,
            duration_seconds=3600,
        )
        entry.project = project
        db.session.add(entry)
        assert project.id is None
        assert client.id is None

    db.session.commit()
    entry = _fresh(entry)
    assert entry.billable_rate == Decimal("60")


def test_new_project_linked_to_existing_client_in_same_flush_is_seen(app, user):
    client = Client(name="Existing Client Same Flush", default_hourly_rate=Decimal("70.00"))
    client.status = "active"
    db.session.add(client)
    db.session.commit()

    with db.session.no_autoflush:
        project = Project(
            name="Pending Project Existing Client",
            client_id=client.id,
            billable=True,
            hourly_rate=None,
            created_by=user.id,
        )
        db.session.add(project)
        entry = TimeEntry(
            user_id=user.id,
            source="auto",
            start_time=START,
            duration_seconds=3600,
        )
        entry.project = project
        db.session.add(entry)
        assert project.id is None

    db.session.commit()
    entry = _fresh(entry)
    assert entry.project_id == project.id
    assert entry.billable_rate == Decimal("70")


def test_project_entry_without_project_rate_saves_client_default(app, user, test_client):
    project = _project(test_client, user, name="Client Fallback Project", rate=None)
    entry = _entry(user, project=project)
    db.session.commit()
    assert _fresh(entry).billable_rate == Decimal("85")


def test_new_client_only_in_same_flush_is_seen(app, user):
    with db.session.no_autoflush:
        client = Client(name="Same Flush Client Only", default_hourly_rate=Decimal("65.00"))
        client.status = "active"
        db.session.add(client)
        entry = TimeEntry(
            user_id=user.id,
            source="auto",
            start_time=START,
            duration_seconds=3600,
        )
        entry.client = client
        db.session.add(entry)
        assert client.id is None

    db.session.commit()
    entry = _fresh(entry)
    assert entry.billable_rate == Decimal("65")


def test_listener_query_count_does_not_grow_for_entries_with_rates(app, user, project):
    for _ in range(20):
        entry = TimeEntry(
            user_id=user.id,
            project_id=project.id,
            start_time=START,
            duration_seconds=3600,
            billable_rate=Decimal("50.00"),
        )
        db.session.add(entry)

    statements = []

    def count_selects(conn, cursor, statement, parameters, context, executemany):
        if statement.lstrip().upper().startswith("SELECT"):
            statements.append(statement)

    event.listen(db.engine, "before_cursor_execute", count_selects)
    try:
        save_rates_before_flush(db.session)
        assert statements == []
        assert all(entry.billable_rate == Decimal("50") for entry in db.session.new)
    finally:
        event.remove(db.engine, "before_cursor_execute", count_selects)
        db.session.rollback()


def test_listener_caches_rate_lookup_per_flush(app, user, project):
    for _ in range(10):
        entry = TimeEntry(
            user_id=user.id,
            project_id=project.id,
            start_time=START,
            duration_seconds=3600,
        )
        db.session.add(entry)

    statements = []

    def count_selects(conn, cursor, statement, parameters, context, executemany):
        if statement.lstrip().upper().startswith("SELECT"):
            statements.append(statement)

    event.listen(db.engine, "before_cursor_execute", count_selects)
    try:
        save_rates_before_flush(db.session)
        assert len(statements) == 2
        assert all(entry.billable_rate == Decimal("75") for entry in db.session.new)
    finally:
        event.remove(db.engine, "before_cursor_execute", count_selects)
        db.session.rollback()


def _load_migration():
    versions = os.path.join(os.path.dirname(os.path.dirname(os.path.abspath(__file__))), "migrations", "versions")
    (path,) = glob.glob(os.path.join(versions, "234_*.py"))
    spec = importlib.util.spec_from_file_location("migration_234", path)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


def _run_migration(engine, fn):
    with engine.begin() as conn:
        with Operations.context(MigrationContext.configure(conn)):
            fn()


def _columns(engine, table):
    return {column["name"]: column for column in sa.inspect(engine).get_columns(table)}


def test_migration_234_upgrade_and_downgrade_on_sqlite():
    migration = _load_migration()
    path = os.path.join(tempfile.gettempdir(), f"migration_234_{uuid.uuid4().hex}.sqlite")
    engine = sa.create_engine(f"sqlite:///{path}")
    meta = sa.MetaData()
    sa.Table(
        "time_entries",
        meta,
        sa.Column("id", sa.Integer, primary_key=True),
        sa.Column("notes", sa.String(200)),
    )
    meta.create_all(engine)
    with engine.begin() as conn:
        conn.execute(sa.text("INSERT INTO time_entries (id, notes) VALUES (1, 'kept')"))
    try:
        _run_migration(engine, migration.upgrade)
        _run_migration(engine, migration.upgrade)
        cols = _columns(engine, "time_entries")
        assert "billable_rate" in cols
        assert cols["billable_rate"]["nullable"] is True
        with engine.connect() as conn:
            row = conn.execute(sa.text("SELECT id, notes, billable_rate FROM time_entries")).one()
        assert (row[0], row[1], row[2]) == (1, "kept", None)

        _run_migration(engine, migration.downgrade)
        assert "billable_rate" not in _columns(engine, "time_entries")
        with engine.connect() as conn:
            row = conn.execute(sa.text("SELECT id, notes FROM time_entries")).one()
        assert (row[0], row[1]) == (1, "kept")
    finally:
        engine.dispose()
        if os.path.exists(path):
            os.remove(path)
