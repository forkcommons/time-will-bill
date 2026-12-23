"""Saved entry rates and dated overrides give the same money on every invoice path."""

from datetime import date, datetime, timedelta
from decimal import Decimal

import pytest
from flask_login import login_user
from sqlalchemy import event

from factories import ClientFactory, InvoiceFactory, ProjectFactory, TimeEntryFactory

from app import db
from app.models import Invoice, RateOverride, TimeEntry
from app.routes.invoices import _draft_page_context
from app.services.invoice_service import InvoiceService
from app.services.invoice_step_one_service import (
    BillingPeriod,
    InvoiceStepOneService,
    RateTable,
    StepOneSelection,
)
from app.services.invoice_time_service import InvoiceTimeService
from app.utils.invoice_time_entry_items import build_time_entry_lines, resolve_entry_rate

pytestmark = [pytest.mark.unit]

START = datetime(2026, 3, 10, 9, 0)


def _make_entry(user, *, hours=1, saved_rate=None):
    client = ClientFactory(name="Saved Rate Client", default_hourly_rate=Decimal("80.00"), created_by=user.id)
    project = ProjectFactory(
        name="Saved Rate Project",
        client_id=client.id,
        hourly_rate=Decimal("100.00"),
        created_by=user.id,
    )
    db.session.commit()
    db.session.add_all(
        [
            RateOverride(
                project_id=project.id,
                user_id=user.id,
                hourly_rate=Decimal("110.00"),
                effective_from=None,
            ),
            RateOverride(
                project_id=project.id,
                user_id=user.id,
                hourly_rate=Decimal("120.00"),
                effective_from=date(2026, 3, 1),
                effective_to=date(2026, 3, 15),
            ),
        ]
    )
    db.session.commit()

    entry = TimeEntryFactory(
        user_id=user.id,
        project_id=project.id,
        task_id=None,
        start_time=START,
        end_time=START + timedelta(hours=hours),
        billable=True,
        billable_rate=saved_rate,
    )
    db.session.commit()
    if saved_rate is None:
        # The session writer saves a configured rate on insert; clear it to test the live path.
        entry.billable_rate = None
        db.session.commit()
        assert entry.billable_rate is None
    return client, project, entry


def _assert_same_everywhere(app, user, client, project, entry, expected_rate, expected_money):
    assert resolve_entry_rate(entry).rate == expected_rate
    assert RateTable([entry.project_id])(entry).rate == expected_rate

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


def test_saved_rate_wins_over_person_project_and_client_on_every_invoice_path(app, user):
    client, project, entry = _make_entry(user, hours=2, saved_rate=Decimal("77.77"))
    assert entry.billable_rate == Decimal("77.77")
    _assert_same_everywhere(
        app, user, client, project, entry, expected_rate=Decimal("77.77"), expected_money=Decimal("155.54")
    )


def test_live_dated_person_override_wins_when_rate_is_not_saved(app, user):
    client, project, entry = _make_entry(user, hours=1.5, saved_rate=None)
    assert entry.billable_rate is None
    _assert_same_everywhere(
        app, user, client, project, entry, expected_rate=Decimal("120.00"), expected_money=Decimal("180.00")
    )


def test_four_decimal_saved_rate_rounds_half_up_on_every_invoice_path(app, user):
    client, project, entry = _make_entry(user, hours=1, saved_rate=Decimal("33.3250"))
    assert entry.billable_rate == Decimal("33.3250")
    _assert_same_everywhere(
        app, user, client, project, entry, expected_rate=Decimal("33.33"), expected_money=Decimal("33.33")
    )


def _select_count(call):
    statements = []

    def count_selects(conn, cursor, statement, parameters, context, executemany):
        if statement.lstrip().upper().startswith("SELECT"):
            statements.append(statement)

    event.listen(db.engine, "before_cursor_execute", count_selects)
    try:
        db.session.expire_all()
        result = call()
    finally:
        event.remove(db.engine, "before_cursor_execute", count_selects)
    return len(statements), result


def test_preview_query_count_does_not_grow_per_entry(app, user):
    client = ClientFactory(name="Query Count Client", default_hourly_rate=None, created_by=user.id)
    project = ProjectFactory(
        name="Query Count Project",
        client_id=client.id,
        hourly_rate=None,
        created_by=user.id,
    )
    db.session.commit()

    march_entry = TimeEntryFactory(
        user_id=user.id,
        project_id=project.id,
        start_time=datetime(2026, 3, 10, 9, 0),
        end_time=datetime(2026, 3, 10, 10, 0),
        billable=True,
    )
    april_entries = [
        TimeEntryFactory(
            user_id=user.id,
            project_id=project.id,
            start_time=datetime(2026, 4, day, 9, 0),
            end_time=datetime(2026, 4, day, 10, 0),
            billable=True,
        )
        for day in range(6, 11)
    ]
    db.session.commit()
    assert march_entry.billable_rate is None
    assert all(entry.billable_rate is None for entry in april_entries)

    db.session.add(
        RateOverride(
            project_id=project.id,
            user_id=None,
            hourly_rate=Decimal("90.00"),
            effective_from=date(2026, 3, 1),
        )
    )
    project.hourly_rate = Decimal("100.00")
    client.default_hourly_rate = Decimal("80.00")
    db.session.commit()

    service = InvoiceStepOneService()
    march_selection = StepOneSelection(
        client=client,
        project_ids=[project.id],
        period=BillingPeriod("custom", date(2026, 3, 1), date(2026, 3, 31)),
        layout="detailed",
        template="{project}",
        currency="EUR",
    )
    april_selection = StepOneSelection(
        client=client,
        project_ids=[project.id],
        period=BillingPeriod("custom", date(2026, 4, 1), date(2026, 4, 30)),
        layout="detailed",
        template="{project}",
        currency="EUR",
    )
    march_count, march_summary = _select_count(lambda: service.summary(march_selection, [project]))
    april_count, april_summary = _select_count(lambda: service.summary(april_selection, [project]))
    assert march_summary.lines == 1
    assert april_summary.lines == 5
    assert march_count == april_count

    invoice_service = InvoiceService()
    march_report_count, march_report = _select_count(
        lambda: invoice_service.get_unbilled_report(
            project_id=project.id,
            start_dt=datetime(2026, 3, 1),
            end_dt=datetime(2026, 3, 31, 23, 59, 59),
        )
    )
    april_report_count, april_report = _select_count(
        lambda: invoice_service.get_unbilled_report(
            project_id=project.id,
            start_dt=datetime(2026, 4, 1),
            end_dt=datetime(2026, 4, 30, 23, 59, 59),
        )
    )
    assert len(march_report["projects"][0]["entry_ids"]) == 1
    assert len(april_report["projects"][0]["entry_ids"]) == 5
    assert march_report_count == april_report_count

    before_count, before_preview = _select_count(lambda: invoice_service.get_client_unbilled_invoice_preview(client.id))
    assert before_preview["entry_count"] == 6
    extra_entries = [
        TimeEntryFactory(
            user_id=user.id,
            project_id=project.id,
            start_time=datetime(2026, 4, day, 9, 0),
            end_time=datetime(2026, 4, day, 10, 0),
            billable=True,
        )
        for day in range(11, 15)
    ]
    db.session.commit()
    for entry in extra_entries:
        entry.billable_rate = None
    db.session.commit()
    after_count, after_preview = _select_count(lambda: invoice_service.get_client_unbilled_invoice_preview(client.id))
    assert after_preview["entry_count"] == 10
    assert before_count == after_count
