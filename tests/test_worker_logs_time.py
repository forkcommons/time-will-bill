"""A normal worker logs time on the projects of the office, in every place where time is logged."""

from datetime import date, datetime, timedelta

import pytest

from app import db
from app.models import Project, Task, TimeEntry

pytestmark = [pytest.mark.integration]


@pytest.fixture
def office_project(app, admin_user, test_client):
    project = Project(name="Office lease", client_id=test_client.id, created_by=admin_user.id)
    db.session.add(project)
    db.session.commit()
    db.session.add(Task(name="Draft", project_id=project.id, created_by=admin_user.id))
    db.session.commit()
    return project.id


@pytest.mark.parametrize(
    "address", ["/dashboard", "/timer/manual", "/timesheet", "/timesheet/week", "/timer/projects", "/tasks/create"]
)
def test_a_worker_can_choose_the_project(authenticated_client, office_project, address):
    page = authenticated_client.get(address, follow_redirects=True)
    assert page.status_code == 200
    assert "Office lease" in page.get_data(as_text=True)


@pytest.mark.parametrize(
    "address", ["/timesheet/api/projects/{}/tasks", "/api/projects/{}/tasks", "/api/tasks?project_id={}"]
)
def test_a_worker_can_choose_the_task(authenticated_client, office_project, address):
    answer = authenticated_client.get(address.format(office_project))
    assert answer.status_code == 200
    assert "Draft" in answer.get_data(as_text=True)


def test_a_worker_saves_hours_and_keeps_the_task(authenticated_client, office_project, user):
    task = Task.query.filter_by(project_id=office_project).one()
    data = {"project_id": office_project, "task_id": task.id, "hours": "1:30", "date": date.today().isoformat()}
    assert authenticated_client.post("/timesheet/api/entries", json=data).status_code in (200, 201)
    entry = TimeEntry.query.filter_by(user_id=user.id).one()
    assert (entry.project_id, entry.task_id, entry.duration_seconds) == (office_project, task.id, 5400)


def test_a_worker_starts_the_timer(authenticated_client, office_project, user):
    authenticated_client.post("/timer/start", data={"project_id": office_project})
    assert TimeEntry.query.filter_by(user_id=user.id, end_time=None).one().project_id == office_project


def test_a_worker_makes_a_task(authenticated_client, office_project, user):
    page = authenticated_client.post(
        "/tasks/create", data={"project_id": office_project, "name": "Call the court"}, follow_redirects=True
    )
    assert Task.query.filter_by(name="Call the court").one().created_by == user.id
    assert "do not have access" not in page.get_data(as_text=True)


def test_the_project_page_and_its_money_stay_closed(authenticated_client, office_project):
    assert authenticated_client.get(f"/projects/{office_project}").status_code in (302, 403)
    assert "Office lease" not in authenticated_client.get("/api/projects").get_data(as_text=True)


def test_a_helper_limited_to_some_clients_stays_limited(
    scope_restricted_authenticated_client, scope_restricted_user, admin_user
):
    from app.models import Client

    other = Client(name="Other Corp")
    db.session.add(other)
    db.session.commit()
    hidden = Project(name="Hidden work", client_id=other.id, created_by=admin_user.id)
    db.session.add(hidden)
    db.session.commit()
    browser = scope_restricted_authenticated_client
    assert "Hidden work" not in browser.get("/timesheet", follow_redirects=True).get_data(as_text=True)
    assert browser.get(f"/timesheet/api/projects/{hidden.id}/tasks").status_code == 403
    data = {"project_id": hidden.id, "hours": "1", "date": date.today().isoformat()}
    assert browser.post("/timesheet/api/entries", json=data).status_code == 403


def _entry(user_id, project_id, task_id=None):
    start = datetime(2026, 12, 1, 9)
    entry = TimeEntry(
        user_id=user_id, project_id=project_id, task_id=task_id, start_time=start, end_time=start + timedelta(hours=1)
    )
    db.session.add(entry)
    db.session.commit()
    return entry


def test_logged_time_does_not_open_the_budget(authenticated_client, office_project, user):
    from app.utils.data_export import _export_user_projects

    project = db.session.get(Project, office_project)
    project.budget_amount, project.hourly_rate = 98765, 432
    _entry(user.id, office_project)
    assert "98765" not in authenticated_client.get("/api/budget/summary").get_data(as_text=True)
    assert "98765" not in authenticated_client.get("/budget/dashboard").get_data(as_text=True)
    assert authenticated_client.get(f"/api/budget/status/{office_project}").status_code == 403
    [row] = _export_user_projects(user)
    assert (row["name"], row["hourly_rate"], row["budget_amount"]) == ("Office lease", None, None)


@pytest.mark.parametrize("address", ["edit", "bulk"])
@pytest.mark.parametrize("others", [True, False])
def test_a_worker_cannot_move_the_hours_of_others(
    authenticated_client, office_project, user, admin_user, project, address, others
):
    task = Task(name="Mine", project_id=office_project, created_by=user.id)
    db.session.add(task)
    db.session.commit()
    task_id, target = task.id, project.id
    entry_id = _entry(admin_user.id if others else user.id, office_project, task_id).id
    if address == "edit":
        authenticated_client.post(f"/tasks/{task_id}/edit", data={"project_id": target, "name": "Mine"})
    else:
        authenticated_client.post("/tasks/bulk-move-project", data={"task_ids[]": [task_id], "project_id": target})
    db.session.expire_all()
    assert db.session.get(TimeEntry, entry_id).project_id == (office_project if others else target)
