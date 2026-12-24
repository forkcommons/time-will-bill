"""Disk-backed jobs for the Harvest move-in page."""

from __future__ import annotations

import contextlib
import errno
import hashlib
import json
import os
import re
import shutil
import subprocess
import sys
import tempfile
import threading
import time
import uuid
import zipfile
from datetime import date, datetime, timezone
from decimal import Decimal
from pathlib import Path
from typing import Any

from flask import current_app
from flask_babel import gettext as _

ROOT_NAME = "harvest_move_in"
STATUS_FILENAME = "status.json"
LOCK_FILENAME = ".lock"
STALE_SECONDS = 120
HEARTBEAT_SECONDS = 15
EXPORT_PREFIX = "export-"
_SAFE_EXPORT_RE = re.compile(r"^export-[A-Za-z0-9][A-Za-z0-9._-]{0,120}$")
_SAFE_NAME_RE = re.compile(r"^[A-Za-z0-9][A-Za-z0-9._-]{0,120}$")
_WRITE_LOCK = threading.RLock()


class JobAlreadyRunning(RuntimeError):
    """Raised when another move-in job already holds the lock."""


def utc_now() -> str:
    return datetime.now(timezone.utc).isoformat().replace("+00:00", "Z")


def _parse_time(value: Any) -> datetime | None:
    if not isinstance(value, str) or not value.strip():
        return None
    text = value.strip()
    try:
        if text.endswith("Z"):
            text = text[:-1] + "+00:00"
        parsed = datetime.fromisoformat(text)
    except ValueError:
        return None
    if parsed.tzinfo is None:
        parsed = parsed.replace(tzinfo=timezone.utc)
    return parsed.astimezone(timezone.utc)


def _json_default(value: Any) -> Any:
    if isinstance(value, Decimal):
        return str(value)
    if isinstance(value, (datetime, date)):
        return value.isoformat()
    if isinstance(value, Path):
        return str(value)
    raise TypeError(f"Object of type {type(value).__name__} is not JSON serializable")


def atomic_write_json(path: Path, payload: Any) -> None:
    """Write JSON beside the destination, then replace it atomically."""
    destination = Path(path)
    destination.parent.mkdir(parents=True, exist_ok=True)
    descriptor, temporary_name = tempfile.mkstemp(
        dir=destination.parent,
        prefix=f".{destination.name}.",
        suffix=".tmp",
    )
    temporary_path = Path(temporary_name)
    try:
        with os.fdopen(descriptor, "w", encoding="utf-8", newline="\n") as handle:
            json.dump(payload, handle, indent=2, sort_keys=True, ensure_ascii=False, default=_json_default)
            handle.write("\n")
            handle.flush()
            os.fsync(handle.fileno())
        for attempt in range(5):
            try:
                os.replace(temporary_path, destination)
                break
            except PermissionError:
                if attempt == 4:
                    raise
                time.sleep(0.05)
        with contextlib.suppress(OSError):
            os.chmod(destination, 0o600)
    finally:
        with contextlib.suppress(OSError):
            temporary_path.unlink(missing_ok=True)


def _read_json(path: Path) -> Any:
    try:
        with Path(path).open("r", encoding="utf-8") as handle:
            return json.load(handle)
    except (OSError, ValueError, TypeError):
        return None


def _upload_folder(upload_folder: str | os.PathLike[str] | None = None) -> Path:
    if upload_folder is not None:
        return Path(upload_folder).expanduser().resolve()
    try:
        configured = current_app.config.get("UPLOAD_FOLDER")
        if configured:
            return Path(configured).expanduser().resolve()
    except RuntimeError:
        pass
    configured = (os.environ.get("UPLOAD_FOLDER") or "").strip()
    if configured:
        return Path(configured).expanduser().resolve()
    data_dir = (os.environ.get("DATA_DIR") or "").strip()
    if data_dir:
        return (Path(data_dir).expanduser() / "uploads").resolve()
    return Path("/data/uploads").resolve()


def job_root(upload_folder: str | os.PathLike[str] | None = None) -> Path:
    return _upload_folder(upload_folder) / ROOT_NAME


def ensure_root(root: Path) -> Path:
    destination = Path(root).expanduser().resolve()
    destination.mkdir(parents=True, exist_ok=True)
    with contextlib.suppress(OSError):
        os.chmod(destination, 0o700)
    return destination


def status_path(root: Path) -> Path:
    return Path(root) / STATUS_FILENAME


def lock_path(root: Path) -> Path:
    return Path(root) / LOCK_FILENAME


def read_status(root: Path) -> dict[str, Any] | None:
    payload = _read_json(status_path(root))
    return payload if isinstance(payload, dict) else None


def write_status(root: Path, payload: dict[str, Any]) -> None:
    with _WRITE_LOCK:
        atomic_write_json(status_path(root), payload)

def _status_file_age(root: Path) -> float | None:
    try:
        return max(0.0, time.time() - status_path(root).stat().st_mtime)
    except OSError:
        return None


def _lock_age(root: Path) -> float | None:
    try:
        return max(0.0, time.time() - lock_path(root).stat().st_mtime)
    except OSError:
        return None


def pid_alive(pid: Any) -> bool:
    """Return True when a process with this PID is still running."""
    try:
        process_id = int(pid)
    except (TypeError, ValueError):
        return False
    if process_id <= 0:
        return False
    if os.name == "nt":
        import ctypes

        process_query_limited_information = 0x1000
        still_active = 259
        kernel32 = ctypes.windll.kernel32
        handle = kernel32.OpenProcess(process_query_limited_information, False, process_id)
        if not handle:
            return kernel32.GetLastError() == 5
        try:
            exit_code = ctypes.c_ulong()
            ok = kernel32.GetExitCodeProcess(handle, ctypes.byref(exit_code))
            return bool(ok and exit_code.value == still_active)
        finally:
            kernel32.CloseHandle(handle)
    try:
        os.kill(process_id, 0)
    except ProcessLookupError:
        return False
    except PermissionError:
        return True
    except OSError:
        return False
    return True


def _status_is_active(status: dict[str, Any] | None, root: Path, now: datetime | None = None) -> bool:
    if not isinstance(status, dict) or status.get("status") != "running":
        return False
    now = now or datetime.now(timezone.utc)
    heartbeat = _parse_time(status.get("heartbeat"))
    if heartbeat is None:
        age = _status_file_age(root)
        if age is None or age > STALE_SECONDS:
            return False
    elif (now - heartbeat).total_seconds() > STALE_SECONDS:
        return False

    pid = status.get("pid")
    if pid in (None, ""):
        age = _status_file_age(root)
        return age is not None and age < 30
    return pid_alive(pid)


def is_job_active(root: Path) -> bool:
    status = read_status(root)
    if _status_is_active(status, root):
        return True
    # A new lock counts even when an old, dead job left "running" in the status.
    path = lock_path(root)
    if not path.exists():
        return False
    age = _lock_age(root)
    return age is not None and age < 30


def _create_lock_file(destination: Path, job_id: str) -> bool:
    try:
        descriptor = os.open(destination, os.O_CREAT | os.O_EXCL | os.O_WRONLY, 0o600)
    except OSError:
        return False
    try:
        with os.fdopen(descriptor, "w", encoding="utf-8", newline="\n") as handle:
            json.dump({"job_id": job_id, "acquired": utc_now()}, handle)
            handle.write("\n")
            handle.flush()
            os.fsync(handle.fileno())
        with contextlib.suppress(OSError):
            os.chmod(destination, 0o600)
        return True
    except OSError:
        with contextlib.suppress(OSError):
            destination.unlink(missing_ok=True)
        return False


def acquire_lock(root: Path, job_id: str) -> bool:
    """Create the job lock atomically. Only one caller takes over a dead lock."""
    ensure_root(root)
    destination = lock_path(root)
    if _create_lock_file(destination, job_id):
        return True
    if is_job_active(root):
        return False

    # One caller owns the takeover slot. Inside it the dead lock is renamed
    # aside before a new lock is made, and the status is checked again.
    guard = Path(root) / ".lock.takeover"
    try:
        guard_descriptor = os.open(guard, os.O_CREAT | os.O_EXCL | os.O_WRONLY, 0o600)
    except FileExistsError:
        with contextlib.suppress(OSError):
            if time.time() - guard.stat().st_mtime > 30:
                guard.unlink()
        return False
    except OSError:
        return False
    try:
        os.close(guard_descriptor)
        with contextlib.suppress(OSError):
            os.chmod(guard, 0o600)
        if is_job_active(root):
            return False
        claim = Path(root) / f".lock.stale-{uuid.uuid4().hex}"
        try:
            os.rename(destination, claim)
        except FileNotFoundError:
            pass
        except OSError:
            return False
        try:
            return _create_lock_file(destination, job_id)
        finally:
            with contextlib.suppress(OSError):
                claim.unlink(missing_ok=True)
    finally:
        with contextlib.suppress(OSError):
            guard.unlink(missing_ok=True)


def release_lock(root: Path, job_id: str | None = None) -> bool:
    destination = lock_path(root)
    payload = _read_json(destination)
    if job_id is not None and isinstance(payload, dict) and payload.get("job_id") != job_id:
        return False
    try:
        destination.unlink()
        return True
    except OSError:
        return False


def public_status(root: Path) -> dict[str, Any]:
    """Return only safe status fields, marking dead running jobs as stopped."""
    root = Path(root)
    raw = read_status(root)
    if not isinstance(raw, dict):
        return {
            "status": "idle",
            "state": "idle",
            "step": None,
            "message": "",
            "started": None,
            "finished": None,
            "pid": None,
            "heartbeat": None,
            "export_id": None,
            "export_folder": None,
            "check_ok": False,
            "saved": False,
            "result_available": False,
            "alive": False,
            "stopped": False,
            "can_retry": False,
        }

    payload: dict[str, Any] = {
        "status": str(raw.get("status") or "failed"),
        "state": str(raw.get("state") or raw.get("status") or "failed"),
        "step": raw.get("step"),
        "message": str(raw.get("message") or ""),
        "started": raw.get("started"),
        "finished": raw.get("finished"),
        "pid": raw.get("pid"),
        "heartbeat": raw.get("heartbeat"),
        "export_id": raw.get("export_id"),
        "export_folder": raw.get("export_folder"),
        "check_ok": bool(raw.get("check_ok")),
        "saved": bool(raw.get("saved")),
        "result_available": bool(raw.get("result_available")),
        "alive": False,
        "stopped": False,
        "can_retry": False,
    }
    if payload["status"] == "running":
        if _status_is_active(raw, root):
            payload["alive"] = True
        else:
            age = _status_file_age(root)
            payload["status"] = "stopped"
            payload["state"] = "stopped"
            payload["stopped"] = True
            payload["can_retry"] = True
            payload["finished"] = raw.get("finished") or (
                utc_now() if age is not None else payload.get("heartbeat")
            )
            payload["message"] = _("The job stopped before it finished.")
    elif payload["status"] == "failed":
        payload["can_retry"] = True
    return payload

def _safe_export_id(folder: Path) -> str:
    name = Path(folder).name
    if _SAFE_NAME_RE.match(name):
        return name
    digest = hashlib.sha256(str(Path(folder).resolve()).encode("utf-8")).hexdigest()[:16]
    return f"export-{digest}"


def get_export_id(folder: Path | str | None) -> str | None:
    if not folder:
        return None
    return _safe_export_id(Path(folder))


def _folder_hash(folder: Path | None) -> str | None:
    if folder is None:
        return None
    return hashlib.sha256(str(Path(folder).resolve()).encode("utf-8")).hexdigest()


def check_result_path(root: Path, export_id: str) -> Path:
    return Path(root) / f"check-{export_id}.json"


def load_result_path(root: Path, export_id: str) -> Path:
    return Path(root) / f"load-{export_id}.json"


def read_check_result(root: Path, export_id: str | None) -> dict[str, Any] | None:
    if not export_id or not _SAFE_NAME_RE.match(export_id):
        return None
    payload = _read_json(check_result_path(root, export_id))
    return payload if isinstance(payload, dict) else None


def read_load_result(root: Path, export_id: str | None) -> dict[str, Any] | None:
    if not export_id or not _SAFE_NAME_RE.match(export_id):
        return None
    payload = _read_json(load_result_path(root, export_id))
    return payload if isinstance(payload, dict) else None


def missing_files_path(root: Path, export_id: str) -> Path:
    return Path(root) / f"missing-files-{export_id}.json"


def read_missing_files(root: Path, export_id: str | None) -> dict[str, Any] | None:
    if not export_id or not _SAFE_NAME_RE.match(export_id):
        return None
    payload = _read_json(missing_files_path(root, export_id))
    if not isinstance(payload, dict) or payload.get("export_id") != export_id:
        return None
    return payload


def _invoice_labels(folder: Path) -> dict[str, str]:
    rows = _read_json(Path(folder) / "invoices.json")
    labels: dict[str, str] = {}
    if not isinstance(rows, list):
        return labels
    for row in rows:
        if not isinstance(row, dict) or row.get("id") is None:
            continue
        number = row.get("number")
        label = number.strip() if isinstance(number, str) and number.strip() else str(row.get("id"))
        labels[str(row.get("id"))] = label
    return labels


def _missing_names(
    index: Any,
    *,
    receipts: bool,
    labels: dict[str, str] | None = None,
) -> list[str]:
    if not isinstance(index, dict):
        return []
    names: list[str] = []
    for file_id in sorted(index):
        entry = index.get(file_id)
        if not isinstance(entry, dict):
            continue
        if entry.get("path") and entry.get("error") is None:
            continue
        original_name = entry.get("original_name")
        if receipts and isinstance(original_name, str) and original_name.strip():
            names.append(original_name.strip())
        elif labels and str(file_id) in labels:
            names.append(labels[str(file_id)])
        else:
            names.append(str(file_id))
    return names


def record_missing_files(
    root: Path,
    export_id: str,
    folder: Path,
    counts: dict[str, Any] | None = None,
) -> dict[str, Any] | None:
    """Save failed download counts and names in the job record, or clear them."""
    index = _read_json(Path(folder) / "files.json")
    index = index if isinstance(index, dict) else {}
    invoice_names = _missing_names(
        index.get("invoice_pdfs"),
        receipts=False,
        labels=_invoice_labels(folder),
    )
    receipt_names = _missing_names(index.get("receipts"), receipts=True)
    invoice_count = len(invoice_names)
    receipt_count = len(receipt_names)
    if isinstance(counts, dict):
        for key, current in (("invoice_pdfs", invoice_count), ("receipts", receipt_count)):
            bucket = counts.get(key)
            if not isinstance(bucket, dict):
                continue
            try:
                failed = int(bucket.get("failed") or 0)
            except (TypeError, ValueError):
                failed = current
            if key == "invoice_pdfs":
                invoice_count = max(invoice_count, failed)
            else:
                receipt_count = max(receipt_count, failed)
    if invoice_count == 0 and receipt_count == 0:
        with contextlib.suppress(OSError):
            missing_files_path(root, export_id).unlink(missing_ok=True)
        return None
    payload = {
        "export_id": export_id,
        "invoice_pdfs": {"count": invoice_count, "names": invoice_names},
        "receipts": {"count": receipt_count, "names": receipt_names},
        "updated": utc_now(),
    }
    atomic_write_json(missing_files_path(root, export_id), payload)
    return payload


def scrub_text(text: Any, secrets: list[str] | tuple[str, ...] = ()) -> str:
    value = str(text if text is not None else "")
    for secret in sorted({str(item) for item in secrets if item}, key=len, reverse=True):
        if secret:
            value = value.replace(secret, "[hidden]")
    return value


def _clean_value(value: Any, secrets: list[str] | tuple[str, ...]) -> Any:
    if isinstance(value, dict):
        cleaned: dict[str, Any] = {}
        for key, item in value.items():
            if str(key) == "account_id":
                continue
            cleaned[str(key)] = _clean_value(item, secrets)
        return cleaned
    if isinstance(value, (list, tuple)):
        return [_clean_value(item, secrets) for item in value]
    if isinstance(value, str):
        return scrub_text(value, secrets)
    if isinstance(value, (Decimal, datetime, date)):
        return _json_default(value)
    return value


def clean_report(report: dict[str, Any], secrets: list[str] | tuple[str, ...] = ()) -> dict[str, Any]:
    cleaned = _clean_value(report, secrets)
    return cleaned if isinstance(cleaned, dict) else {}


def write_check_result(
    root: Path,
    export_id: str,
    report: dict[str, Any],
    *,
    folder: Path | None = None,
    secrets: list[str] | tuple[str, ...] = (),
) -> dict[str, Any]:
    payload = {
        "export_id": export_id,
        "folder_hash": _folder_hash(folder),
        "ok": bool(report.get("ok")),
        "saved": False,
        "dry_run": True,
        "report": clean_report(report, secrets),
    }
    atomic_write_json(check_result_path(root, export_id), payload)
    return payload


def write_load_result(
    root: Path,
    export_id: str,
    report: dict[str, Any],
    *,
    folder: Path | None = None,
    secrets: list[str] | tuple[str, ...] = (),
) -> dict[str, Any]:
    payload = {
        "export_id": export_id,
        "folder_hash": _folder_hash(folder),
        "ok": bool(report.get("ok")),
        "saved": bool(report.get("saved")),
        "dry_run": False,
        "report": clean_report(report, secrets),
    }
    atomic_write_json(load_result_path(root, export_id), payload)
    return payload


def write_load_started(root: Path, export_id: str, folder: Path | None = None) -> dict[str, Any]:
    """Mark that a load may have touched the database. Keep the export."""
    payload = {
        "export_id": export_id,
        "folder_hash": _folder_hash(folder),
        "ok": False,
        "saved": False,
        "dry_run": False,
        "load_started": True,
        "started": utc_now(),
        "report": {},
    }
    atomic_write_json(load_result_path(root, export_id), payload)
    return payload


def _is_under(root: Path, target: Path) -> bool:
    try:
        Path(target).resolve().relative_to(Path(root).resolve())
        return True
    except (OSError, ValueError):
        return False


def latest_export_folder(root: Path) -> Path | None:
    root = Path(root)
    try:
        folders = [child for child in root.iterdir() if child.is_dir() and _SAFE_EXPORT_RE.match(child.name)]
    except OSError:
        return None
    if not folders:
        return None
    folders.sort(key=lambda item: (item.stat().st_mtime, item.name), reverse=True)
    return folders[0]


def find_export_folder(root: Path, status: dict[str, Any] | None = None) -> Path | None:
    root = Path(root)
    if isinstance(status, dict):
        folder_name = status.get("export_folder")
        if isinstance(folder_name, str) and _SAFE_NAME_RE.match(folder_name):
            candidate = root / folder_name
            if candidate.is_dir() and _is_under(root, candidate):
                return candidate
        export_id = status.get("export_id")
        if isinstance(export_id, str) and _SAFE_EXPORT_RE.match(export_id):
            candidate = root / export_id
            if candidate.is_dir() and _is_under(root, candidate):
                return candidate
    return latest_export_folder(root)


def _remove_marker_files(root: Path, export_id: str) -> None:
    for path in (
        check_result_path(root, export_id),
        load_result_path(root, export_id),
        missing_files_path(root, export_id),
        Path(root) / f"bill-pdfs-{export_id}.zip",
    ):
        with contextlib.suppress(OSError):
            path.unlink(missing_ok=True)


def _safe_rmtree(root: Path, target: Path) -> None:
    root_resolved = Path(root).resolve()
    target_resolved = Path(target).resolve()
    if target_resolved == root_resolved or not _is_under(root_resolved, target_resolved):
        raise RuntimeError("Refusing to delete outside the move-in folder")
    shutil.rmtree(target_resolved)


def has_successful_load(root: Path, export_id: str | None) -> bool:
    if not export_id:
        return False
    payload = read_load_result(root, export_id)
    if not isinstance(payload, dict):
        return False
    report = payload.get("report") if isinstance(payload.get("report"), dict) else {}
    return bool(payload.get("saved") is True or report.get("saved") is True)


def has_load_started(root: Path, export_id: str | None) -> bool:
    """True when a load was started or finished, so the export must be kept."""
    if not export_id:
        return False
    payload = read_load_result(root, export_id)
    if not isinstance(payload, dict):
        return False
    if payload.get("load_started") is True:
        return True
    return has_successful_load(root, export_id)


def loaded_export_folder(root: Path) -> Path | None:
    """Return the kept export folder when a load succeeded."""
    root = Path(root)
    try:
        folders = [child for child in root.iterdir() if child.is_dir() and _SAFE_EXPORT_RE.match(child.name)]
    except OSError:
        return None
    folders.sort(key=lambda item: (item.stat().st_mtime, item.name), reverse=True)
    for folder in folders:
        if has_successful_load(root, folder.name):
            return folder
    return None


def cleanup_unloaded_exports(root: Path, *, keep: Path | None = None) -> None:
    root = ensure_root(root)
    keep_resolved = Path(keep).resolve() if keep is not None else None
    for child in list(root.iterdir()):
        if not child.is_dir() or not _SAFE_EXPORT_RE.match(child.name):
            continue
        if keep_resolved is not None and child.resolve() == keep_resolved:
            continue
        export_id = child.name
        if has_load_started(root, export_id):
            continue
        try:
            _safe_rmtree(root, child)
        except (OSError, RuntimeError):
            continue
        _remove_marker_files(root, export_id)


def create_export_folder(root: Path) -> tuple[str, Path]:
    root = ensure_root(root)
    if loaded_export_folder(root) is not None:
        raise ValueError("Your Harvest data is already in. The old bill PDFs are kept here.")
    cleanup_unloaded_exports(root)
    stamp = datetime.now(timezone.utc).strftime("%Y%m%d-%H%M%S")
    export_id = f"export-{stamp}-{uuid.uuid4().hex[:6]}"
    folder = root / export_id
    folder.mkdir(mode=0o700, parents=False, exist_ok=False)
    return export_id, folder

def has_bill_pdfs(folder: Path | None) -> bool:
    if folder is None:
        return False
    invoice_dir = Path(folder) / "files" / "invoices"
    try:
        return any(
            child.is_file() and not child.is_symlink() and child.suffix.lower() == ".pdf"
            for child in invoice_dir.iterdir()
        )
    except OSError:
        return False


def has_ok_check(root: Path, folder: Path | None) -> bool:
    if folder is None:
        return False
    export_id = get_export_id(folder)
    if not export_id:
        return False
    payload = read_check_result(root, export_id)
    if not isinstance(payload, dict):
        return False
    if payload.get("export_id") != export_id or payload.get("ok") is not True:
        return False
    expected_hash = _folder_hash(folder)
    if payload.get("folder_hash") and payload.get("folder_hash") != expected_hash:
        return False
    report = payload.get("report") if isinstance(payload.get("report"), dict) else {}
    return report.get("ok") is True


def _manifest_complete(folder: Path | None) -> bool:
    if folder is None:
        return False
    manifest = _read_json(Path(folder) / "manifest.json")
    return isinstance(manifest, dict) and manifest.get("complete") is True


def delete_unloaded_export(root: Path, folder: Path | None) -> bool:
    if folder is None:
        return False
    root = Path(root).resolve()
    target = Path(folder).resolve()
    if not _is_under(root, target) or target == root:
        return False
    export_id = _safe_export_id(target)
    if has_load_started(root, export_id):
        return False
    try:
        _safe_rmtree(root, target)
    except (OSError, RuntimeError):
        return False
    _remove_marker_files(root, export_id)
    return True


def friendly_error(exc: BaseException | str, *, step: str | None = None, secrets: list[str] | tuple[str, ...] = ()) -> str:
    """Turn common failures into short, plain text without leaking details."""
    if isinstance(exc, BaseException):
        parts = [type(exc).__name__, str(exc)]
        cause = getattr(exc, "__cause__", None)
        if isinstance(cause, BaseException):
            parts.extend([str(cause), str(getattr(cause, "errno", ""))])
        text = " ".join(part for part in parts if part)
        error_number = getattr(exc, "errno", None)
        win_error = getattr(exc, "winerror", None)
    else:
        text = str(exc)
        error_number = None
        win_error = None
    low = text.casefold()

    if "run check first" in low:
        return _("Run Check first. Nothing was saved.")
    if "enter the account id and token" in low:
        return _("Enter the Account ID and token.")
    if "no admin user" in low or "not an admin" in low:
        return _("No admin user was found.")
    if "another move is already running" in low:
        return _("A move is already running.")
    if (
        error_number in (errno.ENOSPC, getattr(errno, "EDQUOT", errno.ENOSPC))
        or win_error in (39, 112)
        or "no space left" in low
        or "disk full" in low
    ):
        return _("The disk is full. Free some space and try again.")
    if (
        error_number in (errno.EACCES, errno.EPERM)
        or win_error == 5
        or "permission denied" in low
        or "access is denied" in low
    ):
        return _("The server could not save the file. Check folder permissions.")
    if "could not write" in low or "could not create" in low:
        return _("The server could not save the file. Check free space and folder permissions.")
    if step in ("fetch", "files"):
        if "did not accept the account number or token" in low:
            return _("Harvest did not accept the Account ID or token.")
        if (
            "administrator token is needed" in low
            or "http 403" in low
            or "http 404" in low
            or "forbidden" in low
            or "not allowed" in low
            or "does not have permission" in low
        ):
            return _("Harvest did not allow this copy. Use an administrator token.")
        if (
            "rate limit" in low
            or "http 429" in low
            or "http 5" in low
            or "harvest is busy" in low
            or "busy" in low
        ):
            return _("Harvest is busy. Wait a few minutes and try again.")
        if (
            "request failed" in low
            or "connection" in low
            or "timeout" in low
            or "timed out" in low
            or "name or service" in low
            or "network" in low
        ):
            return _("Could not reach Harvest. Check your internet connection.")
    if step in ("check", "load") and (
        "manifest" in low
        or "resource file" in low
        or "harvest export" in low
        or "invalid json" in low
        or "incomplete" in low
        or "was not found" in low
    ):
        return _("The copied data is not complete. Start over and copy it again.")
    if step == "check":
        return _("The check could not finish. Nothing was saved.")
    if step == "load":
        return _("The load could not finish. Nothing was saved.")
    return scrub_text(_("Could not finish. Try again."), secrets)


class _Heartbeat:
    def __init__(self, root: Path, job_id: str) -> None:
        self.root = Path(root)
        self.job_id = job_id
        self._stop = threading.Event()
        self._thread = threading.Thread(
            target=self._run,
            name="harvest-move-in-heartbeat",
            daemon=True,
        )

    def start(self) -> None:
        self._thread.start()

    def stop(self) -> None:
        self._stop.set()
        if self._thread.is_alive():
            self._thread.join(timeout=2)

    def _run(self) -> None:
        while not self._stop.wait(HEARTBEAT_SECONDS):
            with _WRITE_LOCK:
                status = read_status(self.root)
                if not isinstance(status, dict):
                    return
                if status.get("job_id") != self.job_id or status.get("status") != "running":
                    return
                status["heartbeat"] = utc_now()
                try:
                    atomic_write_json(status_path(self.root), status)
                except OSError:
                    continue


def _update_running(root: Path, job_id: str, *, message: str | None = None, **changes: Any) -> dict[str, Any] | None:
    with _WRITE_LOCK:
        status = read_status(root)
        if not isinstance(status, dict) or status.get("job_id") != job_id:
            return None
        if status.get("status") != "running":
            return status
        if message is not None:
            status["message"] = message
        status.update(changes)
        status["heartbeat"] = utc_now()
        atomic_write_json(status_path(root), status)
        return status

def _resolve_admin(admin_username: str | None) -> Any:
    from app.models import User

    username = (admin_username or "").strip().casefold()
    admin = None
    if username:
        admin = User.query.filter(User.username.ilike(username)).first()
    else:
        admin = User.query.filter_by(is_admin=True).order_by(User.id.asc()).first()
    if admin is None:
        raise ValueError("No admin user was found.")
    if not getattr(admin, "is_admin", False):
        raise ValueError("The chosen user is not an admin.")
    return admin


def _manifest_secret(folder: Path, secrets: list[str]) -> None:
    manifest = _read_json(Path(folder) / "manifest.json")
    if not isinstance(manifest, dict):
        return
    account_id = str(manifest.get("account_id") or "").strip()
    if account_id and account_id not in secrets:
        secrets.append(account_id)


def run_cli_job(
    step: str,
    *,
    folder: Path | str | None = None,
    admin_username: str | None = None,
    root: Path | str | None = None,
    job_id: str | None = None,
    export_id: str | None = None,
) -> dict[str, Any]:
    """Run one move-in step inside the internal child command and save its status."""
    if step not in ("fetch", "check", "load", "files"):
        raise ValueError("Unknown move-in step")

    account_id = (os.environ.pop("HARVEST_ACCOUNT_ID", "") or "").strip()
    token = (os.environ.pop("HARVEST_TOKEN", "") or "").strip()

    job_root_path = ensure_root(Path(root) if root else job_root())
    job_id = job_id or uuid.uuid4().hex
    secrets = [item for item in (token, account_id) if item]
    existing_lock = _read_json(lock_path(job_root_path))
    if not isinstance(existing_lock, dict) or existing_lock.get("job_id") != job_id:
        if not acquire_lock(job_root_path, job_id):
            raise JobAlreadyRunning("Another move is already running.")

    heartbeat = _Heartbeat(job_root_path, job_id)
    try:
        if folder:
            export_folder = Path(folder).expanduser().resolve()
        elif step == "fetch":
            _created_id, export_folder = create_export_folder(job_root_path)
        else:
            export_folder = loaded_export_folder(job_root_path) or find_export_folder(
                job_root_path, read_status(job_root_path)
            )
            if export_folder is None:
                raise ValueError("Copy your Harvest data first.")

        if not export_folder.exists():
            if step == "fetch":
                export_folder.mkdir(parents=True, exist_ok=True)
            else:
                raise ValueError("The copied data is not available.")

        resolved_export_id = export_id if export_id and _SAFE_NAME_RE.match(export_id) else _safe_export_id(export_folder)
        if _is_under(job_root_path, export_folder) and _SAFE_NAME_RE.match(export_folder.name):
            resolved_export_id = export_folder.name

        _manifest_secret(export_folder, secrets)

        started = utc_now()
        status: dict[str, Any] = {
            "status": "running",
            "state": "running",
            "step": step,
            "message": _("Starting..."),
            "started": started,
            "finished": None,
            "pid": os.getpid(),
            "heartbeat": started,
            "export_id": resolved_export_id,
            "export_folder": export_folder.name,
            "job_id": job_id,
            "check_ok": False,
            "saved": False,
            "result_available": False,
        }
        write_status(job_root_path, status)
        heartbeat.start()

        result_available = False
        check_ok = False
        saved = False
        ok = False
        committed_saved = False

        if step == "fetch":
            if not account_id or not token:
                raise ValueError("Enter the Account ID and token.")
            _update_running(job_root_path, job_id, message=_("Copying your Harvest data..."))
            from app.services.harvest_move import fetch, files

            manifest = fetch.fetch_all(account_id, token, export_folder)
            _update_running(job_root_path, job_id, message=_("Downloading bill PDFs and receipts..."))
            file_result = files.fetch_files(export_folder)
            with contextlib.suppress(OSError):
                record_missing_files(job_root_path, resolved_export_id, export_folder, file_result)
            failed_files = 0
            for key in ("invoice_pdfs", "receipts"):
                bucket = file_result.get(key) if isinstance(file_result, dict) else {}
                if isinstance(bucket, dict):
                    failed_files += int(bucket.get("failed") or 0)
            if failed_files:
                message = _("Copied the data. Some files could not be downloaded.")
            else:
                message = _("Copy finished. Run Check next.")
            ok = bool(isinstance(manifest, dict) and manifest.get("complete") is True)
            if not ok:
                message = _("The copy is not complete. Try again.")
            final_status = {
                **status,
                "status": "ok" if ok else "failed",
                "state": "ok" if ok else "failed",
                "message": message,
                "finished": utc_now(),
                "heartbeat": utc_now(),
                "pid": os.getpid(),
                "check_ok": False,
                "saved": False,
                "result_available": False,
            }
            heartbeat.stop()
            write_status(job_root_path, final_status)
            return final_status

        if step == "files":
            _update_running(job_root_path, job_id, message=_("Trying the missing files again..."))
            from app.services.harvest_move import files

            file_result = files.fetch_files(export_folder)
            try:
                missing = record_missing_files(job_root_path, resolved_export_id, export_folder, file_result)
            except OSError:
                missing = None
            ok = True
            if missing:
                message = _("Tried again. Some files are still missing.")
            else:
                message = _("All files are here.")
            final_status = {
                **status,
                "status": "ok" if ok else "failed",
                "state": "ok" if ok else "failed",
                "message": message,
                "finished": utc_now(),
                "heartbeat": utc_now(),
                "pid": os.getpid(),
                "check_ok": False,
                "saved": False,
                "result_available": False,
            }
            heartbeat.stop()
            write_status(job_root_path, final_status)
            return final_status

        if step == "check":
            _update_running(job_root_path, job_id, message=_("Checking the copied data..."))
            from app.services.harvest_move.load import load_export

            admin = _resolve_admin(admin_username)
            report = load_export(export_folder, admin.id, dry_run=True)
            payload = write_check_result(
                job_root_path,
                resolved_export_id,
                report,
                folder=export_folder,
                secrets=secrets,
            )
            result_available = True
            check_ok = bool(payload.get("ok"))
            ok = check_ok
            saved = False
            if ok:
                message = _("Check passed. Nothing is saved yet.")
            else:
                message = _("Check found problems. Nothing is saved yet.")

        else:
            _update_running(job_root_path, job_id, message=_("Bringing your data in..."))
            if not has_ok_check(job_root_path, export_folder):
                raise ValueError("Run Check first. Nothing was saved.")
            if has_successful_load(job_root_path, resolved_export_id):
                result_available = True
                check_ok = True
                saved = True
                ok = True
                message = _("Moved in. Check the result below.")
            else:
                from app.services.harvest_move.load import load_export

                admin = _resolve_admin(admin_username)
                write_load_started(job_root_path, resolved_export_id, export_folder)
                report = load_export(export_folder, admin.id, dry_run=False)
                committed_saved = bool(report.get("saved"))
                try:
                    payload = write_load_result(
                        job_root_path,
                        resolved_export_id,
                        report,
                        folder=export_folder,
                        secrets=secrets,
                    )
                except Exception:
                    if committed_saved:
                        with contextlib.suppress(OSError):
                            atomic_write_json(
                                load_result_path(job_root_path, resolved_export_id),
                                {
                                    "export_id": resolved_export_id,
                                    "folder_hash": _folder_hash(export_folder),
                                    "ok": True,
                                    "saved": True,
                                    "dry_run": False,
                                    "load_started": False,
                                    "report": clean_report(report, secrets),
                                },
                            )
                        result_available = True
                        check_ok = True
                        saved = True
                        ok = True
                        message = _("Moved in. The result could not be saved.")
                    else:
                        with contextlib.suppress(OSError):
                            load_result_path(job_root_path, resolved_export_id).unlink(missing_ok=True)
                        raise
                else:
                    result_available = True
                    check_ok = True
                    saved = bool(payload.get("saved"))
                    ok = bool(payload.get("ok") and saved)
                    if ok:
                        message = _("Moved in. Check the result below.")
                    else:
                        message = _("The load could not finish. Nothing was saved.")

        final_status = {
            **status,
            "status": "ok" if ok else "failed",
            "state": "ok" if ok else "failed",
            "message": message,
            "finished": utc_now(),
            "heartbeat": utc_now(),
            "pid": os.getpid(),
            "check_ok": check_ok,
            "saved": saved,
            "result_available": result_available,
        }
        heartbeat.stop()
        write_status(job_root_path, final_status)
        return final_status
    except Exception as exc:
        heartbeat.stop()
        committed = bool(locals().get("committed_saved"))
        message = (
            _("Moved in. The result could not be saved.")
            if committed
            else friendly_error(exc, step=step, secrets=secrets)
        )
        existing = read_status(job_root_path) or {}
        current_folder = export_folder if "export_folder" in locals() else None
        current_id = (
            existing.get("export_id")
            or (resolved_export_id if "resolved_export_id" in locals() else None)
            or (_safe_export_id(current_folder) if current_folder is not None else None)
        )
        failed_status = {
            "status": "ok" if committed else "failed",
            "state": "ok" if committed else "failed",
            "step": step,
            "message": message,
            "started": existing.get("started") or utc_now(),
            "finished": utc_now(),
            "pid": os.getpid(),
            "heartbeat": utc_now(),
            "export_id": current_id,
            "export_folder": existing.get("export_folder") or (current_folder.name if current_folder is not None else None),
            "job_id": job_id,
            "check_ok": bool(committed or existing.get("check_ok")),
            "saved": committed,
            "result_available": bool(committed or existing.get("result_available")),
        }
        if step == "load" and has_ok_check(job_root_path, current_folder):
            failed_status["check_ok"] = True
        if step == "check" and current_id:
            marker = read_check_result(job_root_path, current_id)
            if isinstance(marker, dict):
                failed_status["result_available"] = True
                failed_status["check_ok"] = bool(marker.get("ok"))
        with contextlib.suppress(OSError):
            write_status(job_root_path, failed_status)
        return failed_status
    finally:
        heartbeat.stop()
        release_lock(job_root_path, job_id)


def start_job(
    step: str,
    *,
    upload_folder: str | os.PathLike[str] | None = None,
    admin_username: str | None = None,
    account_id: str | None = None,
    token: str | None = None,
    folder: Path | str | None = None,
) -> dict[str, Any]:
    """Start the internal child command and return its initial public status."""
    try:
        root = ensure_root(job_root(upload_folder))
    except Exception as exc:
        message = friendly_error(exc, step=step, secrets=[str(token or ""), str(account_id or "")])
        return {
            "status": "failed",
            "state": "failed",
            "step": step,
            "message": message,
            "error": message,
            "started": False,
            "finished": utc_now(),
            "pid": os.getpid(),
            "heartbeat": utc_now(),
            "export_id": None,
            "export_folder": None,
            "check_ok": False,
            "saved": False,
            "result_available": False,
        }
    job_id = uuid.uuid4().hex
    if not acquire_lock(root, job_id):
        current = public_status(root)
        current["started"] = False
        if current.get("status") != "running":
            current.update(
                {
                    "status": "running",
                    "state": "running",
                    "message": _("A move is already running."),
                    "alive": True,
                    "stopped": False,
                }
            )
        return current

    export_folder: Path | None = Path(folder).expanduser().resolve() if folder else None
    export_id: str | None = None
    try:
        current = read_status(root)
        if isinstance(current, dict) and current.get("status") == "running" and _status_is_active(current, root):
            release_lock(root, job_id)
            result = public_status(root)
            result["started"] = False
            return result
        if step == "fetch":
            if loaded_export_folder(root) is not None:
                release_lock(root, job_id)
                current = public_status(root)
                current["started"] = False
                current["error"] = _("Your Harvest data is already in. The old bill PDFs are kept here.")
                return current
            export_id, export_folder = create_export_folder(root)
        else:
            if step == "files":
                if export_folder is None:
                    export_folder = loaded_export_folder(root) or find_export_folder(root, current)
            else:
                if loaded_export_folder(root) is not None:
                    release_lock(root, job_id)
                    result = public_status(root)
                    result["started"] = False
                    result["error"] = _("Your Harvest data is already in. The old bill PDFs are kept here.")
                    return result
                if export_folder is None:
                    export_folder = find_export_folder(root, current)
            if export_folder is None:
                raise ValueError("Copy your Harvest data first.")
            if step == "load" and not has_ok_check(root, export_folder):
                raise ValueError("Run Check first. Nothing was saved.")
            export_id = _safe_export_id(export_folder)

        started = utc_now()
        initial = {
            "status": "running",
            "state": "running",
            "step": step,
            "message": _("Starting..."),
            "started": started,
            "finished": None,
            "pid": None,
            "heartbeat": started,
            "export_id": export_id,
            "export_folder": export_folder.name,
            "job_id": job_id,
            "check_ok": False,
            "saved": False,
            "result_available": False,
        }
        write_status(root, initial)

        command = [
            sys.executable,
            "-m",
            "flask",
            "harvest-move-in-run",
            "--step",
            step,
            "--folder",
            str(export_folder),
            "--export-id",
            export_id,
            "--job-id",
            job_id,
            "--root",
            str(root),
        ]
        if admin_username:
            command.extend(["--admin", str(admin_username)])

        child_env = os.environ.copy()
        child_env["FLASK_APP"] = "app"
        child_env["UPLOAD_FOLDER"] = str(_upload_folder(upload_folder))
        if step == "fetch":
            child_env["HARVEST_ACCOUNT_ID"] = str(account_id or "")
            child_env["HARVEST_TOKEN"] = str(token or "")
        else:
            child_env.pop("HARVEST_ACCOUNT_ID", None)
            child_env.pop("HARVEST_TOKEN", None)

        program_folder = Path(current_app.root_path).resolve().parent
        popen_kwargs: dict[str, Any] = {
            "cwd": str(program_folder),
            "env": child_env,
            "stdin": subprocess.DEVNULL,
            "stdout": subprocess.DEVNULL,
            "stderr": subprocess.DEVNULL,
            "close_fds": True,
        }
        if os.name == "nt":
            popen_kwargs["creationflags"] = getattr(subprocess, "CREATE_NO_WINDOW", 0)
        else:
            popen_kwargs["start_new_session"] = True

        process = subprocess.Popen(command, **popen_kwargs)
        with _WRITE_LOCK:
            current = read_status(root)
            if (
                isinstance(current, dict)
                and current.get("job_id") == job_id
                and current.get("status") == "running"
                and current.get("pid") in (None, "")
            ):
                current["pid"] = process.pid
                current["heartbeat"] = utc_now()
                atomic_write_json(status_path(root), current)
        result = public_status(root)
        result["started"] = True
        return result
    except Exception as exc:
        message = friendly_error(exc, step=step, secrets=[str(token or ""), str(account_id or "")])
        failed = {
            "status": "failed",
            "state": "failed",
            "step": step,
            "message": message,
            "started": utc_now(),
            "finished": utc_now(),
            "pid": os.getpid(),
            "heartbeat": utc_now(),
            "export_id": export_id,
            "export_folder": export_folder.name if export_folder else None,
            "job_id": job_id,
            "check_ok": False,
            "saved": False,
            "result_available": False,
        }
        with contextlib.suppress(OSError):
            write_status(root, failed)
        release_lock(root, job_id)
        result = public_status(root)
        if result.get("status") != "failed":
            result = dict(failed)
        result["started"] = False
        result["error"] = message
        return result


def build_bill_pdf_zip(root: Path, folder: Path) -> Path | None:
    """Build one ZIP on disk from invoice PDFs and return its path."""
    root = ensure_root(root)
    folder = Path(folder).resolve()
    invoice_dir = folder / "files" / "invoices"
    if not invoice_dir.is_dir() or not _is_under(folder, invoice_dir):
        return None
    try:
        pdfs = sorted(
            (
                child
                for child in invoice_dir.iterdir()
                if child.is_file() and not child.is_symlink() and child.suffix.lower() == ".pdf"
            ),
            key=lambda item: item.name.casefold(),
        )
    except OSError:
        return None
    if not pdfs:
        return None
    export_id = _safe_export_id(folder)
    destination = root / f"bill-pdfs-{export_id}.zip"
    try:
        newest_pdf = max(path.stat().st_mtime for path in pdfs)
        if destination.is_file() and destination.stat().st_mtime >= newest_pdf:
            return destination
    except OSError:
        pass

    descriptor, temporary_name = tempfile.mkstemp(
        dir=root,
        prefix=f".bill-pdfs-{export_id}.",
        suffix=".zip.tmp",
    )
    os.close(descriptor)
    temporary_path = Path(temporary_name)
    try:
        with zipfile.ZipFile(temporary_path, "w", compression=zipfile.ZIP_DEFLATED, allowZip64=True) as archive:
            for pdf in pdfs:
                archive.write(pdf, arcname=pdf.name)
        os.replace(temporary_path, destination)
        with contextlib.suppress(OSError):
            os.chmod(destination, 0o600)
        return destination
    finally:
        with contextlib.suppress(OSError):
            temporary_path.unlink(missing_ok=True)


def current_export(root: Path, status: dict[str, Any] | None = None) -> Path | None:
    return find_export_folder(root, status if status is not None else read_status(root))


def can_check(root: Path, folder: Path | None) -> bool:
    return bool(folder and (Path(folder) / "manifest.json").is_file() and _manifest_complete(folder))
