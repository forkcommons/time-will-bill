import ast
import json
import re
from datetime import date, timedelta
from decimal import Decimal
from io import BytesIO

import openpyxl
import pytest

from factories import InvoiceFactory

from app import db
from app.models import ApiToken, ExpenseCategory, Invoice, InvoiceItem, Quote, Settings, User
from app.utils.excel_export import create_invoice_excel
from app.utils.invoice_pdf_html import render_invoice_html
from app.utils.invoice_templates import builtin_source
from app.utils.pdf_generator import InvoicePDFGenerator
from app.utils.pdf_generator_reportlab import ReportLabTemplateRenderer as _RealReportLabTemplateRenderer
from app.utils.safe_template_render import render_sandboxed_string

JSON = {"Accept": "application/json", "X-Requested-With": "XMLHttpRequest"}


@pytest.fixture(autouse=True)
def disable_audit_logging(monkeypatch):
    monkeypatch.setattr("app.utils.audit.check_audit_table_exists", lambda force_check=False: False)


def _invoice_form(test_client, project, **extra):
    data = {
        "client_id": str(test_client.id),
        "period": "this_month",
        "project_ids": [str(project.id)],
        "projects_touched": "1",
        "hours_layout": "none",
        "issue_date": date.today().isoformat(),
        "due_date": (date.today() + timedelta(days=30)).isoformat(),
        "tax_rate": "8.875",
        "currency_code": "EUR",
    }
    data.update(extra)
    return data


def _create_invoice(authenticated_client, test_client, project, **extra):
    response = authenticated_client.post("/invoices/new", data=_invoice_form(test_client, project, **extra))
    assert response.status_code == 302, response.get_data(as_text=True)
    invoice_id = int(response.headers["Location"].rstrip("/").rsplit("/", 1)[-1])
    return Invoice.query.get(invoice_id)


def _add_line(authenticated_client, invoice, **extra):
    data = {
        "description": "Consulting",
        "quantity": "1",
        "unit_price": "100",
        "line_type": "manual",
        "tax2_applies": "1",
    }
    data.update(extra)
    response = authenticated_client.post(
        f"/invoices/{invoice.id}/lines",
        data=data,
        headers={"X-Requested-With": "XMLHttpRequest", "Accept": "application/json"},
    )
    assert response.status_code == 200, response.get_data(as_text=True)
    return InvoiceItem.query.filter_by(invoice_id=invoice.id).one()


def _excel_values(invoice):
    output, _filename = create_invoice_excel(invoice, list(invoice.items.all()))
    workbook = openpyxl.load_workbook(BytesIO(output.getvalue()), data_only=True)
    return [cell.value for row in workbook.active.iter_rows() for cell in row if cell.value is not None]


def test_two_tax_bill_shows_same_amounts_in_page_pdf_excel_api_and_portal(
    app, authenticated_client, user, test_client, project
):
    invoice = _create_invoice(
        authenticated_client,
        test_client,
        project,
        tax_rate="8.875",
        tax2_rate="10",
        tax2_compound="1",
    )
    item = _add_line(authenticated_client, invoice)
    db.session.refresh(invoice)
    db.session.refresh(item)

    assert invoice.tax_rate == Decimal("8.8750")
    assert invoice.tax2_rate == Decimal("10.0000")
    assert invoice.tax2_compound is True
    assert item.tax2_applies is True
    assert invoice.subtotal == Decimal("100.00")
    assert invoice.tax_amount == Decimal("19.77")
    assert invoice.tax2_amount == Decimal("10.89")
    assert invoice.total_amount == Decimal("119.77")
    assert [(line["kind"], line["amount"]) for line in invoice.tax_lines()] == [
        ("first", Decimal("8.88")),
        ("second", Decimal("10.89")),
    ]

    draft = authenticated_client.get(f"/invoices/{invoice.id}")
    assert draft.status_code == 200
    draft_html = draft.get_data(as_text=True)
    assert "8.875%" in draft_html
    assert "Second tax" in draft_html
    assert 'name="tax2_applies"' in draft_html
    assert "8.88" in draft_html
    assert "10.89" in draft_html
    assert "119.77" in draft_html

    full = authenticated_client.get(f"/invoices/{invoice.id}?view=full")
    assert full.status_code == 200
    full_html = full.get_data(as_text=True)
    assert "Tax (8.875%)" in full_html
    assert "Second tax (10%)" in full_html
    assert "8.88" in full_html
    assert "10.89" in full_html
    assert "119.77" in full_html

    pdf_html = InvoicePDFGenerator(invoice)._generate_html()
    assert "8.875" in pdf_html
    assert "Second tax" in pdf_html
    assert "8.88" in pdf_html
    assert "10.89" in pdf_html
    assert "119.77" in pdf_html

    custom_html = render_invoice_html(builtin_source("simple"), invoice)
    assert "VAT 8.875%" in custom_html
    assert "Second tax 10%" in custom_html
    assert "8.88" in custom_html
    assert "10.89" in custom_html
    assert "119.77" in custom_html

    excel_values = _excel_values(invoice)
    assert "Tax (8.875%):" in excel_values
    assert "Second tax (10%):" in excel_values
    assert 8.88 in excel_values
    assert 10.89 in excel_values
    assert 119.77 in excel_values

    token, plain = ApiToken.create_token(
        user_id=user.id,
        name="Two tax invoice token",
        scopes="read:invoices,write:invoices,read:clients,read:projects",
    )
    db.session.add(token)
    db.session.commit()
    headers = {"Authorization": f"Bearer {plain}"}
    api_response = authenticated_client.get(f"/api/v1/invoices/{invoice.id}", headers=headers)
    assert api_response.status_code == 200
    api_invoice = api_response.get_json()["invoice"]
    assert api_invoice["tax_rate"] == 8.875
    assert api_invoice["tax2_rate"] == 10.0
    assert api_invoice["tax2_compound"] is True
    assert api_invoice["tax_amount"] == 19.77
    assert api_invoice["tax2_amount"] == 10.89
    assert api_invoice["total_amount"] == 119.77
    assert api_invoice["items"][0]["tax2_applies"] is True
    assert [(line["kind"], line["amount"]) for line in api_invoice["tax_lines"]] == [
        ("first", 8.88),
        ("second", 10.89),
    ]

    api_update = authenticated_client.patch(
        f"/api/v1/invoices/{invoice.id}",
        json={"notes": "Edited through the API"},
        headers=headers,
    )
    assert api_update.status_code == 200, api_update.get_data(as_text=True)
    updated_invoice = api_update.get_json()["invoice"]
    assert updated_invoice["tax2_rate"] == 10.0
    assert updated_invoice["tax2_compound"] is True
    assert updated_invoice["tax2_amount"] == 10.89
    assert updated_invoice["tax_lines"][1]["amount"] == 10.89

    user.client_portal_enabled = True
    user.client_id = test_client.id
    user.portal_only = False
    test_client.portal_enabled = True
    test_client.portal_username = "two-tax-portal"
    test_client.set_portal_password("password123")
    db.session.commit()

    portal = authenticated_client.get(f"/client-portal/invoices/{invoice.id}")
    assert portal.status_code == 200
    portal_html = portal.get_data(as_text=True)
    assert "8.875%" in portal_html
    assert "Second tax" in portal_html
    assert "8.88" in portal_html
    assert "10.89" in portal_html
    assert "119.77" in portal_html

    portal_token, portal_plain = ApiToken.create_token(
        user_id=user.id,
        name="Two tax portal token",
        scopes="portal:read",
        client_id=test_client.id,
    )
    db.session.add(portal_token)
    db.session.commit()
    portal_api = authenticated_client.get(
        f"/api/v1/portal/invoices/{invoice.id}", headers={"Authorization": f"Bearer {portal_plain}"}
    )
    assert portal_api.status_code == 200
    portal_data = portal_api.get_json()["invoice"]
    assert portal_data["tax2_rate"] == 10.0
    assert portal_data["tax2_compound"] is True
    assert [line["amount"] for line in portal_data["tax_lines"]] == [8.88, 10.89]
    assert portal_data["total_amount"] == 119.77


def test_editing_bill_keeps_second_tax_and_line_mark(app, authenticated_client, test_client, project):
    invoice = _create_invoice(
        authenticated_client,
        test_client,
        project,
        tax_rate="8.875",
        tax2_rate="10",
        tax2_compound="1",
    )
    item = _add_line(authenticated_client, invoice)

    response = authenticated_client.post(
        f"/invoices/{invoice.id}/step-1",
        data=_invoice_form(
            test_client,
            project,
            tax_rate="8.875",
            tax2_rate="10",
            tax2_compound="1",
        ),
    )
    assert response.status_code == 302, response.get_data(as_text=True)

    db.session.expire_all()
    saved = Invoice.query.get(invoice.id)
    saved_item = InvoiceItem.query.get(item.id)
    assert saved.tax_rate == Decimal("8.8750")
    assert saved.tax2_rate == Decimal("10.0000")
    assert saved.tax2_compound is True
    assert saved.tax_amount == Decimal("19.77")
    assert saved.tax2_amount == Decimal("10.89")
    assert saved_item.tax2_applies is True


def test_one_tax_bill_has_no_second_tax_controls_or_lines(app, authenticated_client, test_client, project):
    invoice = _create_invoice(authenticated_client, test_client, project, tax_rate="8.875")
    _add_line(authenticated_client, invoice, tax2_applies="0")
    db.session.refresh(invoice)

    assert invoice.tax2_rate is None
    assert invoice.tax_amount == Decimal("8.88")
    assert invoice.total_amount == Decimal("108.88")

    draft_html = authenticated_client.get(f"/invoices/{invoice.id}").get_data(as_text=True)
    assert 'id="draftTax"' in draft_html
    assert 'id="draftTax2"' not in draft_html
    assert 'name="tax2_applies"' not in draft_html
    assert "8.88" in draft_html
    assert "108.88" in draft_html

    full_html = authenticated_client.get(f"/invoices/{invoice.id}?view=full").get_data(as_text=True)
    assert "Second tax" not in full_html
    assert "Tax (8.875%)" in full_html
    assert "8.88" in full_html

    pdf_html = InvoicePDFGenerator(invoice)._generate_html()
    assert "Second tax" not in pdf_html
    assert "8.875" in pdf_html
    assert "8.88" in pdf_html

    custom_html = render_invoice_html(builtin_source("simple"), invoice)
    assert "VAT 8.875%" in custom_html
    assert "Second tax" not in custom_html
    assert "8.88" in custom_html

    excel_values = _excel_values(invoice)
    assert "Second tax" not in " ".join(str(value) for value in excel_values)
    assert "Tax (8.875%):" in excel_values
    assert 8.88 in excel_values


def test_invalid_tax_rates_give_form_errors(authenticated_client, test_client, project):
    before = Invoice.query.count()

    first = authenticated_client.post("/invoices/new", data=_invoice_form(test_client, project, tax_rate="not-a-rate"))
    assert first.status_code == 400
    assert "Invalid tax rate format" in first.get_data(as_text=True)
    assert Invoice.query.count() == before

    second = authenticated_client.post(
        "/invoices/new",
        data=_invoice_form(test_client, project, tax2_rate="101", tax2_compound="0"),
    )
    assert second.status_code == 400
    assert "Invalid second tax rate" in second.get_data(as_text=True)
    assert Invoice.query.count() == before


def test_quote_keeps_four_decimal_tax_rate(admin_authenticated_client, app, test_client):
    response = admin_authenticated_client.post(
        "/quotes/create",
        data={
            "client_id": str(test_client.id),
            "title": "Four decimal quote",
            "tax_rate": "8.875",
            "currency_code": "EUR",
            "valid_until": (date.today() + timedelta(days=30)).isoformat(),
            "item_description[]": "Consulting",
            "item_quantity[]": "1",
            "item_price[]": "100",
            "item_unit[]": "hours",
            "item_line_source[]": "custom",
        },
    )
    assert response.status_code == 302, response.get_data(as_text=True)
    quote = Quote.query.filter_by(title="Four decimal quote").one()
    assert quote.tax_rate == Decimal("8.8750")
    page = admin_authenticated_client.get(f"/quotes/{quote.id}")
    assert page.status_code == 200
    assert "8.875%" in page.get_data(as_text=True)


def _invoice(user, project, test_client, invoice_number="INV-TAX-PAGES", **extra):
    invoice = InvoiceFactory(
        invoice_number=invoice_number,
        project_id=project.id,
        client_id=test_client.id,
        client_name=test_client.name,
        due_date=date.today() + timedelta(days=30),
        created_by=user.id,
        status="draft",
        **extra,
    )
    db.session.commit()
    return invoice


def _two_first_tax_groups(user, project, test_client, invoice_number="INV-TAX-PAGES-2"):
    invoice = _invoice(
        user,
        project,
        test_client,
        invoice_number=invoice_number,
        tax_rate=Decimal("5"),
        tax2_rate=Decimal("8"),
        tax2_compound=True,
    )
    first = InvoiceItem(
        invoice_id=invoice.id,
        description="Five percent line",
        quantity=Decimal("1"),
        unit_price=Decimal("100"),
        tax_rate=Decimal("5"),
        tax2_applies=True,
    )
    second = InvoiceItem(
        invoice_id=invoice.id,
        description="Eight percent line",
        quantity=Decimal("1"),
        unit_price=Decimal("100"),
        tax_rate=Decimal("8"),
        tax2_applies=True,
    )
    db.session.add_all([first, second])
    db.session.commit()
    invoice.calculate_totals()
    db.session.commit()
    return invoice, first, second


def _tax_preset_text(page_html: str) -> str:
    match = re.search(r"'tax': \{ text: '((?:[^'\\]|\\.)*)', fontSize: 14 \}", page_html)
    assert match, "The tax preset is missing from the layout editor"
    return ast.literal_eval("'" + match.group(1) + "'")


def _text_template(text: str) -> dict:
    return {
        "page": {
            "size": "A4",
            "width": 210,
            "height": 297,
            "margin": {"top": 20, "right": 20, "bottom": 20, "left": 20},
        },
        "elements": [
            {
                "type": "text",
                "x": 20,
                "y": 20,
                "width": 500,
                "height": 200,
                "text": text,
                "style": {"font": "Helvetica", "size": 12, "color": "#000000", "align": "left"},
            }
        ],
        "styles": {"default": {"font": "Helvetica", "size": 10, "color": "#000000"}},
    }


class _CapturingRenderer:
    captured = None

    def __init__(self, template_json, context, page_size):
        _CapturingRenderer.captured = {"template_json": template_json, "context": context}
        self._renderer = _RealReportLabTemplateRenderer(template_json, context, page_size)

    def render_to_bytes(self):
        return self._renderer.render_to_bytes()


def test_two_tax_draft_page_has_unique_tax_rows_and_json_draws_all_rows(
    app, authenticated_client, user, project, test_client
):
    invoice, first, _second = _two_first_tax_groups(user, project, test_client)
    page = authenticated_client.get(f"/invoices/{invoice.id}")
    assert page.status_code == 200
    html = page.get_data(as_text=True)

    assert html.count('id="draftTaxFirst"') <= 1
    assert html.count('id="draftTaxRows"') == 1

    response = authenticated_client.post(
        f"/invoices/{invoice.id}/lines/{first.id}",
        data={
            "description": first.description,
            "quantity": "2",
            "unit_price": "100",
            "tax_rate": "5",
            "tax2_applies": "1",
        },
        headers=JSON,
    )
    assert response.status_code == 200, response.get_data(as_text=True)
    totals = response.get_json()["totals"]
    assert [line["label"] for line in totals["tax_lines"]] == [
        "VAT 5%",
        "VAT 8%",
        "Second tax 8%",
    ]
    assert [line["note"] for line in totals["tax_lines"]] == [
        "",
        "",
        "on the price plus the first tax",
    ]
    assert [line["amount"] for line in totals["tax_lines"]] == ["10.00", "8.00", "25.44"]

    scripts = authenticated_client.get(f"/invoices/{invoice.id}").get_data(as_text=True)
    match = re.search(r"function drawTaxRows\(.*?\n  \}", scripts, re.S)
    assert match, "The draft script must redraw every tax row"
    draw_tax_rows = match.group(0)
    assert "textContent" in draw_tax_rows
    assert "innerHTML" not in draw_tax_rows


def test_recurring_second_tax_summary_is_openable_and_translated(admin_authenticated_client, recurring_invoice):
    create = admin_authenticated_client.get("/recurring-invoices/create")
    edit = admin_authenticated_client.get(f"/recurring-invoices/{recurring_invoice.id}/edit")
    assert create.status_code == 200
    assert edit.status_code == 200
    expected = '<summary class="cursor-pointer text-sm font-semibold select-none">Add a second tax</summary>'
    assert expected in create.get_data(as_text=True)
    assert expected in edit.get_data(as_text=True)

    for path in ("app/templates/recurring_invoices/create.html", "app/templates/recurring_invoices/edit.html"):
        source = open(path, encoding="utf-8").read()
        for phrase in (
            "Add a second tax",
            "Second tax (%)",
            "How the second tax works",
            "on the price",
            "on the price plus the first tax",
        ):
            assert f"_('{phrase}')" in source


def test_tax_rate_inputs_allow_four_decimals_and_view_keeps_them(app, admin_authenticated_client):
    new_entity = admin_authenticated_client.get("/admin/legal-entities/new")
    assert new_entity.status_code == 200
    entity_html = new_entity.get_data(as_text=True)
    entity_input = re.search(r'<input[^>]*name="default_tax_rate"[^>]*>', entity_html)
    assert entity_input and 'step="0.0001"' in entity_input.group(0)

    category = ExpenseCategory(name="Four decimal rates", default_tax_rate=Decimal("8.875"))
    db.session.add(category)
    db.session.commit()

    form = admin_authenticated_client.get(f"/expense-categories/{category.id}/edit")
    assert form.status_code == 200
    form_html = form.get_data(as_text=True)
    category_input = re.search(r'<input[^>]*name="default_tax_rate"[^>]*>', form_html, re.S)
    assert category_input and 'step="0.0001"' in category_input.group(0)

    view = admin_authenticated_client.get(f"/expense-categories/{category.id}")
    assert view.status_code == 200
    assert "8.875%" in view.get_data(as_text=True)
    assert "8.88%" not in view.get_data(as_text=True)


def test_pdf_layout_invoice_tax_preset_prints_each_tax_line_in_preview_and_pdf(
    app, admin_authenticated_client, admin_user, project, test_client, monkeypatch
):
    invoice, _first, _second = _two_first_tax_groups(admin_user, project, test_client, "INV-TAX-PDF")
    editor = admin_authenticated_client.get("/admin/pdf-layout")
    assert editor.status_code == 200
    tax_text = _tax_preset_text(editor.get_data(as_text=True))
    assert "tax_lines" in tax_text
    template = _text_template(tax_text)

    monkeypatch.setattr("app.utils.pdf_generator_reportlab.ReportLabTemplateRenderer", _CapturingRenderer)
    preview = admin_authenticated_client.post(
        "/admin/pdf-layout/preview",
        data={
            "html": "",
            "css": "",
            "template_json": json.dumps(template),
            "page_size": "A4",
            "invoice_id": invoice.id,
        },
    )
    assert preview.status_code == 200
    assert preview.data.startswith(b"%PDF")
    context = _CapturingRenderer.captured["context"]

    from app.utils.pdf_generator import InvoicePDFGenerator

    real_context = InvoicePDFGenerator(invoice, Settings.get_settings())._prepare_template_context()
    assert callable(getattr(real_context["invoice"], "tax_lines", None))
    real_text = render_sandboxed_string(tax_text, autoescape=False, **real_context)
    assert real_text.count("Tax (") == 2
    assert real_text.count("Second tax (") == 1
    assert "5.00" in real_text and "8.00" in real_text and "17.04" in real_text

    preview_text = render_sandboxed_string(tax_text, autoescape=False, **context)
    assert preview_text.count("Tax (") == 2
    assert preview_text.count("Second tax (") == 1
    assert "5.00" in preview_text and "8.00" in preview_text and "17.04" in preview_text


def test_quote_pdf_layout_tax_preset_still_prints_one_tax_in_preview_and_pdf(
    app, admin_authenticated_client, admin_user, test_client, monkeypatch
):
    quote = Quote(
        quote_number="Q-TAX-PAGES",
        client_id=test_client.id,
        title="Tax preset check",
        subtotal=Decimal("100.00"),
        tax_rate=Decimal("8.875"),
        tax_amount=Decimal("8.88"),
        total_amount=Decimal("108.88"),
        currency_code="EUR",
        created_by=admin_user.id,
    )
    quote.subtotal = Decimal("100.00")
    quote.tax_amount = Decimal("8.88")
    quote.total_amount = Decimal("108.88")
    db.session.add(quote)
    db.session.commit()
    editor = admin_authenticated_client.get("/admin/quote-pdf-layout")
    assert editor.status_code == 200
    tax_text = _tax_preset_text(editor.get_data(as_text=True))
    assert "quote.tax_rate" in tax_text
    template = _text_template(tax_text)

    monkeypatch.setattr("app.utils.pdf_generator_reportlab.ReportLabTemplateRenderer", _CapturingRenderer)
    preview = admin_authenticated_client.post(
        "/admin/quote-pdf-layout/preview",
        data={
            "html": "",
            "css": "",
            "template_json": json.dumps(template),
            "page_size": "A4",
            "quote_id": quote.id,
        },
    )
    assert preview.status_code == 200
    assert preview.data.startswith(b"%PDF")
    context = _CapturingRenderer.captured["context"]
    preview_text = render_sandboxed_string(tax_text, autoescape=False, **context)
    assert "8.875" in preview_text and "8.88" in preview_text

    from app.utils.pdf_generator import QuotePDFGenerator

    real_context = QuotePDFGenerator(quote, Settings.get_settings())._prepare_quote_template_context()
    real_text = render_sandboxed_string(tax_text, autoescape=False, **real_context)
    assert "8.875" in real_text and "8.88" in real_text
