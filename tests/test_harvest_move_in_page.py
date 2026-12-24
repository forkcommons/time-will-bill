"""Tests for the Harvest move-in admin page and disk-backed jobs."""

from __future__ import annotations

import errno
import json
import os
import re
import shutil
import threading
import time
import zipfile
from decimal import Decimal
from io import BytesIO
from pathlib import Path

import pytest

from app import db
from app.models import Client, Project, User
from app.services.harvest_move import jobs

FIXTURE_FOLDER = Path(__file__).parent / "fixtures" / "harvest_move"
ACCOUNT_ID = "acct-demo-001"
TOKEN = "test-harvest-token"
EXPORT_NAME = "export-20260115-test"


def _job_root(app, tmp_path: Path) -> Path:
    app.config["UPLOAD_FOLDER"] = str(tmp_path / "uploads")
    root = jobs.job_root(app.config["UPLOAD_FOLDER"])
    root.mkdir(parents=True, exist_ok=True)
    return root


def _fixture_export(root: Path, name: str = EXPORT_NAME) -> Path:
    folder = root / name
    shutil.copytree(FIXTURE_FOLDER, folder)
    return folder


def _write_fetch_status(root: Path, folder: Path, *, status: str = "ok") -> None:
    now = jobs.utc_now()
    jobs.write_status(
        root,
        {
            "status": status,
            "state": status,
            "step": "fetch",
            "message": "Copy finished. Run Check next.",
            "started": now,
            "finished": now if status != "running" else None,
            "pid": os.getpid() if status == "running" else None,
            "heartbeat": now,
            "export_id": folder.name,
            "export_folder": folder.name,
            "job_id": "test-job",
            "check_ok": False,
            "saved": False,
            "result_available": False,
        },
    )


def _write_loaded_status(root: Path, folder: Path) -> None:
    now = jobs.utc_now()
    jobs.atomic_write_json(
        jobs.load_result_path(root, folder.name),
        {
            "export_id": folder.name,
            "folder_hash": jobs._folder_hash(folder),
            "ok": True,
            "saved": True,
            "dry_run": False,
            "report": {"ok": True, "saved": True, "warnings": [], "created": {}},
        },
    )
    jobs.write_status(
        root,
        {
            "status": "ok",
            "state": "ok",
            "step": "load",
            "message": "Moved in. Check the result below.",
            "started": now,
            "finished": now,
            "pid": os.getpid(),
            "heartbeat": now,
            "export_id": folder.name,
            "export_folder": folder.name,
            "job_id": "test-load",
            "check_ok": True,
            "saved": True,
            "result_available": True,
        },
    )


def test_move_in_page_is_refused_for_non_admin(authenticated_client):
    response = authenticated_client.get("/admin/harvest-move-in")
    assert response.status_code in (302, 403)


def test_move_in_page_has_four_steps(admin_authenticated_client):
    page = admin_authenticated_client.get("/admin/harvest-move-in")
    assert page.status_code == 200
    body = page.get_data(as_text=True)
    for text in ("Copy", "Check", "Bring it in", "Done", "Copy my data"):
        assert text in body
    assert 'name="account_id"' in body
    assert 'name="token"' in body
    assert 'type="password"' in body


def test_move_in_page_is_hidden_in_demo_mode(app, admin_authenticated_client):
    app.config["DEMO_MODE"] = True
    response = admin_authenticated_client.get("/admin/harvest-move-in")
    assert response.status_code == 404


def test_token_goes_only_to_child_environment_not_arguments_or_disk(app, admin_authenticated_client, tmp_path, monkeypatch):
    root = _job_root(app, tmp_path)
    calls = []

    class FakeProcess:
        pid = os.getpid()

    def fake_popen(command, **kwargs):
        calls.append((list(command), dict(kwargs)))
        return FakeProcess()

    monkeypatch.setattr(jobs.subprocess, "Popen", fake_popen)
    response = admin_authenticated_client.post(
        "/admin/harvest-move-in/fetch",
        json={"account_id": ACCOUNT_ID, "token": TOKEN},
    )
    assert response.status_code == 200
    payload = response.get_json()
    assert payload["started"] is True
    assert len(calls) == 1
    command, kwargs = calls[0]
    assert "--step" in command and "fetch" in command
    assert ACCOUNT_ID not in " ".join(command)
    assert TOKEN not in " ".join(command)
    assert kwargs["env"]["HARVEST_ACCOUNT_ID"] == ACCOUNT_ID
    assert kwargs["env"]["HARVEST_TOKEN"] == TOKEN
    for path in root.rglob("*"):
        if path.is_file():
            data = path.read_bytes()
            assert TOKEN.encode() not in data
            assert ACCOUNT_ID.encode() not in data


def test_second_click_shows_running_job_and_does_not_start_another(app, admin_authenticated_client, tmp_path, monkeypatch):
    root = _job_root(app, tmp_path)
    calls = []

    class FakeProcess:
        pid = os.getpid()

    def fake_popen(command, **kwargs):
        calls.append(command)
        return FakeProcess()

    monkeypatch.setattr(jobs.subprocess, "Popen", fake_popen)
    first = admin_authenticated_client.post(
        "/admin/harvest-move-in/fetch",
        json={"account_id": ACCOUNT_ID, "token": TOKEN},
    )
    second = admin_authenticated_client.post(
        "/admin/harvest-move-in/fetch",
        json={"account_id": ACCOUNT_ID, "token": TOKEN},
    )
    assert first.status_code == 200
    assert second.status_code == 200
    assert first.get_json()["started"] is True
    assert second.get_json()["started"] is False
    assert len(calls) == 1
    assert jobs.public_status(root)["status"] == "running"


def test_dead_job_is_reported_as_stopped(app, admin_authenticated_client, tmp_path):
    root = _job_root(app, tmp_path)
    now = jobs.utc_now()
    jobs.write_status(
        root,
        {
            "status": "running",
            "state": "running",
            "step": "fetch",
            "message": "Copying your Harvest data...",
            "started": now,
            "finished": None,
            "pid": 99999999,
            "heartbeat": now,
            "export_id": EXPORT_NAME,
            "export_folder": EXPORT_NAME,
            "job_id": "dead-job",
            "check_ok": False,
            "saved": False,
            "result_available": False,
        },
    )
    status_response = admin_authenticated_client.get("/admin/harvest-move-in/status")
    assert status_response.status_code == 200
    payload = status_response.get_json()
    assert payload["status"] == "stopped"
    assert payload["stopped"] is True
    assert payload["alive"] is False

    page = admin_authenticated_client.get("/admin/harvest-move-in")
    body = page.get_data(as_text=True)
    assert "The job stopped before it finished." in body
    assert "Start over" in body


def test_load_is_refused_without_ok_check_for_same_export(app, admin_authenticated_client, runner, admin_user, tmp_path):
    root = _job_root(app, tmp_path)
    first = _fixture_export(root, "export-first")
    _write_fetch_status(root, first)
    check = runner.invoke(
        args=[
            "harvest-move-in-run",
            "--step",
            "check",
            "--folder",
            str(first),
            "--admin",
            admin_user.username,
            "--root",
            str(root),
        ]
    )
    assert check.exit_code == 0, check.output
    assert jobs.has_ok_check(root, first) is True

    second = _fixture_export(root, "export-second")
    _write_fetch_status(root, second)
    response = admin_authenticated_client.post("/admin/harvest-move-in/load", json={})
    assert response.status_code == 400
    assert "Run Check first" in response.get_json()["error"]
    assert jobs.read_load_result(root, second.name) is None


def test_check_and_load_flow_in_process_with_fixtures(app, admin_authenticated_client, runner, admin_user, tmp_path):
    root = _job_root(app, tmp_path)
    folder = _fixture_export(root)
    _write_fetch_status(root, folder)

    check = runner.invoke(
        args=[
            "harvest-move-in-run",
            "--step",
            "check",
            "--folder",
            str(folder),
            "--admin",
            admin_user.username,
            "--root",
            str(root),
        ]
    )
    assert check.exit_code == 0, check.output
    check_status = jobs.read_status(root)
    assert check_status["status"] == "ok"
    assert check_status["step"] == "check"
    assert check_status["check_ok"] is True
    check_result = jobs.read_check_result(root, folder.name)
    assert check_result["ok"] is True
    assert check_result["report"]["ok"] is True
    assert "account_id" not in check_result["report"]

    check_page = admin_authenticated_client.get("/admin/harvest-move-in")
    check_body = check_page.get_data(as_text=True)
    assert "Check passed." in check_body
    assert "Nothing is saved yet." in check_body
    assert 'id="load-button"' in check_body
    assert "disabled" not in check_body.split('id="load-button"', 1)[1].split(">", 1)[0]

    load = runner.invoke(
        args=[
            "harvest-move-in-run",
            "--step",
            "load",
            "--folder",
            str(folder),
            "--admin",
            admin_user.username,
            "--root",
            str(root),
        ]
    )
    assert load.exit_code == 0, load.output
    load_status = jobs.read_status(root)
    assert load_status["status"] == "ok"
    assert load_status["saved"] is True
    assert Client.query.count() == 2
    assert Project.query.count() == 4
    assert User.query.filter_by(email="alice@example.com").one().has_password is True

    done_page = admin_authenticated_client.get("/admin/harvest-move-in")
    done_body = done_page.get_data(as_text=True)
    assert "Your Harvest data is in." in done_body
    assert "created; each must use" in done_body
    assert 'id="download-bill-pdfs"' in done_body


def test_common_fetch_errors_use_plain_text(app):
    from app.services.harvest_move.fetch import AUTH_ERROR, HarvestFetchError

    cases = [
        (HarvestFetchError(AUTH_ERROR), "Harvest did not accept the Account ID or token."),
        (
            HarvestFetchError("An administrator token is needed to fetch this Harvest account"),
            "Harvest did not allow this copy. Use an administrator token.",
        ),
        (
            HarvestFetchError("Harvest request failed for company"),
            "Could not reach Harvest. Check your internet connection.",
        ),
        (
            HarvestFetchError("Harvest returned HTTP 429 while fetching company"),
            "Harvest is busy. Wait a few minutes and try again.",
        ),
        (OSError(errno.ENOSPC, "No space left on device"), "The disk is full. Free some space and try again."),
    ]
    with app.app_context():
        for error, expected in cases:
            assert jobs.friendly_error(error, step="fetch") == expected


def test_start_failure_returns_plain_disk_message(app, admin_authenticated_client, tmp_path, monkeypatch):
    app.config["UPLOAD_FOLDER"] = str(tmp_path / "uploads")

    def fail_root(_root):
        raise OSError(errno.ENOSPC, "No space left on device")

    monkeypatch.setattr(jobs, "ensure_root", fail_root)
    response = admin_authenticated_client.post(
        "/admin/harvest-move-in/fetch",
        json={"account_id": ACCOUNT_ID, "token": TOKEN},
    )
    assert response.status_code == 500
    payload = response.get_json()
    assert payload["ok"] is False
    assert payload["started"] is False
    assert payload["error"] == "The disk is full. Free some space and try again."


def test_page_shows_none_for_missing_difference_value(app, admin_authenticated_client, tmp_path):
    root = _job_root(app, tmp_path)
    folder = _fixture_export(root)
    _write_fetch_status(root, folder)
    jobs.write_check_result(
        root,
        folder.name,
        {
            "ok": True,
            "saved": False,
            "dry_run": True,
            "created": {},
            "already_there": {},
            "skipped": {},
            "warnings": [],
            "different": {
                "invoices": [
                    {
                        "harvest_id": "1",
                        "bill_number": "A-1",
                        "field": "missing",
                        "harvest_value": None,
                        "stored_value": "100.00",
                    }
                ],
                "expenses": [],
            },
            "hours_by_year": {"file": {}, "database": {}, "ok": True},
            "uninvoiced_billable_hours": {"file": 0, "database": 0, "ok": True},
            "rate_differences": {"count": 0, "money_difference": 0, "examples": []},
        },
        folder=folder,
    )
    now = jobs.utc_now()
    jobs.write_status(
        root,
        {
            "status": "ok",
            "state": "ok",
            "step": "check",
            "message": "Check passed. Nothing is saved yet.",
            "started": now,
            "finished": now,
            "pid": os.getpid(),
            "heartbeat": now,
            "export_id": folder.name,
            "export_folder": folder.name,
            "job_id": "test-check-missing",
            "check_ok": True,
            "saved": False,
            "result_available": True,
        },
    )
    response = admin_authenticated_client.get("/admin/harvest-move-in")
    assert response.status_code == 200
    body = response.get_data(as_text=True)
    assert "A-1" in body
    assert re.search(r'<td class="py-2 pr-3">None</td>\s*<td class="py-2 pr-3">100\.00</td>', body)


def test_page_shows_warnings_and_wrong_rate_list(app, admin_authenticated_client, tmp_path):
    root = _job_root(app, tmp_path)
    folder = _fixture_export(root)
    _write_fetch_status(root, folder)
    jobs.write_check_result(
        root,
        folder.name,
        {
            "ok": True,
            "saved": False,
            "dry_run": True,
            "created": {"users": 1},
            "already_there": {},
            "skipped": {},
            "warnings": ["A warning to read."],
            "unbilled_at_wrong_rate": [
                {
                    "name": "Wrong Rate Project",
                    "hours": Decimal("2.00"),
                    "harvest_value": Decimal("200.00"),
                    "local_value": Decimal("250.00"),
                }
            ],
            "hours_by_year": {"file": {}, "database": {}, "ok": True},
            "uninvoiced_billable_hours": {"file": 0, "database": 0, "ok": True},
            "rate_differences": {"count": 0, "money_difference": 0, "examples": []},
        },
        folder=folder,
    )
    now = jobs.utc_now()
    jobs.write_status(
        root,
        {
            "status": "ok",
            "state": "ok",
            "step": "check",
            "message": "Check passed. Nothing is saved yet.",
            "started": now,
            "finished": now,
            "pid": os.getpid(),
            "heartbeat": now,
            "export_id": folder.name,
            "export_folder": folder.name,
            "job_id": "test-check",
            "check_ok": True,
            "saved": False,
            "result_available": True,
        },
    )
    response = admin_authenticated_client.get("/admin/harvest-move-in")
    assert response.status_code == 200
    body = response.get_data(as_text=True)
    assert "Check before you bill" in body
    assert "Wrong Rate Project" in body
    assert "A warning to read." in body
    assert "Nothing is saved yet." in body


def _make_pdf_export(root: Path) -> Path:
    folder = root / EXPORT_NAME
    invoices = folder / "files" / "invoices"
    invoices.mkdir(parents=True)
    (invoices / "1.pdf").write_bytes(b"%PDF-1.7 one")
    (invoices / "2.pdf").write_bytes(b"%PDF-1.7 two")
    _write_loaded_status(root, folder)
    return folder


def test_loaded_export_is_kept_and_copy_is_refused(app, admin_authenticated_client, tmp_path, monkeypatch):
    root = _job_root(app, tmp_path)
    folder = _make_pdf_export(root)
    calls = []

    def fake_popen(command, **kwargs):
        calls.append(command)
        raise AssertionError("Copy must not start after a successful load")

    monkeypatch.setattr(jobs.subprocess, "Popen", fake_popen)
    response = admin_authenticated_client.post(
        "/admin/harvest-move-in/fetch",
        json={"account_id": ACCOUNT_ID, "token": TOKEN},
    )
    assert response.status_code == 409
    assert "already in" in response.get_json()["error"]
    assert calls == []
    assert jobs.loaded_export_folder(root) == folder
    assert [path for path in root.iterdir() if path.name.startswith("export-")] == [folder]

    page = admin_authenticated_client.get("/admin/harvest-move-in")
    body = page.get_data(as_text=True)
    assert "The old bill PDFs are kept here." in body
    assert "disabled" in body.split('id="copy-button"', 1)[1].split(">", 1)[0]


def test_start_over_removes_unloaded_exports_and_status(app, admin_authenticated_client, tmp_path):
    root = _job_root(app, tmp_path)
    _fixture_export(root, "export-old-one")
    second = _fixture_export(root, "export-old-two")
    _write_fetch_status(root, second)

    response = admin_authenticated_client.post("/admin/harvest-move-in/start-over", json={})
    assert response.status_code == 200
    assert list(root.glob("export-*")) == []
    assert jobs.read_status(root) is None


def test_start_over_keeps_a_loaded_export(app, admin_authenticated_client, tmp_path):
    root = _job_root(app, tmp_path)
    folder = _make_pdf_export(root)

    response = admin_authenticated_client.post("/admin/harvest-move-in/start-over", json={})
    assert response.status_code == 409
    assert folder.is_dir()
    assert jobs.loaded_export_folder(root) == folder


def test_bill_pdf_zip_is_refused_for_non_admin(app, authenticated_client, tmp_path):
    root = _job_root(app, tmp_path)
    _make_pdf_export(root)
    response = authenticated_client.get("/admin/harvest-move-in/bill-pdfs.zip")
    assert response.status_code in (302, 403)


def test_bill_pdf_zip_downloads_all_pdfs_for_admin(app, admin_authenticated_client, tmp_path):
    root = _job_root(app, tmp_path)
    _make_pdf_export(root)
    response = admin_authenticated_client.get("/admin/harvest-move-in/bill-pdfs.zip")
    assert response.status_code == 200
    assert response.mimetype == "application/zip"
    with zipfile.ZipFile(BytesIO(response.data)) as archive:
        assert sorted(archive.namelist()) == ["1.pdf", "2.pdf"]


def test_old_import_removed_and_page_links_to_move_in(app, admin_authenticated_client):
    response = admin_authenticated_client.get("/import-export")
    assert response.status_code == 200
    body = response.get_data(as_text=True)
    assert "Bring your clients, projects, hours and invoices over from Harvest, step by step." in body
    assert "Move in from Harvest" in body
    assert str(jobs.job_root(app.config.get("UPLOAD_FOLDER"))) is not None

def _write_files_index(folder: Path, *, invoice_error: str | None = None, receipt_error: str | None = None) -> None:
    index = {
        "invoice_pdfs": {
            "901": (
                {"path": None, "error": invoice_error}
                if invoice_error is not None
                else {"path": "files/invoices/901.pdf", "error": None}
            )
        },
        "receipts": {
            "201": (
                {"path": None, "error": receipt_error, "original_name": "receipt.pdf"}
                if receipt_error is not None
                else {"path": "files/receipts/201.pdf", "error": None, "original_name": "receipt.pdf"}
            )
        },
        "complete": invoice_error is None and receipt_error is None,
    }
    jobs.atomic_write_json(folder / "files.json", index)


def test_load_started_export_is_kept_and_page_says_saved_is_unknown(
    app, admin_authenticated_client, tmp_path
):
    root = _job_root(app, tmp_path)
    folder = _fixture_export(root)
    jobs.write_load_started(root, folder.name, folder)
    now = jobs.utc_now()
    jobs.write_status(
        root,
        {
            "status": "running",
            "state": "running",
            "step": "load",
            "message": "Bringing your data in...",
            "started": now,
            "finished": None,
            "pid": 99999999,
            "heartbeat": now,
            "export_id": folder.name,
            "export_folder": folder.name,
            "job_id": "dead-load",
            "check_ok": True,
            "saved": False,
            "result_available": False,
        },
    )

    page = admin_authenticated_client.get("/admin/harvest-move-in")
    body = page.get_data(as_text=True)
    assert "We do not know if the data was saved. Click Check to see." in body

    jobs.cleanup_unloaded_exports(root)
    assert folder.is_dir()
    response = admin_authenticated_client.post("/admin/harvest-move-in/start-over", json={})
    assert response.status_code == 200
    assert folder.is_dir()
    assert jobs.has_load_started(root, folder.name) is True

    # A clean failure that saved nothing clears the started marker.
    jobs.write_load_result(root, folder.name, {"ok": False, "saved": False}, folder=folder)
    assert jobs.has_load_started(root, folder.name) is False
    jobs.cleanup_unloaded_exports(root)
    assert not folder.exists()


def test_load_result_write_failure_after_commit_does_not_say_nothing_was_saved(
    app, runner, admin_user, tmp_path, monkeypatch
):
    root = _job_root(app, tmp_path)
    folder = _fixture_export(root)
    _write_fetch_status(root, folder)
    check = runner.invoke(
        args=[
            "harvest-move-in-run",
            "--step",
            "check",
            "--folder",
            str(folder),
            "--admin",
            admin_user.username,
            "--root",
            str(root),
        ]
    )
    assert check.exit_code == 0, check.output

    def fail_write(*args, **kwargs):
        raise OSError(errno.ENOSPC, "No space left on device")

    monkeypatch.setattr(jobs, "write_load_result", fail_write)
    load = runner.invoke(
        args=[
            "harvest-move-in-run",
            "--step",
            "load",
            "--folder",
            str(folder),
            "--admin",
            admin_user.username,
            "--root",
            str(root),
        ]
    )
    assert load.exit_code == 0, load.output
    load_status = jobs.read_status(root)
    assert load_status["saved"] is True
    assert "Nothing was saved" not in load_status["message"]
    assert jobs.has_successful_load(root, folder.name) is True


def test_missing_files_are_saved_shown_and_retried_as_a_job(
    app, admin_authenticated_client, runner, tmp_path, monkeypatch
):
    root = _job_root(app, tmp_path)
    folder = _fixture_export(root)
    invoices = folder / "files" / "invoices"
    invoices.mkdir(parents=True, exist_ok=True)
    (invoices / "1.pdf").write_bytes(b"%PDF-1.7 one")
    _write_loaded_status(root, folder)
    _write_files_index(folder, invoice_error="File download failed", receipt_error="File download failed")
    counts = {
        "invoice_pdfs": {"saved": 0, "failed": 1, "skipped": 0},
        "receipts": {"saved": 0, "failed": 1, "skipped": 0},
    }
    jobs.record_missing_files(root, folder.name, folder, counts)
    recorded = jobs.read_missing_files(root, folder.name)
    assert recorded["export_id"] == folder.name
    assert recorded["invoice_pdfs"] == {"count": 1, "names": ["INV-100"]}
    assert recorded["receipts"] == {"count": 1, "names": ["receipt.pdf"]}
    assert "missing_files" not in (jobs.read_status(root) or {})

    page = admin_authenticated_client.get("/admin/harvest-move-in")
    body = page.get_data(as_text=True)
    assert "Some files could not be downloaded." in body
    assert "Try the missing files again" in body
    assert "receipt.pdf" in body
    assert "The old bill PDFs are in one ZIP file." in body
    assert "Bill PDFs missing: 1." in body

    from app.services.harvest_move import files as files_module

    def fake_fetch_files(export_dir, **kwargs):
        _write_files_index(Path(export_dir))
        return {
            "invoice_pdfs": {"saved": 1, "failed": 0, "skipped": 0},
            "receipts": {"saved": 1, "failed": 0, "skipped": 0},
        }

    monkeypatch.setattr(files_module, "fetch_files", fake_fetch_files)
    child = runner.invoke(
        args=[
            "harvest-move-in-run",
            "--step",
            "files",
            "--folder",
            str(folder),
            "--root",
            str(root),
        ]
    )
    assert child.exit_code == 0, child.output
    assert jobs.read_missing_files(root, folder.name) is None

    jobs.record_missing_files(root, folder.name, folder, counts)
    assert jobs.read_missing_files(root, folder.name) is not None
    calls = []

    class FakeProcess:
        pid = os.getpid()

    def fake_popen(command, **kwargs):
        calls.append((list(command), dict(kwargs)))
        return FakeProcess()

    monkeypatch.setattr(jobs.subprocess, "Popen", fake_popen)
    response = admin_authenticated_client.post("/admin/harvest-move-in/retry-files", json={})
    assert response.status_code == 200
    assert response.get_json()["started"] is True
    assert len(calls) == 1
    command, kwargs = calls[0]
    assert "files" in command
    assert folder.name in command
    assert "HARVEST_TOKEN" not in kwargs["env"]


def test_dead_lock_takeover_has_one_winner(app, tmp_path):
    root = _job_root(app, tmp_path)
    now = jobs.utc_now()
    jobs.write_status(
        root,
        {
            "status": "failed",
            "state": "failed",
            "step": "fetch",
            "message": "The copy is not complete. Try again.",
            "started": now,
            "finished": now,
            "pid": 99999999,
            "heartbeat": now,
            "export_id": None,
            "export_folder": None,
            "job_id": "dead",
            "check_ok": False,
            "saved": False,
            "result_available": False,
        },
    )
    for round_index in range(5):
        lock = jobs.lock_path(root)
        lock.write_text(json.dumps({"job_id": "dead", "acquired": "2000-01-01T00:00:00Z"}), encoding="utf-8")
        old = time.time() - 3600
        os.utime(lock, (old, old))
        barrier = threading.Barrier(2)
        results = []

        def attempt(name):
            barrier.wait()
            results.append((name, jobs.acquire_lock(root, name)))

        threads = [
            threading.Thread(target=attempt, args=(f"job-{round_index}-{index}",))
            for index in range(2)
        ]
        for thread in threads:
            thread.start()
        for thread in threads:
            thread.join()
        winners = [name for name, won in results if won]
        assert len(winners) == 1
        assert jobs.acquire_lock(root, "third") is False
        assert jobs.release_lock(root, winners[0]) is True


def test_new_lock_is_kept_when_a_dead_job_left_running_status(app, tmp_path):
    root = _job_root(app, tmp_path)
    old = "2000-01-01T00:00:00Z"
    jobs.write_status(
        root,
        {"status": "running", "state": "running", "step": "load", "pid": 99999999, "heartbeat": old, "job_id": "dead"},
    )
    assert jobs.acquire_lock(root, "first") is True
    assert jobs.acquire_lock(root, "second") is False


def test_load_rechecks_loaded_and_ok_check_inside_lock(
    app, runner, admin_user, tmp_path, monkeypatch
):
    root = _job_root(app, tmp_path)
    folder = _fixture_export(root)
    _write_fetch_status(root, folder)

    def fake_popen(*args, **kwargs):
        raise AssertionError("Load must not start")

    monkeypatch.setattr(jobs.subprocess, "Popen", fake_popen)
    with app.app_context():
        result = jobs.start_job(
            "load",
            upload_folder=app.config["UPLOAD_FOLDER"],
            admin_username=admin_user.username,
            folder=folder,
        )
    assert result["started"] is False
    assert "Run Check first" in (result.get("error") or result.get("message", ""))

    jobs.write_check_result(root, folder.name, {"ok": True, "saved": False}, folder=folder)
    _write_loaded_status(root, folder)
    with app.app_context():
        result = jobs.start_job(
            "load",
            upload_folder=app.config["UPLOAD_FOLDER"],
            admin_username=admin_user.username,
            folder=folder,
        )
    assert result["started"] is False
    assert "already in" in (result.get("error") or result.get("message", ""))

    from app.services.harvest_move import load as load_module

    def fail_load(*args, **kwargs):
        raise AssertionError("Load must not run twice")

    monkeypatch.setattr(load_module, "load_export", fail_load)
    child = runner.invoke(
        args=[
            "harvest-move-in-run",
            "--step",
            "load",
            "--folder",
            str(folder),
            "--admin",
            admin_user.username,
            "--root",
            str(root),
        ]
    )
    assert child.exit_code == 0, child.output
    assert jobs.read_status(root)["saved"] is True


def test_check_page_shows_the_same_not_saved_lines_as_the_command(
    app, admin_authenticated_client, tmp_path
):
    root = _job_root(app, tmp_path)
    folder = _fixture_export(root)
    _write_fetch_status(root, folder)
    report = {
        "ok": False,
        "saved": False,
        "dry_run": True,
        "created": {},
        "already_there": {},
        "skipped": {},
        "warnings": [],
        "hours_by_year": {"file": {"2024": "10"}, "database": {"2024": "8"}, "ok": False},
        "uninvoiced_billable_hours": {"file": 0, "database": 0, "ok": True},
        "invoices": {"ok": True},
        "expenses": {"ok": True},
        "closed": {"ok": True},
        "fees": {"ok": True},
    }
    jobs.write_check_result(root, folder.name, report, folder=folder)
    now = jobs.utc_now()
    jobs.write_status(
        root,
        {
            "status": "ok",
            "state": "ok",
            "step": "check",
            "message": "Check found problems. Nothing is saved yet.",
            "started": now,
            "finished": now,
            "pid": os.getpid(),
            "heartbeat": now,
            "export_id": folder.name,
            "export_folder": folder.name,
            "job_id": "test-check",
            "check_ok": False,
            "saved": False,
            "result_available": True,
        },
    )
    page = admin_authenticated_client.get("/admin/harvest-move-in")
    body = page.get_data(as_text=True)
    assert "Fix these first:" in body
    assert "Hours differ for 2024." in body
    assert (
        "Hours were billed or changed in Harvest after an earlier load, so load into an empty copy."
        in body
    )


def test_harvest_error_text_is_only_for_copy_and_missing_files(app):
    from app.services.harvest_move.fetch import HarvestFetchError

    with app.app_context():
        local_error = TimeoutError("database timeout")
        assert jobs.friendly_error(local_error, step="check") == "The check could not finish. Nothing was saved."
        assert jobs.friendly_error(local_error, step="load") == "The load could not finish. Nothing was saved."
        harvest_error = HarvestFetchError("Harvest request failed for invoices")
        assert jobs.friendly_error(harvest_error, step="fetch") == "Could not reach Harvest. Check your internet connection."
        assert jobs.friendly_error(harvest_error, step="files") == "Could not reach Harvest. Check your internet connection."


def test_move_in_inline_script_uses_csp_nonce(admin_authenticated_client):
    page = admin_authenticated_client.get("/admin/harvest-move-in")
    body = page.get_data(as_text=True)
    assert re.search(
        r'<script nonce="[^"]+">\s*\(function \(\) \{\s*const page = document\.getElementById\(\'harvest-move-in\'\)',
        body,
    )
