from datetime import date, datetime, timedelta
from decimal import Decimal
from io import BytesIO

from openpyxl import load_workbook
from sqlalchemy import update
from sqlalchemy.orm import joinedload

from app import db
from app.models import Project, ProjectCost, RateOverride, Task, TimeEntry, User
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


def _login(client, user):
    with client.session_transaction() as sess:
        sess["_user_id"] = str(user.id)
        sess["_fresh"] = True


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
    assert [(p["project_name"], p["hours"]) for p in row["projects"]] == [("No project", 3.0)]
    assert report["summary"]["total_estimated_amount"] == 320.0


def test_project_excel_keeps_hours_to_two_decimals(app, admin_authenticated_client, test_client, user):
    projects = [
        Project(name="One Point Quarter", client_id=test_client.id, hourly_rate=Decimal("100.00")),
        Project(name="Quarter One", client_id=test_client.id, hourly_rate=Decimal("100.00")),
        Project(name="Quarter Two", client_id=test_client.id, hourly_rate=Decimal("100.00")),
        Project(name="Quarter Three", client_id=test_client.id, hourly_rate=Decimal("100.00")),
    ]
    db.session.add_all(projects)
    db.session.commit()

    _save_entry(user.id, projects[0].id, datetime(2026, 1, 5, 9), "1.25")
    for project in projects[1:]:
        _save_entry(user.id, project.id, datetime(2026, 1, 5, 9), "0.25")

    response = admin_authenticated_client.get("/reports/project/export/excel?start_date=2026-01-01&end_date=2026-01-31")
    assert response.status_code == 200
    workbook = load_workbook(BytesIO(response.data))
    rows = list(workbook.active.iter_rows(min_row=4, values_only=True))
    by_name = {row[0]: row for row in rows if row[0] and row[0] != "TOTALS"}

    assert Decimal(str(by_name["One Point Quarter"][2])) == Decimal("1.25")
    for name in ("Quarter One", "Quarter Two", "Quarter Three"):
        assert Decimal(str(by_name[name][2])) == Decimal("0.25")
    totals = next(row for row in rows if row[0] == "TOTALS")
    assert Decimal(str(totals[2])) == Decimal("2.00")


def test_project_report_costs_are_limited_to_viewer_rows(app, client, test_client, user):
    other_user = User(username="cost-owner", role="user", email="cost-owner@example.com")
    other_user.is_active = True
    db.session.add(other_user)
    db.session.commit()

    project = Project(name="Cost Scope Project", client_id=test_client.id, hourly_rate=Decimal("100.00"))
    db.session.add(project)
    db.session.commit()
    _save_entry(user.id, project.id, datetime(2026, 1, 5, 9), "1")
    _save_entry(other_user.id, project.id, datetime(2026, 1, 6, 9), "1")
    db.session.add_all(
        [
            ProjectCost(
                project_id=project.id,
                user_id=user.id,
                description="Own cost",
                category="travel",
                amount=Decimal("10.00"),
                cost_date=date(2026, 1, 10),
                billable=True,
            ),
            ProjectCost(
                project_id=project.id,
                user_id=other_user.id,
                description="Other cost",
                category="travel",
                amount=Decimal("25.00"),
                cost_date=date(2026, 1, 11),
                billable=True,
            ),
        ]
    )
    db.session.commit()

    report = ReportingService().get_project_report_data(
        start_dt=datetime(2026, 1, 1),
        end_dt=datetime(2026, 1, 31, 23, 59, 59),
        current_user_id=user.id,
        can_view_all=False,
    )
    project_data = next(row for row in report["projects_data"] if row["id"] == project.id)
    assert project_data["total_costs"] == 10.0
    assert project_data["total_value"] == 110.0
    assert report["summary"]["total_costs"] == 10.0

    _login(client, user)
    response = client.get("/reports/project/export/excel?start_date=2026-01-01&end_date=2026-01-31")
    assert response.status_code == 200
    workbook = load_workbook(BytesIO(response.data))
    row = next(row for row in workbook.active.iter_rows(min_row=4, values_only=True) if row[0] == project.name)
    assert Decimal(str(row[6])) == Decimal("10.00")
    assert Decimal(str(row[7])) == Decimal("110.00")


def test_unpaid_hours_shows_project_rate_only_when_it_matches_amount(app, client, test_client, user):
    mixed_project = Project(name="Mixed Prices", client_id=test_client.id, hourly_rate=Decimal("100.00"))
    matching_project = Project(name="Project Price", client_id=test_client.id, hourly_rate=Decimal("100.00"))
    db.session.add_all([mixed_project, matching_project])
    db.session.commit()

    _save_entry(user.id, mixed_project.id, datetime(2026, 1, 5, 9), "1", saved_rate=Decimal("140.00"))
    _save_entry(user.id, mixed_project.id, datetime(2026, 1, 6, 9), "1")
    _save_entry(user.id, matching_project.id, datetime(2026, 1, 5, 9), "1.25")

    report = ReportingService().get_unpaid_hours_report_data(
        start_dt=datetime(2026, 1, 1),
        end_dt=datetime(2026, 1, 31, 23, 59, 59),
        can_view_all=True,
    )
    by_project = {
        project_row["project"].id: project_row
        for client_row in report["client_data"]
        for project_row in client_row["projects"]
    }
    assert by_project[mixed_project.id]["amount"] == 240.0
    assert by_project[mixed_project.id]["show_rate"] is False
    assert by_project[matching_project.id]["amount"] == 125.0
    assert by_project[matching_project.id]["show_rate"] is True

    _login(client, user)
    response = client.get("/reports/unpaid-hours?start_date=2026-01-01&end_date=2026-01-31")
    assert response.status_code == 200
    html = response.get_data(as_text=True)

    def project_block(name):
        start = html.index(f'<span class="font-medium">{name}</span>')
        end = html.index("</div>", start)
        return html[start:end]

    assert "@ 100.00/h" not in project_block("Mixed Prices")
    assert "@ 100.00/h" in project_block("Project Price")
