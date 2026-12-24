import base64
import importlib.util
import json
import os
import shutil
import sqlite3
import sys
from pathlib import Path
from types import SimpleNamespace

import pytest


REPO_ROOT = Path(__file__).resolve().parents[1]
INSTALLER_DIR = REPO_ROOT / "scripts" / "windows-installer"


def _load_script(name: str, filename: str):
    spec = importlib.util.spec_from_file_location(name, INSTALLER_DIR / filename)
    module = importlib.util.module_from_spec(spec)
    assert spec.loader is not None
    spec.loader.exec_module(module)
    return module


build = _load_script("windows_installer_build", "build.py")
server = _load_script("windows_installer_server", "server.py")
PRODUCT = json.loads((INSTALLER_DIR / "product.json").read_text(encoding="utf-8"))


def _write_answers(path: Path, **overrides) -> None:
    answers = {
        "username": "lawyer.one",
        "password": "correct-horse-battery",
        "company_name": "Example Law Office",
        "currency": "usd",
        "network": False,
    }
    answers.update(overrides)
    path.write_text(json.dumps(answers), encoding="utf-8")


def _read_records(db_path: Path) -> list[str]:
    with sqlite3.connect(db_path) as conn:
        return [row[0] for row in conn.execute("SELECT value FROM records ORDER BY id")]


def test_product_json_is_single_source(tmp_path, monkeypatch):
    setup_text = (INSTALLER_DIR / "setup.iss").read_text(encoding="utf-8")
    for key in ("name", "short_name", "version", "publisher"):
        assert PRODUCT[key]
        assert PRODUCT[key] not in setup_text
    assert str(PRODUCT["default_port"]) not in setup_text

    assert build.load_product(INSTALLER_DIR / "product.json") == PRODUCT
    assert server.load_product(INSTALLER_DIR) == PRODUCT

    stage = tmp_path / "stage"
    stage.mkdir()
    captured = {}

    def fake_run(command, cwd=None, check=True):
        captured["command"] = list(command)
        output = stage / f"{PRODUCT['short_name']}-Setup-{PRODUCT['version']}.exe"
        output.write_bytes(b"fake installer")
        return SimpleNamespace(returncode=0, stdout="", stderr="")

    monkeypatch.setattr(build, "_iscc_command", lambda: "iscc")
    monkeypatch.setattr(build, "_run", fake_run)

    output = build.compile_installer(stage=stage, product=PRODUCT)
    assert output.is_file()

    command = captured["command"]
    expected_defines = {
        "ProductName": PRODUCT["name"],
        "ShortName": PRODUCT["short_name"],
        "Version": PRODUCT["version"],
        "Publisher": PRODUCT["publisher"],
        "DefaultPort": PRODUCT["default_port"],
    }
    for name, value in expected_defines.items():
        assert f"/D{name}={value}" in command


def test_choose_port_returns_first_free_and_tries_twenty(monkeypatch):
    attempts = []
    occupied = {8200, 8201}

    class FakeSocket:
        def __init__(self, *args, **kwargs):
            pass

        def __enter__(self):
            return self

        def __exit__(self, *args):
            return False

        def bind(self, address):
            attempts.append(address[1])
            if address[1] in occupied:
                raise OSError("Address already in use")

    monkeypatch.setattr(server.socket, "socket", FakeSocket)

    assert server.choose_port(8200) == 8202
    assert attempts == [8200, 8201, 8202]

    attempts.clear()
    occupied.update(range(8300, 8320))
    with pytest.raises(server.SetupError, match="No free port was found from 8300 to 8319"):
        server.choose_port(8300)
    assert attempts == list(range(8300, 8320))


def test_build_environment_has_required_settings_and_pango(tmp_path, monkeypatch):
    data = (tmp_path / "data").resolve()
    program = (tmp_path / "program").resolve()
    program.mkdir()
    encryption_key = server.generate_settings_encryption_key()
    settings = {
        "SECRET_KEY": "s" * 48,
        "SETTINGS_ENCRYPTION_KEY": encryption_key,
        "port": 8123,
        "network": True,
    }
    monkeypatch.setenv("TT_BOOTSTRAP_MODE", "migrate")
    monkeypatch.setenv("WEASYPRINT_DLL_DIRECTORIES", "old-pango")
    monkeypatch.setattr(server, "computer_name", lambda: "office-pc")

    env = server.build_environment(data, program, settings, PRODUCT)

    assert env["DATABASE_URL"] == f"sqlite:///{data.as_posix()}/timeandbilling.db"
    assert "/" in env["DATABASE_URL"]
    assert "\\" not in env["DATABASE_URL"].split("sqlite:///", 1)[1]
    assert env["SECRET_KEY"] == settings["SECRET_KEY"]
    assert len(env["SECRET_KEY"]) >= 32
    assert base64.urlsafe_b64decode(encryption_key) and len(base64.urlsafe_b64decode(encryption_key)) == 32
    assert env["SETTINGS_ENCRYPTION_KEY"] == encryption_key
    assert env["DATA_DIR"] == str(data)
    assert env["UPLOAD_FOLDER"] == str(data / "uploads")
    assert env["BACKUP_FOLDER"] == str(data / "backups")
    assert env["INSTALLATION_CONFIG_DIR"] == str(data)
    assert env["LOG_FILE"] == str(data / "logs" / "timetracker.log")
    assert env["FLASK_APP"] == "app"
    assert env["FLASK_ENV"] == "production"
    assert env["CREATE_DEFAULT_ADMIN"] == "false"
    assert env["ADMIN_USERNAMES"] == ""
    assert env["ALLOW_SELF_REGISTER"] == "false"
    assert env["ENABLE_TELEMETRY"] == "false"
    assert env["VERSION_CHECK_GITHUB_REPO"] == ""
    assert env["SESSION_COOKIE_SECURE"] == "false"
    assert env["REMEMBER_COOKIE_SECURE"] == "false"
    assert env["CSRF_COOKIE_SECURE"] == "false"
    assert env["WTF_CSRF_SSL_STRICT"] == "false"
    assert env["PREFERRED_URL_SCHEME"] == "http"
    assert env["APP_BASE_URL"] == "http://office-pc:8123"
    trusted = set(env["WTF_CSRF_TRUSTED_ORIGINS"].split(","))
    assert trusted == {"http://office-pc:8123", "http://localhost:8123"}
    assert env["PYTHONUTF8"] == "1"
    assert "TT_BOOTSTRAP_MODE" not in env
    assert "WEASYPRINT_DLL_DIRECTORIES" not in env

    (tmp_path / "pango").mkdir()
    env_with_pango = server.build_environment(data, program, settings, PRODUCT)
    assert Path(env_with_pango["WEASYPRINT_DLL_DIRECTORIES"]).resolve() == (tmp_path / "pango").resolve()


def test_detect_timezone_uses_the_windows_mapping_and_falls_back(monkeypatch):
    monkeypatch.setattr(server, "_windows_time_zone_name", lambda: "Mountain Standard Time")
    assert server.detect_timezone() == "America/Denver"

    monkeypatch.setattr(server, "_windows_time_zone_name", lambda: "Not a real zone")
    assert server.detect_timezone() == "UTC"

    monkeypatch.setattr(server, "_windows_time_zone_name", lambda: None)
    assert server.detect_timezone() == "UTC"


def test_forwarded_headers_are_stripped_before_app():
    environ = {
        "FORWARDED": "for=203.0.113.1",
        "HTTP_FORWARDED": "for=203.0.113.2",
        "HTTP_X_FORWARDED": "203.0.113.3",
        "HTTP_X_FORWARDED_FOR": "203.0.113.4",
        "HTTP_X_FORWARDED_PROTO": "https",
        "HTTP_X_FORWARDED_HOST": "evil.example",
        "HTTP_X_FORWARDED_PORT": "443",
        "X-Forwarded-For": "203.0.113.5",
        "HTTP_X_FORWARDED_EXTRA": "drop",
        "HTTP_X_NOT_FORWARDED": "keep",
        "REMOTE_ADDR": "10.0.0.5",
    }
    server.strip_forwarded_headers(environ)
    assert set(environ) == {"HTTP_X_NOT_FORWARDED", "REMOTE_ADDR"}
    assert environ["REMOTE_ADDR"] == "10.0.0.5"

    seen = {}

    def app(inner_environ, start_response):
        seen.update(inner_environ)
        start_response("200 OK", [])
        return [b"ok"]

    middleware = server.ForwardedHeaderStripMiddleware(app)
    response = middleware(
        {
            "PATH_INFO": "/",
            "REQUEST_METHOD": "GET",
            "HTTP_FORWARDED": "for=203.0.113.1",
            "FORWARDED": "for=203.0.113.1",
            "HTTP_X_FORWARDED_HOST": "evil.example",
            "HTTP_X_FORWARDED_PROTO": "https",
        },
        lambda *args: None,
    )
    assert list(response) == [b"ok"]
    assert seen == {"PATH_INFO": "/", "REQUEST_METHOD": "GET"}


@pytest.mark.skipif(os.name != "nt", reason="Directory junctions are only available on Windows")
def test_junctions_copy_shipped_files_and_remove_without_data_loss(tmp_path):
    program = tmp_path / "program"
    data = tmp_path / "data"
    uploads = program / "uploads"
    static_uploads = program / "app" / "static" / "uploads"
    uploads.mkdir(parents=True)
    static_uploads.mkdir(parents=True)

    (uploads / "shipped.txt").write_text("shipped", encoding="utf-8")
    (uploads / "both.txt").write_text("new shipped copy", encoding="utf-8")
    (static_uploads / "page.txt").write_text("page", encoding="utf-8")
    (data / "files").mkdir(parents=True)
    (data / "files" / "both.txt").write_text("existing data", encoding="utf-8")

    try:
        server.make_links(program, data)
        assert server.is_reparse_point(uploads)
        assert server.is_reparse_point(static_uploads)
        assert (data / "files" / "both.txt").read_text(encoding="utf-8") == "existing data"
        assert (data / "files" / "shipped.txt").read_text(encoding="utf-8") == "shipped"
        assert (data / "static_uploads" / "page.txt").read_text(encoding="utf-8") == "page"

        (uploads / "made-by-app.txt").write_text("live", encoding="utf-8")
        assert (data / "files" / "made-by-app.txt").read_text(encoding="utf-8") == "live"

        removed = server.remove_links(program)
        assert removed == [uploads, static_uploads]
        assert not os.path.lexists(uploads)
        assert not os.path.lexists(static_uploads)
        assert (data / "files" / "made-by-app.txt").read_text(encoding="utf-8") == "live"
        assert (data / "files" / "both.txt").read_text(encoding="utf-8") == "existing data"

        uploads.mkdir()
        (uploads / "real.txt").write_text("keep", encoding="utf-8")
        assert server.remove_links(program) == []
        assert (uploads / "real.txt").read_text(encoding="utf-8") == "keep"
    finally:
        server.remove_links(program)


def test_setup_runs_migrations_first_setup_and_deletes_answers(tmp_path, monkeypatch):
    data = tmp_path / "data"
    program = tmp_path / "program"
    program.mkdir()
    answers = tmp_path / "answers.json"
    _write_answers(answers, network=True)
    links = []
    commands = []
    contract_files = []
    contract_payload = {}

    monkeypatch.setattr(server, "choose_port", lambda *args, **kwargs: 8123)
    monkeypatch.setattr(server, "make_links", lambda p, d: links.append((Path(p), Path(d))))
    monkeypatch.setattr(server, "detect_timezone", lambda: "America/Denver")

    def fake_run(command, **kwargs):
        command = list(command)
        commands.append((command, dict(kwargs["env"]), Path(kwargs["cwd"])))
        assert command[:3] == [sys.executable, "-m", "flask"]
        if command[3] == "first-setup":
            contract_file = Path(command[5])
            contract_files.append(contract_file)
            assert contract_file.is_file()
            contract_payload.update(json.loads(contract_file.read_text(encoding="utf-8")))
        return SimpleNamespace(returncode=0, stdout="", stderr="")

    monkeypatch.setattr(server.subprocess, "run", fake_run)
    server.run_setup(answers, data, program, PRODUCT)

    assert not answers.exists()
    assert len(commands) == 2
    assert commands[0][0] == [sys.executable, "-m", "flask", "db", "upgrade"]
    assert commands[1][0][:4] == [sys.executable, "-m", "flask", "first-setup"]
    assert commands[1][0][4] == "--from-file"
    assert commands[1][0][5] == str(contract_files[0])
    assert len(contract_files) == 1 and not contract_files[0].exists()
    assert links == [(program.resolve(), data.resolve())]
    assert commands[0][2] == program.resolve()
    assert commands[1][2] == program.resolve()
    assert commands[0][1]["DATABASE_URL"] == f"sqlite:///{data.resolve().as_posix()}/timeandbilling.db"
    assert commands[0][1]["CREATE_DEFAULT_ADMIN"] == "false"
    assert contract_payload == {
        "username": "lawyer.one",
        "password": "correct-horse-battery",
        "company_name": "Example Law Office",
        "timezone": "America/Denver",
        "currency": "USD",
    }

    settings = json.loads((data / "settings.json").read_text(encoding="utf-8"))
    assert settings["port"] == 8123
    assert settings["network"] is True
    assert len(settings["SECRET_KEY"]) >= 32
    assert len(base64.urlsafe_b64decode(settings["SETTINGS_ENCRYPTION_KEY"])) == 32
    for name in ("uploads", "files", "static_uploads", "backups", "logs"):
        assert (data / name).is_dir()


def test_setup_deletes_answers_on_bad_input_and_logs_message(tmp_path, monkeypatch):
    data = tmp_path / "data"
    program = tmp_path / "program"
    program.mkdir()
    answers = tmp_path / "answers.json"
    _write_answers(answers, username="bad name")
    calls = []

    monkeypatch.setattr(server, "choose_port", lambda *args, **kwargs: 8123)
    monkeypatch.setattr(server, "make_links", lambda p, d: calls.append(("links", p, d)))

    code = server.setup_command(
        answers,
        data_dir=data,
        program_root=program,
        product=PRODUCT,
        runner=lambda *args: calls.append(("flask", args)),
    )

    assert code != 0
    assert not answers.exists()
    assert calls == []
    assert not (data / "settings.json").exists()
    assert not (data / "timeandbilling.db").exists()
    log_text = (data / "logs" / "setup.log").read_text(encoding="utf-8")
    assert log_text.strip() == "User name must use only letters, numbers, dot, or dash."
    assert len(log_text.splitlines()) == 1


@pytest.mark.parametrize("fail_on", ["db", "first-setup"])
def test_setup_deletes_answers_when_flask_fails(tmp_path, monkeypatch, fail_on):
    data = tmp_path / "data"
    program = tmp_path / "program"
    program.mkdir()
    answers = tmp_path / "answers.json"
    _write_answers(answers)
    calls = []
    contract_files = []

    monkeypatch.setattr(server, "choose_port", lambda *args, **kwargs: 8123)
    monkeypatch.setattr(server, "make_links", lambda p, d: calls.append(("links", Path(p), Path(d))))

    def fake_run(command, **kwargs):
        command = list(command)
        calls.append(("flask", command[3:]))
        if command[3] == "first-setup":
            contract_files.append(Path(command[5]))
        if command[3] == fail_on:
            return SimpleNamespace(returncode=1, stdout="", stderr="Error: boom\n")
        return SimpleNamespace(returncode=0, stdout="", stderr="")

    monkeypatch.setattr(server.subprocess, "run", fake_run)
    code = server.setup_command(answers, data, program, PRODUCT)

    assert code != 0
    assert not answers.exists()
    assert calls[0] == ("links", program.resolve(), data.resolve())
    assert calls[1] == ("flask", ["db", "upgrade"])
    if fail_on == "first-setup":
        assert len(calls) == 3
        assert calls[2][0] == "flask"
        assert calls[2][1][:2] == ["first-setup", "--from-file"]
        assert calls[2][1][2] == str(contract_files[0])
        assert not contract_files[0].exists()
    else:
        assert len(calls) == 2
    expected = "Database update failed: Error: boom" if fail_on == "db" else "First setup failed: Error: boom"
    log_text = (data / "logs" / "setup.log").read_text(encoding="utf-8")
    assert log_text.strip() == expected
    assert len(log_text.splitlines()) == 1


def test_failed_upgrade_restores_the_database_backup(tmp_path, monkeypatch):
    data = tmp_path / "data"
    program = tmp_path / "program"
    program.mkdir()
    server.create_data_tree(data)
    settings = {
        "SECRET_KEY": "s" * 48,
        "SETTINGS_ENCRYPTION_KEY": server.generate_settings_encryption_key(),
        "port": 8123,
        "network": False,
    }
    (data / "settings.json").write_text(json.dumps(settings), encoding="utf-8")

    db_path = server.database_path(data)
    with sqlite3.connect(db_path) as conn:
        conn.execute("CREATE TABLE records (id INTEGER PRIMARY KEY, value TEXT)")
        conn.execute("INSERT INTO records (value) VALUES ('before update')")
        conn.commit()
    links = []
    commands = []
    monkeypatch.setattr(server, "make_links", lambda p, d: links.append((Path(p), Path(d))))

    def fake_run(command, **kwargs):
        command = list(command)
        commands.append(command)
        assert command[:3] == [sys.executable, "-m", "flask"]
        assert command[3:] == ["db", "upgrade"]
        with sqlite3.connect(db_path) as conn:
            conn.execute("UPDATE records SET value = 'after failed update'")
            conn.commit()
        return SimpleNamespace(returncode=1, stdout="", stderr="Error: migration failed\n")

    monkeypatch.setattr(server.subprocess, "run", fake_run)
    code = server.upgrade_command(data, program, PRODUCT)

    assert code != 0
    assert len(commands) == 1
    assert links == [(program.resolve(), data.resolve())]
    backups = sorted((data / "backups").glob("before-update-*.db"))
    assert len(backups) == 1
    assert _read_records(backups[0]) == ["before update"]
    assert _read_records(db_path) == ["before update"]
    log_text = (data / "logs" / "setup.log").read_text(encoding="utf-8")
    assert log_text.strip() == "Database update failed: Error: migration failed"
    assert len(log_text.splitlines()) == 1


def test_winsw_hash_is_checked_before_any_download(tmp_path, monkeypatch):
    monkeypatch.setattr(build, "WINSW_SHA256", "")

    def fail_download(*args, **kwargs):
        raise AssertionError("network must not be used when the hash is empty")

    monkeypatch.setattr(build.urllib.request, "urlopen", fail_download)
    with pytest.raises(build.BuildError, match="WINSW_SHA256 is empty"):
        build.download_winsw(tmp_path / "stage")


@pytest.mark.skipif(shutil.which("iscc") is None, reason="Inno Setup compiler is not installed")
def test_setup_iss_compiles_with_fake_stage(tmp_path):
    stage = tmp_path / "stage"
    (stage / "program").mkdir(parents=True)
    (stage / "python").mkdir()
    (stage / "service").mkdir()
    (stage / "program" / "server.py").write_text("# fake server\n", encoding="utf-8")
    (stage / "python" / "python.exe").write_bytes(b"fake python")
    (stage / "service" / f"{PRODUCT['short_name']}.exe").write_bytes(b"fake winsw")
    (stage / "THIRD-PARTY-NOTICES").write_text("notices\n", encoding="utf-8")

    output = None
    try:
        output = build.compile_installer(stage=stage, product=PRODUCT)
        assert output.is_file()
        assert output.stat().st_size > 0
    finally:
        if output is not None and output.exists():
            output.unlink()

    assert output is not None and not output.exists()
