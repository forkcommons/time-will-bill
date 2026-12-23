"""Task hourly prices: precedence, saved rates, repricing, forms, Harvest and migration."""

from __future__ import annotations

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
from flask_login import login_user
from sqlalchemy import event
from sqlalchemy.orm import joinedload

from factories import InvoiceFactory

from app import db
from app.models import Client, Invoice, InvoiceTimeLink, Project, RateOverride, Task, TimeEntry, User
from app.routes.invoices import _draft_page_context
from app.services.entry_rate_service import fill_missing_rates, reprice_unbilled
from app.services.invoice_service import InvoiceService
from app.services.invoice_step_one_service import (
    BillingPeriod,
    InvoiceStepOneService,
    RateTable,
    StepOneSelection,
)
from app.services.invoice_time_service import InvoiceTimeService
from app.utils.invoice_time_entry_items import (
    EntryRate,
    build_time_entry_lines,
    resolve_configured_entry_rate,
    resolve_entry_rate,
)

pytestmark = [pytest.mark.unit, pytest.mark.database]

START = datetime(2026, 3, 10, 9, 0)
DAY = date(2026, 3, 10)

RATES = {
    "user_override": Decimal("101.00"),
    "task": Decimal("102.00"),
    "project_override": Decimal("103.00"),
    "project": Decimal("104.00"),
    "client": Decimal("105.00"),
}
PRECEDENCE = ["user_override", "task", "project_override", "project", "client"]


def _client(user, default_rate=None, name="Task Rate Client"):
    client = Client(name=name, default_hourly_rate=default_rate, created_by=user.id)
    client.status = "active"
    db.session.add(client)
    db.session.flush()
    return client


def _project(user, client, rate=None, name="Task Rate Project", created_by=None):
    project = Project(
        name=name,
        client_id=client.id,
        billable=True,
        hourly_rate=rate,
        created_by=(created_by or user).id,
    )
    project.status = "active"
    db.session.add(project)
    db.session.flush()
    return project


def _task(project, user, rate=None, name="Task"):
    task = Task(project_id=project.id, name=name, created_by=user.id, hourly_rate=rate)
    db.session.add(task)
    db.session.flush()
    return task


def _override(project, user_id, rate, start=None, end=None):
    override = RateOverride(
        project_id=project.id,
        user_id=user_id,
        hourly_rate=rate,
        effective_from=start,
        effective_to=end,
    )
    db.session.add(override)
    db.session.flush()
    return override


def _entry(
    user,
    *,
    project=None,
    client=None,
    task=None,
    start=START,
    hours=1,
    billable=True,
    paid=False,
    saved_rate=None,
):
    entry = TimeEntry(
        user_id=user.id,
        project_id=project.id if project is not None else None,
        client_id=client.id if client is not None else None,
        task_id=task.id if task is not None else None,
        start_time=start,
        end_time=start + timedelta(hours=hours),
        billable=billable,
        paid=paid,
        billable_rate=saved_rate,
    )
    db.session.add(entry)
    return entry


def _fresh(entry):
    entry_id = entry.id
    db.session.expire_all()
    return db.session.get(TimeEntry, entry_id)


def _clear_rates(*entries):
    ids = [entry.id for entry in entries]
    db.session.query(TimeEntry).filter(TimeEntry.id.in_(ids)).update({"billable_rate": None}, synchronize_session=False)
    db.session.commit()
    db.session.expire_all()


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


def _task_form(project, task=None, **overrides):
    data = {
        "project_id": str(project.id),
        "name": task.name if task is not None else "Form Task",
        "description": "",
        "priority": "medium",
        "status": "todo",
        "estimated_hours": "",
        "due_date": "",
    }
    data.update(overrides)
    return data


# ---------------------------------------------------------------------------
# Price order


@pytest.mark.parametrize("high, low", [(PRECEDENCE[i], PRECEDENCE[j]) for i in range(5) for j in range(i + 1, 5)])
def test_rate_order_for_every_pair(app, user, high, low):
    configured = {high, low}
    client = _client(
        user,
        default_rate=RATES["client"] if "client" in configured else None,
        name=f"Pair {high} {low}",
    )
    project = _project(
        user,
        client,
        rate=RATES["project"] if "project" in configured else None,
        name=f"Pair {high} {low}",
    )
    task = _task(
        project,
        user,
        rate=RATES["task"] if "task" in configured else None,
        name=f"Pair {high} {low}",
    )
    if "user_override" in configured:
        _override(project, user.id, RATES["user_override"], DAY, DAY)
    if "project_override" in configured:
        _override(project, None, RATES["project_override"], DAY, DAY)
    db.session.commit()

    assert RateOverride.resolve_rate_with_source(project, user_id=user.id, on_date=DAY, task=task) == (
        RATES[high],
        high,
    )


def test_task_price_beats_all_lower_prices_and_zero_is_a_real_price(app, user):
    client = _client(user, default_rate=RATES["client"])
    project = _project(user, client, rate=RATES["project"])
    _override(project, None, RATES["project_override"], DAY, DAY)
    task = _task(project, user, rate=RATES["task"])
    db.session.commit()

    assert RateOverride.resolve_rate_with_source(project, user_id=user.id, on_date=DAY, task=task) == (
        RATES["task"],
        "task",
    )

    _override(project, user.id, RATES["user_override"], DAY, DAY)
    db.session.commit()
    assert RateOverride.resolve_rate_with_source(project, user_id=user.id, on_date=DAY, task=task) == (
        RATES["user_override"],
        "user_override",
    )

    task.hourly_rate = Decimal("0")
    db.session.commit()
    assert RateOverride.resolve_rate_with_source(project, user_id=None, on_date=DAY, task=task) == (
        Decimal("0"),
        "task",
    )


def test_task_price_wins_when_overrides_are_outside_the_date(app, user):
    client = _client(user, default_rate=RATES["client"])
    project = _project(user, client, rate=RATES["project"])
    _override(project, user.id, RATES["user_override"], date(2026, 3, 1), date(2026, 3, 5))
    _override(project, None, RATES["project_override"], date(2026, 3, 1), date(2026, 3, 5))
    task = _task(project, user, rate=RATES["task"])
    db.session.commit()

    assert RateOverride.resolve_rate_with_source(project, user_id=user.id, on_date=DAY, task=task) == (
        RATES["task"],
        "task",
    )


def test_task_price_of_another_project_is_ignored(app, user):
    client = _client(user, default_rate=RATES["client"])
    project = _project(user, client, rate=RATES["project"])
    other = _project(user, client, rate=Decimal("999.00"), name="Other Project")
    foreign_task = _task(other, user, rate=Decimal("998.00"), name="Foreign")
    db.session.commit()

    assert RateOverride.resolve_rate_with_source(project, user_id=None, on_date=DAY, task=foreign_task) == (
        RATES["project"],
        "project",
    )
    project.hourly_rate = None
    db.session.commit()
    assert RateOverride.resolve_rate_with_source(project, user_id=None, on_date=DAY, task=foreign_task) == (
        RATES["client"],
        "client",
    )


def test_resolve_rate_without_task_keeps_old_callers(app, user):
    client = _client(user, default_rate=None)
    project = _project(user, client, rate=None)
    task = _task(project, user, rate=None)
    db.session.commit()

    assert RateOverride.resolve_rate(project, user_id=user.id, on_date=DAY) == Decimal("0")
    assert RateOverride.resolve_rate_with_source(project, user_id=user.id, on_date=DAY) == (Decimal("0"), None)
    assert RateOverride.resolve_rate(project, user_id=user.id, on_date=DAY, task=task) == Decimal("0")
    assert RateOverride.resolve_rate_with_source(project, user_id=user.id, on_date=DAY, task=task) == (
        Decimal("0"),
        None,
    )

    task.hourly_rate = Decimal("200.00")
    db.session.commit()
    assert RateOverride.resolve_rate(project, user_id=user.id, on_date=DAY) == Decimal("0")
    assert RateOverride.resolve_rate(project, user_id=user.id, on_date=DAY, task=task) == Decimal("200.00")


def test_configured_entry_rate_uses_zero_task_price_and_ignores_foreign_task(app, user):
    client = _client(user, default_rate=Decimal("85.00"))
    project = _project(user, client, rate=Decimal("75.00"))
    other = _project(user, client, rate=Decimal("99.00"), name="Other Project")
    zero_task = _task(project, user, rate=Decimal("0"), name="Free")
    foreign_task = _task(other, user, rate=Decimal("123.00"), name="Foreign")
    free_entry = _entry(user, project=project, task=zero_task, saved_rate=Decimal("50.00"))
    foreign_entry = _entry(user, project=project, task=foreign_task, saved_rate=Decimal("50.00"))
    db.session.commit()
    _clear_rates(free_entry, foreign_entry)

    assert resolve_configured_entry_rate(_fresh(free_entry)) == EntryRate(Decimal("0"), True)
    assert resolve_entry_rate(_fresh(free_entry)) == EntryRate(Decimal("0"), True)
    assert resolve_configured_entry_rate(_fresh(foreign_entry)) == EntryRate(Decimal("75.00"), True)


# ---------------------------------------------------------------------------
# Session hook and saved rates


def test_hook_saves_task_rate_and_zero_on_new_entries(app, user, project):
    task = _task(project, user, rate=Decimal("123.45"), name="Paid")
    free = _task(project, user, rate=Decimal("0"), name="Free")
    paid_entry = _entry(user, project=project, task=task)
    free_entry = _entry(user, project=project, task=free)
    db.session.commit()

    assert _fresh(paid_entry).billable_rate == Decimal("123.45")
    assert _fresh(free_entry).billable_rate == Decimal("0.00")
    assert resolve_entry_rate(_fresh(paid_entry)) == EntryRate(Decimal("123.45"), True)
    assert resolve_entry_rate(_fresh(free_entry)) == EntryRate(Decimal("0"), True)


def test_hook_sees_task_created_in_same_flush(app, user, project):
    with db.session.no_autoflush:
        task = Task(project_id=project.id, name="Same Flush Task", created_by=user.id, hourly_rate=Decimal("144.00"))
        db.session.add(task)
        entry = TimeEntry(
            user_id=user.id,
            project_id=project.id,
            start_time=START,
            end_time=START + timedelta(hours=1),
            billable=True,
        )
        entry.task = task
        db.session.add(entry)
        assert task.id is None

    db.session.commit()

    entry = _fresh(entry)
    assert entry.task_id == task.id
    assert entry.billable_rate == Decimal("144.00")


def test_hook_sees_new_project_with_client_and_task_in_same_flush(app, user):
    client = _client(user, default_rate=Decimal("10.00"), name="Same Flush Project Client")
    with db.session.no_autoflush:
        project = Project(
            name="Same Flush Project",
            client_id=client.id,
            billable=True,
            created_by=user.id,
        )
        project.status = "active"
        db.session.add(project)
        task = Task(project_id=None, name="Same Flush Task", created_by=user.id, hourly_rate=Decimal("177.00"))
        task.project = project
        db.session.add(task)
        entry = TimeEntry(
            user_id=user.id,
            source="auto",
            start_time=START,
            duration_seconds=3600,
            billable=True,
        )
        entry.project = project
        entry.task = task
        db.session.add(entry)
        assert project.id is None
        assert task.id is None

    db.session.commit()

    entry = _fresh(entry)
    assert entry.task_id == task.id
    assert entry.billable_rate == Decimal("177.00")


def test_hook_cache_keeps_tasks_apart_in_one_flush(app, user, project):
    first = _task(project, user, rate=Decimal("100.00"), name="First")
    second = _task(project, user, rate=Decimal("200.00"), name="Second")
    no_price = _task(project, user, rate=None, name="No Price")
    entries = [
        _entry(user, project=project, task=first),
        _entry(user, project=project, task=second),
        _entry(user, project=project, task=no_price),
        _entry(user, project=project, task=first),
    ]
    db.session.commit()

    assert [_fresh(entry).billable_rate for entry in entries] == [
        Decimal("100"),
        Decimal("200"),
        Decimal("75"),
        Decimal("100"),
    ]


def test_hook_ignores_task_of_another_project(app, user):
    client = _client(user)
    project = _project(user, client, rate=Decimal("75.00"))
    other = _project(user, client, rate=Decimal("200.00"), name="Other Project")
    foreign_task = _task(other, user, rate=Decimal("999.00"), name="Foreign")
    own_task = _task(project, user, rate=Decimal("150.00"), name="Own")
    foreign_entry = _entry(user, project=project, task=foreign_task)
    own_entry = _entry(user, project=project, task=own_task)
    db.session.commit()

    assert _fresh(foreign_entry).billable_rate == Decimal("75")
    assert _fresh(own_entry).billable_rate == Decimal("150")


def test_hook_resaves_on_task_change_but_task_price_change_leaves_logged_hours(app, user, project):
    first = _task(project, user, rate=Decimal("100.00"), name="First")
    second = _task(project, user, rate=Decimal("120.00"), name="Second")
    first_id = first.id
    entry = _entry(user, project=project, task=first)
    db.session.commit()
    assert _fresh(entry).billable_rate == Decimal("100")

    first = db.session.get(Task, first_id)
    first.hourly_rate = Decimal("150.00")
    db.session.commit()
    assert _fresh(entry).billable_rate == Decimal("100")

    entry = _fresh(entry)
    entry.task_id = second.id
    db.session.commit()
    assert _fresh(entry).billable_rate == Decimal("120")

    entry = _fresh(entry)
    entry.task = db.session.get(Task, first_id)
    db.session.commit()
    assert _fresh(entry).billable_rate == Decimal("150")

    entry = _fresh(entry)
    entry.task_id = None
    db.session.commit()
    assert _fresh(entry).billable_rate == Decimal("75")


def test_explicit_saved_rate_wins_over_task_price(app, user, project):
    task = _task(project, user, rate=Decimal("123.45"))
    entry = _entry(user, project=project, task=task, saved_rate=Decimal("50.00"))
    db.session.commit()
    assert _fresh(entry).billable_rate == Decimal("50.00")


# ---------------------------------------------------------------------------
# Preview, draft and bill agree


def _assert_same_everywhere(app, user, client, project, entry, expected_rate, expected_money):
    assert resolve_entry_rate(entry) == EntryRate(expected_rate, True)
    assert RateTable([entry.project_id])(entry) == EntryRate(expected_rate, True)

    period = BillingPeriod("custom", date(2026, 3, 1), date(2026, 3, 31))
    selection = StepOneSelection(
        client=client,
        project_ids=[project.id],
        period=period,
        layout="detailed",
        template="{project}",
        currency="EUR",
    )
    summary = InvoiceStepOneService().summary(selection, [project])
    assert summary.amount == expected_money

    service = InvoiceService()
    report = service.get_unbilled_report(project_id=project.id)
    row = next(item for item in report["projects"] if item["project_id"] == project.id)
    assert Decimal(str(row["hourly_rate"])) == expected_rate
    assert Decimal(str(row["amount"])) == expected_money
    preview = service.get_client_unbilled_invoice_preview(client.id)
    assert Decimal(str(preview["estimated_total"])) == expected_money

    built = build_time_entry_lines(None, [entry], layout="detailed")
    assert built.items[0].unit_price == expected_rate
    assert Decimal(str(built.items[0].total_amount)) == expected_money

    invoice = InvoiceFactory(
        project_id=project.id,
        client_id=client.id,
        client_name=client.name,
        created_by=user.id,
        tax_rate=Decimal("0"),
    )
    invoice.currency_code = "EUR"
    db.session.add(invoice)
    db.session.commit()
    InvoiceTimeService().add_entries(invoice, [entry], layout="detailed", template="{project}", created_by=user.id)
    invoice.calculate_totals()
    db.session.commit()

    entry_id = entry.id
    invoice_id = invoice.id
    db.session.expire_all()
    invoice = db.session.get(Invoice, invoice_id)
    entry = db.session.get(TimeEntry, entry_id)

    with app.test_request_context("/"):
        login_user(user)
        context = _draft_page_context(invoice)
    line = next(line for line in context["hours_lines"] if any(row["entry"].id == entry_id for row in line["entries"]))
    draft_row = next(row for row in line["entries"] if row["entry"].id == entry_id)
    assert draft_row["rate"] == expected_rate
    assert draft_row["amount"] == expected_money

    invoice.calculate_totals()
    db.session.commit()
    db.session.expire_all()
    invoice = db.session.get(Invoice, invoice_id)
    assert Decimal(str(invoice.total_amount)) == expected_money
    item = invoice.items[0]
    assert Decimal(str(item.unit_price)) == expected_rate
    assert Decimal(str(item.total_amount)) == expected_money


def test_preview_draft_and_bill_agree_on_live_task_price(app, user):
    client = _client(user, default_rate=Decimal("80.00"))
    project = _project(user, client, rate=Decimal("75.00"))
    task = _task(project, user, rate=Decimal("123.45"))
    entry = _entry(user, project=project, task=task, hours=2)
    db.session.commit()
    _clear_rates(entry)

    entry = _fresh(entry)
    assert entry.billable_rate is None
    assert resolve_configured_entry_rate(entry) == EntryRate(Decimal("123.45"), True)
    _assert_same_everywhere(
        app, user, client, project, entry, expected_rate=Decimal("123.45"), expected_money=Decimal("246.90")
    )


def test_preview_draft_and_bill_agree_on_saved_rate_over_task_price(app, user):
    client = _client(user, default_rate=Decimal("80.00"))
    project = _project(user, client, rate=Decimal("75.00"))
    task = _task(project, user, rate=Decimal("123.45"))
    entry = _entry(user, project=project, task=task, saved_rate=Decimal("77.77"), hours=2)
    db.session.commit()

    _assert_same_everywhere(
        app, user, client, project, _fresh(entry), expected_rate=Decimal("77.77"), expected_money=Decimal("155.54")
    )


# ---------------------------------------------------------------------------
# RateTable agreement and query count


def test_rate_table_matches_resolver_for_tasks_overrides_and_zero(app, user):
    client = _client(user, default_rate=Decimal("50.00"))
    project = _project(user, client, rate=Decimal("75.00"))
    other_user = User(username="task_rate_other", email="task-rate-other@example.com", role="user")
    other_user.is_active = True
    db.session.add(other_user)
    db.session.flush()
    _override(project, user.id, Decimal("90.00"), DAY, DAY)
    _override(project, None, Decimal("80.00"), DAY, DAY)
    task_a = _task(project, user, rate=Decimal("120.00"), name="A")
    task_zero = _task(project, user, rate=Decimal("0"), name="Zero")
    task_none = _task(project, user, rate=None, name="None")
    other_project = _project(user, client, rate=Decimal("95.00"), name="Other Project")
    foreign_task = _task(other_project, user, rate=Decimal("999.00"), name="Foreign")

    entries = [
        _entry(other_user, project=project, task=task_a, start=START),
        _entry(other_user, project=project, task=task_zero, start=START),
        _entry(other_user, project=project, task=task_none, start=START),
        _entry(other_user, project=project, task=foreign_task, start=START),
        _entry(other_user, project=project, task=task_a, start=START + timedelta(days=1)),
        _entry(user, project=project, task=task_a, start=START),
        _entry(user, project=project, task=task_zero, start=START),
        _entry(user, project=project, task=task_a, start=START + timedelta(days=1)),
    ]
    db.session.commit()
    _clear_rates(*entries)

    entries = (
        TimeEntry.query.filter(TimeEntry.id.in_([entry.id for entry in entries])).order_by(TimeEntry.id.asc()).all()
    )
    table = RateTable([entry.project_id for entry in entries])
    for entry in entries:
        assert table(entry) == resolve_entry_rate(entry), (entry.id, entry.user_id, entry.task_id)


def _select_count(call):
    statements = []

    def count_selects(conn, cursor, statement, parameters, context, executemany):
        if statement.lstrip().upper().startswith("SELECT"):
            statements.append(statement)

    event.listen(db.engine, "before_cursor_execute", count_selects)
    try:
        result = call()
    finally:
        event.remove(db.engine, "before_cursor_execute", count_selects)
    return len(statements), result


def _entries_without_task_loaded(entries):
    ids = [entry.id for entry in entries]
    db.session.expire_all()
    loaded = (
        TimeEntry.query.options(joinedload(TimeEntry.project).joinedload(Project.client_obj))
        .filter(TimeEntry.id.in_(ids))
        .order_by(TimeEntry.id.asc())
        .all()
    )
    assert all("task" not in entry.__dict__ for entry in loaded)
    return loaded


def test_rate_table_query_count_does_not_grow_per_entry(app, user):
    client = _client(user, default_rate=Decimal("80.00"))
    project = _project(user, client, rate=Decimal("75.00"))
    task = _task(project, user, rate=Decimal("123.45"))
    first = _entry(user, project=project, task=task)
    db.session.commit()
    _clear_rates(first)
    one_entry = _entries_without_task_loaded([first])

    def run_table(entries):
        table = RateTable([project.id])
        return [table(entry) for entry in entries]

    one_count, one_rates = _select_count(lambda: run_table(one_entry))
    assert one_rates == [EntryRate(Decimal("123.45"), True)]

    more = [_entry(user, project=project, task=task) for _ in range(5)]
    db.session.commit()
    _clear_rates(*more)
    many_entries = _entries_without_task_loaded([first, *more])
    many_count, many_rates = _select_count(lambda: run_table(many_entries))
    assert many_rates == [EntryRate(Decimal("123.45"), True)] * 6
    assert many_count == one_count


# ---------------------------------------------------------------------------
# Repricing


def test_reprice_unbilled_uses_task_rates_and_reports_amounts(app, user, project, test_client):
    task_a = _task(project, user, rate=Decimal("100.00"), name="A")
    task_b = _task(project, user, rate=Decimal("200.00"), name="B")
    task_free = _task(project, user, rate=Decimal("0"), name="Free")
    task_none = _task(project, user, rate=None, name="None")
    task_a_id = task_a.id

    a = _entry(user, project=project, task=task_a, hours=2)
    b = _entry(user, project=project, task=task_b, hours=1)
    free = _entry(user, project=project, task=task_free, hours=1)
    none = _entry(user, project=project, task=task_none, hours=1)
    plain = _entry(user, project=project, hours=1)
    non_billable = _entry(user, project=project, task=task_a, hours=1, billable=False)
    paid = _entry(user, project=project, task=task_a, hours=1, paid=True)
    on_draft = _entry(user, project=project, task=task_a, hours=1)
    other = _project(user, test_client, rate=Decimal("90.00"), name="Other Project")
    other_entry = _entry(user, project=other, hours=1)
    db.session.commit()

    invoice = _draft_invoice(project, test_client, user)
    db.session.add(InvoiceTimeLink(time_entry_id=on_draft.id, invoice_id=invoice.id, hours=Decimal("1.0000")))
    db.session.commit()

    task_a = db.session.get(Task, task_a_id)
    task_a.hourly_rate = Decimal("120.00")
    project = db.session.get(Project, project.id)
    project.hourly_rate = Decimal("80.00")
    db.session.commit()

    assert _fresh(a).billable_rate == Decimal("100")
    assert _fresh(paid).billable_rate == Decimal("100")

    dry = reprice_unbilled(project.id, dry_run=True)
    assert dry == {
        "checked": 8,
        "changed": 4,
        "no_rate": 0,
        "skipped_billed": 2,
        "old_amount": Decimal("550.00"),
        "new_amount": Decimal("600.00"),
    }
    assert _fresh(a).billable_rate == Decimal("100")
    assert _fresh(none).billable_rate == Decimal("75")
    assert _fresh(plain).billable_rate == Decimal("75")
    assert _fresh(non_billable).billable_rate == Decimal("100")

    real = reprice_unbilled(project.id, dry_run=False)
    assert real == dry
    assert _fresh(a).billable_rate == Decimal("120")
    assert _fresh(b).billable_rate == Decimal("200")
    assert _fresh(free).billable_rate == Decimal("0")
    assert _fresh(none).billable_rate == Decimal("80")
    assert _fresh(plain).billable_rate == Decimal("80")
    assert _fresh(non_billable).billable_rate == Decimal("120")
    assert _fresh(paid).billable_rate == Decimal("100")
    assert _fresh(on_draft).billable_rate == Decimal("100")
    assert _fresh(other_entry).billable_rate == Decimal("90")

    again = reprice_unbilled(project.id, dry_run=False)
    assert again["checked"] == 8
    assert again["changed"] == 0
    assert again["skipped_billed"] == 2
    assert again["old_amount"] == Decimal("600.00")
    assert again["new_amount"] == Decimal("600.00")


def test_reprice_unbilled_no_rate_leaves_saved_rate(app, user):
    client = _client(user, default_rate=None)
    project = _project(user, client, rate=None)
    task = _task(project, user, rate=None)
    entry = _entry(user, project=project, task=task, saved_rate=Decimal("50.00"))
    db.session.commit()

    dry = reprice_unbilled(project.id, dry_run=True)
    assert dry == {
        "checked": 1,
        "changed": 0,
        "no_rate": 1,
        "skipped_billed": 0,
        "old_amount": Decimal("0.00"),
        "new_amount": Decimal("0.00"),
    }
    assert _fresh(entry).billable_rate == Decimal("50.00")

    real = reprice_unbilled(project.id, dry_run=False)
    assert real == dry
    assert _fresh(entry).billable_rate == Decimal("50.00")


def test_fill_missing_rates_uses_task_price_and_zero(app, user, project):
    task = _task(project, user, rate=Decimal("130.00"))
    free = _task(project, user, rate=Decimal("0"))
    paid_entry = _entry(user, project=project, task=task, hours=2)
    free_entry = _entry(user, project=project, task=free, hours=1)
    db.session.commit()
    _clear_rates(paid_entry, free_entry)

    dry = fill_missing_rates(dry_run=True, project_id=project.id)
    assert dry == {
        "checked": 2,
        "changed": 2,
        "no_rate": 0,
        "skipped_billed": 0,
        "old_amount": Decimal("260.00"),
        "new_amount": Decimal("260.00"),
    }
    assert _fresh(paid_entry).billable_rate is None

    real = fill_missing_rates(dry_run=False, project_id=project.id)
    assert real == dry
    assert _fresh(paid_entry).billable_rate == Decimal("130.00")
    assert _fresh(free_entry).billable_rate == Decimal("0.00")


def test_project_page_reprice_uses_changed_task_price(app, admin_authenticated_client, user, project):
    task = _task(project, user, rate=Decimal("100.00"))
    task_id = task.id
    entry = _entry(user, project=project, task=task, hours=1)
    db.session.commit()
    assert _fresh(entry).billable_rate == Decimal("100")

    task = db.session.get(Task, task_id)
    task.hourly_rate = Decimal("150.00")
    project = db.session.get(Project, project.id)
    project.hourly_rate = Decimal("80.00")
    db.session.commit()
    assert _fresh(entry).billable_rate == Decimal("100")

    page = admin_authenticated_client.get(f"/projects/{project.id}/reprice-unbilled")
    assert page.status_code == 200
    html = page.get_data(as_text=True)
    assert "1 unbilled time entry will change" in html
    assert "Old amount:" in html and "100.00" in html
    assert "New amount:" in html and "150.00" in html
    assert _fresh(entry).billable_rate == Decimal("100")

    resp = admin_authenticated_client.post(f"/projects/{project.id}/reprice-unbilled")
    assert resp.status_code == 302
    assert _fresh(entry).billable_rate == Decimal("150")


# ---------------------------------------------------------------------------
# Forms and API


def test_create_form_hides_and_ignores_task_rate_without_project_edit_permission(
    app, authenticated_client, user, project
):
    page = authenticated_client.get("/tasks/create")
    assert page.status_code == 200
    html = page.get_data(as_text=True)
    assert "Hourly price for this task (optional)" not in html
    assert 'name="hourly_rate"' not in html

    resp = authenticated_client.post(
        "/tasks/create",
        data=_task_form(project, name="Ignored Rate Task", hourly_rate="123.45"),
        follow_redirects=True,
    )
    assert resp.status_code == 200
    task = Task.query.filter_by(name="Ignored Rate Task").one()
    assert task.hourly_rate is None


def test_admin_create_form_saves_zero_and_valid_task_rate_and_rejects_bad_values(
    app, admin_authenticated_client, admin_user, user, project
):
    page = admin_authenticated_client.get("/tasks/create")
    assert page.status_code == 200
    html = page.get_data(as_text=True)
    assert "Hourly price for this task (optional)" in html
    assert 'name="hourly_rate"' in html

    free_resp = admin_authenticated_client.post(
        "/tasks/create",
        data=_task_form(project, name="Admin Free Task", hourly_rate="0"),
        follow_redirects=True,
    )
    assert free_resp.status_code == 200
    assert Task.query.filter_by(name="Admin Free Task").one().hourly_rate == Decimal("0")

    priced_resp = admin_authenticated_client.post(
        "/tasks/create",
        data=_task_form(project, name="Admin Priced Task", hourly_rate="123.45"),
        follow_redirects=True,
    )
    assert priced_resp.status_code == 200
    assert Task.query.filter_by(name="Admin Priced Task").one().hourly_rate == Decimal("123.45")

    for bad_value in ("abc", "-5.00"):
        resp = admin_authenticated_client.post(
            "/tasks/create",
            data=_task_form(project, name=f"Bad {bad_value}", hourly_rate=bad_value),
        )
        assert resp.status_code == 200
        assert "Invalid hourly rate format" in resp.get_data(as_text=True)
        assert Task.query.filter_by(name=f"Bad {bad_value}").count() == 0


def test_edit_form_hides_and_ignores_task_rate_without_project_edit_permission(
    app, authenticated_client, user, project
):
    priced = Task(project_id=project.id, name="Priced", created_by=user.id, hourly_rate=Decimal("55.00"))
    unpriced = Task(project_id=project.id, name="Unpriced", created_by=user.id)
    db.session.add_all([priced, unpriced])
    db.session.commit()
    priced_id, unpriced_id = priced.id, unpriced.id

    for task in (priced, unpriced):
        page = authenticated_client.get(f"/tasks/{task.id}/edit")
        assert page.status_code == 200
        html = page.get_data(as_text=True)
        assert "Hourly price for this task (optional)" not in html
        assert 'name="hourly_rate"' not in html

        resp = authenticated_client.post(
            f"/tasks/{task.id}/edit",
            data=_task_form(project, task=task, hourly_rate="999.00"),
        )
        assert resp.status_code in (302, 303)

    db.session.expire_all()
    assert db.session.get(Task, priced_id).hourly_rate == Decimal("55.00")
    assert db.session.get(Task, unpriced_id).hourly_rate is None


def test_admin_edit_form_validates_and_saves_task_rate(app, admin_authenticated_client, admin_user, project):
    task = Task(project_id=project.id, name="Admin Edit Task", created_by=admin_user.id, hourly_rate=Decimal("55.00"))
    db.session.add(task)
    db.session.commit()
    task_id = task.id

    page = admin_authenticated_client.get(f"/tasks/{task_id}/edit")
    assert page.status_code == 200
    html = page.get_data(as_text=True)
    assert "Hourly price for this task (optional)" in html
    assert 'name="hourly_rate"' in html
    assert 'value="55.00"' in html

    for bad_value in ("abc", "-1.00"):
        resp = admin_authenticated_client.post(
            f"/tasks/{task_id}/edit",
            data=_task_form(project, task=task, hourly_rate=bad_value),
        )
        assert resp.status_code == 200
        assert "Invalid hourly rate format" in resp.get_data(as_text=True)
        db.session.expire_all()
        assert db.session.get(Task, task_id).hourly_rate == Decimal("55.00")

    valid = admin_authenticated_client.post(
        f"/tasks/{task_id}/edit",
        data=_task_form(project, task=task, hourly_rate="88.88"),
    )
    assert valid.status_code == 302
    db.session.expire_all()
    assert db.session.get(Task, task_id).hourly_rate == Decimal("88.88")

    cleared = admin_authenticated_client.post(
        f"/tasks/{task_id}/edit",
        data=_task_form(project, task=task, hourly_rate=""),
    )
    assert cleared.status_code == 302
    db.session.expire_all()
    assert db.session.get(Task, task_id).hourly_rate is None


def test_task_edit_keeps_price_when_form_has_no_rate_field_and_new_project_is_editable(
    app, authenticated_client, admin_user, user
):
    from app.models import Permission, Role

    role = Role.query.filter_by(name="user").first()
    role.add_permission(Permission.query.filter_by(name="edit_own_projects").one())
    db.session.commit()
    db.session.expire_all()

    client = _client(user)
    old_project = _project(user, client, rate=None, name="Old Rate Project", created_by=admin_user)
    new_project = _project(user, client, rate=None, name="New Rate Project", created_by=user)
    task = Task(project_id=old_project.id, name="Keep Price", created_by=user.id, hourly_rate=Decimal("55.00"))
    db.session.add(task)
    db.session.commit()
    task_id = task.id

    page = authenticated_client.get(f"/tasks/{task_id}/edit")
    assert page.status_code == 200
    assert 'name="hourly_rate"' not in page.get_data(as_text=True)

    resp = authenticated_client.post(
        f"/tasks/{task_id}/edit",
        data=_task_form(new_project, task=task),
    )
    assert resp.status_code in (302, 303)
    db.session.expire_all()
    moved = db.session.get(Task, task_id)
    assert moved.project_id == new_project.id
    assert moved.hourly_rate == Decimal("55.00")


def test_task_edit_with_new_project_and_price_prices_moved_hours_at_new_task_price(
    app, admin_authenticated_client, admin_user, user
):
    client = _client(user, default_rate=None)
    old_project = _project(user, client, rate=Decimal("70.00"), name="Old Price Move", created_by=admin_user)
    new_project = _project(user, client, rate=Decimal("80.00"), name="New Price Move", created_by=admin_user)
    task = Task(
        project_id=old_project.id,
        name="Move And Price",
        created_by=admin_user.id,
        hourly_rate=Decimal("50.00"),
    )
    db.session.add(task)
    db.session.flush()
    entry = _entry(user, project=old_project, task=task, hours=1)
    db.session.commit()
    task_id, entry_id = task.id, entry.id
    assert _fresh(entry).billable_rate == Decimal("50.00")

    resp = admin_authenticated_client.post(
        f"/tasks/{task_id}/edit",
        data=_task_form(new_project, task=task, hourly_rate="150.00"),
    )
    assert resp.status_code in (302, 303)

    db.session.expire_all()
    task = db.session.get(Task, task_id)
    entry = db.session.get(TimeEntry, entry_id)
    assert task.project_id == new_project.id
    assert task.hourly_rate == Decimal("150.00")
    assert entry.project_id == new_project.id
    assert entry.billable_rate == Decimal("150.00")


def test_task_edit_failure_after_move_leaves_nothing_saved(app, admin_authenticated_client, admin_user, user):
    from app.models import CustomFieldDefinition

    client = _client(user, default_rate=None)
    old_project = _project(user, client, rate=Decimal("75.00"), name="Old Fail Move", created_by=admin_user)
    new_project = _project(user, client, rate=Decimal("80.00"), name="New Fail Move", created_by=admin_user)
    task = Task(project_id=old_project.id, name="Fail Later", created_by=admin_user.id, hourly_rate=Decimal("55.00"))
    db.session.add(task)
    db.session.flush()
    entry = _entry(user, project=old_project, task=task, hours=1)
    db.session.add(
        CustomFieldDefinition(
            field_key="required_task_cf",
            entity_type="task",
            label="Required Task Field",
            created_by=user.id,
            is_active=True,
            is_mandatory=True,
        )
    )
    db.session.commit()
    task_id, entry_id = task.id, entry.id
    assert _fresh(entry).billable_rate == Decimal("55.00")

    resp = admin_authenticated_client.post(
        f"/tasks/{task_id}/edit",
        data=_task_form(new_project, task=task, hourly_rate="200.00", status="in_progress"),
    )
    assert resp.status_code == 200
    assert "Required Task Field" in resp.get_data(as_text=True)

    db.session.commit()
    db.session.expire_all()
    task = db.session.get(Task, task_id)
    entry = db.session.get(TimeEntry, entry_id)
    assert task.project_id == old_project.id
    assert task.hourly_rate == Decimal("55.00")
    assert task.status == "todo"
    assert entry.project_id == old_project.id
    assert entry.billable_rate == Decimal("55.00")


def test_parse_task_hourly_rate_rounds_half_up_and_rejects_over_column_limit():
    from app.routes.tasks import _parse_task_hourly_rate

    assert _parse_task_hourly_rate("123.455") == (Decimal("123.46"), False)
    assert _parse_task_hourly_rate("1.005") == (Decimal("1.01"), False)
    assert _parse_task_hourly_rate("9999999.994") == (Decimal("9999999.99"), False)
    assert _parse_task_hourly_rate("9999999.995") == (None, True)
    assert _parse_task_hourly_rate("10000000.00") == (None, True)


def test_task_form_rounds_valid_price_and_rejects_price_over_column_limit(app, admin_authenticated_client, project):
    rounded = admin_authenticated_client.post(
        "/tasks/create",
        data=_task_form(project, name="Rounded Task", hourly_rate="12.345"),
        follow_redirects=True,
    )
    assert rounded.status_code == 200
    assert Task.query.filter_by(name="Rounded Task").one().hourly_rate == Decimal("12.35")

    resp = admin_authenticated_client.post(
        "/tasks/create",
        data=_task_form(project, name="Too Expensive Task", hourly_rate="9999999.995"),
    )
    assert resp.status_code == 200
    assert "Invalid hourly rate format" in resp.get_data(as_text=True)
    assert Task.query.filter_by(name="Too Expensive Task").count() == 0


def test_task_rate_is_not_in_task_to_dict_or_api(app, client_with_token, user, project):
    task = Task(project_id=project.id, name="API Task", created_by=user.id, hourly_rate=Decimal("123.45"))
    db.session.add(task)
    db.session.commit()
    assert "hourly_rate" not in task.to_dict()

    resp = client_with_token.get(f"/api/v1/tasks/{task.id}")
    assert resp.status_code == 200, resp.get_json()
    assert "hourly_rate" not in resp.get_json()["task"]

    created = client_with_token.post(
        "/api/v1/tasks",
        json={"project_id": project.id, "name": "API Created Task", "hourly_rate": 99.99},
    )
    assert created.status_code == 201, created.get_json()
    payload = created.get_json()["task"]
    assert "hourly_rate" not in payload
    stored = db.session.get(Task, payload["id"])
    assert stored.hourly_rate is None


# ---------------------------------------------------------------------------
# Migration


def _load_migration():
    versions = os.path.join(os.path.dirname(os.path.dirname(os.path.abspath(__file__))), "migrations", "versions")
    (path,) = glob.glob(os.path.join(versions, "235_*.py"))
    spec = importlib.util.spec_from_file_location("migration_235", path)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


def _run_migration(engine, fn):
    with engine.begin() as conn:
        with Operations.context(MigrationContext.configure(conn)):
            fn()


def _columns(engine, table):
    return {column["name"]: column for column in sa.inspect(engine).get_columns(table)}


def test_migration_235_upgrade_and_downgrade_on_sqlite():
    migration = _load_migration()
    assert migration.revision == "235_task_hourly_rate"
    assert migration.down_revision == "234_entry_billable_rate"

    path = os.path.join(tempfile.gettempdir(), f"migration_235_{uuid.uuid4().hex}.sqlite")
    engine = sa.create_engine(f"sqlite:///{path}")
    meta = sa.MetaData()
    sa.Table(
        "tasks",
        meta,
        sa.Column("id", sa.Integer, primary_key=True),
        sa.Column("name", sa.String(200)),
    )
    meta.create_all(engine)
    with engine.begin() as conn:
        conn.execute(sa.text("INSERT INTO tasks (id, name) VALUES (1, 'kept')"))
    try:
        _run_migration(engine, migration.upgrade)
        _run_migration(engine, migration.upgrade)
        cols = _columns(engine, "tasks")
        assert "hourly_rate" in cols
        assert cols["hourly_rate"]["nullable"] is True
        with engine.connect() as conn:
            row = conn.execute(sa.text("SELECT id, name, hourly_rate FROM tasks")).one()
        assert (row[0], row[1], row[2]) == (1, "kept", None)

        _run_migration(engine, migration.downgrade)
        assert "hourly_rate" not in _columns(engine, "tasks")
        with engine.connect() as conn:
            row = conn.execute(sa.text("SELECT id, name FROM tasks")).one()
        assert (row[0], row[1]) == (1, "kept")
    finally:
        engine.dispose()
        if os.path.exists(path):
            os.remove(path)
