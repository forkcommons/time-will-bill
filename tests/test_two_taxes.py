"""Tests for four-decimal tax rates and the second bill tax."""

from __future__ import annotations

import importlib.util
import io
import os
import tempfile
import uuid
from datetime import date, timedelta
from decimal import Decimal
from pathlib import Path
from types import SimpleNamespace

import pytest
import sqlalchemy as sa
from alembic.migration import MigrationContext
from alembic.operations import Operations

from app import db
from app.models import Invoice, InvoiceItem, RecurringInvoice, Settings
from app.utils.tax_rates import format_tax_rate, parse_tax_rate


def _invoice(user, project, client, **kwargs) -> Invoice:
    inv = Invoice(
        invoice_number=f"INV-TAX-{uuid.uuid4().hex[:10]}",
        project_id=project.id,
        client_name=client.name,
        due_date=date.today() + timedelta(days=30),
        created_by=user.id,
        client_id=client.id,
        **kwargs,
    )
    db.session.add(inv)
    db.session.flush()
    return inv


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


# ---------------------------------------------------------------------------
# Tax rate parsing and formatting
# ---------------------------------------------------------------------------


def test_parse_and_format_tax_rate():
    assert parse_tax_rate("8.875") == Decimal("8.8750")
    assert parse_tax_rate("8.87505") == Decimal("8.8751")  # half up
    assert parse_tax_rate(5) == Decimal("5.0000")
    assert parse_tax_rate("0") == Decimal("0.0000")
    assert format_tax_rate(Decimal("8.8750")) == "8.875"
    assert format_tax_rate(Decimal("5")) == "5"
    assert format_tax_rate(Decimal("0")) == "0"
    assert format_tax_rate(Decimal("8.8755")) == "8.8755"

    for bad in ("-1", "-0.0001", "100.0001", "abc", "", None):
        with pytest.raises(ValueError):
            parse_tax_rate(bad)


# ---------------------------------------------------------------------------
# Calculation
# ---------------------------------------------------------------------------


def test_four_decimal_rate_rounds_half_up_once(app, user, project, test_client):
    inv = _invoice(user, project, test_client, tax_rate=Decimal("8.875"))
    _item(inv, "Work", Decimal("1"), Decimal("1234.56"))
    db.session.commit()

    inv.calculate_totals()

    assert inv.subtotal == Decimal("1234.56")
    assert inv.tax_amount == Decimal("109.57")
    assert inv.tax2_amount == Decimal("0.00")
    assert inv.total_amount == Decimal("1344.13")


def test_simple_and_compound_second_tax(app, user, project, test_client):
    simple = _invoice(user, project, test_client, tax_rate=Decimal("5"), tax2_rate=Decimal("10"), tax2_compound=False)
    _item(simple, "Work", Decimal("1"), Decimal("100.00"))
    simple.calculate_totals()
    assert simple.tax_amount == Decimal("15.00")
    assert simple.tax2_amount == Decimal("10.00")
    assert simple.first_tax_amount == Decimal("5.00")
    assert simple.total_amount == Decimal("115.00")

    compound = _invoice(user, project, test_client, tax_rate=Decimal("5"), tax2_rate=Decimal("10"), tax2_compound=True)
    _item(compound, "Work", Decimal("1"), Decimal("100.00"))
    compound.calculate_totals()
    assert compound.tax_amount == Decimal("15.50")
    assert compound.tax2_amount == Decimal("10.50")
    assert compound.first_tax_amount == Decimal("5.00")
    assert compound.total_amount == Decimal("115.50")


def test_discount_with_line_without_tax_and_line_without_second_tax(app, user, project, test_client):
    inv = _invoice(
        user,
        project,
        test_client,
        tax_rate=Decimal("5"),
        tax2_rate=Decimal("10"),
        tax2_compound=False,
        discount_percent=Decimal("10"),
    )
    _item(inv, "Both taxes", Decimal("1"), Decimal("100.00"))
    _item(inv, "No first tax", Decimal("1"), Decimal("100.00"), tax_rate=Decimal("0"))
    _item(inv, "No second tax", Decimal("1"), Decimal("100.00"), tax2_applies=False)
    db.session.commit()

    inv.calculate_totals()

    # 300 - 10% = 270. First tax: 5% on 90 + 90 = 9.00.
    # Second tax (simple) only on the first two lines: 10% on 90 + 90 = 18.00.
    assert inv.subtotal == Decimal("270.00")
    assert inv.first_tax_amount == Decimal("9.00")
    assert inv.tax2_amount == Decimal("18.00")
    assert inv.tax_amount == Decimal("27.00")
    assert inv.total_amount == Decimal("297.00")

    inv.tax2_compound = True
    inv.calculate_totals()

    # Compound adds the first tax of the same lines (the "Both taxes" line: 5% of 90 = 4.50).
    # (180 + 4.50) * 10% = 18.45, total tax 9.00 + 18.45 = 27.45.
    assert inv.first_tax_amount == Decimal("9.00")
    assert inv.tax2_amount == Decimal("18.45")
    assert inv.tax_amount == Decimal("27.45")
    assert inv.total_amount == Decimal("297.45")


def test_negative_line_and_zero_rate(app, user, project, test_client):
    inv = _invoice(user, project, test_client, tax_rate=Decimal("10"), tax2_rate=Decimal("5"), tax2_compound=False)
    _item(inv, "Credit", Decimal("1"), Decimal("-100.00"))
    _item(inv, "Free", Decimal("1"), Decimal("50.00"), tax_rate=Decimal("0"), tax2_applies=False)
    db.session.commit()

    inv.calculate_totals()

    # -100 * 10% = -10.00; -100 * 5% = -5.00; the 0% line adds nothing to either tax.
    assert inv.subtotal == Decimal("-50.00")
    assert inv.first_tax_amount == Decimal("-10.00")
    assert inv.tax2_amount == Decimal("-5.00")
    assert inv.tax_amount == Decimal("-15.00")
    assert inv.total_amount == Decimal("-65.00")

    inv.tax2_compound = True
    inv.calculate_totals()
    # Compound second tax: (-100 + -10) * 5% = -5.50.
    assert inv.tax2_amount == Decimal("-5.50")
    assert inv.tax_amount == Decimal("-15.50")


def test_tax_lines_add_up_to_total_tax(app, user, project, test_client):
    inv = _invoice(
        user,
        project,
        test_client,
        tax_rate=Decimal("8.875"),
        tax2_rate=Decimal("3.3333"),
        tax2_compound=True,
        discount_amount=Decimal("7.77"),
    )
    _item(inv, "A", Decimal("1"), Decimal("33.33"))
    _item(inv, "B", Decimal("1"), Decimal("66.67"), tax_rate=Decimal("5.5555"))
    _item(inv, "C", Decimal("1"), Decimal("10.00"), tax_rate=Decimal("0"))
    db.session.commit()

    inv.calculate_totals()

    assert inv.tax_amount == inv.first_tax_amount + inv.tax2_amount
    lines = inv.tax_lines()
    assert lines, "tax_lines() must not be empty"
    assert set(lines[0]) == {"kind", "rate", "compound", "taxable", "amount"}
    assert all(isinstance(line["rate"], Decimal) for line in lines)
    assert all(isinstance(line["taxable"], Decimal) for line in lines)
    assert all(isinstance(line["amount"], Decimal) for line in lines)
    assert lines[-1]["kind"] == "second"
    assert lines[-1]["compound"] is True
    assert lines[-1]["rate"] == Decimal("3.3333")
    assert sum((line["amount"] for line in lines), Decimal("0.00")) == inv.tax_amount

    breakdown = inv.tax_breakdown()
    assert set(breakdown[0]) == {"category", "rate", "taxable", "tax"}
    assert sum((Decimal(str(group["tax"])) for group in breakdown), Decimal("0.00")) == inv.first_tax_amount


def test_old_one_tax_bill_keeps_stored_cents(app, user, project, test_client):
    inv = _invoice(user, project, test_client, tax_rate=Decimal("20"), status="sent")
    _item(inv, "Work", Decimal("1"), Decimal("100.00"))
    db.session.commit()

    # Simulate an old bill with stored amounts; a plain update must not recalculate them.
    inv.subtotal = Decimal("100.00")
    inv.tax_amount = Decimal("13.37")
    inv.tax2_rate = None
    inv.tax2_amount = Decimal("0.00")
    inv.total_amount = Decimal("113.37")
    db.session.commit()

    from app.services import InvoiceService

    result = InvoiceService().update_invoice(inv.id, user.id, notes="Updated note")
    assert result["success"] is True
    db.session.refresh(inv)
    assert inv.tax_amount == Decimal("13.37")
    assert inv.tax2_amount == Decimal("0.00")
    assert inv.total_amount == Decimal("113.37")

    assert inv.first_tax_amount == Decimal("13.37")
    tax_lines = inv.tax_lines()
    assert [line["kind"] for line in tax_lines] == ["first"]
    assert tax_lines[0]["amount"] == Decimal("13.37")
    assert sum((line["amount"] for line in tax_lines), Decimal("0.00")) == inv.tax_amount
    breakdown = inv.tax_breakdown()
    assert len(breakdown) == 1
    assert breakdown[0]["category"] == "S"
    assert breakdown[0]["rate"] == 20.0
    assert breakdown[0]["taxable"] == 100.0
    assert breakdown[0]["tax"] == 13.37


# ---------------------------------------------------------------------------
# Copies, corrections, recurring bills and credit notes
# ---------------------------------------------------------------------------


def test_correction_reissue_keeps_both_taxes_and_line_marks(app, user, project, test_client):
    from app.services.invoice_correction_service import InvoiceCorrectionService

    inv = _invoice(
        user,
        project,
        test_client,
        tax_rate=Decimal("5"),
        tax2_rate=Decimal("10"),
        tax2_compound=True,
    )
    _item(inv, "Both", Decimal("1"), Decimal("100.00"))
    _item(inv, "First only", Decimal("1"), Decimal("50.00"), tax2_applies=False)
    db.session.commit()
    inv.calculate_totals()
    inv.status = "sent"
    db.session.commit()

    draft = InvoiceCorrectionService().reissue(inv, "Corrected", user.id)
    db.session.commit()

    assert draft.tax_rate == Decimal("5.0000")
    assert draft.tax2_rate == Decimal("10.0000")
    assert draft.tax2_compound is True
    assert draft.tax2_amount == Decimal("10.50")
    assert draft.tax_amount == Decimal("18.00")  # 7.50 first tax + 10.50 second tax
    draft_items = sorted(draft.items.all(), key=lambda item: item.position)
    assert [item.tax2_applies for item in draft_items] == [True, False]


def test_recurring_bill_keeps_both_taxes(app, user, project, test_client):
    from app.services.recurring_invoice_service import RecurringInvoiceService

    recurring = RecurringInvoice(
        name="Two tax retainer",
        project_id=project.id,
        client_id=test_client.id,
        frequency="monthly",
        next_run_date=date.today(),
        created_by=user.id,
        client_name=test_client.name,
        tax_rate=Decimal("5"),
        tax2_rate=Decimal("10"),
        tax2_compound=True,
        auto_include_time_entries=False,
    )
    db.session.add(recurring)
    db.session.commit()

    invoice = RecurringInvoiceService().generate_invoice(recurring, force=True)
    assert invoice is not None
    assert invoice.tax_rate == Decimal("5.0000")
    assert invoice.tax2_rate == Decimal("10.0000")
    assert invoice.tax2_compound is True
    assert invoice.tax2_amount == Decimal("0.00")


def test_credit_note_keeps_taxes_and_credits_the_right_part(app, user, project, test_client):
    from app.services.credit_note_service import CreditNoteService

    inv = _invoice(
        user,
        project,
        test_client,
        tax_rate=Decimal("5"),
        tax2_rate=Decimal("10"),
        tax2_compound=True,
        status="sent",
    )
    both = _item(inv, "Both", Decimal("2"), Decimal("100.00"))
    _item(inv, "First only", Decimal("1"), Decimal("50.00"), tax2_applies=False)
    db.session.commit()
    inv.calculate_totals()
    db.session.commit()

    assert inv.subtotal == Decimal("250.00")
    assert inv.first_tax_amount == Decimal("12.50")
    assert inv.tax2_amount == Decimal("21.00")  # (200 + 10.00) * 10%
    assert inv.tax_amount == Decimal("33.50")

    partial = CreditNoteService.create_partial_credit(
        inv, user.id, [{"invoice_item_id": both.id, "quantity": Decimal("1")}], auto_issue=False
    )
    assert partial.tax_rate == Decimal("5.0000")
    assert partial.tax2_rate == Decimal("10.0000")
    assert partial.tax2_compound is True
    assert partial.subtotal == Decimal("100.00")
    assert partial.first_tax_amount == Decimal("5.00")
    assert partial.tax2_amount == Decimal("10.50")  # (100 + 5.00) * 10%
    assert partial.tax_amount == Decimal("15.50")
    partial_items = partial.items.all()
    assert len(partial_items) == 1
    assert partial_items[0].tax2_applies is True

    full = CreditNoteService.create_full_credit(inv, user.id, auto_issue=False)
    assert full.tax2_compound is True
    assert full.first_tax_amount == Decimal("12.50")
    assert full.tax2_amount == Decimal("21.00")
    assert full.tax_amount == Decimal("33.50")
    full_items = sorted(full.items.all(), key=lambda item: item.position)
    assert [item.tax2_applies for item in full_items] == [True, False]


# ---------------------------------------------------------------------------
# Electronic invoice writers
# ---------------------------------------------------------------------------


def _cii_invoice(**kwargs):
    item = SimpleNamespace(
        description="Consulting",
        quantity=Decimal("1"),
        unit_price=Decimal("100.00"),
        total_amount=Decimal("100.00"),
    )
    base = dict(
        id=1,
        invoice_number="INV-CII-TAX-1",
        issue_date=date(2026, 1, 15),
        due_date=date(2026, 2, 14),
        currency_code="EUR",
        subtotal=Decimal("100.00"),
        tax_rate=Decimal("8.875"),
        tax_amount=Decimal("8.88"),
        total_amount=Decimal("108.88"),
        amount_paid=Decimal("0"),
        notes=None,
        buyer_reference=None,
        vat_category=None,
        vat_exemption_reason=None,
        vat_exemption_code=None,
        project=None,
        client=None,
        client_name="Buyer Inc",
        client_email=None,
        client_address=None,
        items=[item],
        expenses=[],
        extra_goods=[],
        discount_percent=Decimal("0"),
        discount_amount=Decimal("0"),
    )
    base.update(kwargs)
    return SimpleNamespace(**base)


def _cii_seller():
    from app.utils.cii_invoice import CIIParty

    return CIIParty(
        name="Seller GmbH",
        tax_id="DE123456789",
        address_line="Hauptstr. 1",
        street="Hauptstr. 1",
        city="Berlin",
        postcode="10115",
        country_code="DE",
        email="seller@example.de",
        phone="+49 30 12345",
        endpoint_id="9930:DE123456789",
        endpoint_scheme_id="9930",
    )


def _cii_buyer():
    from app.utils.cii_invoice import CIIParty

    return CIIParty(
        name="Buyer BV",
        tax_id="NL123456789B01",
        address_line="Keizersgracht 1",
        city="Amsterdam",
        postcode="1015 AA",
        country_code="NL",
    )


def test_cii_writer_refuses_second_tax_and_writes_four_decimals():
    from app.utils.cii_invoice import build_cii_invoice_xml

    with pytest.raises(ValueError, match="second tax"):
        build_cii_invoice_xml(
            _cii_invoice(tax2_rate=Decimal("10"), tax2_amount=Decimal("10.00")),
            _cii_seller(),
            _cii_buyer(),
        )

    xml, _ = build_cii_invoice_xml(_cii_invoice(), _cii_seller(), _cii_buyer())
    assert ">8.875<" in xml
    assert "RateApplicablePercent>8.875<" in xml


def test_peppol_writer_refuses_second_tax_and_writes_four_decimals():
    from app.integrations.peppol import PeppolParty, build_peppol_ubl_invoice_xml

    party = PeppolParty(endpoint_id="123", endpoint_scheme_id="0088", name="Party")
    item = SimpleNamespace(
        description="Consulting",
        quantity=Decimal("1"),
        unit_price=Decimal("100.00"),
        total_amount=Decimal("100.00"),
    )
    base = dict(
        id=1,
        invoice_number="INV-PEPPOL-TAX-1",
        issue_date=date(2026, 1, 15),
        due_date=date(2026, 2, 14),
        currency_code="EUR",
        subtotal=Decimal("100.00"),
        tax_rate=Decimal("8.875"),
        tax_amount=Decimal("8.88"),
        total_amount=Decimal("108.88"),
        amount_paid=Decimal("0"),
        notes=None,
        buyer_reference=None,
        client_name="Buyer",
        items=[item],
        expenses=[],
        extra_goods=[],
    )
    with pytest.raises(ValueError, match="second tax"):
        build_peppol_ubl_invoice_xml(
            invoice=SimpleNamespace(**base, tax2_rate=Decimal("10"), tax2_amount=Decimal("10.00")),
            supplier=party,
            customer=party,
        )

    xml, _ = build_peppol_ubl_invoice_xml(invoice=SimpleNamespace(**base), supplier=party, customer=party)
    assert ">8.875<" in xml


def _xr_settings():
    return SimpleNamespace(
        company_name="Acme GmbH",
        company_street="Musterstrasse 1",
        company_postcode="10115",
        company_city="Berlin",
        company_country="DE",
        company_tax_id="DE123456789",
        company_phone="+49 30 123456",
        company_email="billing@acme.de",
        company_iban="DE89370400440532013000",
        company_bic="COBADEFFXXX",
        company_address="Musterstrasse 1, Berlin",
        peppol_sender_endpoint_id="",
        peppol_sender_scheme_id="",
        peppol_sender_country="DE",
        invoice_terms="Pay within 30 days.",
    )


def _xr_client():
    client = SimpleNamespace(
        name="Behoerde",
        street="Amtstrasse 2",
        postcode="80331",
        city="Muenchen",
        country="DE",
        vat_id="DE987654321",
        address="Amtstrasse 2",
        email="einkauf@behoerde.de",
        phone="+49 89 123456",
        leitweg_id="993-470090002-90",
    )
    client.get_custom_field = lambda key, default="": default
    return client


def _xr_invoice(**kwargs):
    item = SimpleNamespace(
        description="Beratung",
        quantity=Decimal("1"),
        unit_price=Decimal("100.00"),
        total_amount=Decimal("100.00"),
    )
    base = dict(
        id=1,
        invoice_number="INV-XR-TAX-1",
        issue_date=date(2026, 1, 15),
        due_date=date(2026, 2, 14),
        currency_code="EUR",
        subtotal=Decimal("100.00"),
        tax_rate=Decimal("8.875"),
        tax_amount=Decimal("8.88"),
        total_amount=Decimal("108.88"),
        buyer_reference=None,
        notes=None,
        items=[item],
        expenses=[],
        extra_goods=[],
        client_name="Behoerde",
        amount_paid=Decimal("0"),
        discount_percent=Decimal("0"),
        discount_amount=Decimal("0"),
    )
    base.update(kwargs)
    return SimpleNamespace(**base)


def test_xrechnung_writer_refuses_second_tax_and_writes_four_decimals():
    from app.utils.xrechnung import build_xrechnung_ubl_invoice_xml

    with pytest.raises(ValueError, match="second tax"):
        build_xrechnung_ubl_invoice_xml(
            _xr_invoice(tax2_rate=Decimal("10"), tax2_amount=Decimal("10.00")),
            _xr_settings(),
            _xr_client(),
        )

    xml, _ = build_xrechnung_ubl_invoice_xml(_xr_invoice(), _xr_settings(), _xr_client())
    assert ">8.875<" in xml


def _fp_settings():
    return SimpleNamespace(
        company_name="Acme Srl",
        company_street="Via Roma 1",
        company_postcode="20121",
        company_city="Milano",
        company_country="IT",
        company_provincia="MI",
        company_tax_id="IT01234567890",
        company_codice_fiscale="01234567890",
        company_regime_fiscale="RF01",
        company_iban="IT60X0542811101000000123456",
        company_bic="BPMOIT22XXX",
        company_address="Via Roma 1, Milano",
        company_email="billing@acme.it",
        company_phone="+39 02 123456",
        sdi_transmitter_id="",
        invoices_default_vat_category="S",
        invoices_default_vat_exemption_reason="",
        invoices_default_vat_exemption_code="",
    )


def _fp_client():
    return SimpleNamespace(
        name="Cliente Spa",
        street="Corso Italia 10",
        postcode="00187",
        city="Roma",
        country="IT",
        provincia="RM",
        vat_id="IT09876543210",
        codice_fiscale="09876543210",
        sdi_codice_destinatario="ABC1234",
        pec_email="",
        codice_destinatario="",
    )


def _fp_invoice(**kwargs):
    item = SimpleNamespace(
        description="Consulenza",
        quantity=Decimal("1"),
        unit_price=Decimal("100.00"),
        total_amount=Decimal("100.00"),
        tax_rate=None,
        discount_percent=None,
        discount_amount=None,
    )
    base = dict(
        id=42,
        invoice_number="FT-2026-1",
        issue_date=date(2026, 1, 15),
        due_date=date(2026, 2, 14),
        currency_code="EUR",
        subtotal=Decimal("100.00"),
        tax_rate=Decimal("8.875"),
        tax_amount=Decimal("8.88"),
        total_amount=Decimal("108.88"),
        notes=None,
        items=[item],
        expenses=[],
        extra_goods=[],
        client_name="Cliente Spa",
        vat_category=None,
        vat_exemption_code=None,
        vat_exemption_reason=None,
        cig=None,
        cup=None,
    )
    base.update(kwargs)
    return SimpleNamespace(**base)


def test_fatturapa_writer_refuses_second_tax_and_writes_four_decimals():
    from app.utils.fatturapa import build_fatturapa_xml

    with pytest.raises(ValueError, match="second tax"):
        build_fatturapa_xml(
            _fp_invoice(tax2_rate=Decimal("10"), tax2_amount=Decimal("10.00")),
            _fp_settings(),
            _fp_client(),
            "00001",
        )

    xml, _filename, _sha = build_fatturapa_xml(_fp_invoice(), _fp_settings(), _fp_client(), "00001")
    assert "<AliquotaIVA>8.875</AliquotaIVA>" in xml


def _minimal_pdf_bytes():
    import pikepdf

    pdf = pikepdf.Pdf.new()
    pdf.add_blank_page(page_size=(595, 842))
    buf = io.BytesIO()
    pdf.save(buf)
    pdf.close()
    return buf.getvalue()


def test_zugferd_refuses_second_tax_and_writes_four_decimals():
    pikepdf = pytest.importorskip("pikepdf")
    from app.utils.zugferd import FACTURX_EMBEDDED_FILENAME, embed_zugferd_xml_in_pdf

    settings = SimpleNamespace(
        company_name="Test Company",
        company_street="Street 1",
        company_postcode="10115",
        company_city="Berlin",
        company_country="DE",
        company_tax_id="DE123456789",
        company_email="billing@example.de",
        company_phone="+49 30 12345",
        company_iban=None,
        company_bic=None,
        peppol_sender_endpoint_id="",
        peppol_sender_scheme_id="",
        peppol_sender_country="DE",
        invoices_default_vat_category="S",
        invoices_default_vat_exemption_reason="",
        invoices_default_vat_exemption_code="",
    )
    pdf_bytes = _minimal_pdf_bytes()

    out, err = embed_zugferd_xml_in_pdf(
        pdf_bytes,
        _cii_invoice(tax2_rate=Decimal("10"), tax2_amount=Decimal("10.00")),
        settings,
    )
    assert out == pdf_bytes
    assert err is not None and "second tax" in err

    out, err = embed_zugferd_xml_in_pdf(pdf_bytes, _cii_invoice(), settings)
    assert err is None
    assert len(out) > len(pdf_bytes)
    with pikepdf.open(io.BytesIO(out)) as pdf:
        xml = pdf.attachments[FACTURX_EMBEDDED_FILENAME].get_file().read_bytes().decode("utf-8")
    assert "RateApplicablePercent>8.875<" in xml


# ---------------------------------------------------------------------------
# Migration 237
# ---------------------------------------------------------------------------


MIGRATION_PATH = Path(__file__).resolve().parent.parent / "migrations" / "versions" / "237_two_taxes.py"


def _load_migration():
    spec = importlib.util.spec_from_file_location("migration_237", MIGRATION_PATH)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


def _run_migration(engine, fn):
    with engine.begin() as conn:
        with Operations.context(MigrationContext.configure(conn)):
            fn()


def test_migration_237_widens_rates_adds_columns_and_rounds_on_downgrade():
    path = os.path.join(tempfile.gettempdir(), f"migration_237_{uuid.uuid4().hex}.sqlite")
    engine = sa.create_engine(f"sqlite:///{path}")
    meta = sa.MetaData()
    tables = {
        "invoices": "tax_rate",
        "invoice_items": "tax_rate",
        "quotes": "tax_rate",
        "quote_templates": "default_tax_rate",
        "recurring_invoices": "tax_rate",
        "credit_notes": "tax_rate",
        "credit_note_items": "tax_rate",
        "expenses": "tax_rate",
        "expense_categories": "default_tax_rate",
        "billing_entities": "default_tax_rate",
    }
    for table_name, column_name in tables.items():
        sa.Table(
            table_name,
            meta,
            sa.Column("id", sa.Integer, primary_key=True),
            sa.Column(column_name, sa.Numeric(5, 2), nullable=True),
        )
    meta.create_all(engine)
    with engine.begin() as conn:
        conn.execute(sa.text("INSERT INTO invoices (id, tax_rate) VALUES (1, 8.8750)"))
        conn.execute(sa.text("INSERT INTO invoice_items (id, tax_rate) VALUES (1, 8.8750)"))

    migration = _load_migration()
    try:
        _run_migration(engine, migration.upgrade)
        _run_migration(engine, migration.upgrade)  # idempotent

        inspector = sa.inspect(engine)
        for table_name, column_name in tables.items():
            column = next(c for c in inspector.get_columns(table_name) if c["name"] == column_name)
            assert column["type"].precision == 7
            assert column["type"].scale == 4
        invoice_columns = {c["name"] for c in inspector.get_columns("invoices")}
        assert {"tax2_rate", "tax2_compound", "tax2_amount"} <= invoice_columns
        item_columns = {c["name"] for c in inspector.get_columns("invoice_items")}
        assert "tax2_applies" in item_columns
        recurring_columns = {c["name"] for c in inspector.get_columns("recurring_invoices")}
        assert {"tax2_rate", "tax2_compound"} <= recurring_columns
        credit_columns = {c["name"] for c in inspector.get_columns("credit_notes")}
        assert {"tax2_rate", "tax2_compound", "tax2_amount"} <= credit_columns
        credit_item_columns = {c["name"] for c in inspector.get_columns("credit_note_items")}
        assert "tax2_applies" in credit_item_columns

        with engine.begin() as conn:
            conn.execute(sa.text("INSERT INTO invoice_items (id, tax_rate) VALUES (2, 5.0000)"))
            default_applies = conn.execute(sa.text("SELECT tax2_applies FROM invoice_items WHERE id = 2")).scalar()
        assert bool(default_applies) is True

        _run_migration(engine, migration.downgrade)
        inspector = sa.inspect(engine)
        with engine.begin() as conn:
            rate = conn.execute(sa.text("SELECT tax_rate FROM invoices WHERE id = 1")).scalar()
        assert Decimal(str(rate)) == Decimal("8.88")
        invoice_columns = {c["name"] for c in inspector.get_columns("invoices")}
        assert not ({"tax2_rate", "tax2_compound", "tax2_amount"} & invoice_columns)
        item_columns = {c["name"] for c in inspector.get_columns("invoice_items")}
        assert "tax2_applies" not in item_columns
        column = next(c for c in inspector.get_columns("invoices") if c["name"] == "tax_rate")
        assert column["type"].precision == 5
        assert column["type"].scale == 2
    finally:
        engine.dispose()
        if os.path.exists(path):
            os.remove(path)
