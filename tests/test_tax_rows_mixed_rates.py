"""Mixed per-line tax rates: each printed rate must come from the bill's tax rows."""

from __future__ import annotations

import re
import uuid
from datetime import date, timedelta
from decimal import Decimal
from io import BytesIO
from types import SimpleNamespace

import openpyxl

from app import db
from app.models import Invoice, InvoiceItem, Settings
from app.utils.excel_export import create_invoice_excel
from app.utils.invoice_pdf_html import build_context, render_invoice_html
from app.utils.invoice_templates import builtin_source
from app.utils.pdf_generator import InvoicePDFGenerator
from app.utils.pdf_generator_fallback import InvoicePDFGeneratorFallback

JSON = {"Accept": "application/json", "X-Requested-With": "XMLHttpRequest"}


def _invoice(user, project, test_client, **kwargs):
    data = {
        "invoice_number": f"INV-MIX-{uuid.uuid4().hex[:10]}",
        "project_id": project.id,
        "client_id": test_client.id,
        "client_name": test_client.name,
        "due_date": date.today() + timedelta(days=30),
        "created_by": user.id,
        "status": "draft",
        "currency_code": "EUR",
    }
    data.update(kwargs)
    invoice = Invoice(**data)
    db.session.add(invoice)
    db.session.flush()
    return invoice


def _item(invoice, description, price, *, quantity=1, tax_rate=None, tax2_applies=True, vat_category=None):
    item = InvoiceItem(
        invoice_id=invoice.id,
        description=description,
        quantity=Decimal(str(quantity)),
        unit_price=Decimal(str(price)),
        tax_rate=tax_rate,
        tax2_applies=tax2_applies,
        vat_category=vat_category,
    )
    db.session.add(item)
    db.session.flush()
    return item


def _bill(user, project, test_client, lines, *, tax_rate=Decimal("10"), **kwargs):
    invoice = _invoice(user, project, test_client, tax_rate=tax_rate, **kwargs)
    items = []
    for index, line in enumerate(lines):
        items.append(_item(invoice, f"Line {index + 1}", **line))
    db.session.commit()
    invoice.calculate_totals()
    db.session.commit()
    return invoice, items


def _draft_html(client, invoice):
    response = client.get(f"/invoices/{invoice.id}")
    assert response.status_code == 200, response.get_data(as_text=True)[:500]
    return response.get_data(as_text=True)


def _view_full_html(client, invoice):
    response = client.get(f"/invoices/{invoice.id}?view=full")
    assert response.status_code == 200, response.get_data(as_text=True)[:500]
    return response.get_data(as_text=True)


def _issued_edit_html(client, invoice):
    previous_status = invoice.status
    invoice.status = "sent"
    db.session.commit()
    try:
        response = client.get(f"/invoices/{invoice.id}/edit")
        assert response.status_code == 200, response.get_data(as_text=True)[:500]
        return response.get_data(as_text=True)
    finally:
        invoice.status = previous_status
        db.session.commit()


def _portal_html(client, user, test_client, invoice):
    user.client_portal_enabled = True
    user.client_id = test_client.id
    db.session.commit()
    response = client.get(f"/client-portal/invoices/{invoice.id}")
    assert response.status_code == 200, response.get_data(as_text=True)[:500]
    return response.get_data(as_text=True)


def _pdf_html(invoice):
    return InvoicePDFGenerator(invoice)._generate_html()


def _pdf_default_html(invoice):
    generator = InvoicePDFGenerator(invoice, Settings.get_settings())
    template = SimpleNamespace(page_size=generator.page_size, template_html="", template_css="")
    html, _css = generator._render_from_custom_template(template=template)
    return html


def _pdf_fallback_pairs(invoice):
    generator = InvoicePDFGeneratorFallback(invoice, Settings.get_settings())
    story = generator._build_items_table()
    table = next(node for node in story if hasattr(node, "_cellvalues"))
    pairs = []
    for row in table._cellvalues:
        label = row[2] if len(row) > 2 else ""
        if isinstance(label, str) and (label.startswith("Tax (") or label.startswith("Second tax (")):
            pairs.append((label, row[3]))
    return pairs


def _excel_pairs(invoice):
    output, _filename = create_invoice_excel(invoice, list(invoice.items.all()))
    workbook = openpyxl.load_workbook(BytesIO(output.getvalue()), data_only=True)
    pairs = []
    for row in workbook.active.iter_rows(values_only=True):
        label = row[2] if len(row) > 2 else ""
        if isinstance(label, str) and (label.startswith("Tax (") or label.startswith("Second tax (")):
            pairs.append((label, float(row[3])))
    return pairs


def _simple_html(invoice):
    return render_invoice_html(builtin_source("simple"), invoice)


def _draft_tax_rows(html):
    rows = []
    for dt_html, dd_html in re.findall(r"<dt[^>]*>(.*?)</dt>\s*<dd[^>]*>(.*?)</dd>", html, re.S):
        label = " ".join(re.sub(r"<[^>]+>", " ", dt_html).split())
        amount = " ".join(re.sub(r"<[^>]+>", " ", dd_html).split())
        if label.startswith(("VAT ", "Second tax ")):
            rows.append((label, amount))
    return rows


def _issued_tax_rows(html):
    rows = []
    for span_html in re.findall(r'<span class="mr-6">(.*?)</span>', html, re.S):
        text = " ".join(re.sub(r"<[^>]+>", " ", span_html).split())
        if text.startswith(("VAT ", "Second tax ")):
            rows.append(text)
    return rows


def _assert_view_pair(html, rate, amount):
    assert re.search(re.escape(f"Tax ({rate}%)") + r"</span>\s*<span>" + re.escape(amount), html)


def _assert_portal_pair(html, rate, amount, *, second=False):
    label = f"Second tax ({rate}%):" if second else f"Tax ({rate}%):"
    assert re.search(re.escape(label) + r"</span>\s*<span>" + re.escape(amount), html)


def _assert_pdf_pair(html, rate, amount, *, second=False):
    label = f"Second tax ({rate}%):" if second else f"Tax ({rate}%):"
    assert re.search(re.escape(label) + r"</td>\s*<td class=\"num\">" + re.escape(amount) + r"</td>", html)


def _assert_simple_pair(html, rate, amount, *, second=False):
    label = f"Second tax {rate}%" if second else f"VAT {rate}%"
    assert re.search(re.escape(label) + r"</td><td>" + re.escape(amount) + r"</td>", html)


def test_mixed_line_rates_show_each_rate_beside_its_own_amount(
    app, authenticated_client, user, project, test_client
):
    invoice, items = _bill(
        user,
        project,
        test_client,
        [
            {"price": 100, "tax_rate": Decimal("10")},
            {"price": 100, "tax_rate": Decimal("20")},
        ],
        tax_rate=Decimal("10"),
    )
    assert invoice.tax_amount == Decimal("30.00")
    assert [(line["kind"], line["rate"], line["amount"]) for line in invoice.tax_lines()] == [
        ("first", Decimal("10"), Decimal("10.00")),
        ("first", Decimal("20"), Decimal("20.00")),
    ]
    assert [(line["kind"], line["rate"], line["amount"]) for line in invoice.tax_rows()] == [
        ("first", Decimal("10"), Decimal("10.00")),
        ("first", Decimal("20"), Decimal("20.00")),
    ]
    assert sum((line["amount"] for line in invoice.tax_rows()), Decimal("0.00")) == invoice.tax_amount
    assert [(group["rate"], group["tax"]) for group in invoice.tax_breakdown()] == [(10.0, 10.0), (20.0, 20.0)]

    full_html = _view_full_html(authenticated_client, invoice)
    _assert_view_pair(full_html, "10", "10.00 EUR")
    _assert_view_pair(full_html, "20", "20.00 EUR")
    assert not re.search(r"Tax \(10%\)</span>\s*<span>30\.00", full_html)

    draft_html = _draft_html(authenticated_client, invoice)
    assert 'id="draftTaxRows"' in draft_html
    assert 'id="draftTax"' not in draft_html
    assert _draft_tax_rows(draft_html) == [("VAT 10%", "10.00 EUR"), ("VAT 20%", "20.00 EUR")]

    issued_html = _issued_edit_html(authenticated_client, invoice)
    assert _issued_tax_rows(issued_html) == ["VAT 10% 10.00 EUR", "VAT 20% 20.00 EUR"]

    portal_html = _portal_html(authenticated_client, user, test_client, invoice)
    _assert_portal_pair(portal_html, "10", "10.00 EUR")
    _assert_portal_pair(portal_html, "20", "20.00 EUR")

    pdf_html = _pdf_html(invoice)
    _assert_pdf_pair(pdf_html, "10", "10.00 EUR")
    _assert_pdf_pair(pdf_html, "20", "20.00 EUR")

    default_html = _pdf_default_html(invoice)
    assert re.search(r"VAT S 10%:</td>\s*<td class=\"num\">10\.00</td>", default_html)
    assert re.search(r"VAT S 20%:</td>\s*<td class=\"num\">20\.00</td>", default_html)

    assert _pdf_fallback_pairs(invoice) == [("Tax (10%):", "10.00 EUR"), ("Tax (20%):", "20.00 EUR")]
    assert _excel_pairs(invoice) == [("Tax (10%):", 10.0), ("Tax (20%):", 20.0)]

    simple = _simple_html(invoice)
    _assert_simple_pair(simple, "10", "10.00")
    _assert_simple_pair(simple, "20", "20.00")

    # Changing one line's rate redraws the rows from the draft JSON, in both directions.
    headers = dict(JSON)
    update_data = {
        "description": items[1].description,
        "quantity": "1",
        "unit_price": "100",
        "tax2_applies": "1",
    }
    two_rates = authenticated_client.post(
        f"/invoices/{invoice.id}/lines/{items[1].id}",
        data={**update_data, "tax_rate": "20"},
        headers=headers,
    )
    assert two_rates.status_code == 200, two_rates.get_data(as_text=True)[:500]
    totals = two_rates.get_json()["totals"]
    assert totals["tax_lines"] == [
        {"label": "VAT 10%", "note": "", "amount": "10.00"},
        {"label": "VAT 20%", "note": "", "amount": "20.00"},
    ]

    one_rate = authenticated_client.post(
        f"/invoices/{invoice.id}/lines/{items[1].id}",
        data={**update_data, "tax_rate": "10"},
        headers=headers,
    )
    assert one_rate.status_code == 200, one_rate.get_data(as_text=True)[:500]
    totals = one_rate.get_json()["totals"]
    assert totals["tax_lines"] == [{"label": "VAT 10%", "note": "S", "amount": "20.00"}]

    # Back to two rates: the page's redraw helper must put draftTax on a single row only.
    two_rates = authenticated_client.post(
        f"/invoices/{invoice.id}/lines/{items[1].id}",
        data={**update_data, "tax_rate": "20"},
        headers=headers,
    )
    assert two_rates.status_code == 200
    assert [line["label"] for line in two_rates.get_json()["totals"]["tax_lines"]] == ["VAT 10%", "VAT 20%"]
    draft_html = _draft_html(authenticated_client, invoice)
    draw_tax_rows = re.search(r"function drawTaxRows\(.*?\n  \}", draft_html, re.S)
    assert draw_tax_rows, "The draft page must redraw every tax row"
    assert "replaceChildren" in draw_tax_rows.group(0)
    assert "amount.id = 'draftTax'" in draw_tax_rows.group(0)


def test_all_lines_at_rate_different_from_invoice_rate_show_true_rate(
    app, authenticated_client, user, project, test_client
):
    invoice, _items = _bill(
        user,
        project,
        test_client,
        [
            {"price": 100, "tax_rate": Decimal("20")},
            {"price": 100, "tax_rate": Decimal("20")},
        ],
        tax_rate=Decimal("10"),
    )
    assert invoice.tax_amount == Decimal("40.00")
    assert [(line["kind"], line["rate"], line["amount"]) for line in invoice.tax_rows()] == [
        ("first", Decimal("20"), Decimal("40.00"))
    ]
    assert [(line["rate"], line["amount"]) for line in invoice.tax_lines()] == [(Decimal("20"), Decimal("40.00"))]

    full_html = _view_full_html(authenticated_client, invoice)
    _assert_view_pair(full_html, "20", "40.00 EUR")
    assert not re.search(r"Tax \(10%\)</span>\s*<span>40\.00", full_html)

    draft_html = _draft_html(authenticated_client, invoice)
    assert _draft_tax_rows(draft_html) == [("VAT 20% S", "40.00 EUR")]
    assert 'id="draftTax"' in draft_html

    issued_html = _issued_edit_html(authenticated_client, invoice)
    assert _issued_tax_rows(issued_html) == ["VAT 20% 40.00 EUR"]
    assert re.search(r'VAT 20% <strong id="issuedTax">40\.00 EUR</strong>', issued_html)

    portal_html = _portal_html(authenticated_client, user, test_client, invoice)
    _assert_portal_pair(portal_html, "20", "40.00 EUR")
    assert "Tax (10%)" not in portal_html

    pdf_html = _pdf_html(invoice)
    _assert_pdf_pair(pdf_html, "20", "40.00 EUR")
    assert "Tax (10%):" not in pdf_html

    default_html = _pdf_default_html(invoice)
    assert re.search(r"Tax \(20%\):</td>\s*<td class=\"num\">40\.00</td>", default_html)
    assert "Tax (10%):" not in default_html

    assert _pdf_fallback_pairs(invoice) == [("Tax (20%):", "40.00 EUR")]
    assert _excel_pairs(invoice) == [("Tax (20%):", 40.0)]
    _assert_simple_pair(_simple_html(invoice), "20", "40.00")


def test_zero_invoice_rate_with_tax_amount_still_shows_the_line_rate(
    app, authenticated_client, user, project, test_client
):
    invoice, _items = _bill(
        user,
        project,
        test_client,
        [{"price": 100, "tax_rate": Decimal("20")}],
        tax_rate=Decimal("0"),
    )
    assert invoice.tax_rate == Decimal("0.0000")
    assert invoice.tax_amount == Decimal("20.00")
    assert [(line["kind"], line["rate"], line["amount"]) for line in invoice.tax_rows()] == [
        ("first", Decimal("20"), Decimal("20.00"))
    ]

    full_html = _view_full_html(authenticated_client, invoice)
    _assert_view_pair(full_html, "20", "20.00 EUR")

    draft_html = _draft_html(authenticated_client, invoice)
    assert _draft_tax_rows(draft_html) == [("VAT 20% S", "20.00 EUR")]
    assert 'id="draftTax"' in draft_html

    issued_html = _issued_edit_html(authenticated_client, invoice)
    assert _issued_tax_rows(issued_html) == ["VAT 20% 20.00 EUR"]
    assert re.search(r'VAT 20% <strong id="issuedTax">20\.00 EUR</strong>', issued_html)

    portal_html = _portal_html(authenticated_client, user, test_client, invoice)
    _assert_portal_pair(portal_html, "20", "20.00 EUR")
    assert "Tax (0%)" not in portal_html

    pdf_html = _pdf_html(invoice)
    _assert_pdf_pair(pdf_html, "20", "20.00 EUR")
    assert "Tax (0%):" not in pdf_html

    default_html = _pdf_default_html(invoice)
    assert re.search(r"Tax \(20%\):</td>\s*<td class=\"num\">20\.00</td>", default_html)
    assert "Tax (0%):" not in default_html

    assert _pdf_fallback_pairs(invoice) == [("Tax (20%):", "20.00 EUR")]
    assert _excel_pairs(invoice) == [("Tax (20%):", 20.0)]
    _assert_simple_pair(_simple_html(invoice), "20", "20.00")


def test_plain_one_rate_looks_as_before_and_zero_tax_keeps_each_pages_behaviour(
    app, authenticated_client, user, project, test_client
):
    plain, _items = _bill(
        user,
        project,
        test_client,
        [
            {"price": 100, "tax_rate": None},
            {"price": 100, "tax_rate": Decimal("10")},
        ],
        tax_rate=Decimal("10"),
    )
    assert [(line["kind"], line["rate"], line["amount"]) for line in plain.tax_rows()] == [
        ("first", Decimal("10"), Decimal("20.00"))
    ]

    full_html = _view_full_html(authenticated_client, plain)
    _assert_view_pair(full_html, "10", "20.00 EUR")
    assert full_html.count("Tax (10%)</span>") == 1

    draft_html = _draft_html(authenticated_client, plain)
    assert _draft_tax_rows(draft_html) == [("VAT 10% S", "20.00 EUR")]
    assert re.search(r'<dd id="draftTax" data-live>20\.00 EUR</dd>', draft_html)

    issued_html = _issued_edit_html(authenticated_client, plain)
    assert _issued_tax_rows(issued_html) == ["VAT 10% 20.00 EUR"]
    assert re.search(r'VAT 10% <strong id="issuedTax">20\.00 EUR</strong>', issued_html)

    portal_html = _portal_html(authenticated_client, user, test_client, plain)
    _assert_portal_pair(portal_html, "10", "20.00 EUR")

    _assert_pdf_pair(_pdf_html(plain), "10", "20.00 EUR")
    assert re.search(r"Tax \(10%\):</td>\s*<td class=\"num\">20\.00</td>", _pdf_default_html(plain))
    assert _pdf_fallback_pairs(plain) == [("Tax (10%):", "20.00 EUR")]
    assert _excel_pairs(plain) == [("Tax (10%):", 20.0)]
    _assert_simple_pair(_simple_html(plain), "10", "20.00")

    zero, _zero_items = _bill(
        user,
        project,
        test_client,
        [{"price": 100, "tax_rate": Decimal("0")}],
        tax_rate=Decimal("0"),
    )
    assert zero.tax_amount == Decimal("0.00")
    _assert_view_pair(_view_full_html(authenticated_client, zero), "0", "0.00 EUR")
    zero_draft = _draft_html(authenticated_client, zero)
    assert _draft_tax_rows(zero_draft) == [("VAT 0% S", "0.00 EUR")]
    assert re.search(r'<dd id="draftTax" data-live>0\.00 EUR</dd>', zero_draft)
    zero_issued = _issued_edit_html(authenticated_client, zero)
    assert _issued_tax_rows(zero_issued) == ["VAT 0% 0.00 EUR"]
    assert re.search(r'VAT 0% <strong id="issuedTax">0\.00 EUR</strong>', zero_issued)

    zero_portal = _portal_html(authenticated_client, user, test_client, zero)
    assert "Tax (0%)" not in zero_portal
    assert "Tax (" not in zero_portal
    assert "Tax (0%):" not in _pdf_html(zero)
    assert "Tax (0%):" not in _pdf_default_html(zero)
    assert _pdf_fallback_pairs(zero) == []
    assert _excel_pairs(zero) == [("Tax (0%):", 0.0)]
    assert "VAT 0%" not in _simple_html(zero)


def test_second_tax_is_still_shown_beside_its_own_amount(
    app, authenticated_client, user, project, test_client
):
    invoice, _items = _bill(
        user,
        project,
        test_client,
        [
            {"price": 100, "tax_rate": Decimal("10"), "tax2_applies": True},
            {"price": 100, "tax_rate": Decimal("20"), "tax2_applies": True},
        ],
        tax_rate=Decimal("10"),
        tax2_rate=Decimal("8"),
        tax2_compound=False,
    )
    assert invoice.tax2_amount == Decimal("16.00")
    assert invoice.tax_amount == Decimal("46.00")
    assert [(line["kind"], line["rate"], line["amount"]) for line in invoice.tax_rows()] == [
        ("first", Decimal("10"), Decimal("10.00")),
        ("first", Decimal("20"), Decimal("20.00")),
        ("second", Decimal("8"), Decimal("16.00")),
    ]

    full_html = _view_full_html(authenticated_client, invoice)
    _assert_view_pair(full_html, "10", "10.00 EUR")
    _assert_view_pair(full_html, "20", "20.00 EUR")
    assert re.search(r"Second tax \(8%\)</span>\s*<span>16\.00 EUR", full_html)

    draft_html = _draft_html(authenticated_client, invoice)
    assert _draft_tax_rows(draft_html) == [
        ("VAT 10%", "10.00 EUR"),
        ("VAT 20%", "20.00 EUR"),
        ("Second tax 8%", "16.00 EUR"),
    ]
    assert 'id="draftTax"' not in draft_html

    issued_html = _issued_edit_html(authenticated_client, invoice)
    assert _issued_tax_rows(issued_html) == [
        "VAT 10% 10.00 EUR",
        "VAT 20% 20.00 EUR",
        "Second tax 8% 16.00 EUR",
    ]
    assert re.search(r'Second tax 8% <strong id="issuedTax">16\.00 EUR</strong>', issued_html)

    portal_html = _portal_html(authenticated_client, user, test_client, invoice)
    _assert_portal_pair(portal_html, "10", "10.00 EUR")
    _assert_portal_pair(portal_html, "20", "20.00 EUR")
    _assert_portal_pair(portal_html, "8", "16.00 EUR", second=True)

    pdf_html = _pdf_html(invoice)
    _assert_pdf_pair(pdf_html, "10", "10.00 EUR")
    _assert_pdf_pair(pdf_html, "20", "20.00 EUR")
    _assert_pdf_pair(pdf_html, "8", "16.00 EUR", second=True)

    default_html = _pdf_default_html(invoice)
    assert re.search(r"VAT S 10%:</td>\s*<td class=\"num\">10\.00</td>", default_html)
    assert re.search(r"VAT S 20%:</td>\s*<td class=\"num\">20\.00</td>", default_html)
    assert re.search(r"Second tax 8%:</td>\s*<td class=\"num\">16\.00</td>", default_html)

    assert _pdf_fallback_pairs(invoice) == [
        ("Tax (10%):", "10.00 EUR"),
        ("Tax (20%):", "20.00 EUR"),
        ("Second tax (8%):", "16.00 EUR"),
    ]
    assert _excel_pairs(invoice) == [
        ("Tax (10%):", 10.0),
        ("Tax (20%):", 20.0),
        ("Second tax (8%):", 16.0),
    ]
    simple = _simple_html(invoice)
    _assert_simple_pair(simple, "10", "10.00")
    _assert_simple_pair(simple, "20", "20.00")
    _assert_simple_pair(simple, "8", "16.00", second=True)


def test_tax_rows_merges_same_rate_categories_and_keeps_tax_lines_and_breakdown(
    app, authenticated_client, user, project, test_client
):
    invoice, _items = _bill(
        user,
        project,
        test_client,
        [
            {"price": 100, "tax_rate": Decimal("20"), "vat_category": "S"},
            {"price": 50, "tax_rate": Decimal("20"), "vat_category": "Z"},
        ],
        tax_rate=Decimal("20"),
    )
    assert invoice.tax_amount == Decimal("30.00")
    lines = invoice.tax_lines()
    assert len(lines) == 2
    assert set(lines[0]) == {"kind", "rate", "compound", "taxable", "amount"}
    assert [(line["kind"], line["rate"], line["amount"]) for line in lines] == [
        ("first", Decimal("20"), Decimal("20.00")),
        ("first", Decimal("20"), Decimal("10.00")),
    ]
    assert [(group["category"], group["rate"], group["tax"]) for group in invoice.tax_breakdown()] == [
        ("S", 20.0, 20.0),
        ("Z", 20.0, 10.0),
    ]
    rows = invoice.tax_rows()
    assert set(rows[0]) == {"kind", "rate", "compound", "amount"}
    assert [(row["kind"], row["rate"], row["amount"]) for row in rows] == [
        ("first", Decimal("20"), Decimal("30.00"))
    ]
    assert sum((row["amount"] for row in rows), Decimal("0.00")) == invoice.tax_amount

    full_html = _view_full_html(authenticated_client, invoice)
    assert full_html.count("Tax (20%)</span>") == 1
    _assert_view_pair(full_html, "20", "30.00 EUR")

    draft_html = _draft_html(authenticated_client, invoice)
    assert _draft_tax_rows(draft_html) == [("VAT 20% S", "30.00 EUR")]
    assert 'id="draftTax"' in draft_html

    portal_html = _portal_html(authenticated_client, user, test_client, invoice)
    assert portal_html.count("Tax (20%):") == 1
    _assert_portal_pair(portal_html, "20", "30.00 EUR")

    pdf_html = _pdf_html(invoice)
    assert pdf_html.count("Tax (20%):") == 1
    _assert_pdf_pair(pdf_html, "20", "30.00 EUR")
    assert _pdf_fallback_pairs(invoice) == [("Tax (20%):", "30.00 EUR")]
    assert _excel_pairs(invoice) == [("Tax (20%):", 30.0)]

    # The page that prints the VAT category keeps both groups.
    default_html = _pdf_default_html(invoice)
    assert re.search(r"VAT S 20%:</td>\s*<td class=\"num\">20\.00</td>", default_html)
    assert re.search(r"VAT Z 20%:</td>\s*<td class=\"num\">10\.00</td>", default_html)


def test_tax_rows_falls_back_and_fake_preview_objects_keep_working(
    app, authenticated_client, user, project, test_client
):
    empty = _invoice(user, project, test_client, tax_rate=Decimal("10"))
    db.session.commit()
    assert empty.tax_lines() == []
    rows = empty.tax_rows()
    assert len(rows) == 1
    assert rows[0]["kind"] == "first"
    assert rows[0]["rate"] == Decimal("10")
    assert rows[0]["compound"] is False
    assert rows[0]["amount"] == Decimal("0.00")

    from app.routes.invoice_templates import sample_invoice

    sample = sample_invoice()
    assert not hasattr(sample, "tax_rows")
    sample_html = render_invoice_html(builtin_source("simple"), sample)
    assert "VAT 20%" in sample_html
    generator = InvoicePDFGenerator(sample)
    context = generator._prepare_template_context()
    assert callable(context["invoice"].tax_lines)

    fallback_story = InvoicePDFGeneratorFallback(sample)._build_items_table()
    fallback_table = next(node for node in fallback_story if hasattr(node, "_cellvalues"))
    assert any(row[2] == "Tax (20%):" for row in fallback_table._cellvalues)

    fake = SimpleNamespace(
        subtotal=Decimal("100.00"),
        tax_rate=Decimal("20"),
        tax_amount=Decimal("20.00"),
        tax2_rate=None,
        tax2_amount=Decimal("0.00"),
        total_amount=Decimal("120.00"),
        currency_code="EUR",
    )
    fake_generator = InvoicePDFGenerator.__new__(InvoicePDFGenerator)
    fake_generator.invoice = fake
    fake_generator.settings = Settings.get_settings()
    assert "Tax (20%):" in fake_generator._generate_totals_rows()

    invoice, _items = _bill(
        user,
        project,
        test_client,
        [{"price": 100, "tax_rate": Decimal("10")}],
        tax_rate=Decimal("10"),
    )
    saved_context = build_context(invoice)
    assert {"tax_rate", "tax_amount", "tax_lines", "has_second_tax"} <= set(saved_context)
