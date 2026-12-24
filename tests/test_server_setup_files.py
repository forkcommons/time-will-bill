"""Checks for the Linux server setup files in docker/server.

These tests do not start Docker. They check the compose file, Caddyfile,
and shell scripts.
"""

from pathlib import Path
import re
import shutil
import subprocess

import pytest
import yaml

ROOT = Path(__file__).resolve().parents[1]
SERVER_DIR = ROOT / "docker" / "server"
COMPOSE_PATH = SERVER_DIR / "compose.yml"
CADDYFILE_PATH = SERVER_DIR / "Caddyfile"
SCRIPTS = ("setup.sh", "update.sh", "backup.sh", "restore.sh")


@pytest.fixture(scope="module")
def compose():
    return yaml.safe_load(COMPOSE_PATH.read_text(encoding="utf-8"))


def _env(service):
    env = service.get("environment", {})
    assert isinstance(env, dict), "compose environment must be a mapping"
    result = {}
    for key, value in env.items():
        if value is None:
            result[str(key)] = ""
        elif isinstance(value, bool):
            result[str(key)] = "true" if value else "false"
        else:
            result[str(key)] = str(value)
    return result


def _command_text(command):
    if isinstance(command, list):
        return " ".join(str(part) for part in command)
    return str(command or "")


def _depends_condition(service, dependency):
    depends_on = service.get("depends_on", {})
    if not isinstance(depends_on, dict):
        return None
    entry = depends_on.get(dependency, {})
    if isinstance(entry, dict):
        return entry.get("condition")
    return None


def test_compose_services_profiles_and_images(compose):
    assert compose["name"] == "${PROJECT_NAME:-time-and-billing}"

    services = compose["services"]
    assert {"app", "db", "caddy", "cloudflared", "init-data"} <= set(services)
    for service in services.values():
        assert "container_name" not in service

    assert services["db"]["image"] == "postgres:16-alpine"
    assert services["caddy"]["profiles"] == ["public"]
    assert services["cloudflared"]["profiles"] == ["tunnel"]

    cloudflared = services["cloudflared"]
    image = cloudflared["image"]
    assert image.startswith("cloudflare/cloudflared:")
    tag = image.rsplit(":", 1)[1]
    assert tuple(int(part) for part in tag.split(".")) >= (2025, 6, 1)
    assert _command_text(cloudflared["command"]).split() == [
        "tunnel",
        "--no-autoupdate",
        "--metrics",
        "localhost:2000",
        "run",
    ]

    for name in ("app", "db", "caddy", "cloudflared"):
        assert services[name]["restart"] == "unless-stopped"


def test_app_build_uses_root_dockerfile(compose):
    app = compose["services"]["app"]
    init = compose["services"]["init-data"]
    assert app["build"] == {"context": "../..", "dockerfile": "Dockerfile"}
    assert init["build"] == app["build"]
    assert init["image"] == app["image"]


def test_only_caddy_publishes_ports(compose):
    services = compose["services"]
    for name in ("app", "db", "cloudflared"):
        assert not services[name].get("ports")

    caddy_ports = services["caddy"]["ports"]
    assert "${HTTP_PORT:-80}:80" in caddy_ports
    assert "${HTTPS_PORT:-443}:443" in caddy_ports


def test_healthchecks_and_start_order(compose):
    services = compose["services"]

    db_health = _command_text(services["db"]["healthcheck"]["test"])
    assert "pg_isready" in db_health

    app_health = services["app"]["healthcheck"]
    app_test = _command_text(app_health["test"])
    assert "curl" in app_test
    assert "http://localhost:8080/_ready" in app_test

    start_period = str(app_health["start_period"])
    match = re.fullmatch(r"(\d+)([smh])", start_period)
    assert match, f"Unexpected start_period: {start_period}"
    seconds = int(match.group(1)) * {"s": 1, "m": 60, "h": 3600}[match.group(2)]
    assert seconds >= 180

    assert _depends_condition(services["app"], "db") == "service_healthy"
    assert _depends_condition(services["app"], "init-data") == "service_completed_successfully"
    assert _depends_condition(services["caddy"], "app") == "service_healthy"
    assert _depends_condition(services["cloudflared"], "app") == "service_healthy"


def test_app_environment_values(compose):
    env = _env(compose["services"]["app"])

    assert env["DATABASE_URL"].startswith("postgresql+psycopg2://")
    assert "@db:5432/" in env["DATABASE_URL"]
    assert "${POSTGRES_PASSWORD" in env["DATABASE_URL"]

    assert "${SECRET_KEY" in env["SECRET_KEY"]
    assert "${SETTINGS_ENCRYPTION_KEY" in env["SETTINGS_ENCRYPTION_KEY"]
    assert env["DATA_DIR"] == "/data"
    assert env["UPLOAD_FOLDER"] == "/data/uploads"
    assert env["LOG_FILE"] == "/app/logs/timetracker.log"
    assert "${TZ" in env["TZ"]
    assert "${CURRENCY" in env["CURRENCY"]
    assert env["APP_BASE_URL"].startswith("https://")
    assert "${SITE_ADDRESS" in env["APP_BASE_URL"]
    assert env["WTF_CSRF_TRUSTED_ORIGINS"] == env["APP_BASE_URL"]
    assert env["PREFERRED_URL_SCHEME"] == "https"

    for key in ("SESSION_COOKIE_SECURE", "REMEMBER_COOKIE_SECURE", "CSRF_COOKIE_SECURE", "WTF_CSRF_SSL_STRICT"):
        assert env[key] == "true"
    for key in ("ALLOW_SELF_REGISTER", "CREATE_DEFAULT_ADMIN", "ENABLE_TELEMETRY"):
        assert env[key] == "false"

    assert env["ADMIN_USERNAMES"] == ""
    assert env["VERSION_CHECK_GITHUB_REPO"] == ""
    assert env["GUNICORN_MAX_REQUESTS"] == "0"
    assert env["LOGIN_RATE_LIMIT"] == "20 per minute"


def test_secrets_are_not_hard_coded(compose):
    services = compose["services"]

    for service_name in ("app", "db"):
        env = _env(services[service_name])
        for key in ("SECRET_KEY", "METRICS_TOKEN", "SETTINGS_ENCRYPTION_KEY", "POSTGRES_PASSWORD"):
            if key in env:
                assert env[key].startswith("${"), f"{service_name}.{key} must come from .env"
                assert ":?" in env[key] or ":-" in env[key]

    cloudflared_env = _env(services["cloudflared"])
    assert cloudflared_env["TUNNEL_TOKEN"].startswith("${")
    assert ":?" in cloudflared_env["TUNNEL_TOKEN"] or ":-" in cloudflared_env["TUNNEL_TOKEN"]

    app_env = _env(services["app"])
    assert "METRICS_TOKEN" in app_env
    skip = {
        "DATABASE_URL",
        "SECRET_KEY",
        "METRICS_TOKEN",
        "SETTINGS_ENCRYPTION_KEY",
        "TZ",
        "CURRENCY",
        "APP_BASE_URL",
        "WTF_CSRF_TRUSTED_ORIGINS",
        "DATA_DIR",
        "UPLOAD_FOLDER",
        "LOG_FILE",
    }
    for key, value in app_env.items():
        if key in skip:
            continue
        assert not re.search(r"[A-Za-z0-9+/=_-]{40,}", value), f"Possible hard-coded secret in app.{key}"


def test_volumes_and_init_service(compose):
    services = compose["services"]
    app_volumes = services["app"]["volumes"]
    for expected in (
        "app_data:/data",
        "app_files:/app/uploads",
        "app_static_uploads:/app/app/static/uploads",
        "app_logs:/app/logs",
    ):
        assert expected in app_volumes

    init = services["init-data"]
    assert str(init["user"]) == "0:0"
    assert init["image"] == services["app"]["image"]
    init_command = _command_text(init["command"])
    assert "mkdir" in init_command
    assert "chown" in init_command
    assert "1000:1000" in init_command
    for expected in (
        "app_data:/data",
        "app_files:/app/uploads",
        "app_static_uploads:/app/app/static/uploads",
        "app_logs:/app/logs",
    ):
        assert expected in init["volumes"]

    assert "db_data:/var/lib/postgresql/data" in services["db"]["volumes"]
    assert "caddy_data:/data" in services["caddy"]["volumes"]
    assert "caddy_config:/config" in services["caddy"]["volumes"]
    assert "./Caddyfile:/etc/caddy/Caddyfile:ro" in services["caddy"]["volumes"]

    expected_volumes = {
        "app_data",
        "app_files",
        "app_static_uploads",
        "app_logs",
        "db_data",
        "caddy_data",
        "caddy_config",
    }
    assert expected_volumes <= set(compose["volumes"])


def test_database_is_isolated_from_caddy_and_cloudflared(compose):
    services = compose["services"]
    db_networks = set(services["db"].get("networks", []))
    caddy_networks = set(services["caddy"].get("networks", []))
    cloudflared_networks = set(services["cloudflared"].get("networks", []))
    app_networks = set(services["app"].get("networks", []))

    assert db_networks
    assert db_networks.isdisjoint(caddy_networks | cloudflared_networks)
    assert db_networks <= app_networks
    assert app_networks - db_networks
    for network in db_networks:
        assert compose["networks"][network].get("internal") is True


def test_caddyfile_configuration():
    text = CADDYFILE_PATH.read_text(encoding="utf-8")
    assert "{$SITE_ADDRESS}" in text
    assert "reverse_proxy app:8080" in text
    assert "tls {$CADDY_TLS} {" in text
    assert "protocols tls1.2 tls1.3" in text
    assert "encode" in text
    assert "request_body" in text
    match = re.search(r"max_size\s+(\d+)\s*MB", text)
    assert match
    assert 16 < int(match.group(1)) <= 24


def test_dockerignore_excludes_nested_server_secrets_and_backups():
    patterns = [
        line.strip()
        for line in (ROOT / ".dockerignore").read_text(encoding="utf-8").splitlines()
        if line.strip() and not line.strip().startswith("#")
    ]

    for pattern in ("**/.env", "**/.env.*", "**/backups/"):
        assert pattern in patterns
    assert "**/env.*" not in patterns


def test_restore_sets_database_password_from_restored_env():
    restore = (SERVER_DIR / "restore.sh").read_text(encoding="utf-8")

    assert "ALTER USER" in restore
    assert "\\getenv app_password POSTGRES_PASSWORD" in restore
    assert "ALTER USER :\"app_user\" WITH PASSWORD :'app_password';" in restore
    assert 'PGPASSWORD="$POSTGRES_PASSWORD"' not in restore


def test_setup_checks_admin_rules_before_build():
    setup = (SERVER_DIR / "setup.sh").read_text(encoding="utf-8")
    build_step = setup.index("==> Building the app image")

    assert "^[a-z0-9._-]{1,100}$" in setup
    assert setup.index("^[a-z0-9._-]{1,100}$") < build_step
    assert "^[a-z0-9._@-]+$" not in setup
    assert "[^[:space:]] && ${#ADMIN_PASSWORD} -ge 8" in setup
    assert setup.index("[^[:space:]] && ${#ADMIN_PASSWORD} -ge 8") < build_step
    assert "The passwords did not match. Try again." in setup


def test_cloudflared_healthcheck_detects_bad_token_and_setup_retries(compose):
    cloudflared = compose["services"]["cloudflared"]
    image = cloudflared["image"]
    assert image.startswith("cloudflare/cloudflared:")
    assert tuple(int(part) for part in image.rsplit(":", 1)[1].split(".")) >= (2025, 6, 1)
    assert _command_text(cloudflared["command"]).split() == [
        "tunnel",
        "--no-autoupdate",
        "--metrics",
        "localhost:2000",
        "run",
    ]
    assert _command_text(cloudflared["healthcheck"]["test"]).split() == [
        "CMD",
        "cloudflared",
        "tunnel",
        "--metrics",
        "localhost:2000",
        "ready",
    ]

    setup = (SERVER_DIR / "setup.sh").read_text(encoding="utf-8")
    assert ".env.tunnel-token-retry" in setup
    assert "The tunnel token is probably wrong. A new run will ask for the token again" in setup
    assert "replace_env_value TUNNEL_TOKEN" in setup


def test_restore_checks_backup_and_saves_before_replacing_data():
    restore = (SERVER_DIR / "restore.sh").read_text(encoding="utf-8")

    assert 'tar -tzf "$tmp/$name"' in restore
    assert "--entrypoint pg_restore db --list /backup/pg_dump.custom" in restore
    assert "check_free_space" in restore
    assert "df -Pk" in restore
    assert "--no-safety-backup" in restore
    assert 'bash "$DIR/backup.sh"' in restore
    assert restore.index('bash "$DIR/backup.sh"') < restore.index("==> Stopping the server")
    assert "createdb -U" in restore
    assert "ALTER DATABASE %I RENAME TO %I" in restore
    assert restore.index("Switching to the restored database") < restore.index("==> Restoring files")


def test_setup_remembers_created_admin_and_reports_reused_admin():
    setup = (SERVER_DIR / "setup.sh").read_text(encoding="utf-8")

    assert 'if [[ -f "$ENV_FILE" && -f "$ADMIN_MARKER_FILE" ]]; then' in setup
    assert setup.index("ADMIN_MARKER_FILE") < setup.index("Admin name [admin]:")
    assert "grep -qx 'admin=existing' \"$ADMIN_MARKER_FILE\"" in setup
    assert 'printf \'admin=%s\\n\' "$ADMIN_USERNAME" > "$ADMIN_MARKER_FILE"' in setup
    assert 'if [[ "$ADMIN_READY" -eq 0 ]]; then' in setup
    assert "ADMIN_REUSED=1" in setup
    assert "The admin from your first try is still the one to use." in setup
    assert "sys.exit(3)" in setup


def test_scripts_are_lf_with_shell_guards():
    for name in SCRIPTS:
        raw = (SERVER_DIR / name).read_bytes()
        assert b"\r" not in raw, f"{name} must use LF line endings"
        text = raw.decode("utf-8")
        assert text.startswith("#!/usr/bin/env bash\n")
        assert "set -euo pipefail" in text

    setup = (SERVER_DIR / "setup.sh").read_text(encoding="utf-8")
    assert "set -o noclobber" in setup
    assert 'chmod 600 "$ENV_FILE"' in setup
    assert "raw = sys.stdin.buffer.read()" in setup
    assert "json.dump(data, handle, ensure_ascii=False)" in setup
    assert '["flask", "first-setup", "--from-file", path]' in setup
    assert "printf '%s\\0' \"$ADMIN_USERNAME\" \"$ADMIN_PASSWORD\" \"$COMPANY_NAME\" \"$TIMEZONE\" \"$CURRENCY\"" in setup
    assert 'docker compose run --rm -T --no-deps app python -c "$BOOTSTRAP_PY"' in setup
    assert '"COMPANY_NAME=$' not in setup
    assert '"ADMIN_PASSWORD=$' not in setup
    assert "ADMIN_PASSWORD_FILE" in setup
    assert "TUNNEL_TOKEN_FILE" in setup
    assert "--password|--admin-password|--token|--tunnel-token" in setup

    update = (SERVER_DIR / "update.sh").read_text(encoding="utf-8")
    assert 'bash "$DIR/backup.sh"' in update
    assert "docker compose build app" in update
    assert "--wait" in update
    assert "./restore.sh --yes" in update

    backup = (SERVER_DIR / "backup.sh").read_text(encoding="utf-8")
    for token in ("pg_dump", "-Fc", "app_data.tar", "app_files.tar", "app_static_uploads.tar", ".env", "chmod 600", "umask 077"):
        assert token in backup

    restore = (SERVER_DIR / "restore.sh").read_text(encoding="utf-8")
    for token in (
        "--yes",
        "docker compose --profile public --profile tunnel stop",
        "pg_restore",
        "app_data.tar",
        "app_files.tar",
        "app_static_uploads.tar",
        "find /data -mindepth 1 -delete",
    ):
        assert token in restore


def test_shell_scripts_parse_with_bash():
    candidates = [shutil.which("bash")]
    candidates.extend(
        [
            "C:/Program Files/Git/bin/bash.exe",
            "C:/Program Files/Git/usr/bin/bash.exe",
            "/bin/bash",
            "/usr/bin/bash",
        ]
    )
    bash = None
    for candidate in candidates:
        if not candidate or not Path(candidate).exists():
            continue
        probe = subprocess.run([candidate, "-c", "true"], capture_output=True, text=True, check=False)
        if probe.returncode == 0:
            bash = candidate
            break
    if not bash:
        pytest.skip("bash is not available on this machine")

    for name in SCRIPTS:
        result = subprocess.run(
            [bash, "-n", name],
            cwd=SERVER_DIR,
            capture_output=True,
            text=True,
            check=False,
        )
        assert result.returncode == 0, f"{name}: {result.stderr}"


def test_scripts_are_marked_runnable_in_git():
    git = shutil.which("git")
    if git is None or not (ROOT / ".git").exists():
        pytest.skip("not a git checkout")
    listed = subprocess.run(
        [git, "ls-files", "-s", "docker/server"], cwd=ROOT, capture_output=True, text=True, check=True, timeout=30
    ).stdout.splitlines()
    scripts = [line for line in listed if line.endswith(".sh")]
    assert len(scripts) == 4
    assert all(line.startswith("100755 ") for line in scripts)


def test_restore_builds_before_it_stops_and_looks_for_data_before_the_check():
    text = (SERVER_DIR / "restore.sh").read_text(encoding="utf-8")
    assert text.index("build app;") < text.index("--profile tunnel stop;")
    assert text.index("HAD_CURRENT_DATA=1") < text.index("--entrypoint pg_restore")
