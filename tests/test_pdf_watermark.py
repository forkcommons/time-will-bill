"""Tests for the optional 'Generated with Time Will Bill' PDF watermark."""

from datetime import date, timedelta
from decimal import Decimal
from types import SimpleNamespace

import pytest
from factories import ClientFactory, ProjectFactory, UserFactory

from app import db
from app.models import Invoice, InvoiceItem, Settings
from app.utils.pdf_watermark import make_page_callback, should_draw_watermark
from app.utils.summary_report_pdf import build_summary_report_pdf
from app.utils.time_entries_pdf import build_time_entries_pdf

# ReportLab compresses page content streams; the clickable link URL is stored
# uncompressed and is a reliable presence marker for the watermark.
WATERMARK_MARKER = b"github.com/forkcommons/time-will-bill"


@pytest.mark.unit
def test_should_draw_watermark_on():
    assert should_draw_watermark(SimpleNamespace(pdf_credit_line=True)) is True


@pytest.mark.unit
def test_should_draw_watermark_off():
    assert should_draw_watermark(SimpleNamespace(pdf_credit_line=False)) is False


@pytest.mark.unit
def test_should_draw_watermark_missing_attr():
    # Missing attribute: off
    assert should_draw_watermark(SimpleNamespace()) is False


@pytest.mark.unit
def test_make_page_callback_calls_existing_then_watermark():
    calls = []

    def existing(canv, doc):
        calls.append("existing")

    class FakeCanv:
        def saveState(self):
            calls.append("save")

        def restoreState(self):
            calls.append("restore")

        def setFont(self, *a, **k):
            pass

        def setFillColor(self, *a, **k):
            pass

        def drawString(self, *a, **k):
            calls.append("draw")

        def stringWidth(self, *a, **k):
            return 100

        def linkURL(self, *a, **k):
            calls.append("link")

    cb = make_page_callback(existing, enabled=True)
    cb(FakeCanv(), SimpleNamespace())
    assert calls == ["existing", "save", "draw", "link", "restore"]

    calls.clear()
    cb_off = make_page_callback(existing, enabled=False)
    cb_off(FakeCanv(), SimpleNamespace())
    assert calls == ["existing"]


def _set_line(on: bool) -> Settings:
    settings = Settings.get_settings()
    settings.pdf_credit_line = on
    db.session.commit()
    return settings


@pytest.mark.integration
def test_summary_report_pdf_includes_watermark_when_on(app):
    with app.app_context():
        _set_line(True)
        pdf_bytes = build_summary_report_pdf(1.5, 8.0, 32.0, [])
        assert pdf_bytes[:4] == b"%PDF"
        assert WATERMARK_MARKER in pdf_bytes


@pytest.mark.integration
def test_summary_report_pdf_omits_watermark_when_off(app):
    with app.app_context():
        _set_line(False)
        pdf_bytes = build_summary_report_pdf(1.5, 8.0, 32.0, [])
        assert pdf_bytes[:4] == b"%PDF"
        assert WATERMARK_MARKER not in pdf_bytes


@pytest.mark.integration
def test_time_entries_pdf_includes_watermark_when_on(app):
    with app.app_context():
        _set_line(True)
        pdf_bytes = build_time_entries_pdf([])
        assert pdf_bytes[:4] == b"%PDF"
        assert WATERMARK_MARKER in pdf_bytes


@pytest.mark.integration
def test_time_entries_pdf_omits_watermark_when_off(app):
    with app.app_context():
        _set_line(False)
        pdf_bytes = build_time_entries_pdf([])
        assert pdf_bytes[:4] == b"%PDF"
        assert WATERMARK_MARKER not in pdf_bytes


@pytest.mark.integration
def test_invoice_fallback_pdf_watermark_respects_setting(app):
    """Fallback invoice generator shows watermark only when turned on."""
    from app.utils.pdf_generator_fallback import InvoicePDFGeneratorFallback

    with app.app_context():
        user = UserFactory(username="wmuser", role="admin", email="wm@example.com")
        db.session.flush()
        client = ClientFactory(name="Watermark Client")
        db.session.flush()
        project = ProjectFactory(name="WM Project", client_id=client.id)
        project.created_by = user.id
        db.session.commit()

        invoice = Invoice(
            invoice_number="WM-001",
            project_id=project.id,
            client_name=client.name,
            client_id=client.id,
            due_date=date.today() + timedelta(days=30),
            tax_rate=Decimal("0.00"),
            created_by=user.id,
        )
        db.session.add(invoice)
        db.session.flush()
        db.session.add(
            InvoiceItem(
                invoice_id=invoice.id,
                description="Work",
                quantity=Decimal("1.00"),
                unit_price=Decimal("100.00"),
            )
        )
        invoice.calculate_totals()
        db.session.commit()

        _set_line(True)
        pdf_unlicensed = InvoicePDFGeneratorFallback(invoice).generate_pdf()
        assert WATERMARK_MARKER in pdf_unlicensed

        _set_line(False)
        pdf_licensed = InvoicePDFGeneratorFallback(invoice).generate_pdf()
        assert WATERMARK_MARKER not in pdf_licensed


@pytest.mark.integration
def test_line_is_off_on_a_new_install_and_the_settings_page_turns_it_on(app, admin_authenticated_client):
    with app.app_context():
        assert Settings.get_settings().pdf_credit_line is False
        assert should_draw_watermark() is False
    assert 'name="pdf_credit_line"' in admin_authenticated_client.get("/admin/settings").get_data(as_text=True)
    for form, wanted in (({"pdf_credit_line": "on"}, True), ({}, False)):
        admin_authenticated_client.post("/admin/settings", data={"timezone": "UTC", "currency": "USD", **form})
        with app.app_context():
            db.session.expire_all()
            assert should_draw_watermark() is wanted


@pytest.mark.unit
def test_migration_239_adds_and_removes_the_setting():
    import importlib.util
    from pathlib import Path

    import sqlalchemy as sa
    from alembic.migration import MigrationContext
    from alembic.operations import Operations

    path = Path(__file__).parents[1] / "migrations" / "versions" / "239_pdf_credit_line.py"
    spec = importlib.util.spec_from_file_location("migration_239", path)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    engine = sa.create_engine("sqlite://")
    with engine.begin() as conn, Operations.context(MigrationContext.configure(conn)):
        conn.execute(sa.text("CREATE TABLE settings (id INTEGER PRIMARY KEY)"))
        conn.execute(sa.text("INSERT INTO settings (id) VALUES (1)"))
        module.upgrade()
        module.upgrade()
        assert conn.execute(sa.text("SELECT pdf_credit_line FROM settings")).scalar() == 0
        module.downgrade()
        assert "pdf_credit_line" not in {c["name"] for c in sa.inspect(conn).get_columns("settings")}
