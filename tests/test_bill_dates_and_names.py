"""Bills use the office's day, not the UTC day, and names keep their "&"."""

import io
from datetime import date, datetime
from decimal import Decimal

import pytest
from factories import ClientFactory, InvoiceFactory
from freezegun import freeze_time

from app import db
from app.models import Client, Invoice, Payment
from app.services.invoice_service import InvoiceService
from app.utils.invoice_numbering import allocate_next_invoice_number, default_issue_date
from app.utils.validation import sanitize_input

# 8:30 in the evening on Dec 23 in Denver is already Dec 24 in UTC
EVENING = {"time_to_freeze": "2026-12-24 03:30:00", "tz_offset": -7}
OFFICE_DAY = date(2026, 12, 23)


def test_new_bill_and_its_number_get_the_office_day(app):
    with app.app_context(), freeze_time(**EVENING):
        client = ClientFactory(name="Evening Client")
        db.session.add(client)  # unsaved work in the session must not change the day
        assert default_issue_date() == OFFICE_DAY
        db.session.commit()
        assert "20261223" in allocate_next_invoice_number(Invoice)


def test_copied_bill_gets_the_office_day(app, admin_authenticated_client):
    with app.app_context():
        invoice = InvoiceFactory(issue_date=date(2026, 11, 1), due_date=date(2026, 12, 1))
        db.session.commit()
        first = invoice.id
    with freeze_time(**EVENING):
        admin_authenticated_client.get(f"/invoices/{first}/duplicate")
        admin_authenticated_client.post(f"/invoices/{first}/duplicate")
    with app.app_context():
        copy = Invoice.query.filter(Invoice.id != first).one()
        assert copy.issue_date == OFFICE_DAY


def test_payments_and_overdue_use_the_office_day(app, monkeypatch):
    # freezegun also shifts datetime.now(timezone.utc) by the offset, so give the UTC time by hand
    monkeypatch.setattr("app.models.invoice.utc_now_naive", lambda: datetime(2026, 12, 24, 3, 30))
    with app.app_context(), freeze_time(**EVENING):
        invoice = InvoiceFactory(issue_date=date(2026, 12, 1), due_date=OFFICE_DAY)
        invoice.status = "sent"
        db.session.flush()
        assert not invoice.is_overdue
        assert invoice.days_overdue == 0
        payment = Payment(invoice_id=invoice.id, amount=Decimal("1.00"))
        db.session.add(payment)
        db.session.flush()
        db.session.refresh(payment)
        assert payment.payment_date == OFFICE_DAY
        invoice.record_payment(Decimal("1.00"))
        assert invoice.payment_date == OFFICE_DAY
        other = InvoiceFactory()
        other.status = "sent"
        db.session.commit()
        assert InvoiceService().transition_status(other, "paid")["success"]
        assert other.payment_date == OFFICE_DAY


@pytest.mark.parametrize(
    "typed, saved",
    [
        ("Smith & Jones", "Smith & Jones"),
        ("AT&T", "AT&T"),
        ("Smith &amp; Jones", "Smith & Jones"),
        ("<b>Bold</b> & <script>x</script>", "Bold & x"),
        ("&lt;script&gt;", "&lt;script&gt;"),
        ("&amp;lt;b&amp;gt;", "&lt;b&gt;"),
    ],
)
def test_sanitize_keeps_and_signs_but_no_tags(typed, saved):
    assert sanitize_input(typed) == saved


def test_sanitize_length_counts_what_the_user_typed():
    assert sanitize_input("A&B", max_length=3) == "A&B"


def _pdf_text(data):
    pikepdf = pytest.importorskip("pikepdf")
    words = []
    with pikepdf.open(io.BytesIO(data)) as pdf:
        for page in pdf.pages:
            for operands, operator in pikepdf.parse_content_stream(page):
                if str(operator) == "Tj":
                    words.append(bytes(operands[0]).decode("latin-1"))
                elif str(operator) == "TJ":
                    words.append("".join(bytes(x).decode("latin-1") for x in operands[0] if isinstance(x, pikepdf.String)))
    return " ".join(words)


@pytest.mark.parametrize("name, on_page", [("Smith & Jones", "Smith &amp; Jones"), ("AT&T", "AT&amp;T")])
def test_client_name_with_and_sign_on_page_and_bills(app, admin_authenticated_client, name, on_page):
    from app.utils.pdf_generator import InvoicePDFGenerator
    from app.utils.pdf_generator_fallback import InvoicePDFGeneratorFallback

    admin_authenticated_client.post("/clients/create", data={"name": name})
    with app.app_context():
        client = Client.query.filter(Client.name == name).one()
        page = admin_authenticated_client.get(f"/clients/{client.id}").get_data(as_text=True)
        assert on_page in page
        assert "&amp;amp;" not in page
        invoice = InvoiceFactory(client_id=client.id, client_name=client.name)
        db.session.commit()
        for maker in (InvoicePDFGenerator, InvoicePDFGeneratorFallback):
            pdf = maker(invoice).generate_pdf()
            text = _pdf_text(pdf).replace(" ", "")  # one name can be stored in pieces
            printed = name.replace(" ", "")
            assert printed in text, maker.__name__
            assert printed + ";" not in text
            assert "&amp;" not in text


def test_pdf_paragraph_prints_and_signs_as_typed_and_keeps_markup():
    from reportlab.lib.styles import getSampleStyleSheet

    from app.utils.pdf_paragraph import Paragraph

    style = getSampleStyleSheet()["Normal"]
    for text, printed in (
        ("AT&T", "AT&T"),
        ("A&copy B", "A&copy B"),
        ("a&#abc; b&#c", "a&#abc; b&#c"),
        ("x&#38;y", "x&y"),
        ("<b>R&amp;D</b> & Sons", "R&D & Sons"),
        ("a<br/>b &lt;c&gt;", "ab <c>"),
    ):
        assert Paragraph(text, style).getPlainText(identify=True) == printed
