from datetime import date, datetime, timedelta
from decimal import Decimal
from io import BytesIO

from openpyxl import load_workbook
from sqlalchemy import update
from sqlalchemy.orm import joinedload

from app import db
from app.models import Project, RateOverride, Task, TimeEntry, User
from app.services import ReportingService
from app.services.entry_money_service import billable_money
from app.utils.invoice_time_entry_items import build_time_entry_lines


def _save_entry(user_id, project_id, start, hours, *, task_id=None, saved_rate=None):
    entry = TimeEntry(
        user_id=user_id,
        project_id=project_id,
        task_id=task_id,
        start_time=start,
        end_time=start + timedelta(seconds=int(Decimal(str(hours)) * 3600)),
        duration_seconds=int(Decimal(str(hours)) * 3600),
        billable=True,
        billable_rate=saved_rate,
    )
    db.session.add(entry)
    db.session.commit()
    return entry


def _make_scenario(test_client, user):
    other_user = User(username="task-user", role="user", email="task-user@example.com")
    other_user.is_active = True
    other_user.set_password("password123")
    db.session.add(other_user)
    db.session.flush()

    project = Project(name="Priced Project", client_id=test_client.id, billable=True, hourly_rate=Decimal("100.00"))
    db.session.add(project)
    db.session.flush()
    task = Task(project_id=project.id, name="Task price", created_by=user.id, hourly_rate=Decimal("120.00"))
    db.session.add(task)
    db.session.add(
        RateOverride(
            project_id=project.id,
            user_id=user.id,
            hourly_rate=Decimal("140.00"),
        )
    )
    db.session.add(
        RateOverride(
            project_id=project.id,
            user_id=None,
            hourly_rate=Decimal("110.00"),
            effective_from=date(2026, 1, 10),
            effective_to=date(2026, 1, 12),
        )
    )
    db.session.commit()

    person_entry = _save_entry(user.id, project.id, datetime(2026, 1, 5, 9), "1")
    task_entry = _save_entry(other_user.id, project.id, datetime(2026, 1, 15, 9), "2", task_id=task.id)
    dated_entry = _save_entry(other_user.id, project.id, datetime(2026, 1, 11, 9), "1.5")
    harvest_entry = _save_entry(
        other_user.id,
        project.id,
        datetime(2026, 1, 16, 9),
        "1",
        task_id=task.id,
        saved_rate=Decimal("150.00"),
    )
    old_entry = _save_entry(other_user.id, project.id, datetime(2026, 1, 20, 9), "2")

    db.session.execute(
        update(TimeEntry)
        .where(TimeEntry.id.in_([person_entry.id, task_entry.id, dated_entry.id, old_entry.id]))
        .values(billable_rate=None)
    )
    db.session.commit()
    db.session.expire_all()
    return project, other_user


def test_report_money_matches_bill_preview_and_excel(app, admin_authenticated_client, test_client, user):
    project, _other_user = _make_scenario(test_client, user)
    start = datetime(2026, 1, 1)
    end = datetime(2026, 1, 31, 23, 59, 59)
    expected = Decimal("895.00")

    entries = (
        TimeEntry.query.options(
            joinedload(TimeEntry.project).joinedload(Project.client_obj),
            joinedload(TimeEntry.user),
            joinedload(TimeEntry.task),
            joinedload(TimeEntry.client),
        )
        .filter(TimeEntry.project_id == project.id)
        .all()
    )
    assert billable_money(TimeEntry.query.filter(TimeEntry.project_id == project.id)) == expected

    bill_preview = build_time_entry_lines(None, entries)
    bill_total = sum((item.total_amount for item in bill_preview.items), Decimal("0"))
    assert bill_total == expected

    report = ReportingService().get_project_report_data(start_dt=start, end_dt=end, can_view_all=True)
    assert report["summary"]["total_billable_amount"] == float(expected)
    assert report["projects_data"][0]["billable_amount"] == float(expected)

    project_summary = ReportingService().get_project_summary(project.id, start_date=start, end_date=end)
    assert project_summary["revenue"]["potential"] == float(expected)

    unpaid = ReportingService().get_unpaid_hours_report_data(start_dt=start, end_dt=end, can_view_all=True)
    assert unpaid["summary"]["total_estimated_amount"] == float(expected)
    assert unpaid["client_data"][0]["estimated_amount"] == float(expected)

    assert project.estimated_cost == float(expected)
    assert project.budget_consumed_amount == float(expected)
    assert project.total_project_value == float(expected)
    assert test_client.estimated_total_cost == float(expected)
    project_json = project.to_dict()
    assert project_json["estimated_cost"] == float(expected)
    assert project_json["budget_consumed_amount"] == float(expected)
    assert project_json["total_project_value"] == float(expected)

    project_export = admin_authenticated_client.get(
        f"/reports/project/export/excel?start_date=2026-01-01&end_date=2026-01-31&project_id={project.id}"
    )
    assert project_export.status_code == 200
    workbook = load_workbook(BytesIO(project_export.data))
    sheet = workbook.active
    project_rows = [row for row in sheet.iter_rows(min_row=4, values_only=True) if row[0] == project.name]
    assert Decimal(str(project_rows[0][5])) == expected

    unpaid_export = admin_authenticated_client.get(
        f"/reports/unpaid-hours/export/excel?start_date=2026-01-01&end_date=2026-01-31&client_id={test_client.id}"
    )
    assert unpaid_export.status_code == 200
    workbook = load_workbook(BytesIO(unpaid_export.data))
    summary = workbook["Summary"]
    project_rows = [row for row in summary.iter_rows(min_row=4, values_only=True) if row[1] == project.name]
    assert Decimal(str(project_rows[0][3])) == expected


def test_unpaid_hours_client_row_counts_projectless_entries(app, test_client, user):
    client_entry = TimeEntry(
        user_id=user.id,
        client_id=test_client.id,
        start_time=datetime(2026, 1, 18, 9),
        end_time=datetime(2026, 1, 18, 11),
        duration_seconds=7200,
        billable=True,
    )
    saved_entry = TimeEntry(
        user_id=user.id,
        client_id=test_client.id,
        start_time=datetime(2026, 1, 19, 9),
        end_time=datetime(2026, 1, 19, 10),
        duration_seconds=3600,
        billable=True,
        billable_rate=Decimal("150.00"),
    )
    db.session.add_all([client_entry, saved_entry])
    db.session.commit()
    db.session.execute(update(TimeEntry).where(TimeEntry.id == client_entry.id).values(billable_rate=None))
    db.session.commit()

    report = ReportingService().get_unpaid_hours_report_data(
        start_dt=datetime(2026, 1, 1),
        end_dt=datetime(2026, 1, 31, 23, 59, 59),
        can_view_all=True,
    )

    row = report["client_data"][0]
    assert row["client"].id == test_client.id
    assert row["total_hours"] == 3.0
    assert row["estimated_amount"] == 320.0
    assert row["projects"] == []
    assert report["summary"]["total_estimated_amount"] == 320.0
