from datetime import datetime, timedelta
from decimal import Decimal

from sqlalchemy import event, update

from app import db
from app.models import Client, Project, RateOverride, Task, TimeEntry
from app.services.entry_money_service import billable_money, billable_money_and_hours


def _entry(
    user_id,
    project_id=None,
    client_id=None,
    *,
    hours=Decimal("1.5"),
    rate=None,
    billable=True,
    start=None,
    task_id=None
):
    start = start or datetime(2026, 1, 15, 9, 0)
    entry = TimeEntry(
        user_id=user_id,
        project_id=project_id,
        client_id=client_id,
        task_id=task_id,
        start_time=start,
        end_time=start + timedelta(seconds=int(hours * 3600)),
        duration_seconds=int(hours * 3600),
        billable=billable,
    )
    db.session.add(entry)
    db.session.commit()
    db.session.execute(update(TimeEntry).where(TimeEntry.id == entry.id).values(billable_rate=rate))
    db.session.commit()
    db.session.expire_all()
    return entry.id


def test_billable_money_uses_saved_rate_grouping_rounding_and_billable_only(app, user, test_client):
    project = Project(name="P", client_id=test_client.id, hourly_rate=Decimal("100.00"))
    db.session.add(project)
    db.session.flush()
    task = Task(project_id=project.id, name="T", created_by=user.id, hourly_rate=Decimal("120.00"))
    db.session.add(task)
    db.session.flush()
    db.session.add(
        RateOverride(
            project_id=project.id,
            user_id=user.id,
            hourly_rate=Decimal("140.00"),
            effective_from=datetime(2026, 1, 1).date(),
            effective_to=datetime(2026, 1, 31).date(),
        )
    )

    db.session.add(RateOverride(project_id=project.id, user_id=None, hourly_rate=Decimal("110.00")))
    db.session.commit()

    _entry(user.id, project.id, start=datetime(2026, 1, 10, 9), hours=Decimal("0.333"), rate=None, task_id=task.id)
    _entry(user.id, project.id, start=datetime(2026, 1, 11, 9), hours=Decimal("2"), rate=Decimal("150.004"))
    _entry(user.id, project.id, start=datetime(2026, 1, 12, 9), hours=Decimal("4"), rate=Decimal("999"), billable=False)
    _entry(user.id, client_id=test_client.id, start=datetime(2026, 1, 13, 9), hours=Decimal("1"), rate=None)

    query = TimeEntry.query
    assert billable_money(query) == Decimal("431.20")
    by_day = billable_money(query, "day")
    assert by_day[datetime(2026, 1, 10).date()] == Decimal("46.20")
    assert by_day[datetime(2026, 1, 11).date()] == Decimal("300.00")
    assert by_day[datetime(2026, 1, 13).date()] == Decimal("85.00")

    by_month_and_user = billable_money_and_hours(query, ("month", "user_id"))
    assert list(by_month_and_user) == [(datetime(2026, 1, 1).date(), user.id)]
    assert by_month_and_user[(datetime(2026, 1, 1).date(), user.id)] == (Decimal("431.20"), Decimal("3.33"))
    assert billable_money(query.filter(TimeEntry.id == -1)) == Decimal("0.00")
    assert billable_money(query.filter(TimeEntry.id == -1), "day") == {}


def test_billable_money_query_count_does_not_grow_with_entries(app, user, test_client):
    project = Project(name="P", client_id=test_client.id, hourly_rate=Decimal("100.00"))
    db.session.add(project)
    db.session.commit()
    first_id = _entry(user.id, project.id, hours=Decimal("1"), rate=None)
    for _ in range(25):
        _entry(user.id, project.id, hours=Decimal("1"), rate=None)

    def count_queries(entry_filter):
        count = 0

        def listener(conn, cursor, statement, parameters, context, executemany):
            nonlocal count
            count += 1

        event.listen(db.engine, "before_cursor_execute", listener)
        try:
            billable_money(TimeEntry.query.filter(entry_filter))
        finally:
            event.remove(db.engine, "before_cursor_execute", listener)
        return count

    one = count_queries(TimeEntry.id == first_id)
    many = count_queries(TimeEntry.id > 0)
    assert one == many
