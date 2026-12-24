"""CLI commands for fetching and loading a Harvest account export."""

from __future__ import annotations

import json
import os
from datetime import date, datetime
from decimal import Decimal
from pathlib import Path
from typing import Any

import click
from flask.cli import with_appcontext

from app.models import User


def register_harvest_commands(app):
    """Register the Harvest move-in fetch and load commands."""

    @app.cli.command("harvest-fetch")
    @with_appcontext
    @click.option(
        "--out",
        "out_dir",
        required=True,
        type=click.Path(file_okay=False, path_type=Path),
        help="New or empty directory for the exported JSON files",
    )
    @click.option(
        "--no-files",
        "no_files",
        is_flag=True,
        help="Skip downloading invoice PDFs and expense receipts after the export",
    )
    @click.option(
        "--files-only",
        "files_only",
        is_flag=True,
        help="Download only invoice PDFs and expense receipts from an existing export",
    )
    def harvest_fetch(out_dir: Path, no_files: bool, files_only: bool):
        """Fetch a complete, read-only Harvest account export."""
        if no_files and files_only:
            raise click.UsageError("--no-files and --files-only cannot be used together")

        manifest = None
        if not files_only:
            account_id = (os.environ.get("HARVEST_ACCOUNT_ID") or "").strip()
            token = (os.environ.get("HARVEST_TOKEN") or "").strip()
            missing = []
            if not account_id:
                missing.append("HARVEST_ACCOUNT_ID")
            if not token:
                missing.append("HARVEST_TOKEN")
            if missing:
                raise click.ClickException("Missing Harvest environment variable(s): " + ", ".join(missing))

            from app.services.harvest_move import fetch

            try:
                manifest = fetch.fetch_all(account_id, token, out_dir, progress=click.echo)
            except Exception as exc:
                raise click.ClickException(str(exc)) from exc

        files_result = None
        if not no_files:
            from app.services.harvest_move import files

            try:
                files_result = files.fetch_files(out_dir, progress=click.echo)
            except Exception as exc:
                raise click.ClickException(str(exc)) from exc

        if manifest is not None:
            resource_items = sum(
                meta.get("count", 0)
                for meta in (manifest.get("resources") or {}).values()
                if isinstance(meta, dict) and isinstance(meta.get("count"), int)
            )
            click.echo(f"Harvest export saved in {out_dir} ({resource_items} records).")
        if isinstance(files_result, dict):
            _print_files_result(files_result, out_dir)

    @app.cli.command("harvest-load")
    @with_appcontext
    @click.option(
        "--from",
        "folder",
        required=True,
        type=click.Path(exists=True, file_okay=False, path_type=Path),
        help="Folder written by harvest-fetch",
    )
    @click.option("--admin", "admin_username", required=True, help="Local admin username recorded as creator")
    @click.option("--dry-run", is_flag=True, help="Check and report without keeping changes")
    @click.option(
        "--report",
        "report_path",
        type=click.Path(dir_okay=False, path_type=Path),
        help="Write the full JSON report to this file",
    )
    def harvest_load(folder: Path, admin_username: str, dry_run: bool, report_path: Path | None):
        """Load people, clients, projects, rates and hours from a Harvest export."""
        from app.services.harvest_move.load import load_export

        admin = User.query.filter_by(username=admin_username.strip().lower()).first()
        if admin is None:
            raise click.ClickException(f"Admin user '{admin_username}' was not found")
        if not admin.is_admin:
            raise click.ClickException(f"User '{admin_username}' is not an admin")
        try:
            report = load_export(folder, admin.id, dry_run=dry_run)
        except Exception as exc:
            raise click.ClickException(str(exc)) from exc
        if report_path is not None:
            _write_report(report_path, report)
        _print_summary(report)
        if report.get("ok"):
            bill_pdf_count = _count_bill_pdfs(folder)
            click.echo(
                f"Bill PDFs in export folder: {bill_pdf_count}. Keep that folder in a safe, private place; "
                "the old bill PDFs are only there."
            )
        if not report.get("ok"):
            raise SystemExit(1)

    @app.cli.command("harvest-move-in-run", hidden=True)
    @with_appcontext
    @click.option("--step", "step", required=True, type=click.Choice(["fetch", "check", "load", "files"]))
    @click.option("--folder", "folder", type=click.Path(file_okay=False, path_type=Path), default=None)
    @click.option("--admin", "admin_username", default=None)
    @click.option("--root", "root", type=click.Path(file_okay=False, path_type=Path), default=None)
    @click.option("--job-id", "job_id", default=None)
    @click.option("--export-id", "export_id", default=None)
    def harvest_move_in_run(step, folder, admin_username, root, job_id, export_id):
        from app.services.harvest_move import jobs

        status = jobs.run_cli_job(
            step,
            folder=folder,
            admin_username=admin_username,
            root=root,
            job_id=job_id,
            export_id=export_id,
        )
        if status.get("status") != "ok":
            raise SystemExit(1)


def _write_report(path: Path, report: dict[str, Any]) -> None:
    destination = Path(path)
    destination.parent.mkdir(parents=True, exist_ok=True)
    with destination.open("w", encoding="utf-8", newline="\n") as handle:
        json.dump(report, handle, indent=2, sort_keys=True, ensure_ascii=False, default=_json_default)
        handle.write("\n")


def _json_default(value: Any) -> Any:
    if isinstance(value, Decimal):
        return str(value)
    if isinstance(value, (datetime, date)):
        return value.isoformat()
    raise TypeError(f"Object of type {type(value).__name__} is not JSON serializable")


WARNING_PREVIEW_LIMIT = 20
DIFFERENCE_PREVIEW_LIMIT = 20


def _print_summary(report: dict[str, Any]) -> None:
    mode = "dry run" if report.get("dry_run") else "load"
    status = "ok" if report.get("ok") else "not ok"
    click.echo(f"Harvest {mode}: {status}")
    _print_unbilled_at_wrong_rate(report.get("unbilled_at_wrong_rate"))
    created = ", ".join(f"{kind} {count}" for kind, count in (report.get("created") or {}).items() if count)
    if created:
        click.echo(f"Created: {created}")
    already_there = ", ".join(f"{kind} {count}" for kind, count in (report.get("already_there") or {}).items() if count)
    if already_there:
        click.echo(f"Already there: {already_there}")
    notice = report.get("created_users_notice")
    if notice:
        click.echo(notice)
    skipped = ", ".join(f"{kind} {count}" for kind, count in (report.get("skipped") or {}).items() if count)
    if skipped:
        click.echo(f"Skipped: {skipped}")
    hours = report.get("hours_by_year") or {}
    file_hours = ", ".join(f"{year}: {_fmt(value)}" for year, value in (hours.get("file") or {}).items())
    db_hours = ", ".join(f"{year}: {_fmt(value)}" for year, value in (hours.get("database") or {}).items())
    click.echo(f"Hours by year (file): {file_hours or 'none'}")
    click.echo(f"Hours by year (database): {db_hours or 'none'}")
    uninvoiced = report.get("uninvoiced_billable_hours") or {}
    click.echo(
        "Uninvoiced billable hours: "
        f"file {_fmt(uninvoiced.get('file'))}, database {_fmt(uninvoiced.get('database'))}"
    )
    differences = report.get("rate_differences") or {}
    click.echo(
        f"Rate differences: {differences.get('count', 0)} "
        f"(local minus Harvest {_fmt(differences.get('money_difference'))})"
    )
    _print_money_summary(report)
    _print_different(report.get("different"))
    warnings = report.get("warnings") or []
    if warnings:
        click.echo(f"Warnings: {len(warnings)}")
        for warning in warnings[:WARNING_PREVIEW_LIMIT]:
            click.echo(f"- {warning}")
        remaining = len(warnings) - WARNING_PREVIEW_LIMIT
        if remaining > 0:
            click.echo(f"... and {remaining} more warnings")
    if not report.get("ok"):
        click.echo("Nothing was saved.")
        for line in _not_saved_lines(report):
            click.echo(line)
    elif report.get("dry_run"):
        click.echo("Dry run: nothing was saved")


def _print_unbilled_at_wrong_rate(projects: Any) -> None:
    if not isinstance(projects, list) or not projects:
        return
    click.echo("CHECK BEFORE YOU BILL:")
    total_difference = Decimal("0")
    for project in projects:
        if not isinstance(project, dict):
            continue
        harvest_value = _as_decimal(project.get("harvest_value"))
        local_value = _as_decimal(project.get("local_value"))
        total_difference += harvest_value - local_value
        click.echo(
            f"- {project.get('name')}: {_fmt(project.get('hours'))} hours, "
            f"Harvest {_fmt_money(harvest_value)}, here {_fmt_money(local_value)}"
        )
    click.echo(f"Total difference: {_fmt_money(total_difference)}")


def _count_bill_pdfs(folder: Path) -> int:
    invoice_dir = Path(folder) / "files" / "invoices"
    if not invoice_dir.is_dir():
        return 0
    return sum(1 for path in invoice_dir.iterdir() if path.is_file() and path.suffix.lower() == ".pdf")


def _print_money_summary(report: dict[str, Any]) -> None:
    invoices = report.get("invoices")
    if isinstance(invoices, dict):
        _print_invoice_groups("Invoices (file)", invoices.get("file"))
        _print_invoice_groups("Invoices (database)", invoices.get("database"))
    closed = report.get("closed")
    if isinstance(closed, dict):
        for label, key in (("Closed bills (file)", "file"), ("Closed bills (database)", "database")):
            bucket = closed.get(key) or {}
            click.echo(f"{label}: count {bucket.get('count', 0)}, owed {_fmt(bucket.get('owed', 0))}")
    expenses = report.get("expenses")
    if isinstance(expenses, dict):
        _print_expense_groups("Expenses (file)", expenses.get("file"))
        _print_expense_groups("Expenses (database)", expenses.get("database"))
        uninvoiced = expenses.get("uninvoiced_billable") or {}
        for label, key in (
            ("Uninvoiced billable expenses (file)", "file"),
            ("Uninvoiced billable expenses (database)", "database"),
        ):
            bucket = uninvoiced.get(key) or {}
            click.echo(f"{label}: count {bucket.get('count', 0)}, total {_fmt(bucket.get('total', 0))}")
    receipts = report.get("receipts")
    if isinstance(receipts, dict):
        click.echo(f"Receipts: copied {receipts.get('copied', 0)}, missing {receipts.get('missing', 0)}")
    retainers = report.get("retainers")
    if isinstance(retainers, dict):
        click.echo(f"Retainers: {retainers.get('count', 0)} bill(s) name a retainer.")
        click.echo("Retainer balances must be entered by hand.")
    fees = report.get("fees")
    if isinstance(fees, dict):
        file_fees = fees.get("file") or {}
        database_fees = fees.get("database") or {}
        click.echo(f"Fees (file): count {file_fees.get('count', 0)}, total {_fmt(file_fees.get('total', 0))}")
        click.echo(
            f"Fees (database): count {database_fees.get('count', 0)}, "
            f"total {_fmt(database_fees.get('total', 0))}, unbilled {database_fees.get('unbilled', 0)}"
        )


def _print_different(different: Any) -> None:
    if not isinstance(different, dict):
        return
    rows: list[tuple[str, dict[str, Any]]] = []
    for kind, label in (("invoices", "invoice"), ("expenses", "expense")):
        entries = different.get(kind)
        if not isinstance(entries, list):
            continue
        for entry in entries:
            if isinstance(entry, dict):
                rows.append((label, entry))
    if not rows:
        return
    click.echo(f"Different: {len(rows)}")
    for label, row in rows[:DIFFERENCE_PREVIEW_LIMIT]:
        bill_number = row.get("bill_number")
        bill_text = bill_number if bill_number not in (None, "") else "none"
        click.echo(
            f"- {label} {row.get('harvest_id')} (bill {bill_text}) {row.get('field')}: "
            f"Harvest {_fmt(row.get('harvest_value'))}, stored {_fmt(row.get('stored_value'))}"
        )
    remaining = len(rows) - DIFFERENCE_PREVIEW_LIMIT
    if remaining > 0:
        click.echo(f"... and {remaining} more differences")


def _print_files_result(result: dict[str, Any], out_dir: Path) -> None:
    invoice_pdfs = result.get("invoice_pdfs")
    invoice_pdfs = invoice_pdfs if isinstance(invoice_pdfs, dict) else {}
    receipts = result.get("receipts")
    receipts = receipts if isinstance(receipts, dict) else {}
    click.echo(
        f"Harvest files saved: invoice PDFs {invoice_pdfs.get('saved', 0)}, " f"receipts {receipts.get('saved', 0)}."
    )
    click.echo(
        f"Harvest files failed: invoice PDFs {invoice_pdfs.get('failed', 0)}, "
        f"receipts {receipts.get('failed', 0)}. "
        f"Running `harvest-fetch --files-only --out {out_dir}` again retries only the failed files."
    )


def _print_invoice_groups(label: str, groups: Any) -> None:
    if not isinstance(groups, dict) or not groups:
        click.echo(f"{label}: none")
        return
    for currency in sorted(groups):
        states = groups.get(currency) or {}
        for state in sorted(states):
            bucket = states.get(state) or {}
            click.echo(
                f"{label}: {currency} {state}: count {bucket.get('count', 0)}, "
                f"total {_fmt(bucket.get('total', 0))}, tax {_fmt(bucket.get('tax', 0))}, "
                f"paid {_fmt(bucket.get('paid', 0))}, owed {_fmt(bucket.get('owed', 0))}"
            )


def _print_expense_groups(label: str, groups: Any) -> None:
    if not isinstance(groups, dict) or not groups:
        click.echo(f"{label}: none")
        return
    for currency in sorted(groups):
        bucket = groups.get(currency) or {}
        click.echo(f"{label}: {currency}: count {bucket.get('count', 0)}, total {_fmt(bucket.get('total', 0))}")


def _not_saved_lines(report: dict[str, Any]) -> list[str]:
    lines: list[str] = []
    needs_empty_copy = False
    hours = report.get("hours_by_year") or {}
    differing_years = report.get("hours_differing_years")
    if differing_years is None:
        file_hours = hours.get("file") or {}
        database_hours = hours.get("database") or {}
        differing_years = [
            year
            for year in sorted(set(file_hours) | set(database_hours))
            if file_hours.get(year) != database_hours.get(year)
        ]
    if not hours.get("ok", True) or differing_years:
        if differing_years:
            years_text = ", ".join(str(year) for year in differing_years)
            lines.append(f"Hours differ for {years_text}.")
        else:
            lines.append("Hours differ between Harvest and the database.")
        needs_empty_copy = True

    uninvoiced = report.get("uninvoiced_billable_hours") or {}
    if not uninvoiced.get("ok", True):
        lines.append(
            "Uninvoiced billable hours differ between Harvest and the database "
            f"(Harvest {_fmt(uninvoiced.get('file'))}, database {_fmt(uninvoiced.get('database'))})."
        )
        needs_empty_copy = True

    running_timers = len(report.get("running_timers") or [])
    skipped = report.get("skipped") or {}
    failed_skipped = {
        kind: skipped[kind]
        for kind in ("users", "clients", "projects", "tasks", "expenses", "invoices", "payments")
        if skipped.get(kind)
    }
    time_entries_skipped = max(0, int(skipped.get("time_entries") or 0) - running_timers)
    if time_entries_skipped:
        failed_skipped["time_entries"] = time_entries_skipped
    if failed_skipped:
        lines.append(
            "Rows were skipped: " + ", ".join(f"{kind} {count}" for kind, count in failed_skipped.items()) + "."
        )
    invoices = report.get("invoices")
    if isinstance(invoices, dict) and not invoices.get("ok", True):
        lines.append("Invoice totals differ between Harvest and the database.")
    expenses = report.get("expenses")
    if isinstance(expenses, dict):
        if not expenses.get("ok", True):
            lines.append("Expense totals differ between Harvest and the database.")
        uninvoiced_money = expenses.get("uninvoiced_billable") or {}
        if not uninvoiced_money.get("ok", True):
            lines.append("Uninvoiced billable expenses differ between Harvest and the database.")
    closed = report.get("closed")
    if isinstance(closed, dict) and not closed.get("ok", True):
        lines.append("Closed bills differ between Harvest and the database.")
    fees = report.get("fees")
    if isinstance(fees, dict) and not fees.get("ok", True):
        lines.append("Harvest fees were not all loaded.")
    if needs_empty_copy:
        lines.append("Hours were billed or changed in Harvest after an earlier load, so load into an empty copy.")
    if not lines:
        lines.append("The final comparison did not pass.")
    return lines


def _fmt(value: Any) -> str:
    if isinstance(value, Decimal):
        return format(value, "f")
    return str(value)


def _as_decimal(value: Any) -> Decimal:
    if isinstance(value, Decimal):
        return value
    return Decimal(str(value or 0))


def _fmt_money(value: Any) -> str:
    return format(_as_decimal(value).quantize(Decimal("0.01")), "f")
