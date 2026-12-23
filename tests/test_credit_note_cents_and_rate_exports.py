"""A full credit equals the bill to the cent; exports show the rate the lines really use."""

import io
import re
from datetime import date, timedelta
from decimal import Decimal
from pathlib import Path

import pytest
from flask import render_template_string
from openpyxl import load_workbook

from app import db
from app.models import Invoice, InvoiceItem
from app.services.credit_note_service import CreditNoteService
from app.utils.excel_export import create_invoices_list_excel


def _bill(user, client_row, lines, **kwargs):
    bill = Invoice(
        invoice_number="CENT-1",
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
        db.session.add(InvoiceItem(bill.id, "Work", quantity, price, position=position, **extra))
    db.session.flush()
    bill.calculate_totals()
    db.session.commit()
    return bill


@pytest.mark.parametrize(
    "lines, bill_fields",
    [
        ([("2", "100", {}), ("0", "50", {})], {}),
        ([("2", "100", {}), ("0", "50", {})], {"discount_percent": 10}),
        ([("1", "10.05", {"discount_percent": 10})] * 2, {}),
        ([("1", "10.05", {})], {"discount_percent": 10}),
        ([("0.33", "33.35", {})] * 3, {}),
    ],
)
def test_full_credit_equals_the_bill(app, user, test_client, lines, bill_fields):
    bill = _bill(user, test_client, lines, **bill_fields)
    note = CreditNoteService.create_full_credit(bill, user.id)
    assert (note.subtotal, note.tax_amount, note.total_amount) == (bill.subtotal, bill.tax_amount, bill.total_amount)
    assert sum(item.total_amount for item in note.items) == note.subtotal
    assert bill.outstanding_amount == 0


@pytest.mark.parametrize("rates, csv_rates, cell", [([20], ["20%"], 20), ([None, 20], ["10%", "20%"], "10 / 20")])
def test_exports_show_the_rates_of_the_lines(app, client, user, test_client, rates, csv_rates, cell):
    bill = _bill(user, test_client, [("1", "100", {"tax_rate": rate}) for rate in rates])
    with client.session_transaction() as sess:
        sess["_user_id"] = str(user.id)
        sess["_fresh"] = True
    text = client.get(f"/invoices/{bill.id}/export/csv").get_data(as_text=True)
    assert re.findall(r"Tax Rate,,,([^\r\n]+)", text) == csv_rates

    output, _ = create_invoices_list_excel([bill])
    sheet = load_workbook(io.BytesIO(output.getvalue())).active
    header = next(c for row in sheet.iter_rows() for c in row if c.value == "Tax Rate (%)")
    assert sheet.cell(row=header.row + 1, column=header.column).value == cell

    page = (Path(app.root_path) / "templates/admin/pdf_layout.html").read_text(encoding="utf-8")
    designer = re.search(r"'tax': \{ text: '(.*?)', fontSize", page).group(1).replace("\\n", "\n")
    shown = render_template_string(designer, invoice=bill, format_money=str)
    assert [Decimal(rate) for rate in re.findall(r"Tax \(([\d.]+)%\)", shown)] == [
        Decimal(rate.rstrip("%")) for rate in csv_rates
    ]
