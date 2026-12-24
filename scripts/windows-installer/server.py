#!/usr/bin/env python3
"""Setup and run helper for the Windows installer.

This file is copied next to product.json and the application files.  It is run
by the bundled Python, not by the developer's Python.
"""

from __future__ import annotations

import argparse
import base64
import datetime as dt
import hashlib
import json
import os
import re
import secrets
import shutil
import socket
import sqlite3
import stat
import subprocess
import sys
import tempfile
import time
from pathlib import Path
from typing import Any, Callable, Mapping, MutableMapping, Sequence


PROGRAM_ROOT = Path(__file__).resolve().parent
DATABASE_NAME = "timeandbilling.db"
SETTINGS_NAME = "settings.json"
SQLITE_BACKUP_TIMEOUT_SECONDS = 60


class SetupError(RuntimeError):
    """A setup problem with a short message suitable for the user."""


def _one_line(value: Any) -> str:
    text = str(value).strip()
    return " ".join(text.splitlines()) or "Unknown error."


def load_product(program_root: Path | str | None = None) -> dict[str, Any]:
    """Read product.json.  It is the single source for product details."""
    root = Path(program_root) if program_root is not None else Path(__file__).resolve().parent
    path = root / "product.json"
    try:
        data = json.loads(path.read_text(encoding="utf-8"))
    except OSError as exc:
        raise SetupError(f"Could not read {path.name}.") from exc
    except (UnicodeError, json.JSONDecodeError) as exc:
        raise SetupError(f"{path.name} is not valid JSON.") from exc

    if not isinstance(data, dict):
        raise SetupError(f"{path.name} must be a JSON object.")
    for key in ("name", "short_name", "version", "publisher"):
        if not isinstance(data.get(key), str) or not data[key].strip():
            raise SetupError(f"{path.name} is missing {key}.")
    port = data.get("default_port")
    if isinstance(port, bool) or not isinstance(port, int) or not (1 <= port <= 65535):
        raise SetupError(f"{path.name} has an invalid default_port.")
    return data


def default_data_dir(product: Mapping[str, Any] | None = None) -> Path:
    product = product or load_product()
    if os.name == "nt":
        base = Path(os.environ.get("PROGRAMDATA") or r"C:\ProgramData")
    else:
        base = Path(os.environ.get("PROGRAMDATA") or "/var/lib")
    return base / str(product["name"])


def settings_path(data_dir: Path | str) -> Path:
    return Path(data_dir) / SETTINGS_NAME


def database_path(data_dir: Path | str) -> Path:
    return Path(data_dir) / DATABASE_NAME


def _write_json(path: Path, data: Mapping[str, Any]) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    temp = path.with_name(f".{path.name}.{os.getpid()}.tmp")
    try:
        with temp.open("w", encoding="utf-8") as handle:
            handle.write(json.dumps(dict(data), indent=2, ensure_ascii=False) + "\n")
            handle.flush()
            os.fsync(handle.fileno())
        os.replace(temp, path)
    finally:
        try:
            temp.unlink(missing_ok=True)
        except OSError:
            pass


def _read_json(path: Path) -> Any:
    raw = path.read_bytes()
    try:
        text = raw.decode("utf-8-sig")
    except UnicodeDecodeError:
        if os.name != "nt":
            raise SetupError(f"{path.name} is not UTF-8.")
        text = raw.decode("mbcs")
    try:
        return json.loads(text)
    except json.JSONDecodeError as exc:
        raise SetupError(f"{path.name} is not valid JSON.") from exc


def read_settings(data_dir: Path | str) -> dict[str, Any]:
    path = settings_path(data_dir)
    try:
        data = _read_json(path)
    except OSError as exc:
        raise SetupError(f"Could not read {path}.") from exc
    if not isinstance(data, dict):
        raise SetupError("settings.json must be a JSON object.")
    for key in ("SECRET_KEY", "SETTINGS_ENCRYPTION_KEY"):
        if not isinstance(data.get(key), str) or not data[key].strip():
            raise SetupError(f"settings.json is missing {key}.")
    port = data.get("port")
    if isinstance(port, bool) or not isinstance(port, int) or not (1 <= port <= 65535):
        raise SetupError("settings.json has an invalid port.")
    if not isinstance(data.get("network"), bool):
        raise SetupError("settings.json has an invalid network setting.")
    return data


def _setup_is_finished(data_dir: Path | str) -> bool:
    try:
        settings = _read_json(settings_path(data_dir))
    except (OSError, UnicodeError, SetupError):
        return False
    return isinstance(settings, dict) and settings.get("setup_done") is True


def _archive_unfinished_database(data_dir: Path | str) -> Path | None:
    data = Path(data_dir)
    source = database_path(data)
    if not source.exists():
        return None
    stamp = dt.datetime.now().strftime("%Y%m%d-%H%M%S-%f")
    destination = data / f"timeandbilling.unfinished-{stamp}.db"
    source.replace(destination)
    for suffix in ("-wal", "-shm", "-journal"):
        sidecar = Path(f"{source}{suffix}")
        if sidecar.exists():
            sidecar.replace(Path(f"{destination}{suffix}"))
    return destination


def create_data_tree(data_dir: Path | str) -> dict[str, Path]:
    data = Path(data_dir)
    paths = {
        "root": data,
        "uploads": data / "uploads",
        "files": data / "files",
        "static_uploads": data / "static_uploads",
        "backups": data / "backups",
        "logs": data / "logs",
    }
    for path in paths.values():
        path.mkdir(parents=True, exist_ok=True)
    return paths


def generate_secret_key() -> str:
    return secrets.token_urlsafe(48)


def generate_settings_encryption_key() -> str:
    # Fernet keys are URL-safe base64 of 32 random bytes.
    return base64.urlsafe_b64encode(secrets.token_bytes(32)).decode("ascii")


def _ipv6_available() -> bool:
    required = ("AF_INET6", "IPPROTO_IPV6", "IPV6_V6ONLY")
    if not all(hasattr(socket, name) for name in required):
        return False
    try:
        with socket.socket(socket.AF_INET6, socket.SOCK_STREAM) as probe:
            probe.setsockopt(socket.IPPROTO_IPV6, socket.IPV6_V6ONLY, 1)
        return True
    except OSError:
        return False


def choose_port(default_port: int, host: str = "127.0.0.1", attempts: int = 20) -> int:
    """Return the first free TCP port from default_port upwards."""
    if isinstance(default_port, bool) or not isinstance(default_port, int):
        raise ValueError("Default port must be a number.")
    if not (1 <= default_port <= 65535):
        raise ValueError("Default port is out of range.")
    if attempts < 1:
        raise ValueError("At least one port try is needed.")
    if os.name == "nt":
        bind_hosts = [(socket.AF_INET, "127.0.0.1"), (socket.AF_INET, "0.0.0.0")]
        if _ipv6_available():
            bind_hosts.extend([(socket.AF_INET6, "::1"), (socket.AF_INET6, "::")])
    else:
        bind_hosts = [(socket.AF_INET, host)]
    for port in range(default_port, min(65536, default_port + attempts)):
        free = True
        for family, bind_host in bind_hosts:
            with socket.socket(family, socket.SOCK_STREAM) as sock:
                if os.name == "nt" and hasattr(socket, "SO_EXCLUSIVEADDRUSE"):
                    sock.setsockopt(socket.SOL_SOCKET, socket.SO_EXCLUSIVEADDRUSE, 1)
                if family == socket.AF_INET6:
                    sock.setsockopt(socket.IPPROTO_IPV6, socket.IPV6_V6ONLY, 1)
                try:
                    sock.bind((bind_host, port))
                except OSError:
                    free = False
                    break
        if free:
            return port
    last_port = min(65535, default_port + attempts - 1)
    raise SetupError(f"No free port was found from {default_port} to {last_port}.")


def _windows_time_zone_name() -> str | None:
    if os.name != "nt":
        return None
    try:
        import winreg

        with winreg.OpenKey(
            winreg.HKEY_LOCAL_MACHINE,
            r"SYSTEM\CurrentControlSet\Control\TimeZoneInformation",
        ) as key:
            value, _ = winreg.QueryValueEx(key, "TimeZoneKeyName")
            if value:
                return str(value).strip()
    except OSError:
        pass
    for name in time.tzname:
        if name:
            return name.strip()
    return None


def detect_timezone() -> str:
    """Map the Windows time zone to an IANA name with Babel; fall back to UTC."""
    name = _windows_time_zone_name()
    if not name:
        return "UTC"
    try:
        from babel.core import get_global

        mapping = get_global("windows_zone_mapping") or {}
        mapped = mapping.get(name)
        if mapped:
            return str(mapped)
    except Exception:
        pass
    return "UTC"


def computer_name() -> str:
    return socket.gethostname().strip() or "localhost"


def address_url(port: int) -> str:
    return f"http://{computer_name()}:{port}"


def build_environment(
    data_dir: Path | str,
    program_root: Path | str | None = None,
    settings: Mapping[str, Any] | None = None,
    product: Mapping[str, Any] | None = None,
) -> dict[str, str]:
    """Build the complete environment used by the Flask app."""
    data = Path(data_dir).resolve()
    program = Path(program_root).resolve() if program_root is not None else Path(__file__).resolve().parent
    settings = dict(settings) if settings is not None else read_settings(data)
    port = int(settings["port"])

    base_url = f"http://{computer_name()}:{port}"
    local_url = f"http://localhost:{port}"
    env = dict(os.environ)
    env.pop("TT_BOOTSTRAP_MODE", None)
    env.update(
        {
            "DATABASE_URL": f"sqlite:///{(data / DATABASE_NAME).as_posix()}",
            "SECRET_KEY": str(settings["SECRET_KEY"]),
            "SETTINGS_ENCRYPTION_KEY": str(settings["SETTINGS_ENCRYPTION_KEY"]),
            # Without a token, anyone on the network can read /metrics.
            "METRICS_TOKEN": hashlib.sha256(f"metrics:{settings['SECRET_KEY']}".encode("utf-8")).hexdigest(),
            "REDIS_ENABLED": "false",
            "DATA_DIR": str(data),
            "UPLOAD_FOLDER": str(data / "uploads"),
            "BACKUP_FOLDER": str(data / "backups"),
            "INSTALLATION_CONFIG_DIR": str(data),
            "LOG_FILE": str(data / "logs" / "timetracker.log"),
            "FLASK_APP": "app",
            "FLASK_ENV": "production",
            "CREATE_DEFAULT_ADMIN": "false",
            "ADMIN_USERNAMES": "",
            "ALLOW_SELF_REGISTER": "false",
            "ENABLE_TELEMETRY": "false",
            "VERSION_CHECK_GITHUB_REPO": "",
            "SESSION_COOKIE_SECURE": "false",
            "REMEMBER_COOKIE_SECURE": "false",
            "CSRF_COOKIE_SECURE": "false",
            "WTF_CSRF_SSL_STRICT": "false",
            "PREFERRED_URL_SCHEME": "http",
            "APP_BASE_URL": base_url,
            "WTF_CSRF_TRUSTED_ORIGINS": f"{base_url},{local_url}",
            "PYTHONUTF8": "1",
        }
    )

    pango = program.parent / "pango"
    if pango.is_dir():
        env["WEASYPRINT_DLL_DIRECTORIES"] = str(pango)
    else:
        env.pop("WEASYPRINT_DLL_DIRECTORIES", None)
    return env


def strip_forwarded_headers(environ: MutableMapping[str, Any]) -> MutableMapping[str, Any]:
    """Drop client-supplied proxy headers before the app's ProxyFix sees them."""
    for key in list(environ.keys()):
        normal = str(key).upper().replace("-", "_")
        if normal in {"FORWARDED", "HTTP_FORWARDED"}:
            environ.pop(key, None)
        elif normal == "HTTP_X_FORWARDED" or normal.startswith("HTTP_X_FORWARDED_"):
            environ.pop(key, None)
        elif normal == "X_FORWARDED" or normal.startswith("X_FORWARDED_"):
            environ.pop(key, None)
    return environ


class ForwardedHeaderStripMiddleware:
    """WSGI wrapper that removes Forwarded and X-Forwarded-* client headers."""

    def __init__(self, app: Callable[[MutableMapping[str, Any], Callable[..., Any]], Any]):
        self.app = app

    def __call__(self, environ: MutableMapping[str, Any], start_response: Callable[..., Any]) -> Any:
        strip_forwarded_headers(environ)
        return self.app(environ, start_response)


def is_reparse_point(path: Path | str) -> bool:
    path = Path(path)
    if os.name != "nt":
        return path.is_symlink()
    try:
        info = os.lstat(path)
    except OSError:
        return False
    attributes = getattr(info, "st_file_attributes", 0)
    if not attributes:
        try:
            import ctypes

            attributes = ctypes.windll.kernel32.GetFileAttributesW(str(path))
        except Exception:
            return False
    return bool(attributes & getattr(stat, "FILE_ATTRIBUTE_REPARSE_POINT", 0x400))


def _links(program_root: Path | str) -> list[tuple[Path, str]]:
    program = Path(program_root)
    return [
        (program / "uploads", "files"),
        (program / "app" / "static" / "uploads", "static_uploads"),
    ]


def create_junction(link: Path | str, target: Path | str) -> None:
    if os.name != "nt":
        raise SetupError("Directory links are only made on Windows.")
    link = Path(link)
    target = Path(target)
    if not target.is_dir():
        raise SetupError(f"The folder {target} is missing.")
    if os.path.lexists(link):
        if is_reparse_point(link):
            remove_junction(link)
        else:
            raise SetupError(f"The folder {link} is already in use.")
    link.parent.mkdir(parents=True, exist_ok=True)
    import _winapi

    _winapi.CreateJunction(str(target), str(link))


def remove_junction(link: Path | str) -> None:
    """Remove a directory junction itself, never its target."""
    link = Path(link)
    if not os.path.lexists(link):
        return
    if not is_reparse_point(link):
        raise SetupError(f"Refusing to remove a real folder: {link}")
    if not link.is_dir():
        raise SetupError(f"Refusing to remove a non-folder link: {link}")
    os.rmdir(link)


def _remove_real_tree(path: Path) -> None:
    """Delete a real folder without following any link inside it."""
    for entry in os.scandir(path):
        if is_reparse_point(entry.path):
            raise SetupError(f"Refusing to delete through a link: {entry.path}")
        if entry.is_dir(follow_symlinks=False):
            _remove_real_tree(Path(entry.path))
        else:
            os.unlink(entry.path)
    os.rmdir(path)


def copy_tree_without_overwrite(source: Path | str, target: Path | str) -> None:
    source = Path(source)
    target = Path(target)
    target.mkdir(parents=True, exist_ok=True)
    for root, dirs, files in os.walk(source, topdown=True, followlinks=False):
        root_path = Path(root)
        rel = root_path.relative_to(source)
        dest_dir = target / rel
        dest_dir.mkdir(parents=True, exist_ok=True)
        dirs[:] = [name for name in dirs if not is_reparse_point(root_path / name)]
        for name in files:
            src_file = root_path / name
            dst_file = dest_dir / name
            if not os.path.lexists(dst_file):
                dst_file.parent.mkdir(parents=True, exist_ok=True)
                shutil.copy2(src_file, dst_file)


def make_links(program_root: Path | str, data_dir: Path | str) -> None:
    """Make the two upload junctions, keeping any shipped files."""
    program = Path(program_root)
    data = Path(data_dir)
    create_data_tree(data)
    for link, target_name in _links(program):
        target = data / target_name
        target.mkdir(parents=True, exist_ok=True)
        if os.path.lexists(link):
            if is_reparse_point(link):
                remove_junction(link)
            elif link.is_dir():
                copy_tree_without_overwrite(link, target)
                _remove_real_tree(link)
            else:
                raise SetupError(f"The path {link} is not a folder.")
        create_junction(link, target)


def remove_links(program_root: Path | str) -> list[Path]:
    """Remove only the two installer junctions.  Real folders are left alone."""
    removed: list[Path] = []
    for link, _ in _links(program_root):
        if not os.path.lexists(link):
            continue
        if is_reparse_point(link):
            remove_junction(link)
            removed.append(link)
    return removed


def validate_answers(answers: Any) -> dict[str, Any]:
    if not isinstance(answers, Mapping):
        raise SetupError("Answers must be a JSON object.")
    username = answers.get("username")
    password = answers.get("password")
    company_name = answers.get("company_name")
    currency = answers.get("currency")
    network = answers.get("network")

    if not isinstance(username, str) or not re.fullmatch(r"[A-Za-z0-9.-]+", username.strip()):
        raise SetupError("User name must use only letters, numbers, dot, or dash.")
    if not isinstance(password, str) or not password.strip() or len(password) < 8:
        raise SetupError("Password must be at least 8 characters.")
    if not isinstance(company_name, str) or not company_name.strip():
        raise SetupError("Company name is required.")
    if not isinstance(currency, str) or not re.fullmatch(r"[A-Za-z]{3}", currency.strip()):
        raise SetupError("Currency must be 3 letters.")
    if not isinstance(network, bool):
        raise SetupError("Network must be true or false.")
    return {
        "username": username.strip(),
        "password": password,
        "company_name": company_name.strip(),
        "currency": currency.strip().upper(),
        "network": network,
    }


def _migration_environment(env: Mapping[str, str]) -> dict[str, str]:
    result = dict(env)
    result["TT_BOOTSTRAP_MODE"] = "migrate"
    return result


def run_flask_command(args: Sequence[str], env: Mapping[str, str], program_root: Path) -> None:
    command = [sys.executable, "-X", "utf8", "-m", "flask", *args]
    completed = subprocess.run(
        command,
        cwd=str(program_root),
        env=dict(env),
        capture_output=True,
        text=True,
        encoding="utf-8",
        errors="replace",
        check=False,
    )
    if completed.returncode != 0:
        lines = (completed.stderr or completed.stdout or "").strip().splitlines()
        detail = lines[-1] if lines else f"exit code {completed.returncode}"
        what = "Database update failed" if list(args[:2]) == ["db", "upgrade"] else "First setup failed"
        raise SetupError(f"{what}: {detail}")


def _sqlite_copy(source: Path, target: Path) -> None:
    target.parent.mkdir(parents=True, exist_ok=True)
    timeout_seconds = float(SQLITE_BACKUP_TIMEOUT_SECONDS)
    connect_timeout = max(0.0, min(1.0, timeout_seconds))
    deadline = time.monotonic() + timeout_seconds

    def _check_deadline(status, remaining, total):
        if status != sqlite3.SQLITE_DONE and time.monotonic() >= deadline:
            raise TimeoutError("The database is busy. Try again later.")

    source_conn = sqlite3.connect(str(source), timeout=connect_timeout)
    try:
        target_conn = sqlite3.connect(str(target), timeout=connect_timeout)
        try:
            source_conn.backup(target_conn, pages=256, progress=_check_deadline)
        finally:
            target_conn.close()
    finally:
        source_conn.close()


def backup_database(data_dir: Path | str, when: dt.datetime | None = None) -> Path:
    data = Path(data_dir)
    source = database_path(data)
    if not source.is_file():
        raise SetupError("The database is missing.")
    backups = data / "backups"
    backups.mkdir(parents=True, exist_ok=True)
    stamp = (when or dt.datetime.now()).strftime("%Y%m%d-%H%M%S-%f")
    destination = backups / f"before-update-{stamp}.db"
    # A power cut must not leave a half copy under a name that setup would restore.
    partial = destination.with_suffix(".partial")
    try:
        _sqlite_copy(source, partial)
        with partial.open("rb+") as handle:
            os.fsync(handle.fileno())
        os.replace(partial, destination)
    except Exception:
        partial.unlink(missing_ok=True)
        raise
    return destination


def restore_database(backup_path: Path | str, data_dir: Path | str) -> None:
    backup = Path(backup_path)
    if not backup.is_file():
        raise SetupError("The database copy is missing.")
    destination = database_path(data_dir)
    for suffix in ("-wal", "-shm", "-journal"):
        Path(f"{destination}{suffix}").unlink(missing_ok=True)
    _sqlite_copy(backup, destination)


def _resolve_product(program_root: Path, product: Mapping[str, Any] | None) -> Mapping[str, Any]:
    if product is not None:
        return product
    try:
        return load_product(program_root)
    except SetupError:
        return load_product(Path(__file__).resolve().parent)


def run_setup(
    answers_path: Path | str,
    data_dir: Path | str | None = None,
    program_root: Path | str | None = None,
    product: Mapping[str, Any] | None = None,
    runner: Callable[[Sequence[str], Mapping[str, str], Path], None] | None = None,
) -> None:
    """Run first setup.  The answers file is always deleted."""
    answers_file = Path(answers_path)
    program = Path(program_root).resolve() if program_root is not None else Path(__file__).resolve().parent
    resolved_product = _resolve_product(program, product)
    data = Path(data_dir).resolve() if data_dir is not None else default_data_dir(resolved_product).resolve()
    runner = runner or run_flask_command
    contract_file: Path | None = None
    settings_file = settings_path(data)
    db_file = database_path(data)
    settings_existed = settings_file.exists()
    db_existed = db_file.exists()
    try:
        try:
            raw_answers = _read_json(answers_file)
        except (OSError, UnicodeError) as exc:
            raise SetupError("Could not read the answers file.") from exc
        answers = validate_answers(raw_answers)
        if not _setup_is_finished(data):
            _archive_unfinished_database(data)
            db_existed = db_file.exists()
        host = "0.0.0.0" if answers["network"] else "127.0.0.1"
        port = choose_port(int(resolved_product["default_port"]), host=host, attempts=20)
        create_data_tree(data)
        settings = {
            "SECRET_KEY": generate_secret_key(),
            "SETTINGS_ENCRYPTION_KEY": generate_settings_encryption_key(),
            "port": port,
            "network": answers["network"],
        }
        _write_json(settings_file, settings)
        make_links(program, data)
        env = build_environment(data, program, settings, resolved_product)

        runner(["db", "upgrade"], _migration_environment(env), program)

        payload = {
            "username": answers["username"],
            "password": answers["password"],
            "company_name": answers["company_name"],
            "timezone": detect_timezone(),
            "currency": answers["currency"],
        }
        fd, temp_name = tempfile.mkstemp(prefix="first-setup-", suffix=".json")
        contract_file = Path(temp_name)
        with os.fdopen(fd, "w", encoding="utf-8") as handle:
            json.dump(payload, handle)
        runner(["first-setup", "--from-file", str(contract_file)], env, program)
        finished_settings = {**settings, "setup_done": True}
        _write_json(settings_file, finished_settings)
        _write_json(data / "backups" / "settings-copy.json", finished_settings)
    except Exception:
        if not db_existed:
            try:
                db_file.unlink(missing_ok=True)
                for suffix in ("-wal", "-shm", "-journal"):
                    Path(f"{db_file}{suffix}").unlink(missing_ok=True)
            except OSError:
                pass
        if not settings_existed:
            try:
                settings_file.unlink(missing_ok=True)
            except OSError:
                pass
        raise
    finally:
        try:
            answers_file.unlink(missing_ok=True)
        except OSError:
            pass
        if contract_file is not None:
            try:
                contract_file.unlink(missing_ok=True)
            except OSError:
                pass


def _log_error(data_dir: Path, exc: BaseException) -> str:
    message = _one_line(exc)
    try:
        logs = Path(data_dir) / "logs"
        logs.mkdir(parents=True, exist_ok=True)
        (logs / "setup.log").write_text(message + "\n", encoding="utf-8")
    except OSError:
        pass
    return message


def setup_command(
    answers_path: Path | str,
    data_dir: Path | str | None = None,
    program_root: Path | str | None = None,
    product: Mapping[str, Any] | None = None,
    runner: Callable[[Sequence[str], Mapping[str, str], Path], None] | None = None,
) -> int:
    program = Path(program_root).resolve() if program_root is not None else Path(__file__).resolve().parent
    resolved_product = _resolve_product(program, product)
    data = Path(data_dir).resolve() if data_dir is not None else default_data_dir(resolved_product).resolve()
    try:
        run_setup(answers_path, data, program, resolved_product, runner)
        return 0
    except Exception as exc:
        message = _log_error(data, exc)
        print(message, file=sys.stderr)
        return 1


def run_upgrade(
    data_dir: Path | str | None = None,
    program_root: Path | str | None = None,
    product: Mapping[str, Any] | None = None,
    runner: Callable[[Sequence[str], Mapping[str, str], Path], None] | None = None,
) -> Path:
    """Link, back up, then migrate.  Restore the database if migration fails."""
    program = Path(program_root).resolve() if program_root is not None else Path(__file__).resolve().parent
    resolved_product = _resolve_product(program, product)
    data = Path(data_dir).resolve() if data_dir is not None else default_data_dir(resolved_product).resolve()
    runner = runner or run_flask_command
    make_links(program, data)
    backup = backup_database(data)
    settings = read_settings(data)
    env = build_environment(data, program, settings, resolved_product)
    try:
        runner(["db", "upgrade"], _migration_environment(env), program)
    except Exception:
        restore_database(backup, data)
        raise
    return backup


def upgrade_command(
    data_dir: Path | str | None = None,
    program_root: Path | str | None = None,
    product: Mapping[str, Any] | None = None,
    runner: Callable[[Sequence[str], Mapping[str, str], Path], None] | None = None,
) -> int:
    program = Path(program_root).resolve() if program_root is not None else Path(__file__).resolve().parent
    resolved_product = _resolve_product(program, product)
    data = Path(data_dir).resolve() if data_dir is not None else default_data_dir(resolved_product).resolve()
    try:
        run_upgrade(data, program, resolved_product, runner)
        return 0
    except Exception as exc:
        message = _log_error(data, exc)
        print(message, file=sys.stderr)
        return 1


def unlink_command(program_root: Path | str | None = None) -> int:
    program = Path(program_root).resolve() if program_root is not None else Path(__file__).resolve().parent
    try:
        remove_links(program)
        return 0
    except Exception as exc:
        print(_one_line(exc), file=sys.stderr)
        return 1


def address_command(data_dir: Path | str | None = None, product: Mapping[str, Any] | None = None) -> int:
    resolved_product = product or load_product()
    data = Path(data_dir).resolve() if data_dir is not None else default_data_dir(resolved_product).resolve()
    try:
        settings = read_settings(data)
        print(address_url(int(settings["port"])))
        return 0
    except Exception as exc:
        print(_one_line(exc), file=sys.stderr)
        return 1


def run_server(
    data_dir: Path | str | None = None,
    program_root: Path | str | None = None,
    product: Mapping[str, Any] | None = None,
) -> None:
    # This import must be first: patch sockets before the app and gevent imports.
    from gevent import monkey

    monkey.patch_all()

    program = Path(program_root).resolve() if program_root is not None else Path(__file__).resolve().parent
    resolved_product = _resolve_product(program, product)
    data = Path(data_dir).resolve() if data_dir is not None else default_data_dir(resolved_product).resolve()
    settings = read_settings(data)
    env = build_environment(data, program, settings, resolved_product)
    os.environ.update(env)
    os.chdir(program)
    if str(program) not in sys.path:
        sys.path.insert(0, str(program))

    from app import create_app, socketio

    app = create_app()
    # create_app adds ProxyFix inside.  Strip headers outside it so clients
    # cannot supply a trusted forwarded host, scheme, or address.
    app.wsgi_app = ForwardedHeaderStripMiddleware(app.wsgi_app)
    host = "0.0.0.0" if settings["network"] else "127.0.0.1"
    socketio.run(app, host=host, port=int(settings["port"]))


def main(argv: Sequence[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description="Windows installer helper")
    sub = parser.add_subparsers(dest="command", required=True)

    setup_parser = sub.add_parser("setup", help="set up a new install")
    setup_parser.add_argument("--answers", required=True, help="answers JSON file")
    sub.add_parser("upgrade", help="back up the database and update it")
    sub.add_parser("run", help="run the app")
    sub.add_parser("unlink", help="remove upload links")
    sub.add_parser("address", help="print the local address")

    args = parser.parse_args(argv)
    try:
        if args.command == "setup":
            return setup_command(args.answers)
        if args.command == "upgrade":
            return upgrade_command()
        if args.command == "run":
            run_server()
            return 0
        if args.command == "unlink":
            return unlink_command()
        if args.command == "address":
            return address_command()
    except Exception as exc:
        print(_one_line(exc), file=sys.stderr)
        return 1
    return 1


if __name__ == "__main__":
    raise SystemExit(main())
