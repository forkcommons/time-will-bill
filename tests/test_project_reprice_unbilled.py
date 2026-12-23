"""Owner action on the project page: use current prices for unbilled hours."""

import uuid
from datetime import date, datetime, timedelta
from decimal import Decimal

import pytest
from sqlalchemy.pool import NullPool

from app import db
from app.models import Activity, Invoice, InvoiceTimeLink, Project, TimeEntry

pytestmark = [pytest.mark.routes, pytest.mark.database]

START = datetime(2026, 3, 10, 9, 0)


@pytest.fixture
def app_config():
    """Enable CSRF at create_app time, as the other CSRF route tests do."""
    return {
        "TESTING": True,
        "SQLALCHEMY_DATABASE_URI": "sqlite:///pytest_project_reprice_unbilled.sqlite",
        "SQLALCHEMY_ENGINE_OPTIONS": {
            "pool_pre_ping": True,
            "connect_args": {"timeout": 30},
            "poolclass": NullPool,
        },
        "FLASK_ENV": "testing",
        "SQLALCHEMY_TRACK_MODIFICATIONS": False,
        "WTF_CSRF_ENABLED": True,
        "WTF_CSRF_SSL_STRICT": False,
        "SECRET_KEY": "test-secret-key-do-not-use-in-production",
        "SERVER_NAME": "localhost:5000",
        "APPLICATION_ROOT": "/",
        "PREFERRED_URL_SCHEME": "http",
        "SESSION_COOKIE_HTTPONLY": True,
        "BABEL_DEFAULT_LOCALE": "en",
    }


def _csrf_token(client):
    return (client.get("/auth/csrf-token").get_json() or {}).get("csrf_token", "")


def _flashes(client):
    with client.session_transaction() as sess:
        return sess.get("_flashes", [])


def _entry(user, project, *, hours=1, saved_rate="50.00", billable=True, paid=False, start=START):
    entry = TimeEntry(
        user_id=user.id,
        project_id=project.id,
        start_time=start,
        end_time=start + timedelta(hours=hours),
        billable=billable,
        paid=paid,
        billable_rate=Decimal(saved_rate) if saved_rate is not None else None,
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


def _rate(entry):
    db.session.expire_all()
    return db.session.get(TimeEntry, entry.id).billable_rate


def _set_project_rate(project, rate):
    project = db.session.get(Project, project.id)
    project.hourly_rate = Decimal(rate)
    db.session.commit()


def test_project_page_shows_link_and_does_not_call_reprice(app, admin_authenticated_client, user, project, monkeypatch):
    first = _entry(user, project, hours=1, saved_rate="50.00")
    second = _entry(user, project, hours=2, saved_rate="40.00", start=START + timedelta(hours=3))
    db.session.commit()
    _set_project_rate(project, "100.00")

    from app.services import entry_rate_service

    calls = []

    def spy(*args, **kwargs):
        calls.append((args, kwargs))
        return entry_rate_service._empty_result()

    monkeypatch.setattr(entry_rate_service, "reprice_unbilled", spy)

    resp = admin_authenticated_client.get(f"/projects/{project.id}")
    assert resp.status_code == 200
    html = resp.get_data(as_text=True)
    assert calls == []
    assert "Use current prices for unbilled hours" in html
    assert f'href="/projects/{project.id}/reprice-unbilled"' in html
    assert "repriceUnbilledForm" not in html
    assert "A new price is used for new hours. Hours already logged keep their price." in html

    assert _rate(first) == Decimal("50")
    assert _rate(second) == Decimal("40")


def test_confirm_page_shows_preview_and_saves_nothing(app, admin_authenticated_client, user, project):
    first = _entry(user, project, hours=1, saved_rate="50.00")
    second = _entry(user, project, hours=2, saved_rate="40.00", start=START + timedelta(hours=3))
    db.session.commit()
    _set_project_rate(project, "100.00")

    resp = admin_authenticated_client.get(f"/projects/{project.id}/reprice-unbilled")
    assert resp.status_code == 200
    html = resp.get_data(as_text=True)
    assert "Use current prices for unbilled hours" in html
    assert "2 unbilled time entries will change" in html
    assert "Old amount:" in html and "130.00" in html
    assert "New amount:" in html and "300.00" in html
    assert "This also changes hours moved from Harvest, unless they are billed." in html
    assert f'<form method="POST" action="/projects/{project.id}/reprice-unbilled">' in html
    assert 'name="csrf_token"' in html
    assert "Cancel" in html

    assert _rate(first) == Decimal("50")
    assert _rate(second) == Decimal("40")
    assert Activity.query.filter_by(entity_type="project", entity_id=project.id, action="repriced").count() == 0


def test_post_without_csrf_token_is_rejected(app, admin_authenticated_client, user, project):
    entry = _entry(user, project, hours=1, saved_rate="50.00")
    db.session.commit()
    _set_project_rate(project, "100.00")

    resp = admin_authenticated_client.post(f"/projects/{project.id}/reprice-unbilled")
    assert resp.status_code in (302, 400)
    assert _rate(entry) == Decimal("50")
    assert Activity.query.filter_by(entity_type="project", entity_id=project.id, action="repriced").count() == 0


def test_post_changes_unbilled_only_and_logs_activity(
    app, admin_user, admin_authenticated_client, user, project, test_client
):
    unbilled = _entry(user, project, hours=1, saved_rate="50.00")
    unbilled_second = _entry(user, project, hours=2, saved_rate="50.00", start=START + timedelta(hours=3))
    non_billable = _entry(user, project, hours=1, saved_rate="50.00", billable=False, start=START + timedelta(hours=6))
    paid = _entry(user, project, hours=1, saved_rate="50.00", paid=True, start=START + timedelta(hours=8))
    on_draft = _entry(user, project, hours=1, saved_rate="50.00", start=START + timedelta(hours=10))
    other_project = Project(
        name="Other Project",
        client_id=project.client_id,
        billable=True,
        hourly_rate=Decimal("90.00"),
        created_by=user.id,
    )
    other_project.status = "active"
    db.session.add(other_project)
    db.session.flush()
    other_entry = _entry(user, other_project, hours=1, saved_rate="50.00")
    db.session.commit()

    invoice = _draft_invoice(project, test_client, user)
    db.session.add(InvoiceTimeLink(time_entry_id=on_draft.id, invoice_id=invoice.id, hours=Decimal("1.0000")))
    db.session.commit()
    _set_project_rate(project, "100.00")

    token = _csrf_token(admin_authenticated_client)
    resp = admin_authenticated_client.post(f"/projects/{project.id}/reprice-unbilled", data={"csrf_token": token})
    assert resp.status_code == 302
    assert resp.headers["Location"].endswith(f"/projects/{project.id}")

    assert _rate(unbilled) == Decimal("100")
    assert _rate(unbilled_second) == Decimal("100")
    assert _rate(non_billable) == Decimal("100")
    assert _rate(paid) == Decimal("50")
    assert _rate(on_draft) == Decimal("50")
    assert _rate(other_entry) == Decimal("50")

    activity = Activity.query.filter_by(entity_type="project", entity_id=project.id, action="repriced").one()
    assert activity.user_id == admin_user.id
    assert "3 unbilled time entries" in activity.description
    assert "old amount 150.00" in activity.description
    assert "new amount 300.00" in activity.description

    assert ("success", "Used the current prices for 3 unbilled time entries.") in _flashes(admin_authenticated_client)


def test_no_changes_confirm_page_has_no_post_and_post_logs_no_activity(app, admin_authenticated_client, project):
    page = admin_authenticated_client.get(f"/projects/{project.id}/reprice-unbilled")
    assert page.status_code == 200
    html = page.get_data(as_text=True)
    assert "No unbilled time entries will change." in html
    assert "This also changes hours moved from Harvest, unless they are billed." in html
    assert f'action="/projects/{project.id}/reprice-unbilled"' not in html
    assert '<form method="POST"' not in html
    assert "Cancel" in html

    token = _csrf_token(admin_authenticated_client)
    resp = admin_authenticated_client.post(f"/projects/{project.id}/reprice-unbilled", data={"csrf_token": token})
    assert resp.status_code == 302
    assert ("info", "Used the current prices for 0 unbilled time entries.") in _flashes(admin_authenticated_client)
    assert Activity.query.filter_by(entity_type="project", entity_id=project.id, action="repriced").count() == 0


def test_user_without_permission_gets_same_answer_on_get_and_post(app, authenticated_client, user, project):
    entry = _entry(user, project, hours=1, saved_rate="50.00")
    db.session.commit()
    _set_project_rate(project, "100.00")

    page = authenticated_client.get(f"/projects/{project.id}")
    assert page.status_code == 200
    assert "Use current prices for unbilled hours" not in page.get_data(as_text=True)

    get_resp = authenticated_client.get(f"/projects/{project.id}/reprice-unbilled")
    token = _csrf_token(authenticated_client)
    post_resp = authenticated_client.post(f"/projects/{project.id}/reprice-unbilled", data={"csrf_token": token})
    assert get_resp.status_code == 403
    assert post_resp.status_code == 403
    assert get_resp.status_code == post_resp.status_code
    assert _rate(entry) == Decimal("50")
    assert Activity.query.filter_by(entity_type="project", entity_id=project.id, action="repriced").count() == 0
