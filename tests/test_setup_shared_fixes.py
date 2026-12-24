"""Shared setup/default fixes: startup admin, stats, updates, dates, logs, backups, SQLite."""

import importlib.util
import logging
import os
import sqlite3
import subprocess
import sys
import time
from pathlib import Path
from unittest.mock import patch
from zipfile import ZIP_DEFLATED, ZipFile

import pytest
from sqlalchemy import text

from app import _apply_sqlite_file_pragmas, _is_sqlite_file_database, db
from app.config.analytics_defaults import TELE_ENABLED_DEFAULT, get_analytics_config
from app.models import Settings, User
from app.services.version_service import VersionService
from app.utils.backup import _sqlite_online_backup, create_backup, restore_backup
from app.utils.database_bootstrap import ensure_bootstrap_users, ensure_super_admin_exists
from app.utils.deleted_usernames import get_configured_admin_usernames, is_configured_admin_username
from app.utils.setup_logging import setup_logging


def _make_dir_link(target: Path, link: Path) -> None:
    try:
        os.symlink(target, link, target_is_directory=True)
    except OSError:
        if os.name == "nt":
            subprocess.run(["cmd", "/c", "mklink", "/J", str(link), str(target)], check=True, capture_output=True)
        else:
            raise


# --- CREATE_DEFAULT_ADMIN and admin-name handling ------------------------------------------------


def test_create_default_admin_false_skips_startup_admin_paths(app, runner, monkeypatch):
    app.config["ADMIN_USERNAMES"] = ["admin"]
    app.config["ADMIN_BOOTSTRAP_PASSWORD"] = "bootstrap123"
    monkeypatch.setenv("CREATE_DEFAULT_ADMIN", "false")

    with app.app_context():
        regular = User(username="admin", role="user")
        regular.is_active = True
        db.session.add(regular)
        db.session.commit()
        regular_id = regular.id

    with app.app_context():
        ensure_bootstrap_users(app)
        ensure_super_admin_exists(app)

    result = runner.invoke(args=["init-db"])
    assert result.exit_code == 0, result.output

    with app.app_context():
        user = User.query.get(regular_id)
        assert user.role == "user"
        assert not user.is_admin
        assert not user.is_super_admin


def test_docker_ensure_default_data_skips_admin_when_disabled(app, monkeypatch):
    start_fixed = Path(__file__).resolve().parents[1] / "docker" / "start-fixed.py"
    spec = importlib.util.spec_from_file_location("start_fixed_setup_test", start_fixed)
    module = importlib.util.module_from_spec(spec)
    assert spec.loader is not None
    spec.loader.exec_module(module)

    app.config["ADMIN_USERNAMES"] = ["admin"]
    monkeypatch.setenv("CREATE_DEFAULT_ADMIN", "false")

    assert module.ensure_default_data(app) is True
    with app.app_context():
        assert User.query.filter_by(username="admin").first() is None


def test_empty_admin_usernames_does_not_fall_back_or_promote_on_login(app, client, monkeypatch):
    app.config["ADMIN_USERNAMES"] = []
    monkeypatch.setenv("CREATE_DEFAULT_ADMIN", "false")
    monkeypatch.setenv("ALLOW_SELF_REGISTER", "true")

    assert get_configured_admin_usernames({"ADMIN_USERNAMES": []}) == []
    assert is_configured_admin_username("admin", config={"ADMIN_USERNAMES": []}) is False

    with app.app_context():
        settings = Settings.get_settings()
        settings.allow_self_register = True
        db.session.commit()
        existing = User(username="admin", role="user")
        existing.is_active = True
        existing.set_password("password123")
        db.session.add(existing)
        db.session.commit()
        existing_id = existing.id

    response = client.post(
        "/login",
        data={"username": "admin", "password": "password123"},
        follow_redirects=True,
    )
    assert response.status_code in (200, 302)
    client.get("/")  # trigger before_request promotion hook too

    with app.app_context():
        user = User.query.get(existing_id)
        assert user.role == "user"
        assert not user.is_admin
        assert not user.is_super_admin


def test_empty_admin_usernames_does_not_make_self_registered_admin(app, client, monkeypatch):
    app.config["ADMIN_USERNAMES"] = []
    monkeypatch.setenv("CREATE_DEFAULT_ADMIN", "false")
    monkeypatch.setenv("ALLOW_SELF_REGISTER", "true")

    with app.app_context():
        settings = Settings.get_settings()
        settings.allow_self_register = True
        db.session.commit()

    response = client.post(
        "/login",
        data={"username": "admin", "password": "newuserpass123"},
        follow_redirects=True,
    )
    assert response.status_code in (200, 302)
    client.get("/")

    with app.app_context():
        user = User.query.filter_by(username="admin").first()
        assert user is not None
        assert user.role == "user"
        assert not user.is_admin


@pytest.mark.parametrize("path", ["self-register-local", "self-register-none", "existing-login"])
def test_create_default_admin_false_blocks_configured_username_admin_role(app, monkeypatch, path):
    app.config["ADMIN_USERNAMES"] = ["admin"]
    app.config["AUTH_METHOD"] = "none" if path == "self-register-none" else "local"
    monkeypatch.setenv("CREATE_DEFAULT_ADMIN", "false")
    monkeypatch.setenv("ALLOW_SELF_REGISTER", "true")

    with app.app_context():
        settings = Settings.get_settings()
        settings.allow_self_register = True
        if path == "existing-login":
            existing = User(username="admin", role="user")
            existing.is_active = True
            existing.set_password("password123")
            db.session.add(existing)
        db.session.commit()

    client = app.test_client()
    response = client.post(
        "/login",
        data={
            "username": "admin",
            "password": "" if path == "self-register-none" else "password123",
        },
        follow_redirects=True,
    )
    assert response.status_code in (200, 302)
    client.get("/timesheet")

    with app.app_context():
        user = User.query.filter_by(username="admin").first()
        assert user is not None
        assert user.role == "user"
        assert not user.is_admin
        assert not user.is_super_admin


def test_root_app_cli_honors_create_default_admin_false(tmp_path):
    root = Path(__file__).resolve().parents[1]
    db_path = tmp_path / "root-app.sqlite"
    env = os.environ.copy()
    env.update(
        {
            "FLASK_ENV": "testing",
            "CREATE_DEFAULT_ADMIN": "false",
            "ADMIN_USERNAMES": "admin",
            "DATABASE_URL": f"sqlite:///{db_path.as_posix()}",
            "UPLOAD_FOLDER": str(tmp_path / "uploads"),
            "INSTALLATION_CONFIG_DIR": str(tmp_path / "config"),
            "SECRET_KEY": "test-secret-key",
        }
    )

    init_result = subprocess.run(
        [sys.executable, "-B", "-m", "flask", "--app", "app.py", "init-db"],
        cwd=root,
        env=env,
        capture_output=True,
        text=True,
        check=False,
    )
    assert init_result.returncode == 0, init_result.stdout + init_result.stderr

    check = sqlite3.connect(db_path)
    try:
        assert check.execute("SELECT username FROM users WHERE username = 'admin'").fetchall() == []
    finally:
        check.close()

    create_result = subprocess.run(
        [sys.executable, "-B", "-m", "flask", "--app", "app.py", "create-admin"],
        cwd=root,
        env=env,
        input="another-admin\n",
        capture_output=True,
        text=True,
        check=False,
    )
    assert create_result.returncode != 0
    assert "first-setup" in (create_result.stdout + create_result.stderr)


# --- Setup POST guard ----------------------------------------------------------------------------


def test_setup_post_requires_signed_in_admin_when_default_admin_disabled(app, client, installation_config, monkeypatch):
    monkeypatch.setattr("app.routes.setup.get_installation_config", lambda: installation_config)
    app.config["ADMIN_USERNAMES"] = []
    monkeypatch.setenv("CREATE_DEFAULT_ADMIN", "false")

    with app.app_context():
        original_company = Settings.get_settings().company_name

    assert client.get("/setup").status_code == 200
    response = client.post("/setup", data={"company_name": "Stranger Co", "timezone": "UTC"})
    assert response.status_code == 403
    assert installation_config.is_setup_complete() is False

    with app.app_context():
        regular = User(username="regular-user", role="user")
        regular.is_active = True
        regular.set_password("password123")
        db.session.add(regular)
        admin = User(username="signed-in-admin", role="admin")
        admin.is_active = True
        admin.set_password("password123")
        db.session.add(admin)
        db.session.commit()

    client.post("/login", data={"username": "regular-user", "password": "password123"}, follow_redirects=True)
    response = client.post("/setup", data={"company_name": "Regular Co", "timezone": "UTC"})
    assert response.status_code == 403
    assert installation_config.is_setup_complete() is False

    client.get("/logout", follow_redirects=True)
    client.post("/login", data={"username": "signed-in-admin", "password": "password123"}, follow_redirects=True)
    response = client.post("/setup", data={"company_name": "Admin Co", "timezone": "UTC"}, follow_redirects=False)
    assert response.status_code in (302, 303)
    assert installation_config.is_setup_complete() is True

    with app.app_context():
        assert Settings.get_settings().company_name == "Admin Co"
        assert Settings.get_settings().company_name != original_company

    # After first-setup / setup completion, /setup redirects and does not accept a POST.
    stranger_client = app.test_client()
    response = stranger_client.post("/setup", data={"company_name": "After Co", "timezone": "UTC"}, follow_redirects=False)
    assert response.status_code in (302, 303)
    with app.app_context():
        assert Settings.get_settings().company_name == "Admin Co"


# --- Statistics off by default -------------------------------------------------------------------


def test_statistics_off_by_default_in_config_installation_and_setup_page(
    app, client, admin_user, installation_config, monkeypatch
):
    assert TELE_ENABLED_DEFAULT == "false"
    assert get_analytics_config()["telemetry_enabled_default"] is False

    installation_config.mark_setup_complete()
    assert installation_config.get_telemetry_preference() is False

    monkeypatch.setattr("app.routes.setup.get_installation_config", lambda: installation_config)
    monkeypatch.setenv("CREATE_DEFAULT_ADMIN", "true")
    Path(installation_config.config_path).write_text("{}", encoding="utf-8")
    installation_config._config = {}

    response = client.get("/setup")
    assert response.status_code == 200
    html = response.get_data(as_text=True)
    checkbox_line = next(line for line in html.splitlines() if 'name="telemetry_enabled"' in line)
    assert "checked" not in checkbox_line
    assert "off by default" in html.lower()
    assert "on by default" not in html.lower()

    client.post(
        "/login",
        data={"username": admin_user.username, "password": "password123"},
        follow_redirects=True,
    )
    admin_response = client.get("/admin/telemetry")
    assert admin_response.status_code == 200
    assert "share by default" not in admin_response.get_data(as_text=True).lower()


# --- Update check --------------------------------------------------------------------------------


def test_empty_update_repo_makes_no_network_call_and_shows_no_notice(app):
    app.config["VERSION_CHECK_GITHUB_REPO"] = ""
    with app.app_context():
        with patch("app.services.version_service.requests.get") as fake_get:
            assert VersionService._fetch_from_github_api() is None
            assert VersionService.get_latest_release() is None
            out = VersionService.build_check_response(None)
            fake_get.assert_not_called()
    assert out["update_available"] is False
    assert out["latest_version"] is None


# --- Windows-safe dates --------------------------------------------------------------------------


def test_timesheet_day_and_week_render_without_platform_strftime(app, authenticated_client):
    day_response = authenticated_client.get("/timesheet?date=2026-11-16")
    assert day_response.status_code == 200
    day_html = day_response.get_data(as_text=True)
    assert "16 Nov" in day_html

    week_response = authenticated_client.get("/timesheet/week?date=2026-11-16")
    assert week_response.status_code == 200
    week_html = week_response.get_data(as_text=True)
    assert "16 Nov" in week_html
    assert "22 Nov 2026" in week_html


def test_timesheet_week_days_one_to_nine_have_no_leading_zero(app, authenticated_client):
    cases = [
        ("2026-01-04", "4 Jan 2026", "04 Jan 2026"),
        ("2026-01-05", "5 Jan –", "05 Jan –"),
        ("2026-02-01", "1 Feb 2026", "01 Feb 2026"),
        ("2026-02-02", "2 Feb –", "02 Feb –"),
        ("2026-02-02", "8 Feb 2026", "08 Feb 2026"),
        ("2026-02-09", "9 Feb –", "09 Feb –"),
        ("2026-04-06", "6 Apr –", "06 Apr –"),
        ("2026-05-03", "3 May 2026", "03 May 2026"),
        ("2026-06-07", "7 Jun 2026", "07 Jun 2026"),
    ]
    for query_date, expected, padded in cases:
        response = authenticated_client.get(f"/timesheet/week?date={query_date}")
        assert response.status_code == 200
        html = response.get_data(as_text=True)
        assert expected in html
        assert padded not in html


# --- Logging -------------------------------------------------------------------------------------


def test_setup_logging_puts_app_jsonl_next_to_log_file(app, tmp_path, monkeypatch):
    app_logger = app.logger
    root_logger = logging.getLogger()
    tt_logger = logging.getLogger("timetracker")
    old_app_handlers = list(app_logger.handlers)
    old_root_handlers = list(root_logger.handlers)
    old_tt_handlers = list(tt_logger.handlers)

    log_file = tmp_path / "my-logs" / "timetracker.log"
    monkeypatch.setenv("LOG_FILE", str(log_file))
    monkeypatch.setenv("LOG_LEVEL", "INFO")
    try:
        setup_logging(app)
        json_log = tmp_path / "my-logs" / "app.jsonl"
        assert log_file.exists()
        assert json_log.exists()
        handler_paths = {getattr(handler, "baseFilename", None) for handler in tt_logger.handlers}
        assert str(json_log.resolve()) in handler_paths
    finally:
        for handler in list(app_logger.handlers) + list(root_logger.handlers) + list(tt_logger.handlers):
            try:
                handler.close()
            except Exception:
                pass
        app_logger.handlers = old_app_handlers
        root_logger.handlers = old_root_handlers
        tt_logger.handlers = old_tt_handlers


# --- SQLite settings -----------------------------------------------------------------------------


def test_sqlite_file_pragmas_set_wal_timeout_and_normal_without_foreign_keys(tmp_path):
    assert _is_sqlite_file_database(f"sqlite:///{(tmp_path / 'file.db').as_posix()}")
    assert not _is_sqlite_file_database("sqlite:///:memory:")
    assert not _is_sqlite_file_database("sqlite://")
    assert not _is_sqlite_file_database("postgresql+psycopg2://user:pass@localhost/db")

    conn = sqlite3.connect(tmp_path / "pragmas.db")
    try:
        _apply_sqlite_file_pragmas(conn)
        assert conn.execute("PRAGMA journal_mode").fetchone()[0].lower() == "wal"
        assert conn.execute("PRAGMA busy_timeout").fetchone()[0] == 30000
        assert conn.execute("PRAGMA synchronous").fetchone()[0] == 1
        assert conn.execute("PRAGMA foreign_keys").fetchone()[0] == 0
    finally:
        conn.close()


def test_sqlite_file_pragmas_do_not_fight_test_plugin(app):
    with app.app_context():
        assert db.session.execute(text("PRAGMA busy_timeout")).scalar() == 30000
        assert str(db.session.execute(text("PRAGMA journal_mode")).scalar()).lower() in ("wal", "memory")
        assert db.session.execute(text("PRAGMA synchronous")).scalar() in (0, 1)


# --- Backups -------------------------------------------------------------------------------------


def test_sqlite_backup_captures_uncheckpointed_wal_data(app, tmp_path, monkeypatch):
    live = tmp_path / "live.sqlite"
    writer = sqlite3.connect(live)
    writer.execute("PRAGMA journal_mode=WAL")
    writer.execute("PRAGMA wal_autocheckpoint=0")
    writer.execute("CREATE TABLE wal_probe (value TEXT)")
    writer.execute("INSERT INTO wal_probe VALUES ('in wal')")
    writer.commit()
    assert Path(str(live) + "-wal").exists()

    class DummySettings:
        def to_dict(self):
            return {}

    monkeypatch.setitem(app.config, "SQLALCHEMY_DATABASE_URI", f"sqlite:///{live.as_posix()}")
    monkeypatch.setitem(app.config, "BACKUP_FOLDER", str(tmp_path / "backups"))
    monkeypatch.setitem(app.config, "UPLOAD_FOLDER", str(tmp_path / "data_uploads"))
    monkeypatch.setattr("app.models.settings.Settings.get_settings", classmethod(lambda cls: DummySettings()))
    monkeypatch.setattr("app.utils.backup._get_alembic_revision", lambda session: None)

    try:
        archive = create_backup(app)
    finally:
        writer.close()

    with ZipFile(archive) as zf:
        restored = tmp_path / "restored.sqlite"
        restored.write_bytes(zf.read("db.sqlite"))
    check = sqlite3.connect(restored)
    try:
        assert check.execute("SELECT value FROM wal_probe").fetchall() == [("in wal",)]
    finally:
        check.close()


def test_sqlite_restore_can_write_into_existing_wal_file(tmp_path):
    source = tmp_path / "source.sqlite"
    src = sqlite3.connect(source)
    src.execute("CREATE TABLE restored (value TEXT)")
    src.execute("INSERT INTO restored VALUES ('new')")
    src.commit()
    src.close()

    target = tmp_path / "target.sqlite"
    dst = sqlite3.connect(target)
    dst.execute("PRAGMA journal_mode=WAL")
    dst.execute("CREATE TABLE restored (value TEXT)")
    dst.execute("INSERT INTO restored VALUES ('old')")
    dst.commit()
    dst.close()

    _sqlite_online_backup(source, target)

    check = sqlite3.connect(target)
    try:
        assert check.execute("SELECT value FROM restored").fetchall() == [("new",)]
    finally:
        check.close()


def test_sqlite_backup_and_restore_stop_when_database_is_locked(app, tmp_path, monkeypatch):
    source = tmp_path / "source.sqlite"
    src = sqlite3.connect(source)
    src.execute("CREATE TABLE probe (value TEXT)")
    src.execute("INSERT INTO probe VALUES ('new')")
    src.commit()
    src.close()

    dest = tmp_path / "dest.sqlite"
    locker = sqlite3.connect(dest)
    locker.execute("CREATE TABLE probe (value TEXT)")
    locker.commit()
    locker.execute("BEGIN IMMEDIATE")
    locker.execute("INSERT INTO probe VALUES ('held')")
    started = time.monotonic()
    try:
        with pytest.raises(TimeoutError, match="busy"):
            _sqlite_online_backup(source, dest, timeout_seconds=0.2)
    finally:
        locker.rollback()
        locker.close()
    assert time.monotonic() - started < 2

    live = tmp_path / "live.sqlite"
    live_db = sqlite3.connect(live)
    live_db.execute("CREATE TABLE probe (value TEXT)")
    live_db.execute("INSERT INTO probe VALUES ('old')")
    live_db.commit()
    live_db.close()

    archive = tmp_path / "backup.zip"
    with ZipFile(archive, "w", compression=ZIP_DEFLATED) as zf:
        zf.write(source, "db.sqlite")

    monkeypatch.setitem(app.config, "SQLALCHEMY_DATABASE_URI", f"sqlite:///{live.as_posix()}")
    monkeypatch.setattr("app.utils.backup._SQLITE_RESTORE_TIMEOUT_SECONDS", 0.2)
    monkeypatch.setattr("flask_migrate.upgrade", lambda *args, **kwargs: None)

    locker = sqlite3.connect(live)
    locker.execute("BEGIN IMMEDIATE")
    locker.execute("INSERT INTO probe VALUES ('held')")
    try:
        ok, message = restore_backup(app, str(archive))
    finally:
        locker.rollback()
        locker.close()

    assert ok is False
    assert message == "Failed to write SQLite database file"


def test_backup_restores_program_uploads_and_static_uploads(app, tmp_path, monkeypatch):
    monkeypatch.setattr("flask_migrate.upgrade", lambda *args, **kwargs: None)
    program_root = tmp_path / "program"
    app_root = program_root / "app"
    static_uploads = app_root / "static" / "uploads"
    logo = static_uploads / "logos" / "logo.txt"
    logo.parent.mkdir(parents=True)
    logo.write_text("logo", encoding="utf-8")

    program_uploads = program_root / "uploads"
    deed = program_uploads / "client_attachments" / "deed.pdf"
    deed.parent.mkdir(parents=True)
    deed.write_bytes(b"deed")
    chat = program_uploads / "chat_attachments" / "note.txt"
    chat.parent.mkdir(parents=True)
    chat.write_text("chat", encoding="utf-8")

    data_uploads = tmp_path / "data_uploads"
    receipt = data_uploads / "receipts" / "receipt.pdf"
    receipt.parent.mkdir(parents=True)
    receipt.write_bytes(b"receipt")

    monkeypatch.setattr(app, "root_path", str(app_root))
    monkeypatch.setitem(app.config, "UPLOAD_FOLDER", str(data_uploads))
    monkeypatch.setitem(app.config, "BACKUP_FOLDER", str(tmp_path / "backups"))

    with app.app_context():
        archive = create_backup(app)

    with ZipFile(archive) as zf:
        names = set(zf.namelist())
    assert "app_uploads/client_attachments/deed.pdf" in names
    assert "app_uploads/chat_attachments/note.txt" in names
    assert "uploads/logos/logo.txt" in names
    assert "data_uploads/receipts/receipt.pdf" in names

    for path in (deed, chat, logo, receipt):
        path.unlink()

    with app.app_context():
        ok, message = restore_backup(app, archive)
    assert ok, message
    assert deed.read_bytes() == b"deed"
    assert chat.read_text(encoding="utf-8") == "chat"
    assert logo.read_text(encoding="utf-8") == "logo"
    assert receipt.read_bytes() == b"receipt"


@pytest.mark.parametrize("target_kind", ["upload_folder", "static_uploads"])
def test_app_uploads_not_stored_twice_when_linked_to_same_folder(app, tmp_path, monkeypatch, target_kind):
    program_root = tmp_path / "program"
    app_root = program_root / "app"
    static_uploads = app_root / "static" / "uploads"
    static_uploads.mkdir(parents=True)
    data_uploads = tmp_path / "data_uploads"
    data_uploads.mkdir()

    if target_kind == "upload_folder":
        target = data_uploads
    else:
        target = static_uploads
    sample = target / "client_attachments" / "same.txt"
    sample.parent.mkdir(parents=True)
    sample.write_text("same", encoding="utf-8")

    program_uploads = program_root / "uploads"
    _make_dir_link(target, program_uploads)

    monkeypatch.setattr(app, "root_path", str(app_root))
    monkeypatch.setitem(app.config, "UPLOAD_FOLDER", str(data_uploads))
    monkeypatch.setitem(app.config, "BACKUP_FOLDER", str(tmp_path / "backups"))

    with app.app_context():
        archive = create_backup(app)

    with ZipFile(archive) as zf:
        names = set(zf.namelist())
    assert not any(name.startswith("app_uploads/") for name in names)
    expected_prefix = "data_uploads/" if target_kind == "upload_folder" else "uploads/"
    assert f"{expected_prefix}client_attachments/same.txt" in names


def test_backup_follows_symlinked_app_uploads_folder(app, tmp_path, monkeypatch):
    program_root = tmp_path / "program"
    app_root = program_root / "app"
    (app_root / "static" / "uploads").mkdir(parents=True)
    external_uploads = tmp_path / "external_uploads"
    attachment = external_uploads / "quote_attachments" / "quote.pdf"
    attachment.parent.mkdir(parents=True)
    attachment.write_bytes(b"quote")
    _make_dir_link(external_uploads, program_root / "uploads")

    monkeypatch.setattr(app, "root_path", str(app_root))
    monkeypatch.setitem(app.config, "UPLOAD_FOLDER", str(tmp_path / "data_uploads"))
    monkeypatch.setitem(app.config, "BACKUP_FOLDER", str(tmp_path / "backups"))

    with app.app_context():
        archive = create_backup(app)

    with ZipFile(archive) as zf:
        assert "app_uploads/quote_attachments/quote.pdf" in zf.namelist()


def test_old_backup_without_app_uploads_still_restores(app, tmp_path, monkeypatch):
    monkeypatch.setattr("flask_migrate.upgrade", lambda *args, **kwargs: None)
    program_root = tmp_path / "program"
    app_root = program_root / "app"
    static_uploads = app_root / "static" / "uploads"
    logo = static_uploads / "logos" / "logo.txt"
    logo.parent.mkdir(parents=True)
    logo.write_text("logo", encoding="utf-8")
    data_uploads = tmp_path / "data_uploads"
    receipt = data_uploads / "receipts" / "receipt.pdf"
    receipt.parent.mkdir(parents=True)
    receipt.write_bytes(b"receipt")

    monkeypatch.setattr(app, "root_path", str(app_root))
    monkeypatch.setitem(app.config, "UPLOAD_FOLDER", str(data_uploads))
    monkeypatch.setitem(app.config, "BACKUP_FOLDER", str(tmp_path / "backups"))

    with app.app_context():
        archive = create_backup(app)

    old_archive = tmp_path / "old-format.zip"
    with ZipFile(archive) as src, ZipFile(old_archive, "w", compression=ZIP_DEFLATED) as dst:
        for item in src.infolist():
            if not item.filename.startswith("app_uploads/"):
                dst.writestr(item, src.read(item.filename))

    logo.unlink()
    receipt.unlink()
    with app.app_context():
        ok, message = restore_backup(app, old_archive)
    assert ok, message
    assert logo.read_text(encoding="utf-8") == "logo"
    assert receipt.read_bytes() == b"receipt"


def test_backup_db_command_captures_uncheckpointed_wal_data(app, tmp_path, monkeypatch):
    live = tmp_path / "live.sqlite"
    writer = sqlite3.connect(live)
    writer.execute("PRAGMA journal_mode=WAL")
    writer.execute("PRAGMA wal_autocheckpoint=0")
    writer.execute("CREATE TABLE wal_probe (value TEXT)")
    writer.execute("INSERT INTO wal_probe VALUES ('in wal')")
    writer.commit()
    monkeypatch.setattr("app.config.Config.SQLALCHEMY_DATABASE_URI", f"sqlite:///{live.as_posix()}")
    try:
        result = app.test_cli_runner().invoke(args=["backup-db"])
    finally:
        writer.close()
    assert result.exit_code == 0, result.output
    copies = list((tmp_path / "backups").glob("*.db"))
    assert len(copies) == 1
    check = sqlite3.connect(copies[0])
    try:
        assert check.execute("SELECT value FROM wal_probe").fetchall() == [("in wal",)]
    finally:
        check.close()
