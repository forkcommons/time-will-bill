import base64
import hashlib
import importlib.util
import io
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

    options = []

    class FakeSocket:
        def __init__(self, *args, **kwargs):
            pass

        def __enter__(self):
            return self

        def __exit__(self, *args):
            return False

        def setsockopt(self, *args):
            options.append(args)

        def bind(self, address):
            attempts.append(address[1])
            if address[1] in occupied:
                raise OSError("Address already in use")

    monkeypatch.setattr(server.socket, "socket", FakeSocket)
    if os.name == "nt":
        monkeypatch.setattr(server, "_ipv6_available", lambda: False)

    assert server.choose_port(8200) == 8202
    if os.name == "nt":
        assert attempts == [8200, 8201, 8202, 8202]
        assert options
        assert all(option[1] == server.socket.SO_EXCLUSIVEADDRUSE for option in options)
    else:
        assert attempts == [8200, 8201, 8202]

    attempts.clear()
    occupied.update(range(8300, 8320))
    with pytest.raises(server.SetupError, match="No free port was found from 8300 to 8319"):
        server.choose_port(8300)
    assert attempts == list(range(8300, 8320))


@pytest.mark.skipif(os.name != "nt", reason="Windows port checks include IPv6")
def test_choose_port_checks_ipv6_only_sockets_on_windows(monkeypatch):
    attempts = []

    class FakeSocket:
        def __init__(self, family, *args, **kwargs):
            self.family = family
            self.options = []

        def __enter__(self):
            return self

        def __exit__(self, *args):
            return False

        def setsockopt(self, level, option, value):
            self.options.append((level, option, value))

        def bind(self, address):
            attempts.append((self.family, address[0], address[1], tuple(self.options)))

    monkeypatch.setattr(server.socket, "socket", FakeSocket)
    monkeypatch.setattr(server, "_ipv6_available", lambda: True)

    assert server.choose_port(8500) == 8500
    assert [(family, host, port) for family, host, port, _ in attempts] == [
        (server.socket.AF_INET, "127.0.0.1", 8500),
        (server.socket.AF_INET, "0.0.0.0", 8500),
        (server.socket.AF_INET6, "::1", 8500),
        (server.socket.AF_INET6, "::", 8500),
    ]
    for family, _, _, options in attempts:
        assert (server.socket.SOL_SOCKET, server.socket.SO_EXCLUSIVEADDRUSE, 1) in options
        if family == server.socket.AF_INET6:
            assert (server.socket.IPPROTO_IPV6, server.socket.IPV6_V6ONLY, 1) in options

    attempts.clear()
    monkeypatch.setattr(server, "_ipv6_available", lambda: False)
    assert server.choose_port(8500) == 8500
    assert [(family, host, port) for family, host, port, _ in attempts] == [
        (server.socket.AF_INET, "127.0.0.1", 8500),
        (server.socket.AF_INET, "0.0.0.0", 8500),
    ]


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

    assert env["DATABASE_URL"] == f"sqlite:///{data.as_posix()}/timewillbill.db"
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
        assert command[:5] == [sys.executable, "-X", "utf8", "-m", "flask"]
        if command[5] == "first-setup":
            contract_file = Path(command[7])
            contract_files.append(contract_file)
            assert contract_file.is_file()
            contract_payload.update(json.loads(contract_file.read_text(encoding="utf-8")))
        elif command[5] == "db":
            before_db = json.loads((data / "settings.json").read_text(encoding="utf-8"))
            assert before_db.get("setup_done") is not True
        return SimpleNamespace(returncode=0, stdout="", stderr="")

    monkeypatch.setattr(server.subprocess, "run", fake_run)
    server.run_setup(answers, data, program, PRODUCT)

    assert not answers.exists()
    assert len(commands) == 2
    assert commands[0][0] == [sys.executable, "-X", "utf8", "-m", "flask", "db", "upgrade"]
    assert commands[1][0][:7] == [sys.executable, "-X", "utf8", "-m", "flask", "first-setup", "--from-file"]
    assert commands[1][0][7] == str(contract_files[0])
    assert len(contract_files) == 1 and not contract_files[0].exists()
    assert links == [(program.resolve(), data.resolve())]
    assert commands[0][2] == program.resolve()
    assert commands[1][2] == program.resolve()
    assert commands[0][1]["DATABASE_URL"] == f"sqlite:///{data.resolve().as_posix()}/timewillbill.db"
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
    assert settings["setup_done"] is True
    assert len(settings["SECRET_KEY"]) >= 32
    assert len(base64.urlsafe_b64decode(settings["SETTINGS_ENCRYPTION_KEY"])) == 32
    settings_copy = json.loads((data / "backups" / "settings-copy.json").read_text(encoding="utf-8"))
    assert settings_copy == settings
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
    assert not (data / "timewillbill.db").exists()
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
        calls.append(("flask", command[5:]))
        if command[5] == "first-setup":
            contract_files.append(Path(command[7]))
        if command[5] == fail_on:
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
    assert not (data / "settings.json").exists()
    assert not (data / "timewillbill.db").exists()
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
        assert command[:5] == [sys.executable, "-X", "utf8", "-m", "flask"]
        assert command[5:] == ["db", "upgrade"]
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


def test_write_json_flushes_syncs_and_keeps_settings_copy(tmp_path, monkeypatch):
    data = tmp_path / "data"
    program = tmp_path / "program"
    program.mkdir()
    answers = tmp_path / "answers.json"
    _write_answers(answers)
    fsync_calls = []
    replacements = []
    real_fsync = server.os.fsync
    real_replace = server.os.replace

    def record_fsync(handle):
        fsync_calls.append(handle)
        return real_fsync(handle)

    def record_replace(source, target):
        replacements.append((Path(source), Path(target)))
        return real_replace(source, target)

    monkeypatch.setattr(server.os, "fsync", record_fsync)
    monkeypatch.setattr(server.os, "replace", record_replace)
    monkeypatch.setattr(server, "choose_port", lambda *args, **kwargs: 8123)
    monkeypatch.setattr(server, "make_links", lambda *args: None)

    server.run_setup(answers, data, program, PRODUCT, runner=lambda *args: None)

    settings = json.loads((data / "settings.json").read_text(encoding="utf-8"))
    settings_copy = json.loads((data / "backups" / "settings-copy.json").read_text(encoding="utf-8"))
    assert settings_copy == settings
    assert len(fsync_calls) == 3
    assert len(replacements) == 3
    assert all(source.parent == target.parent for source, target in replacements)
    assert not list(data.glob(".settings.json.*.tmp"))
    assert not list((data / "backups").glob(".settings-copy.json.*.tmp"))


def test_setup_renames_unfinished_database_and_cleans_database_first(tmp_path, monkeypatch):
    data = tmp_path / "data"
    program = tmp_path / "program"
    program.mkdir()
    data.mkdir()
    old_db = data / "timewillbill.db"
    old_db.write_bytes(b"old database")
    sidecars = {"-wal": b"old wal", "-shm": b"old shm", "-journal": b"old journal"}
    for suffix, payload in sidecars.items():
        (data / f"timewillbill.db{suffix}").write_bytes(payload)
    answers = tmp_path / "answers.json"
    _write_answers(answers)
    unlinks = []
    real_unlink = Path.unlink

    def record_unlink(path, *args, **kwargs):
        unlinks.append(path.name)
        return real_unlink(path, *args, **kwargs)

    monkeypatch.setattr(Path, "unlink", record_unlink)
    monkeypatch.setattr(server, "choose_port", lambda *args, **kwargs: 8123)
    monkeypatch.setattr(server, "make_links", lambda *args: None)

    def fail_after_new_database(args, env, root):
        assert list(args[:2]) == ["db", "upgrade"]
        assert json.loads((data / "settings.json").read_text(encoding="utf-8")).get("setup_done") is not True
        (data / "timewillbill.db").write_bytes(b"new database")
        raise server.SetupError("Database update failed: boom")

    with pytest.raises(server.SetupError, match="Database update failed: boom"):
        server.run_setup(answers, data, program, PRODUCT, runner=fail_after_new_database)

    unfinished = sorted(data.glob("timewillbill.unfinished-*.db"))
    assert len(unfinished) == 1
    assert unfinished[0].read_bytes() == b"old database"
    for suffix, payload in sidecars.items():
        assert Path(f"{unfinished[0]}{suffix}").read_bytes() == payload
    assert not old_db.exists()
    assert not (data / "settings.json").exists()
    assert "timewillbill.db" in unlinks and "settings.json" in unlinks
    assert unlinks.index("timewillbill.db") < unlinks.index("settings.json")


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


def _setup_text() -> str:
    return (INSTALLER_DIR / "setup.iss").read_text(encoding="utf-8")


def test_service_account_is_localservice():
    text = _setup_text()
    assert "<domain>NT AUTHORITY</domain>" in text
    assert "<user>LocalService</user>" in text
    assert "<username>NT AUTHORITY\\LocalService</username>" not in text


def test_three_install_modes_reattach_and_setup_done_cleanup(tmp_path, monkeypatch):
    text = _setup_text()
    assert "function GetInstallMode: Integer;" in text
    assert "ModeNew = 0" in text and "ModeUpdate = 1" in text and "ModeReattach = 2" in text
    assert "if FileExists(ServerPy) then\n    Result := ModeUpdate\n  else\n    Result := ModeReattach" in text
    assert "procedure DoReattach;" in text
    assert "if InstallMode <> ModeNew then" in text
    assert "function EnsureService: Boolean;" in text
    assert "EnsureService" in text[text.index("procedure DoReattach;"):]

    data = tmp_path / "data"
    program = tmp_path / "program"
    program.mkdir()
    data.mkdir()
    old_settings = data / "settings.json"
    old_db = data / "timewillbill.db"
    old_settings.write_text('{"old": true}', encoding="utf-8")
    old_db.write_bytes(b"old database")
    answers = tmp_path / "answers.json"
    _write_answers(answers)

    monkeypatch.setattr(server, "make_links", lambda *args: None)
    monkeypatch.setattr(server, "choose_port", lambda *args, **kwargs: 8123)

    def fail(*args, **kwargs):
        raise server.SetupError("boom")

    with pytest.raises(server.SetupError, match="boom"):
        server.run_setup(answers, data, program, PRODUCT, runner=fail)

    assert old_settings.exists()
    assert not old_db.exists()
    unfinished = sorted(data.glob("timewillbill.unfinished-*.db"))
    assert len(unfinished) == 1
    assert unfinished[0].read_bytes() == b"old database"


def test_failed_setup_has_nonzero_exit_and_finished_page_warning():
    text = _setup_text()
    assert "function GetCustomSetupExitCode: Integer;" in text
    assert "if InstallFailed then\n    Result := 1" in text
    assert "WizardForm.RunList.Visible := False;" in text
    assert "WizardForm.RunList.Checked[0] := False;" in text
    assert "'Setup did not finish.'" in text
    assert "procedure CleanupFailedNew;" in text
    assert "procedure DeinitializeSetup;" in text
    start = text.index("procedure DoFirstInstall;")
    end = text.index("procedure DoUpdate;", start)
    assert "Abort;" not in text[start:end]


def test_update_cancel_rolls_back_and_stale_previous_folders_recover():
    text = _setup_text()
    assert "procedure DeinitializeSetup;" in text
    assert "UpdatePrepared and (not UpdateFinished)" in text
    assert "RollbackPreviousFolders" in text
    assert "function RecoverPreviousFolders: Boolean;" in text
    assert "DirExists(PreviousProgramDir) or DirExists(PreviousPythonDir) or FileExists(UpdateMarker)" in text
    assert "Old update files are in the way" not in text


def test_update_marker_controls_power_loss_recovery():
    text = _setup_text()
    marker = "UpdateMarker := AddBackslashIfNeeded(DataDir) + 'update-in-progress.txt';"
    assert marker in text
    assert "function WriteUpdateMarker: Boolean;" in text
    assert "Lines[0] := NewestBackupName;" in text
    assert "if not WriteUpdateMarker then" in text

    prepare = text[text.index("function PrepareToInstall"):text.index("procedure FailSetup")]
    assert prepare.index("WriteUpdateMarker") < prepare.index("RenameFile(ProgramDir, PreviousProgramDir)")

    recover_start = text.index("function RecoverPreviousFolders")
    recover_end = text.index("function PrepareToInstall", recover_start)
    recover = text[recover_start:recover_end]
    assert "if FileExists(UpdateMarker) then" in recover
    assert "BackupBeforeUpdate := ReadUpdateMarker;" in recover
    assert "UpgradeStarted := True;" in recover
    assert "Result := RollbackPreviousFolders;" in recover
    assert "WaitForReady" not in recover
    assert "DelTree(PreviousProgramDir" in recover

    update_start = text.index("procedure DoUpdate;")
    update_end = text.index("procedure DoReattach;", update_start)
    update = text[update_start:update_end]
    assert update.index("DeleteUpdateMarker") < update.index("DelTree(PreviousProgramDir")
    rollback_start = text.index("function RollbackPreviousFolders")
    rollback_end = text.index("function RecoverPreviousFolders", rollback_start)
    assert "DeleteUpdateMarker" in text[rollback_start:rollback_end]


def test_rollback_and_uninstall_remove_junctions_without_new_python():
    text = _setup_text()
    assert "function RemoveLinksIn(const Root: String): Boolean;" in text
    assert "function RemoveLinksWithCmd: Boolean;" in text
    assert "Params := '/c rmdir \"' + Link + '\"';" in text
    assert "/c rmdir /s" not in text
    assert "RunServer('unlink'" not in text
    assert "if not RemoveLinksWithCmd then" in text


def test_previous_folders_after_uninstall_are_cleaned_safely():
    text = _setup_text()
    assert 'Type: filesandordirs; Name: "{app}\\program.previous"' in text
    assert 'Type: filesandordirs; Name: "{app}\\python.previous"' in text
    uninstall_start = text.index("procedure CurUninstallStepChanged")
    uninstall = text[uninstall_start:]
    assert "PreviousProgramDir := ExpandConstant('{app}\\program.previous');" in uninstall
    assert uninstall.index("RemoveLinksIn(PreviousProgramDir)") < uninstall.index("if ServiceExists then")
    rollback_start = text.index("function RollbackPreviousFolders")
    rollback = text[rollback_start:text.index("function RecoverPreviousFolders", rollback_start)]
    assert "if ServiceExists and (not StartServiceAndWait) then Exit;" in rollback


def test_user_text_files_are_written_utf8_without_bom():
    text = _setup_text()
    assert "SaveStringsToUTF8FileWithoutBOM(Path, Lines, False)" in text
    assert "SaveStringsToUTF8FileWithoutBOM(ServiceXml, Lines, False)" in text
    assert "SaveStringToFile(" not in text


def test_new_data_folder_permissions_and_trust_checks():
    text = _setup_text()
    assert "/setowner *S-1-5-32-544 /T" in text
    assert "/reset /T" in text
    assert "/inheritance:r /grant:r" in text
    assert "*S-1-5-18:(OI)(CI)F" in text
    assert "*S-1-5-32-544:(OI)(CI)F" in text
    assert "*S-1-5-19:(OI)(CI)M" in text
    assert "function DataFolderTrusted(const Folder: String): Boolean;" in text
    assert "PathIsReparse(Folder)" in text
    assert "GetOwner([Security.Principal.SecurityIdentifier]).Value" in text
    assert "S-1-5-32-544" in text and "S-1-5-18" in text
    assert "PowerShellQuote(Folder)" in text
    assert "The data folder was not made by this setup. Move it or delete it, then run setup again." in text
    init = text[text.index("function InitializeSetup"):text.index("procedure InitializeWizard")]
    assert "DataExistedBefore := DirExists(DataDir) or PathIsReparse(DataDir);" in init
    assert "if DataExistedBefore and (not DataFolderTrusted(DataDir)) then" in init
    assert init.index("DataFolderTrusted(DataDir)") < init.index("ReadSettingsValues")
    assert "NewDataHasForeignFiles" not in text
    assert "FolderHasAnyEntry" not in text
    assert "LogsOnlyHaveLogFiles" not in text
    assert "The data folder already has files in it. Move them first." not in text


def test_new_setup_locks_data_folder_before_files_are_copied():
    text = _setup_text()
    prepare = text[text.index("function PrepareToInstall"):text.index("procedure FailSetup")]
    new_start = prepare.index("if InstallMode = ModeNew then")
    new_block = prepare[new_start:prepare.index("if not StopService then", new_start)]
    assert "if (not DataExistedBefore) and (DirExists(DataDir) or PathIsReparse(DataDir)) and (not DataFolderTrusted(DataDir)) then" in new_block
    assert "if not LockDataFolder then" in new_block
    assert "The data folder could not be secured." in new_block
    do_first = text[text.index("procedure DoFirstInstall;"):text.index("procedure DoUpdate;")]
    do_update = text[text.index("procedure DoUpdate;"):text.index("procedure DoReattach;")]
    do_reattach = text[text.index("procedure DoReattach;"):text.index("procedure CurStepChanged(")]
    assert "LockDataFolder" not in do_first
    assert "LockDataFolder" not in do_update
    assert "LockDataFolder" not in do_reattach


def test_initialize_setup_stops_for_missing_or_damaged_settings():
    text = _setup_text()
    init = text[text.index("function InitializeSetup"):text.index("procedure InitializeWizard")]
    assert "if FileExists(DbFile) then" in init
    assert "if not FileExists(SettingsFile) then" in init
    assert "if not SettingsFileHasRequiredKeys then" in init
    assert "The settings file is missing. Put back a copy of settings.json from a backup, then run setup again." in init
    assert "The settings file is damaged. Put back a copy of settings.json from a backup, then run setup again." in init
    assert "backups\settings-copy.json" in init
    assert "ConvertFrom-Json" in text
    assert "SECRET_KEY" in text and "SETTINGS_ENCRYPTION_KEY" in text
    cleanup = text[text.index("procedure CleanupFailedNew;"):text.index("procedure DoFirstInstall;")]
    assert cleanup.index("DeleteFile(DbFile);") < cleanup.index("DeleteFile(SettingsFile);")


def test_prepare_restores_links_and_service_on_early_exits():
    text = _setup_text()
    helper_start = text.index("function RestoreLinksAndService: Boolean;")
    helper = text[helper_start:text.index("function XmlEscape", helper_start)]
    assert "MakeJunctionsForProgram(ProgramDir)" in helper
    assert "ServiceExists" in helper
    assert "StartServiceAndWait" in helper
    prepare = text[text.index("function PrepareToInstall"):text.index("procedure FailSetup")]
    assert prepare.count("RestoreLinksAndService;") >= 5
    for marker in (
        "if not RemoveLinksWithCmd then",
        "if not SettingsReadOK then",
        "if not WriteUpdateMarker then",
        "if not RenameFile(ProgramDir, PreviousProgramDir) then",
        "if DirExists(PythonDir) and (not RenameFile(PythonDir, PreviousPythonDir)) then",
    ):
        start = prepare.index(marker)
        block = prepare[start:prepare.find("Exit;", start)]
        assert "RestoreLinksAndService;" in block


def test_all_installer_messages_are_suppressible():
    text = _setup_text()
    assert "SuppressibleMsgBox(" in text
    assert "MsgBox(" not in text.replace("SuppressibleMsgBox(", "")


def test_utf8_flag_is_passed_to_every_python_run():
    text = _setup_text()
    assert "'-X utf8 \"' + ServerPy" in text
    assert "<arguments>-X utf8" in text
    source = (INSTALLER_DIR / "server.py").read_text(encoding="utf-8")
    assert 'command = [sys.executable, "-X", "utf8", "-m", "flask", *args]' in source


def test_wizard_and_server_refuse_blank_password():
    text = _setup_text()
    assert "(Trim(SignInPage.Values[1]) = '') or (Length(SignInPage.Values[1]) < 8)" in text
    with pytest.raises(server.SetupError, match="Password"):
        server.validate_answers(
            {
                "username": "lawyer.one",
                "password": "        ",
                "company_name": "Example Law Office",
                "currency": "USD",
                "network": False,
            }
        )


def test_sqlite_copy_stops_after_sixty_seconds(tmp_path, monkeypatch):
    class FakeConnection:
        def backup(self, target, *, pages=-1, progress=None, **kwargs):
            assert pages > 0
            assert progress is not None
            progress(0, 1, 2)

        def close(self):
            pass

    connections = iter([FakeConnection(), FakeConnection()])
    times = iter([0.0, 60.1])
    monkeypatch.setattr(server.sqlite3, "connect", lambda *args, **kwargs: next(connections))
    monkeypatch.setattr(server.time, "monotonic", lambda: next(times))

    with pytest.raises(TimeoutError, match="database is busy"):
        server._sqlite_copy(tmp_path / "source.db", tmp_path / "target.db")


def test_build_fetches_pinned_pango_dlls_and_lists_licenses(tmp_path, monkeypatch):
    packages = build.load_pango_packages()
    assert len(packages) == 27
    licenses = {item["NAME"].removeprefix("mingw-w64-ucrt-x86_64-"): item["license"] for item in packages}
    assert licenses["pango"] == "LGPL-2.1"
    assert licenses["glib2"] == "LGPL-2.1-or-later"
    assert licenses["libdatrie"] == "LGPL"
    assert licenses["cairo"] == "LGPL-2.1 or MPL-1.1"
    assert licenses["harfbuzz"] == "MIT"
    assert licenses["freetype"] == "FTL or GPL-2.0-or-later"
    assert licenses["zlib"] == "Zlib"
    assert licenses["libpng"] == "libpng"
    assert licenses["bzip2"] == "bzip2"
    assert licenses["fontconfig"] == "MIT-style"
    assert licenses["pcre2"] == "BSD-3-Clause"
    assert licenses["lzo2"] == "GPL-2.0-or-later"
    assert licenses["gettext-runtime"] == "LGPL-2.1-or-later and GPL-3.0-or-later"
    assert licenses["libwinpthread"] == "MIT and BSD-3-Clause"
    assert licenses["cc-libs"] == "GPL-3.0-or-later with GCC exception"
    assert licenses["tzdata"] == "public domain"

    notices_dir = tmp_path / "notices"
    notices_dir.mkdir()
    notice = build.write_notices(notices_dir).read_text(encoding="utf-8")
    assert "mingw-w64-ucrt-x86_64-pango 1.59.0-1 - LGPL-2.1" in notice
    assert "mingw-w64-ucrt-x86_64-gettext-runtime 1.0-1 - LGPL-2.1-or-later and GPL-3.0-or-later" in notice

    payload = b"fake zstd archive"
    package = {
        "NAME": "mingw-w64-ucrt-x86_64-pango",
        "VERSION": "1.0-1",
        "FILENAME": "pango-test.tar.zst",
        "SHA256SUM": hashlib.sha256(payload).hexdigest(),
        "license": "LGPL-2.1",
    }

    class FakeMember:
        def __init__(self, name):
            self.name = name

        def isfile(self):
            return True

    class FakeArchive:
        def __enter__(self):
            return self

        def __exit__(self, *args):
            return False

        def __iter__(self):
            return iter(
                [
                    FakeMember("ucrt64/bin/pango-1.dll"),
                    FakeMember("ucrt64/bin/pango-2.dll"),
                    FakeMember("ucrt64/bin/tool.exe"),
                    FakeMember("ucrt64/share/ignore.dll"),
                ]
            )

        def extractfile(self, member):
            return io.BytesIO(b"dll:" + member.name.encode("ascii"))

    requested = []

    def fake_urlopen(request, timeout=60):
        requested.append(request.full_url)
        return io.BytesIO(payload)

    monkeypatch.setattr(build, "load_pango_packages", lambda: [package])
    monkeypatch.setattr(build, "_require_pango_zstd", lambda: None)
    monkeypatch.setattr(build.urllib.request, "urlopen", fake_urlopen)
    monkeypatch.setattr(build, "_open_pango_archive", lambda path: FakeArchive())

    dlls = build.fetch_pango(tmp_path / "stage", tmp_path / "cache")
    assert requested == ["https://repo.msys2.org/mingw/ucrt64/pango-test.tar.zst"]
    assert (tmp_path / "cache" / "pango-test.tar.zst").read_bytes() == payload
    assert {path.name for path in dlls} == {"pango-1.dll", "pango-2.dll"}
    assert (tmp_path / "stage" / "pango" / "pango-1.dll").read_bytes() == b"dll:ucrt64/bin/pango-1.dll"

    calls = {}
    monkeypatch.setattr(build, "build", lambda **kwargs: calls.update(kwargs))
    assert build.main(["--no-pango", "--fast"]) == 0
    assert calls == {"pango": None, "no_pango": True, "fast": True}
    assert (INSTALLER_DIR / "fetch_pango.py").is_file()


def test_build_fast_uses_fast_compression(tmp_path, monkeypatch):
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
    build.compile_installer(stage=stage, product=PRODUCT, fast=True)
    assert "/DFast=1" in captured["command"]
    assert "#ifdef Fast\nCompression=lzma2/fast" in _setup_text()


def test_half_written_update_backup_never_gets_the_real_name(tmp_path, monkeypatch):
    server.database_path(tmp_path).write_bytes(b"x")

    def power_cut(source, target):
        target.write_bytes(b"half")
        raise KeyboardInterrupt

    monkeypatch.setattr(server, "_sqlite_copy", power_cut)
    with pytest.raises(KeyboardInterrupt):
        server.backup_database(tmp_path)
    assert not list((tmp_path / "backups").glob("before-update-*.db"))


def test_setup_makes_and_removes_the_links_to_the_program():
    script = (INSTALLER_DIR / "setup.iss").read_text(encoding="utf-8-sig")
    for place in ("commonprograms", "commondesktop"):
        assert "SaveStringsToUTF8FileWithoutBOM(ExpandConstant('{%s}\\{#ProductName}.url')" % place in script
        assert 'Type: files; Name: "{%s}\\{#ProductName}.url"' % place in script
