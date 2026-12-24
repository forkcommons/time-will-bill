"""Tests for `flask first-setup`."""

import json

import pytest

from app import db
from app.models import Settings, User


def _write_json(path, payload):
    path.write_text(json.dumps(payload), encoding="utf-8")
    return path


def _payload(**overrides):
    data = {
        "username": "Boss.User",
        "password": "goodpass123",
        "company_name": "Acme Law",
        "timezone": "America/Denver",
        "currency": "USD",
    }
    data.update(overrides)
    return data


@pytest.fixture
def cli_setup(app, runner, installation_config, monkeypatch):
    monkeypatch.setattr("app.utils.installation.get_installation_config", lambda: installation_config)
    return runner, installation_config


def test_first_setup_creates_first_admin_and_completes_setup(app, cli_setup, tmp_path):
    runner, installation_config = cli_setup
    input_path = _write_json(tmp_path / "first-setup.json", _payload())

    result = runner.invoke(args=["first-setup", "--from-file", str(input_path)])

    assert result.exit_code == 0, result.output
    assert not input_path.exists()
    with app.app_context():
        user = User.query.filter_by(username="boss.user").first()
        assert user is not None
        assert user.has_password
        assert user.check_password("goodpass123")
        assert user.is_active
        assert user.role == "admin"
        assert user.is_admin
        assert user.is_super_admin
        settings = Settings.get_settings()
        assert settings.company_name == "Acme Law"
        assert settings.timezone == "America/Denver"
        assert settings.currency == "USD"
        assert settings.allow_analytics is False
        assert "inventory" in settings.disabled_module_ids
        assert "invoices" not in settings.disabled_module_ids
        assert (settings.date_format, settings.time_format) == ("MM/DD/YYYY", "12h")
        assert settings.invoice_pdf_template == "builtin:simple"
    assert installation_config.is_setup_complete() is True
    assert installation_config.get_telemetry_preference() is False


def test_first_setup_refuses_when_admin_with_password_exists(app, cli_setup, tmp_path):
    runner, installation_config = cli_setup
    with app.app_context():
        existing = User(username="existing-admin", role="admin")
        existing.is_active = True
        existing.set_password("existingpass123")
        db.session.add(existing)
        db.session.commit()
        before_count = User.query.count()
        settings = Settings.get_settings()
        settings.company_name = "Original Co"
        settings.timezone = "UTC"
        settings.currency = "EUR"
        db.session.commit()

    input_path = _write_json(tmp_path / "first-setup.json", _payload(username="newadmin"))

    result = runner.invoke(args=["first-setup", "--from-file", str(input_path)])

    assert result.exit_code == 3, result.output
    assert not input_path.exists()
    with app.app_context():
        assert User.query.count() == before_count
        assert User.query.filter_by(username="newadmin").first() is None
        settings = Settings.get_settings()
        assert settings.company_name == "Original Co"
        assert settings.timezone == "UTC"
        assert settings.currency == "EUR"
    assert installation_config.is_setup_complete() is True
    assert installation_config._load_config().get("setup_complete") is True


def test_first_setup_can_give_existing_passwordless_admin_a_password(app, cli_setup, tmp_path):
    runner, installation_config = cli_setup
    with app.app_context():
        existing = User(username="admin", role="admin")
        existing.is_active = False
        db.session.add(existing)
        db.session.commit()
        existing_id = existing.id
        assert not existing.has_password

    input_path = _write_json(tmp_path / "first-setup.json", _payload(username="ADMIN"))

    result = runner.invoke(args=["first-setup", "--from-file", str(input_path)])

    assert result.exit_code == 0, result.output
    assert not input_path.exists()
    with app.app_context():
        user = User.query.get(existing_id)
        assert user is not None
        assert user.username == "admin"
        assert user.check_password("goodpass123")
        assert user.is_active
        assert user.is_admin
        assert user.is_super_admin
    assert installation_config.is_setup_complete() is True


@pytest.mark.parametrize(
    "bad_data",
    [
        _payload(password="short"),
        _payload(timezone="Not/A_Real_Zone"),
        _payload(username="bad user"),
        _payload(currency="US"),
        _payload(currency="US Dollars"),
        {k: v for k, v in _payload().items() if k != "company_name"},
    ],
)
def test_first_setup_bad_input_saves_nothing_and_deletes_file(app, cli_setup, tmp_path, bad_data):
    runner, installation_config = cli_setup
    with app.app_context():
        before_users = User.query.count()
        before_settings = Settings.get_settings()
        before = (before_settings.company_name, before_settings.timezone, before_settings.currency)
    input_path = _write_json(tmp_path / "bad-first-setup.json", bad_data)

    result = runner.invoke(args=["first-setup", "--from-file", str(input_path)])

    assert result.exit_code == 2, result.output
    assert "Invalid setup file" in result.output
    assert not input_path.exists()
    with app.app_context():
        assert User.query.count() == before_users
        settings = Settings.get_settings()
        assert (settings.company_name, settings.timezone, settings.currency) == before
    assert installation_config.is_setup_complete() is False


def test_first_setup_invalid_json_exits_2_and_deletes_file(app, cli_setup, tmp_path):
    runner, installation_config = cli_setup
    input_path = tmp_path / "broken.json"
    input_path.write_text("{not json", encoding="utf-8")

    result = runner.invoke(args=["first-setup", "--from-file", str(input_path)])

    assert result.exit_code == 2
    assert "not valid JSON" in result.output
    assert not input_path.exists()
    assert installation_config.is_setup_complete() is False


def test_first_setup_invalid_utf8_exits_2_and_deletes_file(app, cli_setup, tmp_path):
    runner, installation_config = cli_setup
    input_path = tmp_path / "bad-encoding.json"
    input_path.write_bytes(b"\xff\xfe")

    result = runner.invoke(args=["first-setup", "--from-file", str(input_path)])

    assert result.exit_code == 2
    assert "Invalid setup file" in result.output
    assert not input_path.exists()
    assert installation_config.is_setup_complete() is False


def test_first_setup_accepts_utf8_bom(app, cli_setup, tmp_path):
    runner, installation_config = cli_setup
    input_path = tmp_path / "bom-first-setup.json"
    input_path.write_bytes(b"\xef\xbb\xbf" + json.dumps(_payload()).encode("utf-8"))

    result = runner.invoke(args=["first-setup", "--from-file", str(input_path)])

    assert result.exit_code == 0, result.output
    assert not input_path.exists()
    with app.app_context():
        user = User.query.filter_by(username="boss.user").first()
        assert user is not None
        assert user.is_admin
        assert user.check_password("goodpass123")
    assert installation_config.is_setup_complete() is True


def test_first_setup_exits_nonzero_when_completion_cannot_be_saved(app, cli_setup, tmp_path, monkeypatch):
    runner, installation_config = cli_setup

    def fail_dump(*args, **kwargs):
        raise OSError("disk full")

    monkeypatch.setattr("app.utils.installation.json.dump", fail_dump)
    input_path = _write_json(tmp_path / "first-setup.json", _payload())

    result = runner.invoke(args=["first-setup", "--from-file", str(input_path)])

    assert result.exit_code not in (0, 3), result.output
    assert "Could not save that setup is complete." in result.output
    assert "First setup is complete." not in result.output
    assert not input_path.exists()
    assert installation_config._load_config().get("setup_complete") is not True


def test_first_setup_with_empty_admin_usernames_stays_closed_afterward(
    app, client, cli_setup, tmp_path, monkeypatch
):
    runner, installation_config = cli_setup
    app.config["ADMIN_USERNAMES"] = []
    monkeypatch.setenv("CREATE_DEFAULT_ADMIN", "false")
    monkeypatch.setenv("ALLOW_SELF_REGISTER", "true")
    input_path = _write_json(tmp_path / "first-setup.json", _payload())

    result = runner.invoke(args=["first-setup", "--from-file", str(input_path)])

    assert result.exit_code == 0, result.output
    assert installation_config.is_setup_complete() is True
    with app.app_context():
        settings = Settings.get_settings()
        settings.allow_self_register = True
        db.session.commit()
        original_company = settings.company_name

    response = client.post(
        "/login",
        data={"username": "admin", "password": "strangerpass123"},
        follow_redirects=True,
    )
    assert response.status_code in (200, 302)
    client.get("/")
    with app.app_context():
        stranger = User.query.filter_by(username="admin").first()
        assert stranger is not None
        assert stranger.role == "user"
        assert not stranger.is_admin
        assert not stranger.is_super_admin

    response = client.post(
        "/setup",
        data={"company_name": "Late Co", "timezone": "UTC"},
        follow_redirects=False,
    )
    assert response.status_code in (302, 303)
    with app.app_context():
        assert Settings.get_settings().company_name == original_company

    client.get("/logout", follow_redirects=True)
    login_response = client.post(
        "/login",
        data={"username": "boss.user", "password": "goodpass123"},
        follow_redirects=False,
    )
    assert login_response.status_code in (302, 303)
    assert "/login" not in login_response.headers.get("Location", "")
    assert client.get("/timesheet").status_code == 200


def test_first_setup_rejects_non_admin_username_conflict(app, cli_setup, tmp_path):
    runner, installation_config = cli_setup
    with app.app_context():
        regular = User(username="boss.user", role="user")
        regular.is_active = True
        db.session.add(regular)
        db.session.commit()
        regular_id = regular.id
        user_count = User.query.count()

    input_path = _write_json(tmp_path / "first-setup.json", _payload())

    result = runner.invoke(args=["first-setup", "--from-file", str(input_path)])

    assert result.exit_code == 2
    assert not input_path.exists()
    with app.app_context():
        user = User.query.get(regular_id)
        assert user.role == "user"
        assert not user.has_password
        assert User.query.count() == user_count
    assert installation_config.is_setup_complete() is False
