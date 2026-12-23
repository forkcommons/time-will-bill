from datetime import date, datetime, timedelta
from decimal import Decimal

from app import db
from app.models import (
    Expense,
    Invoice,
    InvoiceItem,
    InvoiceTimeLink,
    Project,
    ProjectCost,
    ProjectFee,
    TimeEntry,
    UserCostRate,
)
from app.services.entry_money_service import billable_money, billable_money_and_hours
from app.services.invoice_time_service import InvoiceTimeService, not_fixed_fee_clause
from app.services.metrics_service import MetricsService
from app.services.project_fee_service import add_fees_to_invoice, create_fee
from app.services.project_health_service import ProjectHealthService


def _project(test_client, user, name="Fixed Fee Project", *, fixed=True, hourly_rate=None):
    project = Project(name=name, client_id=test_client.id, hourly_rate=hourly_rate, billable=True, status="active")
    project.is_fixed_fee = fixed
    project.created_by = user.id
    db.session.add(project)
    db.session.commit()
    return project


def _entry(user, project=None, test_client=None, *, hours="1", rate="100.00", paid=False, start=None):
    start = start or datetime(2026, 1, 15, 9)
    seconds = int(Decimal(str(hours)) * 3600)
    entry = TimeEntry(
        user_id=user.id,
        project_id=project.id if project is not None else None,
        client_id=test_client.id if test_client is not None else None,
        start_time=start,
        end_time=start + timedelta(seconds=seconds),
        duration_seconds=seconds,
        billable=True,
        billable_rate=Decimal(str(rate)),
        paid=paid,
    )
    db.session.add(entry)
    db.session.commit()
    return entry


def _invoice(test_client, project, user, *, status, number):
    invoice = Invoice(
        invoice_number=number,
        project_id=project.id,
        client_name=test_client.name,
        due_date=date(2026, 2, 15),
        created_by=user.id,
        client_id=test_client.id,
        tax_rate=Decimal("0"),
        issue_date=date(2026, 1, 31),
    )
    invoice.status = status
    db.session.add(invoice)
    db.session.flush()
    return invoice


def _link(invoice, entry):
    item = InvoiceItem(
        invoice_id=invoice.id,
        description="Hours",
        quantity=Decimal("1"),
        unit_price=Decimal("1.00"),
        position=0,
    )
    db.session.add(item)
    db.session.flush()
    db.session.add(
        InvoiceTimeLink(
            time_entry_id=entry.id,
            invoice_id=invoice.id,
            invoice_item_id=item.id,
            hours=Decimal("1.0000"),
        )
    )
    db.session.commit()
    return item


def _login(client, user):
    from flask import g

    with client.session_transaction() as session:
        session["_user_id"] = str(user.id)
        session["_fresh"] = True
    g.pop("_login_user", None)


def test_fixed_fee_hours_have_no_money_but_count_in_budget_and_return_when_hourly(app, user, test_client):
    project = _project(test_client, user)
    entry = _entry(user, project, hours="2", rate="123.45")
    query = TimeEntry.query.filter(TimeEntry.id == entry.id)

    assert billable_money(query) == Decimal("0.00")
    assert billable_money(query, budget=True) == Decimal("246.90")
    assert billable_money_and_hours(query, budget=True) == (Decimal("246.90"), Decimal("2.00"))
    assert project.budget_consumed_amount == 246.90

    db.session.expire_all()
    assert TimeEntry.query.get(entry.id).billable_rate == Decimal("123.4500")
    project = db.session.get(Project, project.id)
    project.is_fixed_fee = False
    db.session.commit()
    assert billable_money(query) == Decimal("246.90")


def test_fixed_fee_hours_count_only_when_on_non_cancelled_bill_or_without_project(app, user, test_client):
    project = _project(test_client, user)
    draft_entry = _entry(user, project, rate="100")
    sent_entry = _entry(user, project, rate="110")
    cancelled_entry = _entry(user, project, rate="120")
    paid_outside = _entry(user, project, rate="130", paid=True)
    unbilled_fixed = _entry(user, project, rate="140")
    no_project = _entry(user, test_client=test_client, rate="50")

    draft = _invoice(test_client, project, user, status="draft", number="INV-FEE-DRAFT")
    sent = _invoice(test_client, project, user, status="sent", number="INV-FEE-SENT")
    cancelled = _invoice(test_client, project, user, status="cancelled", number="INV-FEE-CANCELLED")
    _link(draft, draft_entry)
    _link(sent, sent_entry)
    _link(cancelled, cancelled_entry)

    entries = TimeEntry.query.filter(
        TimeEntry.id.in_(
            [
                draft_entry.id,
                sent_entry.id,
                cancelled_entry.id,
                paid_outside.id,
                unbilled_fixed.id,
                no_project.id,
            ]
        )
    )
    assert billable_money(entries) == Decimal("260.00")

    service = InvoiceTimeService()
    assert unbilled_fixed.id not in {row.id for row in service.unbilled_query().all()}
    assert no_project.id in {row.id for row in service.unbilled_query().all()}
    assert service.eligible_entry_ids(draft, [draft_entry.id]) == {draft_entry.id}


def test_not_fixed_fee_clause_allows_no_project_and_hourly_projects(app, user, test_client):
    fixed = _project(test_client, user, name="Fixed")
    hourly = _project(test_client, user, name="Hourly", fixed=False)
    fixed_entry = _entry(user, fixed)
    hourly_entry = _entry(user, hourly)
    no_project = _entry(user, test_client=test_client)

    ids = {
        row.id
        for row in TimeEntry.query.filter(
            not_fixed_fee_clause(),
            TimeEntry.id.in_([fixed_entry.id, hourly_entry.id, no_project.id]),
        ).all()
    }
    assert ids == {hourly_entry.id, no_project.id}


def test_profit_includes_fee_in_period_and_excludes_fee_outside_period(app, user, test_client):
    project = _project(test_client, user)
    only_fee_project = _project(test_client, user, name="Fee Only")
    db.session.add(UserCostRate(user_id=user.id, cost_rate=Decimal("30.00")))
    create_fee(project, "January", date(2026, 1, 15), Decimal("1000.00"), user.id)
    create_fee(project, "March", date(2026, 3, 15), Decimal("500.00"), user.id)
    create_fee(only_fee_project, "Only fee", date(2026, 1, 20), Decimal("500.00"), user.id)
    _entry(user, project, hours="2", rate="120", start=datetime(2026, 1, 10, 9))
    db.session.add(
        Expense(
            user_id=user.id,
            project_id=project.id,
            title="Travel",
            category="travel",
            amount=Decimal("40.00"),
            tax_amount=Decimal("5.00"),
            expense_date=date(2026, 1, 12),
            status="approved",
        )
    )
    db.session.add(
        ProjectCost(
            project_id=project.id,
            user_id=user.id,
            description="Hosting",
            category="software",
            amount=Decimal("25.00"),
            cost_date=date(2026, 1, 13),
        )
    )
    db.session.commit()

    rows = MetricsService().profitability_by_project(date(2026, 1, 1), date(2026, 1, 31), is_admin=True)
    row = next(item for item in rows if item["project_id"] == project.id)
    assert row["work_value"] == 1000.0
    assert row["labor_cost"] == 60.0
    assert row["expenses"] == 45.0
    assert row["project_costs"] == 25.0
    assert row["total_cost"] == 130.0
    assert row["margin"] == 870.0

    only_fee_row = next(item for item in rows if item["project_id"] == only_fee_project.id)
    assert only_fee_row["work_value"] == 500.0
    assert only_fee_row["margin"] == 500.0


def test_weekly_health_counts_fee_in_its_fee_week_and_health_work_value(app, user, test_client):
    project = _project(test_client, user)
    project.budget_amount = Decimal("1000.00")
    db.session.commit()
    fee_day = date.today() - timedelta(days=2)
    create_fee(project, "Milestone", fee_day, Decimal("300.00"), user.id)
    db.session.commit()

    health = ProjectHealthService.get_health(project)
    iso = fee_day.isocalendar()
    week = f"{iso[0]}-W{iso[1]:02d}"
    assert health["budget"]["consumed"] == 300.0
    assert {row["week"]: row["amount"] for row in health["weekly_spend"]}[week] == 300.0


def test_analytics_adds_fees_for_admin_only(app, client, user, admin_user, test_client):
    fixed = _project(test_client, user, name="Fixed Fee Analytics")
    hourly = _project(test_client, user, name="Hourly Analytics", fixed=False, hourly_rate=Decimal("100.00"))
    recent_fee = date.today() - timedelta(days=2)
    create_fee(fixed, "Milestone", recent_fee, Decimal("250.00"), user.id)
    recent_entry = datetime.now() - timedelta(days=2)
    _entry(user, hourly, hours="1", rate="100", start=recent_entry)
    db.session.commit()

    _login(client, admin_user)
    revenue = client.get("/api/analytics/revenue-metrics?days=30").get_json()
    assert revenue["total_revenue"] == 350.0
    fee_index = revenue["project_labels"].index("Fixed Fee Analytics")
    assert revenue["project_revenue"][fee_index] == 250.0

    efficiency = client.get("/api/analytics/project-efficiency?days=30").get_json()
    efficiency_index = efficiency["labels"].index("Fixed Fee Analytics")
    assert efficiency["datasets"][1]["data"][efficiency_index] == 250.0

    comparison = client.get("/api/analytics/revenue-vs-payments?days=30").get_json()
    assert comparison["potential_revenue"] == 350.0

    _login(client, user)
    non_admin = client.get("/api/analytics/revenue-metrics?days=30").get_json()
    assert non_admin["total_revenue"] == 100.0
    assert "Fixed Fee Analytics" not in non_admin["project_labels"]
    non_admin_comparison = client.get("/api/analytics/revenue-vs-payments?days=30").get_json()
    assert non_admin_comparison["potential_revenue"] == 100.0


def test_deleting_a_draft_line_releases_its_fee(app, user, test_client):
    project = _project(test_client, user)
    invoice = _invoice(test_client, project, user, status="draft", number="INV-FEE-LINE")
    db.session.commit()
    fee = create_fee(project, "Milestone", date(2026, 1, 15), Decimal("200.00"), user.id)
    items = add_fees_to_invoice(invoice, [fee.id])
    db.session.commit()

    InvoiceTimeService().delete_line(invoice, items[0])
    db.session.commit()
    released = db.session.get(ProjectFee, fee.id)
    assert released.invoice_id is None
    assert released.invoice_item_id is None
    assert not released.is_billed


def test_project_lists_split_budget_from_money_and_count_the_fee(app, user, test_client):
    project = _project(test_client, user)
    _entry(user, project, hours="2", rate="50.00")
    create_fee(project, "Setup", date(2026, 1, 10), Decimal("900.00"), user.id)
    db.session.commit()

    for precomputed in (False, True):
        if precomputed:
            Project.precompute_page_stats([project])
        assert project.budget_consumed_amount == 100.0
        assert project.estimated_cost == 0.0
        assert project.total_project_value == 900.0
        data = project.to_dict()
        assert (data["budget_consumed_amount"], data["estimated_cost"], data["total_project_value"]) == (100, None, 900)
