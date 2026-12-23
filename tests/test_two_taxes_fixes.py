"""Regression tests for the two-tax review fixes."""

from __future__ import annotations

import uuid
from datetime import date, datetime, timedelta
from decimal import Decimal
from types import SimpleNamespace

import pytest
import sqlalchemy as sa

from app import db
from app.models import ApiToken, Client, CreditNote, Invoice, InvoiceItem, TimeEntry


def _auth_headers(token: str) -> dict[str, str]:
    return {"Authorization": f"Bearer {token}", "Content-Type": "application/json"}


@pytest.fixture
def tax_api_token(app, admin_user):
    token, plain = ApiToken.create_token(
        user_id=admin_user.id,
        name="Two-tax fixes",
        scopes=(
            "read:invoices,write:invoices,read:recurring_invoices,write:recurring_invoices,"
            "read:clients,read:projects"
        ),
        expires_days=30,
    )
    db.session.add(token)
    db.session.commit()
    return plain


def _invoice(user, project, client, **kwargs) -> Invoice:
    invoice = Invoice(
        invoice_number=f"INV-FIX-{uuid.uuid4().hex[:10]}",
        project_id=project.id,
        client_id=client.id,
        client_name=client.name,
        due_date=date.today() + timedelta(days=30),
        created_by=user.id,
        **kwargs,
    )
    db.session.add(invoice)
    db.session.flush()
    return invoice


def _item(invoice, description, quantity, unit_price, **kwargs) -> InvoiceItem:
    item = InvoiceItem(
        invoice_id=invoice.id,
        description=description,
        quantity=quantity,
        unit_price=unit_price,
        **kwargs,
    )
    db.session.add(item)
    return item


def _client(project):
    return db.session.get(Client, project.client_id)


def _credit_note(invoice, user, **kwargs) -> CreditNote:
    cn = CreditNote(
        invoice_id=invoice.id,
        credit_number=f"CN-FIX-{uuid.uuid4().hex[:10]}",
        created_by=user.id,
        **kwargs,
    )
    db.session.add(cn)
    db.session.flush()
    return cn


def _entry(user, project, start, hours=1):
    entry = TimeEntry(
        user_id=user.id,
        project_id=project.id,
        start_time=start,
        end_time=start + timedelta(hours=hours),
        billable=True,
        source="manual",
    )
    db.session.add(entry)
    db.session.flush()
    return entry


def test_credit_note_no_lines_does_not_compound_amount_tax(app, user, project, test_client):
    invoice = _invoice(user, project, test_client, tax_rate=Decimal("0"))
    db.session.commit()
    cn = _credit_note(invoice, user, amount=Decimal("100.00"), tax_rate=Decimal("5"), tax2_rate=None)

    cn.calculate_totals()
    first = (cn.subtotal, cn.tax_amount, cn.total_amount, cn.amount)
    cn.calculate_totals()
    second = (cn.subtotal, cn.tax_amount, cn.total_amount, cn.amount)

    assert first == (Decimal("100.00"), Decimal("5.00"), Decimal("105.00"), Decimal("100.00"))
    assert second == first


def test_tax_rate_type_keeps_two_or_needed_decimals_and_four_place_ddl(app, user, project, test_client):
    from app.utils.tax_rates import TaxRateType

    assert TaxRateType().process_result_value(Decimal("20.0000"), None) == Decimal("20.00")
    assert str(TaxRateType().process_result_value(Decimal("20.0000"), None)) == "20.00"
    assert str(TaxRateType().process_result_value(Decimal("8.5000"), None)) == "8.50"
    assert str(TaxRateType().process_result_value(Decimal("8.8750"), None)) == "8.875"
    assert TaxRateType().process_result_value(None, None) is None

    checks = {
        "invoices": ("Invoice", "tax_rate", "tax2_rate"),
        "invoice_items": ("InvoiceItem", "tax_rate"),
        "quotes": ("Quote", "tax_rate"),
        "quote_templates": ("QuoteTemplate", "default_tax_rate"),
        "recurring_invoices": ("RecurringInvoice", "tax_rate", "tax2_rate"),
        "credit_notes": ("CreditNote", "tax_rate", "tax2_rate"),
        "credit_note_items": ("CreditNoteItem", "tax_rate"),
        "expenses": ("Expense", "tax_rate"),
        "expense_categories": ("ExpenseCategory", "default_tax_rate"),
        "billing_entities": ("BillingEntity", "default_tax_rate"),
    }
    import app.models as models

    for table_name, (model_name, *columns) in checks.items():
        model = getattr(models, model_name)
        for column_name in columns:
            assert isinstance(model.__table__.c[column_name].type, TaxRateType)

    inspector = sa.inspect(db.engine)
    for table_name, (_model_name, *columns) in checks.items():
        for column_name in columns:
            column = next(c for c in inspector.get_columns(table_name) if c["name"] == column_name)
            assert (column["type"].precision, column["type"].scale) == (7, 4)

    invoice = _invoice(user, project, test_client, tax_rate=Decimal("20"), tax2_rate=Decimal("8.875"))
    db.session.commit()
    db.session.expire(invoice, ["tax_rate", "tax2_rate"])
    assert str(invoice.tax_rate) == "20.00"
    assert str(invoice.tax2_rate) == "8.875"


def test_api_boolean_tax_fields_accept_only_true_false_1_0(client, tax_api_token, admin_user, project):
    headers = _auth_headers(tax_api_token)
    cl = _client(project)
    payload = {
        "project_id": project.id,
        "client_id": cl.id,
        "client_name": cl.name,
        "due_date": (date.today() + timedelta(days=14)).isoformat(),
        "tax_rate": 5,
        "tax2_rate": 10,
        "tax2_compound": "false",
    }
    resp = client.post("/api/v1/invoices", headers=headers, json=payload)
    assert resp.status_code == 201, resp.get_json()
    invoice_id = resp.get_json()["invoice"]["id"]
    assert resp.get_json()["invoice"]["tax2_compound"] is False

    resp = client.patch(f"/api/v1/invoices/{invoice_id}", headers=headers, json={"tax2_compound": "0"})
    assert resp.status_code == 200
    assert resp.get_json()["invoice"]["tax2_compound"] is False
    resp = client.patch(f"/api/v1/invoices/{invoice_id}", headers=headers, json={"tax2_compound": "yes"})
    assert resp.status_code == 400
    assert "tax2_compound" in resp.get_json()["message"]

    recurring_payload = {
        "name": "Bool recurring",
        "project_id": project.id,
        "client_id": cl.id,
        "client_name": cl.name,
        "frequency": "monthly",
        "next_run_date": date.today().isoformat(),
        "tax2_compound": "0",
    }
    resp = client.post("/api/v1/recurring-invoices", headers=headers, json=recurring_payload)
    assert resp.status_code == 201, resp.get_json()
    ri_id = resp.get_json()["recurring_invoice"]["id"]
    assert resp.get_json()["recurring_invoice"]["tax2_compound"] is False
    resp = client.patch(f"/api/v1/recurring-invoices/{ri_id}", headers=headers, json={"tax2_compound": "true"})
    assert resp.status_code == 200
    assert resp.get_json()["recurring_invoice"]["tax2_compound"] is True
    resp = client.patch(f"/api/v1/recurring-invoices/{ri_id}", headers=headers, json={"tax2_compound": "false"})
    assert resp.status_code == 200
    assert resp.get_json()["recurring_invoice"]["tax2_compound"] is False
    resp = client.patch(f"/api/v1/recurring-invoices/{ri_id}", headers=headers, json={"tax2_compound": "maybe"})
    assert resp.status_code == 400
    assert "tax2_compound" in resp.get_json()["message"]

    resp = client.put(
        f"/api/v1/invoices/{invoice_id}/items",
        headers=headers,
        json={"items": [{"description": "Line", "quantity": 1, "unit_price": 100, "tax2_applies": "0"}]},
    )
    assert resp.status_code == 200, resp.get_json()
    assert resp.get_json()["invoice"]["items"][0]["tax2_applies"] is False
    resp = client.put(
        f"/api/v1/invoices/{invoice_id}/items",
        headers=headers,
        json={"items": [{"description": "Line", "quantity": 1, "unit_price": 100, "tax2_applies": "maybe"}]},
    )
    assert resp.status_code == 400
    assert "tax2_applies" in resp.get_json()["message"]

    cn_resp = client.post("/api/v1/credit-notes", headers=headers, json={"invoice_id": invoice_id, "amount": 10})
    assert cn_resp.status_code == 201, cn_resp.get_json()
    cn_id = cn_resp.get_json()["credit_note"]["id"]
    resp = client.patch(f"/api/v1/credit-notes/{cn_id}", headers=headers, json={"tax2_compound": "false"})
    assert resp.status_code == 200
    assert resp.get_json()["credit_note"]["tax2_compound"] is False
    resp = client.patch(f"/api/v1/credit-notes/{cn_id}", headers=headers, json={"tax2_compound": 2})
    assert resp.status_code == 400
    assert "tax2_compound" in resp.get_json()["message"]


def test_patch_unchanged_tax_value_does_not_recalculate_issued_bill(client, tax_api_token, admin_user, project):
    cl = _client(project)
    invoice = _invoice(
        admin_user,
        project,
        cl,
        tax_rate=Decimal("20"),
        status="sent",
        subtotal=Decimal("100.00"),
        tax_amount=Decimal("13.37"),
        total_amount=Decimal("113.37"),
    )
    _item(invoice, "Work", Decimal("1"), Decimal("100.00"))
    db.session.commit()
    headers = _auth_headers(tax_api_token)

    resp = client.patch(f"/api/v1/invoices/{invoice.id}", headers=headers, json={"tax2_compound": False})
    assert resp.status_code == 200
    db.session.refresh(invoice)
    assert invoice.tax_amount == Decimal("13.37")
    assert invoice.total_amount == Decimal("113.37")

    resp = client.patch(f"/api/v1/invoices/{invoice.id}", headers=headers, json={"tax_rate": "20.0000"})
    assert resp.status_code == 200
    db.session.refresh(invoice)
    assert invoice.tax_amount == Decimal("13.37")

    resp = client.patch(f"/api/v1/invoices/{invoice.id}", headers=headers, json={"tax_rate": "18"})
    assert resp.status_code == 200
    db.session.refresh(invoice)
    assert invoice.tax_amount == Decimal("18.00")


@pytest.mark.parametrize("bad_rate", ["101", "abc"])
def test_put_items_invalid_tax_rate_changes_nothing(client, tax_api_token, admin_user, project, bad_rate):
    cl = _client(project)
    invoice = _invoice(admin_user, project, cl, tax_rate=Decimal("5"), status="draft")
    original = _item(invoice, "Original", Decimal("1"), Decimal("100.00"))
    db.session.commit()
    headers = _auth_headers(tax_api_token)

    resp = client.put(
        f"/api/v1/invoices/{invoice.id}/items",
        headers=headers,
        json={"items": [{"description": "Bad", "quantity": 1, "unit_price": 200, "tax_rate": bad_rate}]},
    )
    assert resp.status_code == 400
    assert "tax" in resp.get_json()["message"].lower()
    db.session.expire_all()
    items = Invoice.query.get(invoice.id).items.all()
    assert [(item.id, item.description, item.quantity, item.unit_price) for item in items] == [
        (original.id, "Original", Decimal("1.00"), Decimal("100.00"))
    ]


def test_rebuild_lines_keeps_second_tax_exclusions_and_total(app, user, project, test_client):
    from app.services.invoice_time_service import InvoiceTimeService

    invoice = _invoice(
        user,
        project,
        test_client,
        tax_rate=Decimal("5"),
        tax2_rate=Decimal("10"),
        tax2_compound=True,
    )
    first = _entry(user, project, datetime(2026, 3, 1, 9, 0))
    second = _entry(user, project, datetime(2026, 3, 2, 9, 0))
    db.session.commit()
    service = InvoiceTimeService()
    service.add_entries(invoice, [first, second], layout="detailed")
    db.session.commit()
    lines = sorted(invoice.items.all(), key=lambda item: item.position)
    by_entry = {int(item.time_entry_ids): item for item in lines}
    by_entry[first.id].tax2_applies = False
    db.session.commit()
    before_total = sum((item.total_amount for item in lines), Decimal("0"))

    service.rebuild_lines(invoice, layout="task")
    db.session.commit()

    lines = sorted(invoice.items.all(), key=lambda item: item.position)
    assert len(lines) == 2
    assert sum((item.total_amount for item in lines), Decimal("0")) == before_total
    marked = {int(item.time_entry_ids): item.tax2_applies for item in lines}
    assert marked[first.id] is False
    assert marked[second.id] is True
    assert invoice.tax2_amount == Decimal("7.88")


def test_recollect_keeps_second_tax_exclusions_and_total(app, user, project, test_client):
    from app.services.invoice_step_one_service import (
        BillingPeriod,
        InvoiceStepOneService,
        StepOneSelection,
    )
    from app.services.invoice_time_service import InvoiceTimeService

    invoice = _invoice(
        user,
        project,
        test_client,
        tax_rate=Decimal("5"),
        tax2_rate=Decimal("10"),
        tax2_compound=True,
        period_start=date(2026, 3, 1),
        period_end=date(2026, 3, 31),
    )
    first = _entry(user, project, datetime(2026, 3, 1, 9, 0))
    second = _entry(user, project, datetime(2026, 3, 2, 9, 0))
    db.session.commit()
    service = InvoiceTimeService()
    service.add_entries(invoice, [first, second], layout="detailed")
    db.session.commit()
    lines = sorted(invoice.items.all(), key=lambda item: item.position)
    by_entry = {int(item.time_entry_ids): item for item in lines}
    by_entry[first.id].tax2_applies = False
    db.session.commit()
    before_total = sum((item.total_amount for item in lines), Decimal("0"))
    selection = StepOneSelection(
        client=test_client,
        project_ids=[project.id],
        period=BillingPeriod("custom", date(2026, 3, 1), date(2026, 3, 31)),
        layout="task",
        template="{task}",
        invoice=invoice,
        primary_project_id=project.id,
    )

    InvoiceStepOneService().recollect(invoice, selection, [project], user.id)
    db.session.commit()

    lines = sorted(invoice.items.all(), key=lambda item: item.position)
    assert len(lines) == 2
    assert sum((item.total_amount for item in lines), Decimal("0")) == before_total
    marked = {int(item.time_entry_ids): item.tax2_applies for item in lines}
    assert marked[first.id] is False
    assert marked[second.id] is True
    assert invoice.tax2_amount == Decimal("7.88")


def test_credit_note_tax_parts_group_rates_and_add_up(app, user, project, test_client, monkeypatch):
    from app.services.credit_note_service import CreditNoteService

    invoice = _invoice(
        user,
        project,
        test_client,
        tax_rate=Decimal("5"),
        tax2_rate=Decimal("10"),
        tax2_compound=True,
        status="sent",
    )
    _item(invoice, "Both", Decimal("1"), Decimal("100.00"), tax_rate=Decimal("5"))
    _item(invoice, "First only", Decimal("1"), Decimal("100.00"), tax_rate=Decimal("8.875"), tax2_applies=False)
    db.session.commit()
    invoice.calculate_totals()
    db.session.commit()
    cn = CreditNoteService.create_full_credit(invoice, user.id, auto_issue=False)

    lines = cn.tax_lines()
    first = [line for line in lines if line["kind"] == "first"]
    second = [line for line in lines if line["kind"] == "second"]
    assert sorted((line["rate"], line["taxable"], line["amount"]) for line in first) == [
        (Decimal("5.0000"), Decimal("100.00"), Decimal("5.00")),
        (Decimal("8.875"), Decimal("100.00"), Decimal("8.88")),
    ]
    assert len(second) == 1
    assert second[0]["taxable"] == Decimal("105.00")
    assert second[0]["amount"] == Decimal("10.50")
    assert sum((line["amount"] for line in lines), Decimal("0.00")) == cn.tax_amount

    from app.routes.credit_notes import _credit_note_tax_lines

    assert _credit_note_tax_lines(cn) == lines

    rounding_invoice = _invoice(user, project, test_client, tax_rate=Decimal("0"), status="sent")
    _item(rounding_invoice, "A", Decimal("1"), Decimal("10.00"), tax_rate=Decimal("5.5555"))
    _item(rounding_invoice, "B", Decimal("1"), Decimal("10.00"), tax_rate=Decimal("6.6666"))
    db.session.commit()
    rounding_invoice.calculate_totals()
    db.session.commit()
    rounding_cn = CreditNoteService.create_full_credit(rounding_invoice, user.id, auto_issue=False)
    assert sum((line["amount"] for line in rounding_cn.tax_lines()), Decimal("0.00")) == rounding_cn.tax_amount

    paragraphs = []

    class DummyDoc:
        def __init__(self, *args, **kwargs):
            pass

        def build(self, story):
            return None

    def capture_paragraph(text, style):
        paragraphs.append(text)
        return SimpleNamespace()

    import app.utils.credit_note_pdf as credit_note_pdf

    monkeypatch.setattr(credit_note_pdf, "SimpleDocTemplate", DummyDoc)
    monkeypatch.setattr(credit_note_pdf, "Paragraph", capture_paragraph)
    credit_note_pdf.generate_credit_note_pdf(cn)
    pdf_text = " ".join(paragraphs)
    assert "Tax (5%)" in pdf_text
    assert "Tax (8.875%)" in pdf_text
    assert "Second tax (10%)" in pdf_text


def test_parse_tax_rate_accepts_decimal_comma_and_rejects_mixed_separators():
    from app.utils.tax_rates import parse_tax_rate

    assert parse_tax_rate("8,875") == Decimal("8.8750")
    with pytest.raises(ValueError):
        parse_tax_rate("1,234.5")
    with pytest.raises(ValueError):
        parse_tax_rate("1,2,3")


def test_dexxter_writes_rate_decimals_and_refuses_second_tax():
    from app.utils.dexxter_export import manifest_row_for_invoice

    base = dict(
        id=1,
        invoice_number="INV-1",
        issue_date=date(2026, 1, 1),
        client_name="Client",
        currency_code="EUR",
        subtotal=Decimal("100.00"),
        tax_amount=Decimal("8.88"),
        total_amount=Decimal("108.88"),
        status="sent",
        client=None,
        buyer_snapshot=None,
    )
    assert manifest_row_for_invoice(SimpleNamespace(**base, tax_rate=Decimal("8.875")))["tax_rate"] == "8.875"
    assert manifest_row_for_invoice(SimpleNamespace(**base, tax_rate=Decimal("5")))["tax_rate"] == "5.00"
    assert manifest_row_for_invoice(SimpleNamespace(**base, tax_rate=Decimal("8.8755")))["tax_rate"] == "8.8755"

    with pytest.raises(ValueError, match="Electronic invoices cannot include a second tax"):
        manifest_row_for_invoice(
            SimpleNamespace(**base, tax_rate=Decimal("5"), tax2_rate=Decimal("10"), tax2_amount=Decimal("10.00"))
        )
