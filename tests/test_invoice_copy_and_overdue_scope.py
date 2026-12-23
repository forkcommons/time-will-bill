"""A copied bill keeps its discounts; the dashboard shows only the user's own overdue bills."""

from datetime import date, timedelta
from decimal import Decimal

import pytest
from flask import template_rendered

from app import db
from app.models import Invoice, InvoiceItem, Permission, Role
from app.services.invoice_service import InvoiceService


def _login(client, user):
    with client.session_transaction() as sess:
        sess["_user_id"] = str(user.id)
        sess["_fresh"] = True


def _bill(user, client_row, number, due=None, line=None, **kwargs):
    bill = Invoice(
        invoice_number=number,
        project_id=None,
        client_name=client_row.name,
        client_id=client_row.id,
        due_date=due or date.today() + timedelta(days=30),
        created_by=user.id,
        tax_rate=Decimal("10"),
        **kwargs,
    )
    db.session.add(bill)
    db.session.flush()
    db.session.add(InvoiceItem(bill.id, "Work", Decimal("10"), Decimal("100"), **(line or {})))
    db.session.flush()
    bill.calculate_totals()
    db.session.commit()
    return bill


@pytest.mark.parametrize(
    "bill_discount, line_discount, total",
    [
        ({"discount_percent": Decimal("10")}, {}, "990.00"),
        ({"discount_amount": Decimal("50")}, {}, "1045.00"),
        ({}, {"discount_percent": Decimal("20")}, "880.00"),
        ({"discount_percent": Decimal("10")}, {"discount_amount": Decimal("100")}, "891.00"),
    ],
)
def test_copy_keeps_discounts(app, client, user, test_client, bill_discount, line_discount, total):
    bill = _bill(user, test_client, "COPY-1", line=line_discount, **bill_discount)
    assert bill.total_amount == Decimal(total)
    _login(client, user)
    assert client.get(f"/invoices/{bill.id}/duplicate").status_code == 302

    copy = Invoice.query.filter(Invoice.id != bill.id).one()
    assert copy.total_amount == Decimal(total)
    assert (copy.discount_percent, copy.discount_amount) == (bill.discount_percent, bill.discount_amount)
    old_line, new_line = bill.items.one(), copy.items.one()
    assert (new_line.discount_percent, new_line.discount_amount) == (
        old_line.discount_percent,
        old_line.discount_amount,
    )


@pytest.mark.parametrize("as_admin, count, total", [(False, 1, 1100.0), (True, 2, 2200.0)])
def test_dashboard_overdue_matches_the_bill_list(
    app, client, user, admin_user, test_client, as_admin, count, total
):
    permission = Permission.query.filter_by(name="create_invoices").first()
    if permission is None:
        permission = Permission(name="create_invoices", category="invoices")
        db.session.add(permission)
    role = Role(name="biller-test")
    role.permissions.append(permission)
    db.session.add(role)
    user.roles.append(role)
    late = date.today() - timedelta(days=5)
    for owner, number in ((user, "LATE-OWN"), (admin_user, "LATE-ADMIN")):
        _bill(owner, test_client, number, due=late).status = "overdue"
    db.session.commit()

    seen = []

    def note(sender, template, context, **extra):
        if template.name == "main/dashboard.html":
            seen.append(context["overdue_invoices_summary"])

    who = admin_user if as_admin else user
    _login(client, who)
    with template_rendered.connected_to(note, app):
        assert client.get("/dashboard").status_code == 200

    assert (seen[0]["count"], seen[0]["total"]) == (count, total)
    listed = InvoiceService().list_invoices(status="overdue", user_id=who.id, is_admin=as_admin)["invoices"]
    assert len(listed) == count
