"""Admin page for moving a Harvest account into TimeTracker."""

from __future__ import annotations

import contextlib
from decimal import Decimal, InvalidOperation
from pathlib import Path
from typing import Any

from flask import Blueprint, abort, current_app, jsonify, render_template, request, send_file
from flask_babel import gettext as _
from flask_login import current_user, login_required

from app.services.harvest_move import jobs
from app.services.harvest_move.cli import _not_saved_lines
from app.utils.decorators import admin_required

harvest_move_in_bp = Blueprint("harvest_move_in", __name__)


@harvest_move_in_bp.before_request
def _block_demo_mode():
    if current_app.config.get("DEMO_MODE"):
        abort(404)


def _root() -> Path:
    return jobs.job_root(current_app.config.get("UPLOAD_FOLDER"))


def _admin_username() -> str:
    return str(getattr(current_user, "username", "") or getattr(current_user, "id", ""))


def _request_data() -> dict[str, Any]:
    if request.is_json:
        payload = request.get_json(silent=True)
        return payload if isinstance(payload, dict) else {}
    return request.form.to_dict()


def _error(message: str, status_code: int = 400):
    return jsonify({"ok": False, "started": False, "error": message}), status_code


def _job_response(result: dict[str, Any], status_code: int = 200):
    payload = dict(result)
    payload["ok"] = payload.get("status") not in ("failed", "stopped")
    if payload.get("status") in ("failed", "stopped") and not payload.get("error"):
        payload["error"] = payload.get("message") or _("Could not finish. Try again.")
    if payload.get("status") == "failed" and not payload.get("started"):
        status_code = 500
    return jsonify(payload), status_code


def _status_payload(root: Path) -> dict[str, Any]:
    raw = jobs.read_status(root)
    public = jobs.public_status(root)
    folder = jobs.find_export_folder(root, raw)
    export_id = jobs.get_export_id(folder) if folder is not None else public.get("export_id")
    load_result = jobs.read_load_result(root, export_id)
    load_ok = bool(
        isinstance(load_result, dict)
        and load_result.get("saved") is True
        and load_result.get("export_id") == export_id
    )
    active = public.get("status") == "running"
    if not load_ok and not active:
        loaded_folder = jobs.loaded_export_folder(root)
        if loaded_folder is not None:
            folder = loaded_folder
            export_id = jobs.get_export_id(loaded_folder)
            load_result = jobs.read_load_result(root, export_id)
            load_ok = bool(
                isinstance(load_result, dict)
                and load_result.get("saved") is True
                and load_result.get("export_id") == export_id
            )
    check_ok = jobs.has_ok_check(root, folder)
    copy_ready = jobs.can_check(root, folder)
    load_unknown = bool(not active and not load_ok and jobs.has_load_started(root, export_id))
    if load_unknown and public.get("status") in ("stopped", "failed"):
        public["message"] = _("We do not know if the data was saved. Click Check to see.")
    missing_files = jobs.read_missing_files(root, export_id)
    can_check_now = bool(not active and folder is not None and copy_ready and not load_ok)
    can_load_now = bool(not active and folder is not None and check_ok and not load_ok)
    public.update(
        {
            "export_id": export_id or public.get("export_id"),
            "export_folder": folder.name if folder is not None else public.get("export_folder"),
            "check_ok": check_ok,
            "load_ok": load_ok,
            "load_unknown": load_unknown,
            "done": load_ok,
            "copy_ready": copy_ready,
            "can_check": can_check_now,
            "can_load": can_load_now,
            "can_retry_files": bool(not active and missing_files and folder is not None and copy_ready),
            "missing_files": missing_files,
            "has_bill_pdfs": jobs.has_bill_pdfs(folder),
        }
    )
    return public


@harvest_move_in_bp.route("/admin/harvest-move-in")
@harvest_move_in_bp.route("/harvest-move-in")
@login_required
@admin_required
def index():
    root = _root()
    status = _status_payload(root)
    raw = jobs.read_status(root)
    folder = jobs.find_export_folder(root, raw)
    export_id = status.get("export_id")
    check_result = jobs.read_check_result(root, export_id)
    load_result = jobs.read_load_result(root, export_id)
    load_ok = bool(status.get("done"))
    check_report = (
        check_result.get("report")
        if isinstance(check_result, dict) and isinstance(check_result.get("report"), dict) and not load_ok
        else None
    )
    done_report = None
    if load_ok:
        if isinstance(load_result, dict) and isinstance(load_result.get("report"), dict):
            done_report = load_result.get("report")
        elif isinstance(check_result, dict) and isinstance(check_result.get("report"), dict):
            done_report = check_result.get("report")

    stopped = status.get("status") == "stopped"
    failed = status.get("status") == "failed"
    running = status.get("status") == "running"
    load_unknown = bool(status.get("load_unknown"))
    can_retry_fetch = bool(stopped or (failed and status.get("step") == "fetch"))
    can_start_over = bool(
        not load_ok
        and not load_unknown
        and (stopped or failed or (folder is not None and check_result and not status.get("check_ok")))
    )
    context = {
        "status": status,
        "running": running,
        "stopped": stopped,
        "failed": failed,
        "load_unknown": load_unknown,
        "missing_files": status.get("missing_files"),
        "can_retry_files": status.get("can_retry_files", False),
        "can_check": status.get("can_check", False),
        "can_load": status.get("can_load", False),
        "can_retry_fetch": can_retry_fetch,
        "can_start_over": can_start_over,
        "load_ok": load_ok,
        "check_view": _report_view(check_report) if isinstance(check_report, dict) else None,
        "done_view": _report_view(done_report) if isinstance(done_report, dict) else None,
        "status_message": status.get("message") or "",
        "backup_url": _backup_url(),
        "poll_url": _status_url(),
        "display_number": display_number,
        "display_money": display_money,
    }
    return render_template("harvest_move_in/index.html", **context)


def _backup_url() -> str:
    from flask import url_for

    with contextlib.suppress(Exception):
        return url_for("admin.backups_management")
    return "/admin/backups"


def _status_url() -> str:
    from flask import url_for

    with contextlib.suppress(Exception):
        return url_for("harvest_move_in.status")
    return "/admin/harvest-move-in/status"


@harvest_move_in_bp.route("/admin/harvest-move-in/status")
@harvest_move_in_bp.route("/api/harvest-move-in/status")
@login_required
@admin_required
def status():
    response = jsonify(_status_payload(_root()))
    response.headers["Cache-Control"] = "no-store"
    return response


@harvest_move_in_bp.route("/admin/harvest-move-in/fetch", methods=["POST"])
@harvest_move_in_bp.route("/admin/harvest-move-in/copy", methods=["POST"])
@harvest_move_in_bp.route("/admin/harvest-move-in/start", methods=["POST"])
@login_required
@admin_required
def start_fetch():
    data = _request_data()
    account_id = str(data.get("account_id") or "").strip()
    token = str(data.get("token") or "").strip()
    if not account_id or not token:
        return _error(_("Enter the Account ID and token."))
    root = _root()
    if jobs.loaded_export_folder(root) is not None and not jobs.is_job_active(root):
        return _error(_("Your Harvest data is already in. The old bill PDFs are kept here."), 409)
    result = jobs.start_job(
        "fetch",
        upload_folder=current_app.config.get("UPLOAD_FOLDER"),
        admin_username=_admin_username(),
        account_id=account_id,
        token=token,
    )
    return _job_response(result)


@harvest_move_in_bp.route("/admin/harvest-move-in/check", methods=["POST"])
@login_required
@admin_required
def start_check():
    root = _root()
    if jobs.is_job_active(root):
        result = jobs.start_job(
            "check",
            upload_folder=current_app.config.get("UPLOAD_FOLDER"),
            admin_username=_admin_username(),
        )
        return _job_response(result)
    if jobs.loaded_export_folder(root) is not None:
        return _error(_("Your Harvest data is already in. The old bill PDFs are kept here."), 409)
    status = jobs.read_status(root)
    folder = jobs.find_export_folder(root, status)
    if folder is None:
        return _error(_("Copy your Harvest data first."))
    if not jobs.can_check(root, folder):
        return _error(_("The copied data is not complete. Start over and copy it again."))
    result = jobs.start_job(
        "check",
        upload_folder=current_app.config.get("UPLOAD_FOLDER"),
        admin_username=_admin_username(),
        folder=folder,
    )
    return _job_response(result)


@harvest_move_in_bp.route("/admin/harvest-move-in/load", methods=["POST"])
@harvest_move_in_bp.route("/admin/harvest-move-in/bring-in", methods=["POST"])
@login_required
@admin_required
def start_load():
    root = _root()
    if jobs.is_job_active(root):
        result = jobs.start_job(
            "load",
            upload_folder=current_app.config.get("UPLOAD_FOLDER"),
            admin_username=_admin_username(),
        )
        return _job_response(result)
    if jobs.loaded_export_folder(root) is not None:
        return _error(_("Your Harvest data is already in. The old bill PDFs are kept here."), 409)
    status = jobs.read_status(root)
    folder = jobs.find_export_folder(root, status)
    if folder is None or not jobs.has_ok_check(root, folder):
        return _error(_("Run Check first. Nothing was saved."))
    result = jobs.start_job(
        "load",
        upload_folder=current_app.config.get("UPLOAD_FOLDER"),
        admin_username=_admin_username(),
        folder=folder,
    )
    return _job_response(result)


@harvest_move_in_bp.route("/admin/harvest-move-in/retry-files", methods=["POST"])
@login_required
@admin_required
def retry_files():
    root = _root()
    status = jobs.read_status(root)
    folder = jobs.find_export_folder(root, status)
    if folder is None:
        folder = jobs.loaded_export_folder(root)
    if folder is None:
        return _error(_("Copy your Harvest data first."))
    if not jobs.can_check(root, folder):
        return _error(_("The copied data is not complete. Start over and copy it again."))
    result = jobs.start_job(
        "files",
        upload_folder=current_app.config.get("UPLOAD_FOLDER"),
        admin_username=_admin_username(),
        folder=folder,
    )
    return _job_response(result)


@harvest_move_in_bp.route("/admin/harvest-move-in/start-over", methods=["POST"])
@harvest_move_in_bp.route("/admin/harvest-move-in/reset", methods=["POST"])
@login_required
@admin_required
def start_over():
    root = _root()
    if jobs.is_job_active(root):
        result = jobs.public_status(root)
        result["started"] = False
        return _job_response(result)
    status = jobs.read_status(root)
    folder = jobs.find_export_folder(root, status)
    if jobs.loaded_export_folder(root) is not None:
        return _error(_("Your Harvest data is already in. The old bill PDFs are kept here."), 409)
    if folder is not None:
        jobs.delete_unloaded_export(root, folder)
    jobs.cleanup_unloaded_exports(root)
    with contextlib.suppress(OSError):
        jobs.status_path(root).unlink(missing_ok=True)
    jobs.release_lock(root)
    return jsonify(jobs.public_status(root))


@harvest_move_in_bp.route("/admin/harvest-move-in/bill-pdfs.zip")
@harvest_move_in_bp.route("/admin/harvest-move-in/download-bill-pdfs")
@login_required
@admin_required
def download_bill_pdfs():
    root = _root()
    folder = jobs.find_export_folder(root, jobs.read_status(root))
    if folder is None:
        abort(404)
    archive = jobs.build_bill_pdf_zip(root, folder)
    if archive is None:
        abort(404)
    return send_file(
        archive,
        mimetype="application/zip",
        as_attachment=True,
        download_name="harvest-bill-pdfs.zip",
        max_age=0,
    )

REPORT_KIND_ORDER = (
    "users",
    "clients",
    "contacts",
    "projects",
    "tasks",
    "rates",
    "time_entries",
    "expense_categories",
    "expenses",
    "invoices",
    "payments",
    "fees",
)


def _decimal(value: Any) -> Decimal:
    if isinstance(value, Decimal):
        return value
    try:
        return Decimal(str(value or 0))
    except (InvalidOperation, ValueError, TypeError):
        return Decimal("0")


def display_number(value: Any) -> str:
    """Show a report number without exponent notation."""
    number = _decimal(value)
    try:
        return format(number, "f")
    except (ValueError, TypeError):
        return str(value if value is not None else 0)


def display_money(value: Any) -> str:
    return format(_decimal(value).quantize(Decimal("0.01")), "f")


def _map_value(mapping: Any, key: str) -> Any:
    if not isinstance(mapping, dict):
        return 0
    if key in mapping:
        return mapping.get(key, 0)
    try:
        int_key = int(key)
    except (TypeError, ValueError):
        return 0
    return mapping.get(int_key, 0)


def _kind_rows(mapping: Any) -> list[dict[str, Any]]:
    if not isinstance(mapping, dict):
        return []
    ordered = [kind for kind in REPORT_KIND_ORDER if kind in mapping]
    ordered.extend(sorted(kind for kind in mapping if kind not in REPORT_KIND_ORDER))
    rows = []
    for kind in ordered:
        count = mapping.get(kind)
        if count in (0, None, ""):
            continue
        rows.append({"kind": kind, "count": count})
    return rows


def _invoice_rows(groups: Any) -> list[dict[str, Any]]:
    if not isinstance(groups, dict):
        return []
    rows = []
    for currency in sorted(groups):
        states = groups.get(currency)
        if not isinstance(states, dict):
            continue
        for state in sorted(states):
            bucket = states.get(state)
            if not isinstance(bucket, dict) or not bucket.get("count"):
                continue
            rows.append(
                {
                    "currency": currency,
                    "state": state,
                    "count": bucket.get("count", 0),
                    "total": bucket.get("total", 0),
                    "tax": bucket.get("tax", 0),
                    "paid": bucket.get("paid", 0),
                    "owed": bucket.get("owed", 0),
                }
            )
    return rows


def _expense_rows(groups: Any) -> list[dict[str, Any]]:
    if not isinstance(groups, dict):
        return []
    rows = []
    for currency in sorted(groups):
        bucket = groups.get(currency)
        if not isinstance(bucket, dict) or not bucket.get("count"):
            continue
        rows.append(
            {
                "currency": currency,
                "count": bucket.get("count", 0),
                "total": bucket.get("total", 0),
            }
        )
    return rows


def _difference_rows(report: dict[str, Any]) -> list[dict[str, Any]]:
    different = report.get("different")
    if not isinstance(different, dict):
        return []
    rows = []
    for kind_key, kind_label in (("invoices", "invoice"), ("expenses", "expense")):
        entries = different.get(kind_key)
        if not isinstance(entries, list):
            continue
        for entry in entries:
            if not isinstance(entry, dict):
                continue
            rows.append(
                {
                    "kind": kind_label,
                    "harvest_id": entry.get("harvest_id"),
                    "bill_number": entry.get("bill_number"),
                    "field": entry.get("field"),
                    "harvest_value": entry.get("harvest_value"),
                    "stored_value": entry.get("stored_value"),
                }
            )
    return rows


def _report_view(report: dict[str, Any]) -> dict[str, Any]:
    hours = report.get("hours_by_year") if isinstance(report.get("hours_by_year"), dict) else {}
    file_hours = hours.get("file") if isinstance(hours.get("file"), dict) else {}
    db_hours = hours.get("database") if isinstance(hours.get("database"), dict) else {}
    differing_years = {str(year) for year in (report.get("hours_differing_years") or [])}
    years = sorted(
        {str(year) for year in file_hours} | {str(year) for year in db_hours},
        key=lambda year: (int(year) if str(year).lstrip("-").isdigit() else 0, str(year)),
    )
    hours_rows = []
    for year in years:
        from_file = _map_value(file_hours, year)
        from_here = _map_value(db_hours, year)
        hours_rows.append(
            {
                "year": year,
                "harvest": from_file,
                "here": from_here,
                "difference": _decimal(from_file) - _decimal(from_here),
                "ok": year not in differing_years,
            }
        )

    amount_side = (
        report.get("billable_amount_by_year")
        if isinstance(report.get("billable_amount_by_year"), dict)
        else {}
    )
    file_amount = amount_side.get("file") if isinstance(amount_side.get("file"), dict) else {}
    db_amount = amount_side.get("database") if isinstance(amount_side.get("database"), dict) else {}
    amount_years = sorted(
        {str(year) for year in file_amount} | {str(year) for year in db_amount},
        key=lambda year: (int(year) if str(year).lstrip("-").isdigit() else 0, str(year)),
    )
    amount_rows = []
    for year in amount_years:
        from_file = _map_value(file_amount, year)
        from_here = _map_value(db_amount, year)
        amount_rows.append(
            {
                "year": year,
                "harvest": from_file,
                "here": from_here,
                "difference": _decimal(from_file) - _decimal(from_here),
                "ok": bool(amount_side.get("ok", True)),
            }
        )

    wrong_rates = []
    wrong_total = Decimal("0")
    for item in report.get("unbilled_at_wrong_rate") or []:
        if not isinstance(item, dict):
            continue
        harvest_value = _decimal(item.get("harvest_value"))
        local_value = _decimal(item.get("local_value"))
        difference = harvest_value - local_value
        wrong_total += difference
        wrong_rates.append(
            {
                "name": item.get("name") or "",
                "hours": item.get("hours", 0),
                "harvest_value": harvest_value,
                "local_value": local_value,
                "difference": difference,
            }
        )

    rate_differences = report.get("rate_differences") if isinstance(report.get("rate_differences"), dict) else {}
    rate_examples = []
    for item in rate_differences.get("examples") or []:
        if not isinstance(item, dict):
            continue
        rate_examples.append(
            {
                "spent_date": item.get("spent_date"),
                "hours": item.get("hours", 0),
                "harvest_rate": item.get("harvest_rate", 0),
                "local_rate": item.get("local_rate", 0),
                "money_difference": item.get("money_difference", 0),
            }
        )

    invoices = report.get("invoices") if isinstance(report.get("invoices"), dict) else {}
    expenses = report.get("expenses") if isinstance(report.get("expenses"), dict) else {}
    expense_uninvoiced = (
        expenses.get("uninvoiced_billable")
        if isinstance(expenses.get("uninvoiced_billable"), dict)
        else {}
    )
    closed = report.get("closed") if isinstance(report.get("closed"), dict) else {}
    receipts = report.get("receipts") if isinstance(report.get("receipts"), dict) else {}
    retainers = report.get("retainers") if isinstance(report.get("retainers"), dict) else {}
    fees = report.get("fees") if isinstance(report.get("fees"), dict) else {}
    fee_file = fees.get("file") if isinstance(fees.get("file"), dict) else {}
    fee_database = fees.get("database") if isinstance(fees.get("database"), dict) else {}
    uninvoiced_hours = (
        report.get("uninvoiced_billable_hours")
        if isinstance(report.get("uninvoiced_billable_hours"), dict)
        else {}
    )

    return {
        "ok": bool(report.get("ok")),
        "saved": bool(report.get("saved")),
        "dry_run": bool(report.get("dry_run")),
        "created_rows": _kind_rows(report.get("created")),
        "already_there_rows": _kind_rows(report.get("already_there")),
        "skipped_rows": _kind_rows(report.get("skipped")),
        "created_users_notice": report.get("created_users_notice") or "",
        "hours_rows": hours_rows,
        "hours_ok": bool(hours.get("ok", True)),
        "differing_years": sorted(differing_years),
        "amount_rows": amount_rows,
        "amount_ok": bool(amount_side.get("ok", True)),
        "uninvoiced_hours": {
            "file": uninvoiced_hours.get("file", 0),
            "database": uninvoiced_hours.get("database", 0),
            "ok": bool(uninvoiced_hours.get("ok", True)),
        },
        "wrong_rates": wrong_rates,
        "wrong_total": wrong_total,
        "rate_difference_count": rate_differences.get("count", 0),
        "rate_difference_money": rate_differences.get("money_difference", 0),
        "rate_examples": rate_examples,
        "invoice_rows_harvest": _invoice_rows(invoices.get("file")),
        "invoice_rows_here": _invoice_rows(invoices.get("database")),
        "invoices_ok": bool(invoices.get("ok", True)),
        "expense_rows_harvest": _expense_rows(expenses.get("file")),
        "expense_rows_here": _expense_rows(expenses.get("database")),
        "expenses_ok": bool(expenses.get("ok", True)),
        "expense_uninvoiced_file": expense_uninvoiced.get("file") if isinstance(expense_uninvoiced.get("file"), dict) else {},
        "expense_uninvoiced_here": expense_uninvoiced.get("database") if isinstance(expense_uninvoiced.get("database"), dict) else {},
        "expense_uninvoiced_ok": bool(expense_uninvoiced.get("ok", True)),
        "closed_harvest": closed.get("file") if isinstance(closed.get("file"), dict) else {},
        "closed_here": closed.get("database") if isinstance(closed.get("database"), dict) else {},
        "closed_ok": bool(closed.get("ok", True)),
        "receipts_copied": receipts.get("copied", 0),
        "receipts_missing": receipts.get("missing", 0),
        "retainers_count": retainers.get("count", 0),
        "retainers_note": retainers.get("note") or _("Retainer balances must be entered by hand."),
        "fee_file": fee_file,
        "fee_database": fee_database,
        "fees_ok": bool(fees.get("ok", True)),
        "different_rows": _difference_rows(report),
        "warnings": [str(item) for item in (report.get("warnings") or []) if item],
        "not_loaded_rows": _kind_rows(report.get("not_loaded")),
        "not_saved_lines": _not_saved_lines(report) if not report.get("ok") else [],
        "running_timers_count": len(report.get("running_timers") or []),
        "harvest_admin_count": len(report.get("harvest_administrators") or []),
    }
