"""Holes that the security check before version 0.1.0 found. Each test is the attack."""

import io
from datetime import datetime, timedelta

import pytest

from app import db
from app.models import Client, Invoice, Project, RecurringInvoice, TimeEntry, User


@pytest.fixture
def shop(admin_user):
    client = Client(name="Secret client", email="secret@client.example")
    db.session.add(client)
    db.session.flush()
    project = Project(name="Secret case", client_id=client.id, billable=True, hourly_rate=300)
    db.session.add(project)
    db.session.flush()
    start = datetime.now() - timedelta(days=2)
    db.session.add(
        TimeEntry(
            user_id=admin_user.id,
            project_id=project.id,
            start_time=start,
            end_time=start + timedelta(hours=2),
            notes="Very private note",
            billable=True,
        )
    )
    db.session.commit()
    return client, project


def _form(client, project):
    return {
        "name": "Mine",
        "project_id": project.id,
        "client_id": client.id,
        "client_name": "x",
        "frequency": "monthly",
        "interval": "1",
        "next_run_date": "2027-01-01",
        "due_date_days": "30",
        "tax_rate": "0",
    }


def _login(app, name, password):
    from flask import g

    g.pop("_login_user", None)
    browser = app.test_client()
    browser.post("/login", data={"username": name, "password": password})
    return browser


def _signed_in(browser):
    from flask import g

    g.pop("_login_user", None)  # all browsers of a test share this memory; a real server starts clean
    return browser.get("/profile").status_code == 200


def test_a_worker_cannot_bill_the_hours_of_the_office(authenticated_client, shop, user):
    response = authenticated_client.post("/recurring-invoices/create", data=_form(*shop))
    assert response.status_code == 403
    assert RecurringInvoice.query.count() == 0
    # one that is left from before the rule
    client, project = shop
    old = RecurringInvoice(
        name="Old",
        project_id=project.id,
        client_id=client.id,
        client_name="x",
        frequency="monthly",
        next_run_date=datetime.now().date(),
        created_by=user.id,
    )
    db.session.add(old)
    db.session.commit()
    assert authenticated_client.post(f"/recurring-invoices/{old.id}/generate").status_code == 403
    assert Invoice.query.count() == 0


def test_a_worker_cannot_do_it_with_an_api_key(client, shop, user):
    from app.models import ApiToken

    token, plain = ApiToken.create_token(user_id=user.id, name="t", scopes="write:recurring_invoices")
    db.session.add(token)
    db.session.commit()
    customer, project = shop
    body = {**_form(customer, project), "project_id": project.id, "client_id": customer.id}
    response = client.post("/api/v1/recurring-invoices", json=body, headers={"Authorization": f"Bearer {plain}"})
    assert response.status_code == 403
    assert RecurringInvoice.query.count() == 0


def test_the_owner_can_still_make_a_repeating_bill(admin_authenticated_client, shop):
    response = admin_authenticated_client.post("/recurring-invoices/create", data=_form(*shop))
    assert response.status_code == 302
    assert RecurringInvoice.query.count() == 1


def test_an_account_without_a_password_cannot_be_taken(app, admin_user):
    db.session.add(User(username="newperson", role="user"))
    db.session.commit()
    browser = _login(app, "newperson", "attacker-pw-1")
    assert not _signed_in(browser)
    db.session.expire_all()
    assert not User.query.filter_by(username="newperson").one().has_password


def test_the_first_account_of_a_new_installation_can_choose_its_password(app):
    User.query.update({"password_hash": None})
    if not User.query.first():
        db.session.add(User(username="first", role="admin"))
    db.session.commit()
    name = User.query.first().username
    assert _signed_in(_login(app, name, "a-good-password"))


def test_a_new_person_needs_a_first_password(app, admin_authenticated_client):
    app.config["AUTH_METHOD"] = "local"
    admin_authenticated_client.post("/admin/users/create", data={"username": "nopass", "role": "user"})
    assert User.query.filter_by(username="nopass").first() is None
    admin_authenticated_client.post(
        "/admin/users/create", data={"username": "haspass", "role": "user", "default_password": "long-enough-1"}
    )
    assert User.query.filter_by(username="haspass").one().has_password


def test_a_new_password_signs_out_the_other_browsers(app, user):
    here, thief = _login(app, "testuser", "password123"), _login(app, "testuser", "password123")
    assert _signed_in(here) and _signed_in(thief)
    assert _signed_in(here)
    here.post(
        "/change-password",
        data={"current_password": "password123", "new_password": "brand-new-pw-1", "confirm_password": "brand-new-pw-1"},
    )
    db.session.expire_all()
    assert User.query.filter_by(username="testuser").one().check_password("brand-new-pw-1")
    assert _signed_in(here)
    assert not _signed_in(thief)


def test_an_old_session_without_a_mark_is_refused_outside_tests(app, user):
    from app.utils.session_user import session_id_for, user_for_session_id

    assert user_for_session_id(session_id_for(user)).id == user.id
    app.testing = False
    try:
        assert user_for_session_id(str(user.id)) is None
        assert user_for_session_id("nonsense|x") is None
        assert user_for_session_id(f"{user.id}|wrong") is None
    finally:
        app.testing = True


@pytest.mark.parametrize("address", ["/api/import/csv/clients", "/api/import/csv", "/api/import/toggl"])
def test_a_worker_cannot_make_clients_with_an_import(authenticated_client, address):
    data = {"file": (io.BytesIO(b"name,email\nEvil,evil@example.com\n"), "c.csv")}
    assert authenticated_client.post(address, data=data, content_type="multipart/form-data").status_code == 403
    assert Client.query.filter_by(name="Evil").first() is None


@pytest.mark.parametrize("remembered", [True, False])
def test_a_new_password_keeps_the_long_cookie_only_where_it_was(app, user, remembered):
    from flask import session
    from flask_login import login_user

    from app.utils.session_user import keep_signed_in

    headers = {"Cookie": "remember_token=x"} if remembered else {}
    with app.test_request_context("/", headers=headers):
        login_user(user, remember=False)
        keep_signed_in(user)
        assert (session.get("_remember") == "set") is remembered
