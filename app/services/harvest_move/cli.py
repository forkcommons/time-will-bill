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
    def harvest_fetch(out_dir: Path):
        """Fetch a complete, read-only Harvest account export."""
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
        resource_items = sum(
            meta.get("count", 0)
            for meta in (manifest.get("resources") or {}).values()
            if isinstance(meta, dict) and isinstance(meta.get("count"), int)
        )
        click.echo(f"Harvest export saved in {out_dir} ({resource_items} records).")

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
        if not report.get("ok"):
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


def _print_summary(report: dict[str, Any]) -> None:
    mode = "dry run" if report.get("dry_run") else "load"
    status = "ok" if report.get("ok") else "not ok"
    click.echo(f"Harvest {mode}: {status}")
    created = ", ".join(f"{kind} {count}" for kind, count in (report.get("created") or {}).items() if count)
    if created:
        click.echo(f"Created: {created}")
    notice = report.get("created_users_notice")
    if not notice:
        created_users = (report.get("created") or {}).get("users", 0)
        verb = "person was" if created_users == 1 else "people were"
        notice = f'{created_users} {verb} created; each must use "forgot password" or get a password from an admin.'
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
    warnings = report.get("warnings") or []
    if warnings:
        click.echo(f"Warnings: {len(warnings)}")
    if not report.get("ok"):
        click.echo("Nothing was saved.")
        for line in _not_saved_lines(report):
            click.echo(line)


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
    failed_skipped = {kind: skipped[kind] for kind in ("users", "clients", "projects", "tasks") if skipped.get(kind)}
    time_entries_skipped = max(0, int(skipped.get("time_entries") or 0) - running_timers)
    if time_entries_skipped:
        failed_skipped["time_entries"] = time_entries_skipped
    if failed_skipped:
        lines.append(
            "Rows were skipped: " + ", ".join(f"{kind} {count}" for kind, count in failed_skipped.items()) + "."
        )
    if needs_empty_copy:
        lines.append("Hours were billed or changed in Harvest after an earlier load, so load into an empty copy.")
    if not lines:
        lines.append("The final comparison did not pass.")
    return lines


def _fmt(value: Any) -> str:
    if isinstance(value, Decimal):
        return format(value, "f")
    return str(value)
