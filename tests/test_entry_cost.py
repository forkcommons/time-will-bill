"""Saved and live people costs on time entries."""

import importlib.util
import json
from datetime import date, datetime, timedelta
from decimal import Decimal
from pathlib import Path

import pytest
import sqlalchemy as sa
from flask import url_for

from app import db
from app.models import AuditLog, Settings, TimeEntry, User, UserCostRate
from app.services.entry_cost_service import (
    CostTotal,
    delete_cost_rate,
    labor_cost,
    resolve_entry_cost,
    set_cost_rate,
)

pytestmark = [pytest.mark.unit, pytest.mark.database]


def _entry(user, project, start, *, hours=1, billable=True, paid=False, cost_rate=None, explicit_cost=False):
    kwargs = {}
    if explicit_cost:
        kwargs["cost_rate"] = cost_rate
    entry = TimeEntry(
        user_id=user.id,
        project_id=project.id,
        start_time=start,
        end_time=start + timedelta(hours=hours),
        billable=billable,
        paid=paid,
        **kwargs,
    )
    db.session.add(entry)
    return entry


def _fresh(entry):
    db.session.expire_all()
    return db.session.get(TimeEntry, entry.id)


def _cost_row(user, rate, start_date=None):
    row = UserCostRate(user_id=user.id, cost_rate=Decimal(str(rate)), start_date=start_date)
    db.session.add(row)
    db.session.commit()
    return row


def test_new_entry_saves_resolved_cost_and_zero_is_a_real_cost(app, user, project):
    _cost_row(user, "0", None)
    entry = _entry(user, project, datetime(2026, 3, 10, 9, 0))
    db.session.commit()
    entry = _fresh(entry)
    assert entry.cost_rate == Decimal("0.0000")
    assert resolve_entry_cost(entry) == Decimal("0.0000")


def test_unknown_cost_stays_null_and_save_is_not_blocked(app, user, project):
    entry = _entry(user, project, datetime(2026, 3, 10, 9, 0))
    db.session.commit()
    entry = _fresh(entry)
    assert entry.cost_rate is None
    assert resolve_entry_cost(entry) is None


def test_explicit_harvest_null_is_preserved(app, user, project):
    _cost_row(user, "42", None)
    entry = _entry(user, project, datetime(2026, 3, 10, 9, 0), explicit_cost=True, cost_rate=None)
    db.session.commit()
    assert _fresh(entry).cost_rate is None


def test_person_or_date_change_resaves_cost(app, user, admin_user, project):
    _cost_row(user, "20", date(2026, 1, 1))
    _cost_row(admin_user, "30", date(2026, 1, 1))
    entry = _entry(user, project, datetime(2026, 2, 10, 9, 0))
    db.session.commit()
    assert _fresh(entry).cost_rate == Decimal("20.0000")

    entry = _fresh(entry)
    entry.user_id = admin_user.id
    db.session.commit()
    assert _fresh(entry).cost_rate == Decimal("30.0000")

    entry = _fresh(entry)
    entry.start_time = datetime(2025, 12, 10, 9, 0)
    db.session.commit()
    assert _fresh(entry).cost_rate is None


def test_labor_cost_counts_all_finished_entries_and_reports_unknown_hours(app, user, project):
    _cost_row(user, "40", date(2026, 1, 1))
    first = _entry(user, project, datetime(2026, 2, 1, 9, 0), hours=2, billable=True)
    second = _entry(user, project, datetime(2026, 2, 2, 9, 0), hours=1, billable=False)
    active = _entry(user, project, datetime(2026, 2, 3, 9, 0), hours=3)
    active.end_time = None
    db.session.query(TimeEntry).filter(TimeEntry.id == active.id).update({"end_time": None}, synchronize_session=False)
    db.session.commit()
    db.session.query(TimeEntry).filter(TimeEntry.id.in_([first.id, second.id])).update(
        {"cost_rate": None}, synchronize_session=False
    )
    db.session.commit()

    total = labor_cost(TimeEntry.query)
    assert isinstance(total, CostTotal)
    assert total.hours == Decimal("3.00")
    assert total.cost == Decimal("120.00")
    assert total.unknown_hours == Decimal("0.00")

    db.session.query(TimeEntry).filter(TimeEntry.id == second.id).update(
        {"start_time": datetime(2025, 12, 1, 9, 0), "cost_rate": None}, synchronize_session=False
    )
    db.session.commit()
    total = labor_cost(TimeEntry.query)
    assert total.hours == Decimal("3.00")
    assert total.cost == Decimal("80.00")
    assert total.unknown_hours == Decimal("1.00")


def test_labor_cost_grouping_and_constant_query_count(app, user, project):
    _cost_row(user, "25", date(2026, 1, 1))
    for day in range(1, 4):
        _entry(user, project, datetime(2026, 2, day, 9, 0))
    db.session.commit()

    statements = []

    def capture(conn, cursor, statement, parameters, context, executemany):
        statements.append(statement)

    sa.event.listen(db.engine, "before_cursor_execute", capture)
    try:
        grouped = labor_cost(TimeEntry.query, group_by="day")
    finally:
        sa.event.remove(db.engine, "before_cursor_execute", capture)
    assert grouped[date(2026, 2, 1)] == CostTotal(Decimal("25.00"), Decimal("1.00"), Decimal("0.00"))
    assert len(statements) == 2


def test_set_cost_rate_updates_window_and_billed_entries_without_touching_bill_price(app, user, project):
    february = _entry(user, project, datetime(2026, 2, 10, 9, 0), paid=True)
    march = _entry(user, project, datetime(2026, 3, 10, 9, 0))
    db.session.commit()
    original_bill_rate = _fresh(february).billable_rate

    preview = set_cost_rate(user.id, Decimal("20"), date(2026, 1, 1), dry_run=True)
    assert preview == 2
    assert _fresh(february).cost_rate is None
    assert UserCostRate.query.filter_by(user_id=user.id).count() == 0

    assert set_cost_rate(user.id, Decimal("20"), date(2026, 1, 1)) == 2
    assert _fresh(february).cost_rate == Decimal("20.0000")
    assert _fresh(march).cost_rate == Decimal("20.0000")
    assert _fresh(february).billable_rate == original_bill_rate

    assert set_cost_rate(user.id, Decimal("30"), date(2026, 3, 1)) == 1
    assert _fresh(february).cost_rate == Decimal("20.0000")
    assert _fresh(march).cost_rate == Decimal("30.0000")
    assert _fresh(march).billable_rate == original_bill_rate


def test_set_cost_rate_refuses_negative_cost(app, user, project):
    with pytest.raises(ValueError):
        set_cost_rate(user.id, Decimal("-1"), date(2026, 1, 1))
    assert UserCostRate.query.count() == 0


def test_delete_cost_rate_reveals_remaining_row_or_unknown(app, user, project):
    february = _entry(user, project, datetime(2026, 2, 10, 9, 0))
    march = _entry(user, project, datetime(2026, 3, 10, 9, 0))
    db.session.commit()
    set_cost_rate(user.id, Decimal("20"), date(2026, 1, 1))
    set_cost_rate(user.id, Decimal("30"), date(2026, 3, 1))
    january_row = UserCostRate.query.filter_by(user_id=user.id, start_date=date(2026, 1, 1)).one()
    march_row = UserCostRate.query.filter_by(user_id=user.id, start_date=date(2026, 3, 1)).one()

    assert delete_cost_rate(march_row.id, dry_run=True) == 1
    assert db.session.get(UserCostRate, march_row.id) is not None
    assert delete_cost_rate(march_row.id) == 1
    assert _fresh(february).cost_rate == Decimal("20.0000")
    assert _fresh(march).cost_rate == Decimal("20.0000")

    assert delete_cost_rate(january_row.id) == 2
    assert _fresh(february).cost_rate is None
    assert _fresh(march).cost_rate is None


def test_normal_user_gets_no_cost_from_entry_dict_or_api(app, user, project, client_with_token):
    _cost_row(user, "55", None)
    entry = _entry(user, project, datetime(2026, 3, 10, 9, 0))
    db.session.commit()

    serialized = _fresh(entry).to_dict()
    assert "cost_rate" not in serialized
    assert "billable_rate" not in serialized

    response = client_with_token.get(f"/api/v1/time-entries/{entry.id}")
    assert response.status_code == 200
    payload = response.get_json()
    assert "cost_rate" not in str(payload)
    assert "billable_rate" not in str(payload)


def test_admin_cost_preview_and_apply(app, admin_authenticated_client, user, project):
    entry = _entry(user, project, datetime(2026, 3, 10, 9, 0), hours=2)
    db.session.commit()

    response = admin_authenticated_client.get(url_for("admin.edit_user", user_id=user.id))
    assert response.status_code == 200
    assert b"What this person costs" in response.data

    preview = admin_authenticated_client.post(
        url_for("admin.preview_user_cost_rate", user_id=user.id),
        data={"action": "save", "cost_rate": "25.50", "start_date": "2026-01-01"},
    )
    assert preview.status_code == 200
    assert b"2.00 hours will change" in preview.data
    assert UserCostRate.query.count() == 0

    applied = admin_authenticated_client.post(
        url_for("admin.apply_user_cost_rate", user_id=user.id),
        data={"action": "save", "cost_rate": "25.50", "start_date": "2026-01-01"},
        follow_redirects=True,
    )
    assert applied.status_code == 200
    assert b"Cost rate saved" in applied.data
    assert UserCostRate.query.filter_by(user_id=user.id).one().cost_rate == Decimal("25.5000")
    assert _fresh(entry).cost_rate == Decimal("25.5000")


def test_normal_user_cannot_use_admin_cost_routes_or_page(app, authenticated_client, user):
    response = authenticated_client.post(
        url_for("admin.preview_user_cost_rate", user_id=user.id),
        data={"action": "save", "cost_rate": "25", "start_date": "2026-01-01"},
    )
    assert response.status_code == 403
    apply_response = authenticated_client.post(
        url_for("admin.apply_user_cost_rate", user_id=user.id),
        data={"action": "save", "cost_rate": "25", "start_date": "2026-01-01"},
    )
    assert apply_response.status_code == 403
    page = authenticated_client.get(url_for("admin.edit_user", user_id=user.id))
    assert page.status_code != 200
    assert b"What this person costs" not in page.data


def test_deleting_user_removes_cost_rows(app, admin_authenticated_client, user):
    _cost_row(user, "12", None)
    assert UserCostRate.query.filter_by(user_id=user.id).count() == 1
    user_id = user.id
    response = admin_authenticated_client.post(url_for("admin.delete_user", user_id=user_id), follow_redirects=True)
    assert response.status_code == 200
    assert db.session.get(User, user_id) is None
    assert UserCostRate.query.filter_by(user_id=user_id).count() == 0


def test_gdpr_erasure_removes_cost_rows(app, admin_authenticated_client, user):
    _cost_row(user, "12", None)
    user_id = user.id
    response = admin_authenticated_client.post(
        url_for("admin.erase_user_gdpr", user_id=user_id), data={"reason": "test"}, follow_redirects=True
    )
    assert response.status_code == 200
    assert UserCostRate.query.filter_by(user_id=user_id).count() == 0
    assert db.session.get(User, user_id).anonymized_at is not None


def test_migration_236_upgrade_twice_and_downgrade_twice(tmp_path):
    from alembic.migration import MigrationContext
    from alembic.operations import Operations

    migration_path = next((Path(__file__).parents[1] / "migrations" / "versions").glob("236_*.py"))
    spec = importlib.util.spec_from_file_location("migration_236", migration_path)
    migration = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(migration)

    def run(fn):
        with engine.begin() as connection:
            with Operations.context(MigrationContext.configure(connection)):
                fn()

    engine = sa.create_engine(f"sqlite:///{tmp_path / 'migration.sqlite'}")
    meta = sa.MetaData()
    sa.Table("users", meta, sa.Column("id", sa.Integer, primary_key=True))
    sa.Table(
        "time_entries",
        meta,
        sa.Column("id", sa.Integer, primary_key=True),
        sa.Column("notes", sa.String(200)),
    )
    meta.create_all(engine)
    try:
        run(migration.upgrade)
        run(migration.upgrade)
        inspector = sa.inspect(engine)
        assert "cost_rate" in {column["name"] for column in inspector.get_columns("time_entries")}
        assert "user_cost_rates" in inspector.get_table_names()

        run(migration.downgrade)
        run(migration.downgrade)
        inspector = sa.inspect(engine)
        assert "cost_rate" not in {column["name"] for column in inspector.get_columns("time_entries")}
        assert "user_cost_rates" not in inspector.get_table_names()
    finally:
        engine.dispose()


def test_admin_backup_includes_cost_rows_and_entry_cost(app, admin_user, user, project, tmp_path):
    from app.utils.data_export import create_backup

    _cost_row(user, "35", date(2026, 1, 1))
    entry = _entry(user, project, datetime(2026, 2, 10, 9, 0))
    db.session.commit()
    app.config["UPLOAD_FOLDER"] = str(tmp_path)

    result = create_backup(admin_user.id)
    payload = json.loads(Path(result["filepath"]).read_text(encoding="utf-8"))
    assert payload["time_entries"][0]["cost_rate"] == "35.0000"
    assert payload["user_cost_rates"][0]["cost_rate"] == "35.0000"
    assert payload["user_cost_rates"][0]["user_id"] == user.id


def test_pending_cost_row_is_used_by_new_entry_in_same_flush(app, user, project):
    db.session.add(UserCostRate(user_id=user.id, cost_rate=Decimal("44"), start_date=None))
    entry = _entry(user, project, datetime(2026, 3, 10, 9, 0))
    db.session.commit()
    assert _fresh(entry).cost_rate == Decimal("44.0000")


def test_cost_lookup_failure_does_not_stop_entry_save(app, user, project, monkeypatch):
    from app.services import entry_cost_service

    def fail(*args, **kwargs):
        raise RuntimeError("cost lookup unavailable")

    monkeypatch.setattr(entry_cost_service, "_resolve_cost_for", fail)
    entry = _entry(user, project, datetime(2026, 3, 10, 9, 0))
    db.session.commit()
    assert _fresh(entry).cost_rate is None


def test_cost_rate_bulk_updates_avoid_id_in_lists_and_keep_entry_updated_at(app, user, project):
    entry = _entry(user, project, datetime(2026, 3, 10, 9, 0))
    original_updated_at = datetime(2020, 1, 1, 12, 0)
    entry.updated_at = original_updated_at
    db.session.commit()

    statements = []

    def capture(conn, cursor, statement, parameters, context, executemany):
        statements.append(statement)

    sa.event.listen(db.engine, "before_cursor_execute", capture)
    try:
        preview = set_cost_rate(user.id, Decimal("25.55555"), date(2026, 1, 1), dry_run=True)
        applied = set_cost_rate(user.id, Decimal("25.55555"), date(2026, 1, 1))
    finally:
        sa.event.remove(db.engine, "before_cursor_execute", capture)

    assert preview == applied == 1
    updates = [s for s in statements if s.lstrip().upper().startswith("UPDATE TIME_ENTRIES")]
    assert len(updates) == 1
    assert " IN (" not in updates[0].upper()
    entry = _fresh(entry)
    assert entry.cost_rate == Decimal("25.5556")
    assert entry.updated_at == original_updated_at

    row = UserCostRate.query.filter_by(user_id=user.id, start_date=date(2026, 1, 1)).one()
    entry.updated_at = original_updated_at
    db.session.commit()
    statements.clear()
    sa.event.listen(db.engine, "before_cursor_execute", capture)
    try:
        delete_preview = delete_cost_rate(row.id, dry_run=True)
        delete_applied = delete_cost_rate(row.id)
    finally:
        sa.event.remove(db.engine, "before_cursor_execute", capture)

    assert delete_preview == delete_applied == 1
    updates = [s for s in statements if s.lstrip().upper().startswith("UPDATE TIME_ENTRIES")]
    assert len(updates) == 1
    assert " IN (" not in updates[0].upper()
    assert not any(s.lstrip().upper().startswith("SELECT") and "TIME_ENTRIES.NOTES" in s.upper() for s in statements)
    entry = _fresh(entry)
    assert entry.cost_rate is None
    assert entry.updated_at == original_updated_at


def test_cost_rate_above_column_limit_is_refused_in_service_and_form(app, admin_authenticated_client, user, project):
    entry = _entry(user, project, datetime(2026, 3, 10, 9, 0))
    db.session.commit()

    with pytest.raises(ValueError, match="99999999.9999"):
        set_cost_rate(user.id, Decimal("100000000.0000"), date(2026, 1, 1))
    assert UserCostRate.query.filter_by(user_id=user.id).count() == 0
    assert _fresh(entry).cost_rate is None

    response = admin_authenticated_client.post(
        url_for("admin.preview_user_cost_rate", user_id=user.id),
        data={"action": "save", "cost_rate": "99999999.99995", "start_date": "2026-01-01"},
    )
    assert response.status_code == 302
    assert UserCostRate.query.filter_by(user_id=user.id).count() == 0

    preview = admin_authenticated_client.post(
        url_for("admin.preview_user_cost_rate", user_id=user.id),
        data={"action": "save", "cost_rate": "25.55555", "start_date": "2026-01-01"},
    )
    assert preview.status_code == 200
    assert b'value="25.5556"' in preview.data

    applied = admin_authenticated_client.post(
        url_for("admin.apply_user_cost_rate", user_id=user.id),
        data={"action": "save", "cost_rate": "25.55555", "start_date": "2026-01-01"},
    )
    assert applied.status_code == 302
    assert UserCostRate.query.filter_by(user_id=user.id).one().cost_rate == Decimal("25.5556")


def test_audit_rows_do_not_store_people_cost_or_saved_billable_rate(app, user, project):
    entry = _entry(user, project, datetime(2026, 3, 10, 9, 0))
    db.session.commit()
    entry = _fresh(entry)
    entry.cost_rate = Decimal("45.1234")
    entry.billable_rate = Decimal("123.4567")
    db.session.flush()

    logs = AuditLog.query.filter_by(entity_type="TimeEntry", entity_id=entry.id).all()
    assert logs
    assert all(log.field_name not in ("cost_rate", "billable_rate") for log in logs)
    for log in logs:
        assert "45.1234" not in (log.old_value or "")
        assert "45.1234" not in (log.new_value or "")
        assert "123.4567" not in (log.old_value or "")
        assert "123.4567" not in (log.new_value or "")
        assert "cost_rate" not in (log.change_description or "")
        assert "billable_rate" not in (log.change_description or "")

    from app.utils.audit import get_entity_name

    row = UserCostRate(user_id=user.id, cost_rate=Decimal("55.9999"), start_date=None)
    db.session.add(row)
    db.session.commit()
    assert "55.9999" not in get_entity_name(row)
    for log in AuditLog.query.filter_by(entity_type="UserCostRate", entity_id=row.id).all():
        assert "55.9999" not in (log.old_value or "")
        assert "55.9999" not in (log.new_value or "")
        assert "55.9999" not in (log.change_description or "")


def test_self_service_gdpr_erasure_removes_cost_rows(app, authenticated_client, user):
    _cost_row(user, "12", None)
    user_id = user.id
    with app.app_context():
        settings = Settings.get_settings()
        disabled = list(settings.disabled_module_ids or [])
        if "import_export" in disabled:
            settings.disabled_module_ids = [m for m in disabled if m != "import_export"]
            db.session.add(settings)
            db.session.commit()

    response = authenticated_client.post("/api/erase-account", json={"confirm": True, "reason": "self erase"})
    assert response.status_code == 200

    with app.app_context():
        assert UserCostRate.query.filter_by(user_id=user_id).count() == 0
        assert db.session.get(User, user_id).anonymized_at is not None
