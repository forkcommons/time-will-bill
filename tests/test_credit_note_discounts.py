"""Credit notes must account for invoice-level and line-level discounts."""

from datetime import date, timedelta
from decimal import Decimal

import pytest
from factories import ClientFactory, InvoiceFactory, InvoiceItemFactory


def _make_invoice(
    app,
    user,
    project,
    *,
    tax_rate=Decimal("20.00"),
    tax2_rate=None,
    tax2_compound=False,
    discount_amount=Decimal("0"),
    discount_percent=Decimal("0"),
):
    from app import db

    client = ClientFactory(name="Discount Client")
    db.session.commit()
    inv = InvoiceFactory(
        project_id=project.id,
        client_id=client.id,
        client_name=client.name,
        created_by=user.id,
        due_date=date.today() + timedelta(days=14),
        tax_rate=tax_rate,
        tax2_rate=tax2_rate,
        tax2_compound=tax2_compound,
    )
    inv.status = "sent"
    inv.discount_amount = discount_amount
    inv.discount_percent = discount_percent
    db.session.commit()
    return inv


def _add_item(
    app,
    inv,
    description,
    quantity,
    unit_price,
    *,
    tax_rate=None,
    tax2_applies=True,
    discount_amount=Decimal("0"),
    discount_percent=Decimal("0"),
):
    from app import db

    item = InvoiceItemFactory(
        invoice_id=inv.id,
        description=description,
        quantity=quantity,
        unit_price=unit_price,
    )
    item.tax_rate = tax_rate
    item.tax2_applies = tax2_applies
    item.discount_amount = discount_amount
    item.discount_percent = discount_percent
    db.session.commit()
    return item


def _calculate(inv):
    from app import db

    inv.calculate_totals()
    db.session.commit()
    return inv


def _assert_full_credit_matches(inv, user):
    from app import db
    from app.services.credit_note_service import CreditNoteService

    cn = CreditNoteService.create_full_credit(inv, user.id)
    db.session.refresh(inv)
    db.session.refresh(cn)

    assert cn.subtotal == inv.subtotal
    assert cn.tax_amount == inv.tax_amount
    assert cn.tax2_amount == inv.tax2_amount
    assert cn.total_amount == inv.total_amount
    assert cn.amount == cn.total_amount
    assert inv.outstanding_amount == Decimal("0")
    assert sum((Decimal(str(line.total_amount)) for line in cn.items.all()), Decimal("0")) == cn.subtotal
    return cn


def test_full_credit_respects_percent_bill_discount(app, user, project):
    inv = _make_invoice(app, user, project, discount_percent=Decimal("10"))
    _add_item(app, inv, "Consulting", Decimal("2"), Decimal("100.00"))
    _calculate(inv)

    _assert_full_credit_matches(inv, user)


def test_full_credit_respects_fixed_bill_discount(app, user, project):
    inv = _make_invoice(app, user, project, discount_amount=Decimal("25.00"))
    _add_item(app, inv, "Consulting", Decimal("2"), Decimal("100.00"))
    _calculate(inv)

    _assert_full_credit_matches(inv, user)


def test_full_credit_respects_line_and_bill_discounts(app, user, project):
    inv = _make_invoice(app, user, project, discount_amount=Decimal("34.00"))
    _add_item(app, inv, "Design", Decimal("2"), Decimal("100.00"), discount_amount=Decimal("40.00"))
    _add_item(app, inv, "Support", Decimal("4"), Decimal("50.00"), discount_amount=Decimal("20.00"))
    _calculate(inv)

    _assert_full_credit_matches(inv, user)


def test_full_credit_respects_mixed_tax_rates_with_bill_discount(app, user, project):
    inv = _make_invoice(app, user, project, discount_percent=Decimal("10"))
    _add_item(app, inv, "Reduced", Decimal("1"), Decimal("100.00"), tax_rate=Decimal("10"))
    _add_item(app, inv, "Standard", Decimal("2"), Decimal("100.00"), tax_rate=Decimal("20"))
    _calculate(inv)

    _assert_full_credit_matches(inv, user)


def test_full_credit_respects_compound_second_tax_with_bill_discount(app, user, project):
    inv = _make_invoice(
        app,
        user,
        project,
        tax_rate=Decimal("5"),
        tax2_rate=Decimal("10"),
        tax2_compound=True,
        discount_amount=Decimal("30.00"),
    )
    _add_item(app, inv, "First", Decimal("2"), Decimal("100.00"), tax_rate=Decimal("5"))
    _add_item(app, inv, "Second", Decimal("1"), Decimal("100.00"), tax_rate=Decimal("5"))
    _calculate(inv)

    _assert_full_credit_matches(inv, user)


def test_full_credit_distributes_odd_cent_to_largest_line(app, user, project):
    inv = _make_invoice(app, user, project, discount_amount=Decimal("1.00"))
    _add_item(app, inv, "A", Decimal("1"), Decimal("10.01"))
    _add_item(app, inv, "B", Decimal("1"), Decimal("10.00"))
    _add_item(app, inv, "C", Decimal("1"), Decimal("1.00"))
    _calculate(inv)

    cn = _assert_full_credit_matches(inv, user)
    lines = sorted(cn.items.all(), key=lambda line: line.position)
    assert [Decimal(str(line.total_amount)) for line in lines] == [
        Decimal("9.54"),
        Decimal("9.52"),
        Decimal("0.95"),
    ]


def test_partial_credit_prorates_fixed_line_discount(app, user, project):
    from app.services.credit_note_service import CreditNoteService

    inv = _make_invoice(app, user, project, tax_rate=Decimal("0"))
    item = _add_item(app, inv, "Consulting", Decimal("10"), Decimal("100.00"), discount_amount=Decimal("50.00"))
    _calculate(inv)
    assert inv.subtotal == Decimal("950.00")

    cn = CreditNoteService.create_partial_credit(
        inv, user.id, [{"invoice_item_id": item.id, "quantity": Decimal("4")}]
    )
    line = cn.items.one()
    assert cn.subtotal == Decimal("380.00")
    assert line.line_net == Decimal("380.00")
    assert Decimal(str(line.discount_amount)) == Decimal("20.00")


def test_partial_credit_prorates_fixed_line_discount_with_bill_discount(app, user, project):
    from app.services.credit_note_service import CreditNoteService

    inv = _make_invoice(app, user, project, tax_rate=Decimal("0"), discount_amount=Decimal("95.00"))
    item = _add_item(app, inv, "Consulting", Decimal("10"), Decimal("100.00"), discount_amount=Decimal("50.00"))
    _calculate(inv)
    assert inv.subtotal == Decimal("855.00")

    cn = CreditNoteService.create_partial_credit(
        inv, user.id, [{"invoice_item_id": item.id, "quantity": Decimal("4")}]
    )
    line = cn.items.one()
    assert cn.subtotal == Decimal("342.00")
    assert line.line_net == Decimal("342.00")
    assert Decimal(str(line.discount_amount)) == Decimal("58.00")


def test_partial_credit_full_quantity_takes_off_all_fixed_line_discount(app, user, project):
    from app.services.credit_note_service import CreditNoteService

    inv = _make_invoice(app, user, project, tax_rate=Decimal("0"))
    item = _add_item(app, inv, "Consulting", Decimal("10"), Decimal("100.00"), discount_amount=Decimal("50.00"))
    _calculate(inv)

    cn = CreditNoteService.create_partial_credit(
        inv, user.id, [{"invoice_item_id": item.id, "quantity": Decimal("10")}]
    )
    line = cn.items.one()
    assert cn.subtotal == Decimal("950.00")
    assert line.line_net == Decimal("950.00")
    assert Decimal(str(line.discount_amount)) == Decimal("50.00")


def test_partial_credit_without_discount_matches_previous_result(app, user, project):
    from app.services.credit_note_service import CreditNoteService

    inv = _make_invoice(app, user, project, tax_rate=Decimal("20"))
    item = _add_item(app, inv, "Consulting", Decimal("10"), Decimal("100.00"))
    _calculate(inv)

    cn = CreditNoteService.create_partial_credit(
        inv, user.id, [{"invoice_item_id": item.id, "quantity": Decimal("4")}]
    )
    line = cn.items.one()
    assert cn.subtotal == Decimal("400.00")
    assert cn.tax_amount == Decimal("80.00")
    assert cn.total_amount == Decimal("480.00")
    assert line.line_net == Decimal("400.00")
    assert Decimal(str(line.discount_amount)) == Decimal("0")


def test_full_credit_without_bill_discount_preserves_copied_line_discount(app, user, project):
    from app.services.credit_note_service import CreditNoteService

    inv = _make_invoice(app, user, project, tax_rate=Decimal("0"))
    _add_item(
        app,
        inv,
        "Consulting",
        Decimal("2"),
        Decimal("100.00"),
        discount_percent=Decimal("10"),
        discount_amount=Decimal("25.00"),
    )
    _calculate(inv)

    cn = CreditNoteService.create_full_credit(inv, user.id)
    line = cn.items.one()
    # The fixed amount wins over the percent, on the bill and on the note.
    assert Decimal(str(line.discount_amount)) == Decimal("25.00")
    assert line.total_amount == inv.subtotal == Decimal("175.00")
