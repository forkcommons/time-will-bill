"""Faults a new office met in the first full walkthrough of the program."""

import io
import json
from datetime import date, datetime, timedelta
from decimal import Decimal
from pathlib import Path

import pytest

from app import db
from app.models import Client, Invoice, Project, Settings, TimeEntry
from app.services.invoice_step_one_service import InvoiceStepOneService
from app.utils.module_registry import ModulePreset, ModuleRegistry
from app.utils.pdf_generator_reportlab import ReportLabTemplateRenderer
from app.utils.pdf_template_schema import get_default_template

ROOT = Path(__file__).resolve().parent.parent


def _design(lines):
    """The standard design with fixed texts, so that only the layout is tested."""
    design = get_default_template("Letter")
    for element in design["elements"]:
        if element["type"] == "table":
            element["data"] = "{{ rows }}"
            element["row_template"] = {c["field"]: "{{ item.name }}" for c in element["columns"]}
        elif "{{" in element["text"]:
            element["text"] = "x"
    rows = [{"name": f"L{n}."} for n in range(1, lines + 1)]
    return design, rows


@pytest.mark.parametrize("lines,pages", [(1, 1), (8, 1), (40, 2), (90, 4)])
def test_a_long_bill_shows_every_line_and_then_the_total(app, monkeypatch, lines, pages):
    import pikepdf

    design, rows = _design(lines)
    with app.test_request_context():
        renderer = ReportLabTemplateRenderer(design, {}, "Letter")
        monkeypatch.setattr(renderer, "_resolve_data_source", lambda source: rows)
        monkeypatch.setattr(renderer, "_process_row_template", lambda field, template, item: item["name"])
        with pikepdf.open(io.BytesIO(renderer.render_to_bytes())) as pdf:
            count = len(pdf.pages)
    assert abs(count - pages) <= 1
    bottom = renderer.page_height - renderer._page_margins_pt()["bottom"]
    for _page, top, _part, _x, height in renderer._table_parts:
        assert top + height <= bottom + 1
    if lines > 8:
        header_rows = len(renderer._table_parts)
        assert sum(len(part._cellvalues) for _p, _y, part, _x, _h in renderer._table_parts) == lines + header_rows
    by_text = {d["element"].get("text"): d.get("page", 1) for d in renderer.absolute_elements}
    assert by_text["Subtotal:"] == count
    assert by_text["Bill To:"] == 1


def test_the_total_is_below_the_table(app, monkeypatch):
    design, rows = _design(14)
    with app.test_request_context():
        renderer = ReportLabTemplateRenderer(design, {}, "Letter")
        monkeypatch.setattr(renderer, "_resolve_data_source", lambda source: rows)
        monkeypatch.setattr(renderer, "_process_row_template", lambda field, template, item: item["name"])
        renderer.render_to_bytes()
    page, top, _part, _x, height = renderer._table_parts[-1]
    total = next(d for d in renderer.absolute_elements if d["element"].get("text") == "Subtotal:")
    assert total.get("page", 1) > page or total["element"]["y"] >= top + height


def test_addresses_of_five_lines_have_room_in_the_standard_design():
    def places(design):
        return {e["text"]: e["y"] for e in design["elements"] if e["type"] == "text"}, next(
            e["y"] for e in design["elements"] if e["type"] == "table"
        )

    texts, table = places(get_default_template("A4"))
    company = next(y for t, y in texts.items() if "company_address" in t)
    client = next(y for t, y in texts.items() if "client_address" in t)
    assert texts["Bill To:"] - company >= 5 * 14
    assert table - client >= 5 * 14


def test_no_example_texts_on_a_new_bill(app):
    settings = Settings()
    for name in ("company_address", "company_email", "company_phone", "company_website"):
        assert getattr(settings, name) == ""
    assert "Company Address" not in json.dumps(get_default_template("A4"))
    assert "Client Address" not in json.dumps(get_default_template("A4"))


def test_bill_dates_follow_the_office(app):
    from app.utils.timezone import document_date_format

    with app.app_context():
        settings = Settings.get_settings()
        settings.date_format = "YYYY-MM-DD"
        db.session.commit()
        assert document_date_format() == "%d.%m.%Y"
        settings.date_format = "MM/DD/YYYY"
        db.session.commit()
        with app.test_request_context():
            assert document_date_format() == "%m/%d/%Y"
            assert document_date_format("%d.%m.%Y") == "%m/%d/%Y"
            assert document_date_format("%d %b %Y") == "%d %b %Y"


@pytest.mark.parametrize("currency,word", [("USD", "Tax"), ("CAD", "Tax"), ("EUR", "VAT"), ("GBP", "VAT"), (None, "VAT")])
def test_tax_word(app, currency, word):
    from app.utils.tax_rates import tax_word

    with app.test_request_context():
        assert tax_word(currency) == word


def test_the_office_set_keeps_the_billing_work_and_hides_the_rest():
    off = set(ModuleRegistry.get_disabled_ids_for_preset(ModulePreset.OFFICE.value))
    for needed in ("timer", "timesheet", "clients", "contacts", "projects", "invoices", "recurring_invoices"):
        assert needed not in off
    for needed in ("payments", "expenses", "quotes", "reports", "time_approvals", "budget_alerts", "import_export"):
        assert needed not in off
    assert {"inventory", "leads", "deals", "kiosk", "gamification", "team_chat", "gantt"} <= off


def _entry(user, client, start, hours=2):
    project = Project.query.filter_by(client_id=client.id).first()
    entry = TimeEntry(
        user_id=user.id, project_id=project.id, start_time=start, end_time=start + timedelta(hours=hours), billable=True
    )
    db.session.add(entry)
    db.session.commit()


@pytest.mark.parametrize("days_ago,kind", [(None, "last_month"), (0, "this_month"), (400, "all")])
def test_a_new_bill_starts_with_a_period_that_has_hours(app, user, days_ago, kind):
    client = Client(name="Period client")
    db.session.add(client)
    db.session.flush()
    project = Project(name="Period project", client_id=client.id, billable=True, hourly_rate=100)
    db.session.add(project)
    db.session.commit()
    if days_ago is not None:
        day = date.today() - timedelta(days=days_ago)
        _entry(user, client, datetime(day.year, day.month, day.day, 9))
    assert InvoiceStepOneService().period_with_hours(client, [project.id], True).kind == kind


def test_calendar_works_while_a_timer_runs(authenticated_client, user, project):
    now = datetime.now().replace(microsecond=0)
    db.session.add(TimeEntry(user_id=user.id, project_id=project.id, start_time=now, end_time=None))
    db.session.commit()
    start, end = (now - timedelta(days=5)).isoformat() + ".000Z", (now + timedelta(days=5)).isoformat() + ".000Z"
    response = authenticated_client.get(f"/api/calendar/data?start={start}&end={end}")
    assert response.status_code == 200
    assert any(entry.get("is_running") for entry in response.get_json()["time_entries"])


def test_calendar_event_is_saved_in_the_time_of_the_office(authenticated_client):
    settings = Settings.get_settings()
    settings.timezone = "America/Denver"
    db.session.commit()
    response = authenticated_client.post(
        "/api/calendar/events",
        json={"title": "Court", "start": "2026-12-22T17:00:00.000Z", "end": "2026-12-22T18:00:00.000Z"},
    )
    assert response.status_code == 201
    assert response.get_json()["event"]["start"].startswith("2026-12-22T10:00")


def test_a_person_can_export_the_own_data(authenticated_client, user):
    from app.models import Activity

    db.session.add(Activity(user_id=user.id, action="created", entity_type="project", entity_id=1, description="Made it"))
    db.session.commit()
    response = authenticated_client.post("/api/export/gdpr", json={"format": "json"})
    assert response.status_code == 200, response.get_data(as_text=True)


@pytest.mark.parametrize("name", ["invoice_pdf_templates"])
def test_migration_renews_only_designs_nobody_changed(app, monkeypatch, name):
    import importlib.util

    import sqlalchemy as sa
    from alembic.migration import MigrationContext
    from alembic.operations import Operations

    spec = importlib.util.spec_from_file_location("m240", ROOT / "migrations/versions/240_office_defaults.py")
    migration = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(migration)
    first = get_default_template("A4", first_layout=True)
    own = get_default_template("Letter", first_layout=True)
    own["elements"][0]["text"] = "MY BILL"
    engine = sa.create_engine("sqlite://")
    with engine.begin() as bind:
        bind.execute(sa.text(f"CREATE TABLE {name} (id INTEGER, page_size TEXT, template_json TEXT)"))
        bind.execute(sa.text("CREATE TABLE settings (id INTEGER, company_address TEXT, company_email TEXT)"))
        bind.execute(sa.text("INSERT INTO settings VALUES (1, 'Your Company Address', 'me@office.example')"))
        for number, design in ((1, first), (2, own)):
            bind.execute(
                sa.text(f"INSERT INTO {name} VALUES (:i, :s, :d)"),
                {"i": number, "s": design["page"]["size"], "d": json.dumps(design)},
            )
        monkeypatch.setattr(migration, "op", Operations(MigrationContext.configure(bind)))
        migration.upgrade()
        rows = dict(bind.execute(sa.text(f"SELECT id, template_json FROM {name}")).fetchall())
        settings = bind.execute(sa.text("SELECT company_address, company_email FROM settings")).one()
    assert json.loads(rows[1]) == get_default_template("A4")
    assert json.loads(rows[2]) == own
    assert tuple(settings) == ("", "me@office.example")


def test_page_scripts_are_not_broken():
    recurring = (ROOT / "app/templates/recurring_tasks/list.html").read_text(encoding="utf-8")
    assert ".toLocaleString(\n" not in recurring
    mileage = (ROOT / "app/templates/mileage/list.html").read_text(encoding="utf-8")
    script_open = False
    for line in mileage.splitlines():
        if "<script" in line:
            script_open = True
        if "</script>" in line:
            script_open = False
        assert not (script_open and "<form" in line), line


def _office(**values):
    settings = Settings.get_settings()
    for name, value in values.items():
        setattr(settings, name, value)
    db.session.commit()
    return settings


def test_new_records_get_the_time_of_the_office(app, user, monkeypatch):
    """created_at was the time in Rome: the settings could not be read while something was being saved."""
    from app.utils.timezone import now_in_app_timezone

    monkeypatch.delenv("TZ", raising=False)
    _office(timezone="America/Denver")
    quote = _quote(user)
    now = now_in_app_timezone().replace(tzinfo=None)
    assert now_in_app_timezone().tzinfo.key == "America/Denver"
    assert abs(quote.created_at - now) < timedelta(minutes=2)


def test_reading_the_time_zone_saves_nothing(app, user):
    from app.utils.timezone import get_app_timezone

    _office(timezone="America/Denver")
    client = Client(name="Not saved yet")
    db.session.add(client)
    assert get_app_timezone() == "America/Denver"
    assert client in db.session.new
    db.session.rollback()


@pytest.mark.parametrize(
    "path", ["/expenses/create", "/payments/create", "/quotes/create", "/quote-templates/create", "/mileage/create"]
)
def test_new_forms_start_with_the_money_of_the_office(admin_authenticated_client, app, path):
    import re

    _office(currency="USD")
    page = admin_authenticated_client.get(path)
    if page.status_code == 404:
        pytest.skip("no such page")
    html = page.get_data(as_text=True)
    name = r'[^>]*name="(?:default_)?currency(?:_code)?"'
    field = re.search(rf"<select{name}.*?</select>|<input{name}[^>]*>", html, re.S).group()
    chosen = re.findall(r'value="([A-Z]{3})"\s*selected', field) or re.findall(r'value="([A-Z]{3})"', field)
    assert chosen == ["USD"]


def _quote(user):
    from app.models import Quote, QuoteItem

    client = Client(name="Smith & Jones", address="12 Main St")
    db.session.add(client)
    db.session.flush()
    quote = Quote(
        quote_number="Q-1", client_id=client.id, title="Estate plan", created_by=user.id, currency_code="USD"
    )
    db.session.add(quote)
    db.session.flush()
    db.session.add(QuoteItem(quote_id=quote.id, description="Will and trust", quantity=5, unit_price=250))
    db.session.commit()
    quote.calculate_totals()
    db.session.commit()
    return quote


def test_a_quote_pdf_is_a_quote_with_client_and_lines(app, user):
    from pypdf import PdfReader

    from app.utils.pdf_generator import QuotePDFGenerator

    with app.test_request_context():
        pdf = QuotePDFGenerator(_quote(user), settings=Settings.get_settings(), page_size="Letter").generate_pdf()
    text = "\n".join(page.extract_text() for page in PdfReader(io.BytesIO(pdf)).pages)
    for word in ("QUOTE", "Q-1", "Smith & Jones", "12 Main St", "Will and trust", "1,250.00 USD"):
        assert word in text
    for word in ("INVOICE", "No data", "Client Name", "Due Date"):
        assert word not in text


def test_a_quote_pdf_with_a_discount_adds_up(app, user):
    from pypdf import PdfReader

    from app.utils.pdf_generator import QuotePDFGenerator

    with app.test_request_context():
        quote = _quote(user)
        quote.discount_type, quote.discount_amount = "percentage", Decimal("10")
        quote.calculate_totals()
        db.session.commit()
        pdf = QuotePDFGenerator(quote, settings=Settings.get_settings(), page_size="Letter").generate_pdf()
    text = "\n".join(page.extract_text() for page in PdfReader(io.BytesIO(pdf)).pages)
    for word in ("Subtotal:", "1,250.00 USD", "Discount:", "-125.00 USD", "1,125.00 USD"):
        assert word in text


def test_a_dollar_bill_has_no_buttons_for_other_countries(admin_authenticated_client, app, user):
    from app.models import Invoice

    client = Client(name="Buttons Inc")
    db.session.add(client)
    db.session.flush()
    bills = {}
    for number, currency in (("B-1", "USD"), ("B-2", "EUR")):
        bill = Invoice(
            invoice_number=number,
            project_id=None,
            client_id=client.id,
            client_name=client.name,
            due_date=date.today(),
            created_by=user.id,
            currency_code=currency,
        )
        bill.status = "sent"
        db.session.add(bill)
        db.session.commit()
        bills[currency] = admin_authenticated_client.get(f"/invoices/{bill.id}").get_data(as_text=True)
    assert "Download XRechnung" not in bills["USD"] and "Download FatturaPA" not in bills["USD"]
    assert "Download XRechnung" in bills["EUR"]
    assert "Pay Online" not in bills["USD"]
    for word in ("Record Payment", "Export PDF", "Duplicate", "Export CSV"):
        assert word in bills["USD"]


def test_pages_do_not_link_to_parts_that_are_off(admin_authenticated_client, app):
    settings = Settings.get_settings()
    settings.disabled_module_ids = ["mileage", "per_diem", "custom_reports", "scheduled_reports", "integrations"]
    db.session.commit()
    expenses = admin_authenticated_client.get("/expenses").get_data(as_text=True)
    assert "/mileage/create" not in expenses and "/per-diem/create" not in expenses
    reports = admin_authenticated_client.get("/reports").get_data(as_text=True)
    for address in ("/reports/builder", "/reports/scheduled", "/calendar/integrations"):
        assert f'href="{address}' not in reports


def test_the_socket_can_read_the_office_address_outside_a_request(app):
    import threading

    import flask

    from app.utils.urls import get_configured_app_base_url

    _office(app_base_url="http://office.test:8080")
    seen = []

    thread = threading.Thread(target=lambda: seen.append((flask.has_app_context(), get_configured_app_base_url(app))))
    thread.start()
    thread.join()
    assert seen[0][0] is False
    assert seen[0][1]


@pytest.mark.parametrize("page", ["/dashboard", "/time-entries"])
def test_a_worker_gets_no_link_to_a_project_page_that_is_forbidden(authenticated_client, app, user, admin_user, page):
    client = Client(name="Worker Link Client")
    db.session.add(client)
    db.session.flush()
    project = Project(name="Worker Link Project", client_id=client.id, billable=True)
    project.created_by = admin_user.id
    db.session.add(project)
    db.session.flush()
    start = datetime.now().replace(microsecond=0) - timedelta(hours=2)
    db.session.add(
        TimeEntry(user_id=user.id, project_id=project.id, start_time=start, end_time=start + timedelta(hours=1))
    )
    db.session.commit()

    forbidden = authenticated_client.get(f"/projects/{project.id}").status_code == 403
    text = authenticated_client.get(page).get_data(as_text=True)

    assert forbidden, "the test needs a worker who may not open this project"
    assert "Worker Link Project" in text
    assert f'href="/projects/{project.id}"' not in text
