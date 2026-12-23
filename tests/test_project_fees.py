"""Fixed fees: the model, the fee service, freeing fees with their bill line, and migration 238."""

from __future__ import annotations

import importlib.util
import os
import tempfile
import uuid
from datetime import date, timedelta
from decimal import Decimal

import pytest
import sqlalchemy as sa
from alembic.migration import MigrationContext
from alembic.operations import Operations

from app import db
from app.models import Client, Invoice, InvoiceItem, Project, ProjectFee
from app.services.invoice_service import InvoiceService
from app.services.project_fee_service import (
    FeeError,
    add_fees_to_invoice,
    create_fee,
    create_monthly_fees,
    delete_fee,
    fees_total_by_project,
    release_line_fees,
    set_fixed_fee,
    unbilled_fees,
    update_fee,
)

pytestmark = [pytest.mark.unit, pytest.mark.models]


def _invoice(user, project, client, **kwargs) -> Invoice:
    invoice = Invoice(
        invoice_number=f"INV-FEE-{uuid.uuid4().hex[:10]}",
        project_id=project.id,
        client_name=client.name,
        due_date=date.today() + timedelta(days=30),
        created_by=user.id,
        client_id=client.id,
        **kwargs,
    )
    db.session.add(invoice)
    db.session.flush()
    return invoice


def _fixed_project(project) -> Project:
    set_fixed_fee(project, True)
    return project


# ---------------------------------------------------------------------------
# Project flag, create, monthly
# ---------------------------------------------------------------------------


def test_project_is_hourly_by_default_and_fixed_fee_is_read_only(app, user, project, test_client):
    assert project.is_fixed_fee is False
    assert project.to_dict()["is_fixed_fee"] is False
    # The initializer does not take it, so an explicit field list cannot mass-assign it
    with pytest.raises(TypeError):
        Project(name="Sneaky", client_id=test_client.id, is_fixed_fee=True)

    _fixed_project(project)
    db.session.commit()
    assert project.is_fixed_fee is True
    assert project.to_dict()["is_fixed_fee"] is True


def test_create_fee_defaults_and_validation(app, user, project):
    _fixed_project(project)
    fee = create_fee(project, "  Design phase  ", date(2026, 2, 10), "1250.5", user.id)
    db.session.commit()

    assert fee.name == "Design phase"
    assert fee.fee_date == date(2026, 2, 10)
    assert fee.amount == Decimal("1250.50")
    assert fee.created_by == user.id
    assert fee.created_at is not None
    assert fee.is_billed is False
    assert fee.invoice_id is None and fee.invoice_item_id is None
    assert unbilled_fees([project.id]) == [fee]

    with pytest.raises(FeeError) as negative:
        create_fee(project, "Bad", date(2026, 2, 10), "-1", user.id)
    assert negative.value.code == "invalid_amount"
    with pytest.raises(FeeError) as blank:
        create_fee(project, "   ", date(2026, 2, 10), "10", user.id)
    assert blank.value.code == "invalid_name"
    # A zero fee is allowed
    assert create_fee(project, "Free", date(2026, 2, 11), 0, user.id).amount == Decimal("0.00")


def test_monthly_fees_keep_the_day_or_use_the_last_day_of_the_month(app, user, project):
    _fixed_project(project)
    fees = create_monthly_fees(project, "Retainer", Decimal("500.00"), date(2026, 1, 31), 4, user.id)
    db.session.commit()

    assert [fee.fee_date for fee in fees] == [
        date(2026, 1, 31),
        date(2026, 2, 28),
        date(2026, 3, 31),
        date(2026, 4, 30),
    ]
    assert all(fee.name == "Retainer" and fee.amount == Decimal("500.00") for fee in fees)
    # Across a year boundary
    year_end = create_monthly_fees(project, "Year end", Decimal("100.00"), date(2026, 11, 30), 3, user.id)
    assert [fee.fee_date for fee in year_end] == [date(2026, 11, 30), date(2026, 12, 30), date(2027, 1, 30)]

    for bad in (0, 61):
        with pytest.raises(FeeError) as exc:
            create_monthly_fees(project, "Too many", Decimal("1"), date(2026, 1, 1), bad, user.id)
        assert exc.value.code == "invalid_months"


# ---------------------------------------------------------------------------
# Billed fees are locked; going back to hourly
# ---------------------------------------------------------------------------


def test_billed_fee_cannot_be_changed_or_deleted(app, user, project, test_client):
    _fixed_project(project)
    fee = create_fee(project, "Build", date(2026, 3, 1), Decimal("800.00"), user.id)
    invoice = _invoice(user, project, test_client)
    add_fees_to_invoice(invoice, [fee.id])
    db.session.commit()
    item_id = fee.invoice_item_id

    with pytest.raises(FeeError) as changed:
        update_fee(fee, "Renamed", date(2026, 3, 2), Decimal("900.00"))
    assert changed.value.code == "fee_billed"
    with pytest.raises(FeeError) as deleted:
        delete_fee(fee)
    assert deleted.value.code == "fee_billed"
    assert fee.name == "Build"
    assert fee.amount == Decimal("800.00")
    assert fee.invoice_item_id == item_id

    # Once the line lets go, the fee can be changed and deleted again
    release_line_fees([item_id])
    db.session.commit()
    assert fee.is_billed is False
    update_fee(fee, "Renamed", date(2026, 3, 2), Decimal("900.00"))
    assert fee.amount == Decimal("900.00")
    delete_fee(fee)
    db.session.commit()
    assert db.session.get(ProjectFee, fee.id) is None


def test_back_to_hourly_refused_with_a_billed_fee(app, user, project, test_client):
    _fixed_project(project)
    billed = create_fee(project, "Billed", date(2026, 1, 10), Decimal("100.00"), user.id)
    unbilled = create_fee(project, "Unbilled", date(2026, 2, 10), Decimal("50.00"), user.id)
    invoice = _invoice(user, project, test_client)
    add_fees_to_invoice(invoice, [billed.id])
    db.session.commit()

    with pytest.raises(FeeError) as exc:
        set_fixed_fee(project, False)
    assert exc.value.code == "has_billed_fees"
    assert project.is_fixed_fee is True

    release_line_fees([billed.invoice_item_id])
    set_fixed_fee(project, False)
    db.session.commit()
    assert project.is_fixed_fee is False
    # Unbilled fees stay in the table, just not offered or counted while the project is hourly
    assert ProjectFee.query.filter_by(project_id=project.id).count() == 2
    assert unbilled_fees([project.id]) == []
    assert fees_total_by_project(date(2026, 1, 1), date(2026, 12, 31)) == {}
    assert db.session.get(ProjectFee, unbilled.id) is not None


# ---------------------------------------------------------------------------
# Billing fees
# ---------------------------------------------------------------------------


def test_add_fees_to_invoice_makes_one_ordinary_line_each_and_only_once(app, user, project, test_client):
    _fixed_project(project)
    setup = create_fee(project, "Setup", date(2026, 1, 5), Decimal("1000.00"), user.id)
    monthly = create_fee(project, "January", date(2026, 1, 31), Decimal("250.50"), user.id)
    invoice = _invoice(user, project, test_client, tax_rate=Decimal("10"))
    db.session.commit()

    items = add_fees_to_invoice(invoice, [setup.id, monthly.id])
    db.session.commit()

    assert len(items) == 2
    assert [item.description for item in items] == ["Test Project: Setup", "Test Project: January"]
    assert all(item.quantity == Decimal("1.00") for item in items)
    assert [item.unit_price for item in items] == [Decimal("1000.00"), Decimal("250.50")]
    # Same tax handling as a typed line
    assert all(item.tax_rate is None and item.tax2_applies is True and item.vat_category is None for item in items)
    assert all(item.discount_amount == Decimal("0.00") and item.discount_percent == Decimal("0.00") for item in items)
    assert setup.invoice_id == invoice.id and setup.invoice_item_id == items[0].id
    assert monthly.invoice_id == invoice.id and monthly.invoice_item_id == items[1].id
    assert setup.is_billed is True and monthly.is_billed is True
    assert invoice.subtotal == Decimal("1250.50")
    assert invoice.tax_amount == Decimal("125.05")
    assert invoice.total_amount == Decimal("1375.55")

    # Not offered as unbilled any more; offered with the draft it is on
    assert unbilled_fees([project.id]) == []
    assert unbilled_fees([project.id], include_invoice=invoice) == [setup, monthly]

    # A fee can be on one bill only
    with pytest.raises(FeeError) as again:
        add_fees_to_invoice(invoice, [setup.id])
    assert again.value.code == "fee_billed"
    assert len(invoice.items.all()) == 2

    with pytest.raises(FeeError) as not_found:
        add_fees_to_invoice(invoice, [999999])
    assert not_found.value.code == "not_found"
    invoice.status = "sent"
    with pytest.raises(FeeError) as not_draft:
        add_fees_to_invoice(invoice, [])
    assert not_draft.value.code == "not_draft"


def test_add_fee_to_a_bill_for_another_client_is_refused(app, user, project, test_client):
    _fixed_project(project)
    fee = create_fee(project, "Setup", date(2026, 1, 5), Decimal("100.00"), user.id)
    other_client = Client(name="Other Client")
    other_client.status = "active"
    db.session.add(other_client)
    db.session.flush()
    other_project = _fixed_project(Project(name="Other Project", client_id=other_client.id, created_by=user.id))
    db.session.add(other_project)
    other_fee = create_fee(other_project, "Other", date(2026, 1, 5), Decimal("200.00"), user.id)
    db.session.commit()

    invoice = _invoice(user, project, test_client)
    db.session.commit()
    with pytest.raises(FeeError) as wrong:
        add_fees_to_invoice(invoice, [fee.id, other_fee.id])
    assert wrong.value.code == "wrong_client"
    assert fee.invoice_id is None and fee.invoice_item_id is None
    assert other_fee.invoice_id is None and other_fee.invoice_item_id is None
    assert invoice.items.count() == 0


# ---------------------------------------------------------------------------
# Freeing fees: line replacement, bill delete, cancel, correction
# ---------------------------------------------------------------------------


def _draft_with_two_fees(user, project, test_client):
    _fixed_project(project)
    first = create_fee(project, "One", date(2026, 1, 10), Decimal("100.00"), user.id)
    second = create_fee(project, "Two", date(2026, 2, 10), Decimal("200.00"), user.id)
    invoice = _invoice(user, project, test_client)
    items = add_fees_to_invoice(invoice, [first.id, second.id])
    db.session.commit()
    return invoice, first, second, items


def test_line_replacement_keeps_a_staying_fee_and_frees_a_dropped_one(app, user, project, test_client):
    invoice, first, second, items = _draft_with_two_fees(user, project, test_client)
    result = InvoiceService().set_invoice_items(
        invoice.id,
        user.id,
        [
            {
                "id": items[0].id,
                "description": "Test Project: One (edited)",
                "quantity": "1",
                "unit_price": "100.00",
            }
        ],
        is_admin=True,
    )
    assert result["success"] is True

    kept_item = invoice.items.one()
    assert kept_item.description == "Test Project: One (edited)"
    assert first.invoice_id == invoice.id
    assert first.invoice_item_id == kept_item.id
    assert first.is_billed is True
    assert second.invoice_id is None and second.invoice_item_id is None
    assert second.is_billed is False
    assert unbilled_fees([project.id]) == [second]
    assert invoice.subtotal == Decimal("100.00")


def test_deleting_a_draft_bill_frees_its_fees(app, user, project, test_client):
    invoice, first, second, _items = _draft_with_two_fees(user, project, test_client)

    result = InvoiceService().delete_invoice(invoice.id, user.id)
    assert result["success"] is True

    for fee in (first, second):
        assert fee.invoice_id is None
        assert fee.invoice_item_id is None
        assert fee.is_billed is False
    assert unbilled_fees([project.id]) == [first, second]


def test_cancelling_a_bill_frees_its_fees(app, user, project, test_client):
    invoice, first, second, _items = _draft_with_two_fees(user, project, test_client)

    result = InvoiceService().transition_status(invoice, "cancelled", actor_id=user.id)
    db.session.commit()
    assert result["success"] is True
    assert invoice.status == "cancelled"

    for fee in (first, second):
        assert fee.invoice_id is None
        assert fee.invoice_item_id is None
        assert fee.is_billed is False
    assert unbilled_fees([project.id]) == [first, second]


def test_reissue_correction_moves_the_fee_to_the_new_line(app, user, project, test_client):
    from app.services.invoice_correction_service import InvoiceCorrectionService

    invoice, first, second, _items = _draft_with_two_fees(user, project, test_client)
    invoice.status = "sent"
    db.session.commit()
    old_item_ids = {first.invoice_item_id, second.invoice_item_id}

    draft = InvoiceCorrectionService().reissue(invoice, "Corrected fee", user.id)
    db.session.commit()

    assert draft.id != invoice.id and draft.status == "draft"
    assert invoice.status == "cancelled"
    new_item_ids = {item.id for item in draft.items.all()}
    assert new_item_ids.isdisjoint(old_item_ids)
    for fee in (first, second):
        assert fee.invoice_id == draft.id
        assert fee.invoice_item_id in new_item_ids
        assert fee.is_billed is True
    assert draft.subtotal == Decimal("300.00")
    assert unbilled_fees([project.id]) == []
    assert unbilled_fees([project.id], include_invoice=draft) == [first, second]


def test_update_and_delete_fee_lock_and_read_the_row_again_before_checking_is_billed(app, user, project, test_client):
    from sqlalchemy import event

    _fixed_project(project)
    fee = create_fee(project, "Locked", date(2026, 4, 1), Decimal("100.00"), user.id)
    invoice = _invoice(user, project, test_client)
    db.session.commit()
    stale = db.session.get(ProjectFee, fee.id)
    assert stale.invoice_item_id is None
    item = InvoiceItem(
        invoice_id=invoice.id,
        description="Test Project: Locked",
        quantity=Decimal("1"),
        unit_price=Decimal("100.00"),
    )
    db.session.add(item)
    db.session.flush()
    # Another request puts the fee on a bill while this session still holds the unbilled copy
    db.session.execute(
        sa.text("UPDATE project_fees SET invoice_id = :invoice_id, invoice_item_id = :item_id WHERE id = :fee_id"),
        {"invoice_id": invoice.id, "item_id": item.id, "fee_id": fee.id},
    )
    db.session.flush()
    assert stale.invoice_item_id is None

    locked_selects = []

    def capture(state):
        if state.is_select and getattr(state.statement, "_for_update_arg", None) is not None:
            locked_selects.append(state.statement)

    event.listen(db.session, "do_orm_execute", capture)
    try:
        with pytest.raises(FeeError) as changed:
            update_fee(stale, "Renamed", date(2026, 4, 2), Decimal("250.00"))
        assert changed.value.code == "fee_billed"
        with pytest.raises(FeeError) as deleted:
            delete_fee(stale)
        assert deleted.value.code == "fee_billed"
    finally:
        event.remove(db.session, "do_orm_execute", capture)
    assert len(locked_selects) == 2
    row = db.session.get(ProjectFee, fee.id)
    assert row.invoice_item_id == item.id
    assert (row.name, row.amount) == ("Locked", Decimal("100.00"))
    db.session.rollback()


# ---------------------------------------------------------------------------
# Totals by project
# ---------------------------------------------------------------------------


def test_fees_total_by_project_counts_fixed_fee_projects_only_billed_or_not(app, user, project, test_client):
    hourly = Project(name="Hourly", client_id=test_client.id, created_by=user.id)
    db.session.add(hourly)
    other_project = Project(name="Other fixed", client_id=test_client.id, created_by=user.id)
    db.session.add(other_project)
    db.session.flush()
    _fixed_project(project)
    _fixed_project(other_project)

    in_period = create_fee(project, "Inside", date(2026, 3, 1), Decimal("100.00"), user.id)
    create_fee(project, "Outside", date(2026, 4, 1), Decimal("999.00"), user.id)
    create_fee(other_project, "Other inside", date(2026, 3, 31), Decimal("50.25"), user.id)
    create_fee(hourly, "Hourly project fee", date(2026, 3, 15), Decimal("777.00"), user.id)
    invoice = _invoice(user, project, test_client)
    add_fees_to_invoice(invoice, [in_period.id])
    db.session.commit()

    totals = fees_total_by_project(date(2026, 3, 1), date(2026, 3, 31))
    assert totals == {project.id: Decimal("100.00"), other_project.id: Decimal("50.25")}
    assert fees_total_by_project(date(2026, 3, 1), date(2026, 3, 31), [other_project.id]) == {
        other_project.id: Decimal("50.25")
    }
    assert fees_total_by_project(date(2026, 3, 1), date(2026, 3, 31), []) == {}
    assert fees_total_by_project(date(2026, 3, 1), date(2026, 3, 31), [hourly.id]) == {}


# ---------------------------------------------------------------------------
# Migration 238
# ---------------------------------------------------------------------------

MIGRATION_PATH = os.path.join(
    os.path.dirname(os.path.dirname(os.path.abspath(__file__))),
    "migrations",
    "versions",
    "238_project_fees.py",
)


def _load_migration():
    spec = importlib.util.spec_from_file_location("migration_238", MIGRATION_PATH)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


def _run(engine, fn):
    with engine.begin() as conn:
        with Operations.context(MigrationContext.configure(conn)):
            fn()


@pytest.fixture
def migration_engine():
    path = os.path.join(tempfile.gettempdir(), f"migration_238_{uuid.uuid4().hex}.sqlite")
    engine = sa.create_engine(f"sqlite:///{path}")
    meta = sa.MetaData()
    sa.Table("projects", meta, sa.Column("id", sa.Integer, primary_key=True), sa.Column("name", sa.String(200)))
    sa.Table("users", meta, sa.Column("id", sa.Integer, primary_key=True))
    sa.Table("invoices", meta, sa.Column("id", sa.Integer, primary_key=True))
    sa.Table("invoice_items", meta, sa.Column("id", sa.Integer, primary_key=True))
    meta.create_all(engine)
    with engine.begin() as conn:
        conn.execute(sa.text("INSERT INTO projects (id, name) VALUES (1, 'Existing')"))
    yield engine
    engine.dispose()
    if os.path.exists(path):
        os.remove(path)


def test_migration_238_upgrade_and_downgrade_on_sqlite(migration_engine):
    migration = _load_migration()
    _run(migration_engine, migration.upgrade)

    inspector = sa.inspect(migration_engine)
    assert "is_fixed_fee" in {c["name"] for c in inspector.get_columns("projects")}
    columns = {c["name"]: c for c in inspector.get_columns("project_fees")}
    assert set(columns) == {
        "id",
        "project_id",
        "name",
        "fee_date",
        "amount",
        "invoice_id",
        "invoice_item_id",
        "created_by",
        "created_at",
    }
    assert columns["amount"]["nullable"] is False
    indexes = {index["name"] for index in inspector.get_indexes("project_fees")}
    assert "ix_project_fees_project_id" in indexes
    with migration_engine.connect() as conn:
        # Existing projects get the server default false
        assert conn.execute(sa.text("SELECT is_fixed_fee FROM projects WHERE id = 1")).scalar() in (0, False)
        conn.execute(sa.text("UPDATE projects SET is_fixed_fee = 1 WHERE id = 1"))
    with migration_engine.begin() as conn:
        conn.execute(
            sa.text(
                "INSERT INTO project_fees (project_id, name, fee_date, amount, created_at) "
                "VALUES (1, 'Setup', '2026-01-01', 100.00, '2026-01-01 00:00:00')"
            )
        )

    # Running it twice changes nothing
    _run(migration_engine, migration.upgrade)
    assert sa.inspect(migration_engine).has_table("project_fees")

    _run(migration_engine, migration.downgrade)
    inspector = sa.inspect(migration_engine)
    assert not inspector.has_table("project_fees")
    assert "is_fixed_fee" not in {c["name"] for c in inspector.get_columns("projects")}
    with migration_engine.connect() as conn:
        assert conn.execute(sa.text("SELECT count(*) FROM projects")).scalar() == 1


def test_add_fee_of_a_project_that_went_back_to_hourly_is_refused(app, user, project, test_client):
    _fixed_project(project)
    fee = create_fee(project, "Old fee", date(2026, 3, 1), "500.00", user.id)
    set_fixed_fee(project, False)
    invoice = _invoice(user, project, test_client)
    db.session.commit()

    with pytest.raises(FeeError) as refused:
        add_fees_to_invoice(invoice, [fee.id])
    assert refused.value.code == "not_fixed_fee"
    assert fee.invoice_item_id is None
    assert invoice.items.count() == 0
