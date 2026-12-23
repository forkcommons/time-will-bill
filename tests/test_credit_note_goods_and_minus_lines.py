"""A full credit covers extra goods, expenses and minus lines, and equals the bill to the cent."""

from datetime import date, timedelta
from decimal import Decimal

import pytest

from app import db
from app.models import Expense, ExtraGood, Invoice, InvoiceItem
from app.services.credit_note_service import CreditNoteService


def _bill(user, client_row, lines, goods=(), expenses=(), **kwargs):
    bill = Invoice(
        invoice_number="FULL-1",
        project_id=None,
        client_name=client_row.name,
        client_id=client_row.id,
        due_date=date.today() + timedelta(days=30),
        created_by=user.id,
        tax_rate=Decimal("10"),
        **kwargs,
    )
    db.session.add(bill)
    db.session.flush()
    for position, (quantity, price, extra) in enumerate(lines):
        db.session.add(InvoiceItem(bill.id, f"Work {position}", quantity, price, position=position, **extra))
    for name, quantity, price in goods:
        db.session.add(
            ExtraGood(name=name, quantity=quantity, unit_price=price, invoice_id=bill.id, created_by=user.id)
        )
    for title, amount, tax in expenses:
        expense = Expense(
            user_id=user.id,
            title=title,
            category="travel",
            amount=amount,
            expense_date=date.today(),
            tax_amount=tax,
            client_id=client_row.id,
        )
        db.session.add(expense)
        db.session.flush()
        expense.mark_as_invoiced(bill.id)
    db.session.flush()
    bill.calculate_totals()
    db.session.commit()
    return bill


WORK = ("10", "100", {})
CASES = {
    "goods": ([WORK], [("Cable", 2, 100)], [], {}),
    "expense with its own tax": ([WORK], [], [("Train", 50, 5)], {}),
    "goods only": ([], [("Cable", 1, "19.99")], [], {}),
    "all, percent discount": ([WORK], [("Cable", 3, "33.33")], [("Train", 50, 5)], {"discount_percent": 7}),
    "all, fixed discount, odd cents": (
        [("1", "10.01", {}), ("1", "10.01", {"tax_rate": 20})],
        [("Cable", 1, "10.01")],
        [("Train", "10.01", 0)],
        {"discount_amount": "1.01"},
    ),
    "compound second tax": (
        [WORK, ("1", "50", {"tax2_applies": False})],
        [("Cable", 2, 100)],
        [("Train", 50, 5)],
        {"tax2_rate": 5, "tax2_compound": True, "discount_percent": 3},
    ),
    "minus quantity": ([WORK, ("-1", "100", {})], [], [], {}),
    "minus price": ([WORK, ("1", "-100", {})], [], [], {}),
    "minus line and bill discount": ([WORK, ("-1", "33.33", {"tax_rate": 20})], [], [], {"discount_percent": 10}),
    "line discount bigger than the line": ([WORK, ("1", "50", {"discount_amount": 80})], [], [], {}),
    "lines add up to zero, fixed discount": ([WORK, ("-10", "100", {})], [], [], {"discount_amount": 10}),
    "half cents": ([("0.5", "10.01", {}), ("0.5", "10.03", {})], [("Cable", "0.5", "10.01")], [], {}),
    "no quantity, but a discount": ([WORK, ("0", "50", {"discount_amount": 30})], [], [], {}),
}


@pytest.mark.parametrize("name", CASES)
def test_full_credit_equals_the_bill(app, user, test_client, name):
    lines, goods, expenses, fields = CASES[name]
    bill = _bill(user, test_client, lines, goods, expenses, **fields)
    printed = (bill.subtotal, bill.tax_amount, bill.tax2_amount, bill.total_amount)

    note = CreditNoteService.create_full_credit(bill, user.id)

    assert (note.subtotal, note.tax_amount, note.tax2_amount, note.total_amount) == printed
    assert (bill.subtotal, bill.tax_amount, bill.tax2_amount, bill.total_amount) == printed
    assert sum(item.total_amount for item in note.items) == note.subtotal
    assert sum(line["amount"] for line in note.tax_lines()) == note.tax_amount
    assert bill.outstanding_amount == 0
    names = [item.description for item in sorted(note.items, key=lambda item: item.position)]
    assert names[len(lines) :] == [good[0] for good in goods] + [expense[0] for expense in expenses]


def test_partial_credit_takes_only_the_chosen_lines(app, user, test_client):
    bill = _bill(user, test_client, [WORK, ("-2", "100", {})], [("Cable", 2, 100)])
    minus = bill.items.filter_by(position=1).one()
    note = CreditNoteService.create_partial_credit(bill, user.id, [{"invoice_item_id": minus.id, "quantity": -1}])
    assert [(item.description, item.total_amount) for item in note.items] == [("Work 1", Decimal("-100.00"))]


def test_credit_note_page_and_pdf_show_goods_and_minus_lines(app, client, user, test_client):
    bill = _bill(user, test_client, [WORK, ("-1", "100", {})], [("Cable", 2, 100)])
    note = CreditNoteService.create_full_credit(bill, user.id)
    with client.session_transaction() as sess:
        sess["_user_id"] = str(user.id)
        sess["_fresh"] = True
    page = client.get(f"/credit-notes/{note.id}").get_data(as_text=True)
    assert "Cable" in page and "-100.00" in page and "1210.00" in page
    from app.utils.fatturapa import _collect_lines

    assert [line["line_total"] for line in _collect_lines(note)] == [item.total_amount for item in note.items]
    for kind in ("pdf", "ubl"):
        assert client.get(f"/credit-notes/{note.id}/{kind}").status_code == 200
