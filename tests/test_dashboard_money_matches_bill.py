"""Reports, dashboard, project health and budgets use each entry's bill price."""

from datetime import datetime, timedelta
from decimal import ROUND_HALF_UP, Decimal

from sqlalchemy import update

from app import db
from app.models import Project, RateOverride, Task, TimeEntry, User
from app.services.project_health_service import ProjectHealthService
from app.services.stats_service import compute_value_dashboard_for_tests
from app.utils.budget_forecasting import analyze_cost_trends, analyze_resource_allocation, calculate_burn_rate
from app.utils.invoice_time_entry_items import build_time_entry_lines

CENT = Decimal("0.01")


def _add_entry(user_id, project_id, hours, day_offset, task_id=None, saved_rate=None):
    start = datetime.now().replace(microsecond=0) - timedelta(days=day_offset)
    seconds = int(Decimal(hours) * 3600)
    entry = TimeEntry(
        user_id=user_id,
        project_id=project_id,
        task_id=task_id,
        start_time=start,
        end_time=start + timedelta(seconds=seconds),
        duration_seconds=seconds,
        billable=True,
    )
    db.session.add(entry)
    db.session.commit()
    entry_id = entry.id
    if saved_rate is not None:
        db.session.execute(update(TimeEntry).where(TimeEntry.id == entry_id).values(billable_rate=saved_rate))
        db.session.commit()
    db.session.expire_all()
    return entry_id


def _bill_preview(entry_ids):
    entries = TimeEntry.query.filter(TimeEntry.id.in_(entry_ids)).all()
    lines = build_time_entry_lines(None, entries, layout="detailed")
    total = sum((item.quantity * item.unit_price for item in lines.items), Decimal("0"))
    return total.quantize(CENT, rounding=ROUND_HALF_UP)


def _login(client, user):
    with client.session_transaction() as sess:
        sess["_user_id"] = str(user.id)
        sess["_fresh"] = True


def _second_user(username):
    other = User(username=username, role="user", email=f"{username}@example.com")
    other.is_active = True
    db.session.add(other)
    db.session.commit()
    return other


def test_dashboard_money_matches_bill_with_person_task_and_saved_prices(app, client, user, admin_user, test_client):
    other = _second_user("billuser2")
    project = Project(
        name="Bill Project",
        client_id=test_client.id,
        hourly_rate=Decimal("100.00"),
        billable=True,
        status="active",
        budget_amount=Decimal("10000.00"),
        budget_threshold_percent=80,
        created_by=user.id,
    )
    db.session.add(project)
    db.session.flush()
    task = Task(project_id=project.id, name="Task Price", hourly_rate=Decimal("120.00"), created_by=user.id)
    db.session.add(task)
    db.session.add(RateOverride(project_id=project.id, user_id=user.id, hourly_rate=Decimal("140.00")))
    db.session.commit()

    person_entry = _add_entry(user.id, project.id, "1.5", 2)
    task_entry = _add_entry(other.id, project.id, "2", 3, task_id=task.id)
    saved_entry = _add_entry(other.id, project.id, "1.25", 4, saved_rate=Decimal("150.00"))
    project_entry = _add_entry(other.id, project.id, "0.75", 5)
    all_ids = [person_entry, task_entry, saved_entry, project_entry]

    expected = _bill_preview(all_ids)
    assert expected == Decimal("712.50")

    _login(client, admin_user)
    revenue = client.get("/api/analytics/revenue-metrics").get_json()
    assert revenue["total_revenue"] == 712.50
    assert revenue["billable_hours"] == 5.5
    assert revenue["avg_hourly_rate"] == 129.55
    assert revenue["project_labels"] == ["Bill Project"]
    assert revenue["project_revenue"] == [712.50]

    efficiency = client.get("/api/analytics/project-efficiency").get_json()
    assert efficiency["labels"] == ["Bill Project"]
    assert efficiency["datasets"][1]["data"] == [712.50]

    vs_payments = client.get("/api/analytics/revenue-vs-payments").get_json()
    assert vs_payments["potential_revenue"] == 712.50

    value = compute_value_dashboard_for_tests(user)
    assert value["estimated_value_tracked"] == float(_bill_preview([person_entry]))

    health = ProjectHealthService.get_health(project)
    assert health["budget"]["consumed"] == 712.50
    assert round(sum(week["amount"] for week in health["weekly_spend"]), 2) == 712.50

    burn = calculate_burn_rate(project.id, days=30)
    assert burn["period_total"] == 712.50

    trends = analyze_cost_trends(project.id, days=90, granularity="day")
    assert round(sum(period["cost"] for period in trends["periods"]), 2) == 712.50

    allocation = analyze_resource_allocation(project.id, days=30)
    assert allocation["total_cost"] == 712.50
    assert allocation["total_hours"] == 5.5
    costs = {row["user_id"]: row["cost"] for row in allocation["users"]}
    assert costs[user.id] == 210.0
    assert costs[other.id] == 502.5
    assert allocation["hourly_rate"] == 100.0


def test_project_without_own_price_uses_person_price_in_dashboard_and_analytics(
    app, client, user, admin_user, test_client
):
    project = Project(
        name="Person Priced Project",
        client_id=test_client.id,
        hourly_rate=None,
        billable=True,
        status="active",
        budget_amount=Decimal("5000.00"),
        created_by=user.id,
    )
    db.session.add(project)
    db.session.flush()
    db.session.add(RateOverride(project_id=project.id, user_id=user.id, hourly_rate=Decimal("130.00")))
    db.session.commit()

    entry_id = _add_entry(user.id, project.id, "2", 2)
    expected = _bill_preview([entry_id])
    assert expected == Decimal("260.00")

    _login(client, admin_user)
    revenue = client.get("/api/analytics/revenue-metrics").get_json()
    assert revenue["total_revenue"] == 260.00
    assert revenue["project_labels"] == ["Person Priced Project"]
    assert revenue["project_revenue"] == [260.00]

    efficiency = client.get("/api/analytics/project-efficiency").get_json()
    assert "Person Priced Project" in efficiency["labels"]
    assert efficiency["datasets"][1]["data"][efficiency["labels"].index("Person Priced Project")] == 260.00

    vs_payments = client.get("/api/analytics/revenue-vs-payments").get_json()
    assert vs_payments["potential_revenue"] == 260.00

    value = compute_value_dashboard_for_tests(user)
    assert value["estimated_value_tracked"] == 260.0

    health = ProjectHealthService.get_health(project)
    assert health["budget"]["consumed"] == 260.00
    assert round(sum(week["amount"] for week in health["weekly_spend"]), 2) == 260.00

    assert calculate_burn_rate(project.id, days=30)["period_total"] == 260.00
    trends = analyze_cost_trends(project.id, days=90, granularity="day")
    assert round(sum(period["cost"] for period in trends["periods"]), 2) == 260.00
