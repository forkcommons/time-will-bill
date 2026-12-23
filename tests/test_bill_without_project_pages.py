"""Pages, exports and PDF writers for a bill with no project."""

import html
import json
import re
from datetime import date, datetime, time, timedelta
from decimal import Decimal
from pathlib import Path

import pytest
from factories import ClientFactory, ProjectFactory
from app import db
from app.models import Invoice, InvoiceItem, Settings, TimeEntry, User
from app.services.invoice_time_service import InvoiceTimeService
from app.utils.invoice_pdf_html import render_invoice_html
from app.utils.invoice_templates import builtin_source
from app.utils.pdf_generator import InvoicePDFGenerator
from app.utils.pdf_generator_fallback import InvoicePDFGeneratorFallback
from app.utils.pdf_generator_reportlab import ReportLabTemplateRenderer
from app.utils.safe_template_render import render_sandboxed_string

JSON = {"Accept": "application/json", "X-Requested-With": "XMLHttpRequest"}
TEMPLATES = Path(__file__).resolve().parents[1] / "app" / "templates" / "invoices"


@pytest.fixture(autouse=True)
def disable_audit_logging(monkeypatch):
    monkeypatch.setattr("app.utils.audit.check_audit_table_exists", lambda force_check=False: False)


def _login(client, user):
    client.get("/logout")
    with client.session_transaction() as sess:
        sess["_user_id"] = str(user.id)
        sess["_fresh"] = True


def _period():
    today = date.today()
    start = today - timedelta(days=2)
    end = today
    return start, end


def _entry(user, client, project=None, *, note="Client work", hours=2, day=None):
    day = day or (date.today() - timedelta(days=1))
    start = datetime.combine(day, time(9, 0))
    return TimeEntry(
        user_id=user.id,
        project_id=project.id if project else None,
        client_id=client.id if project is None else None,
        start_time=start,
        end_time=start + timedelta(hours=hours),
        duration_seconds=int(hours * 3600),
        notes=note,
        billable=True,
        paid=False,
    )


def _step_one_form(client, *, no_project=True, project_ids=(), **extra):
    start, end = _period()
    data = {
        "client_id": str(client.id),
        "client_name": client.name,
        "period": "custom",
        "period_start": start.isoformat(),
        "period_end": end.isoformat(),
        "projects_touched": "1",
        "project_ids": [str(pid) for pid in project_ids],
        "hours_layout": "person",
        "line_template": "{note}",
        "issue_date": date.today().isoformat(),
        "due_date": (date.today() + timedelta(days=30)).isoformat(),
        "tax_rate": "8.875",
        "tax2_rate": "10",
        "tax2_compound": "1",
        "currency_code": "EUR",
    }
    if no_project:
        data["no_project"] = "1"
    data.update(extra)
    return data


def _create_no_project_bill(client, user, business_client, project):
    _login(client, user)
    response = client.post(
        "/invoices/new",
        data=_step_one_form(business_client, no_project=True, project_ids=[project.id]),
    )
    assert response.status_code == 302, response.get_data(as_text=True)[:4000]
    invoice = Invoice.query.filter_by(client_id=business_client.id).order_by(Invoice.id.desc()).first()
    assert invoice is not None
    assert invoice.project_id is None
    return invoice


def _add_typed_line(client, invoice, description="Typed fixed fee", amount="90.00"):
    response = client.post(
        f"/invoices/{invoice.id}/lines",
        data={
            "description": description,
            "quantity": "1",
            "unit_price": amount,
            "line_type": "manual",
            "tax2_applies": "1",
        },
        headers=JSON,
    )
    assert response.status_code == 200, response.get_data(as_text=True)
    db.session.expire_all()
    return InvoiceItem.query.filter_by(invoice_id=invoice.id, description=description).one()


def _visible_text(markup):
    markup = re.sub(r"<(script|style)\b[^>]*>.*?</\1>", " ", markup, flags=re.I | re.S)
    return html.unescape(re.sub(r"<[^>]+>", " ", markup))


def _assert_no_none(text, where):
    assert not re.search(r"\bNone\b", text), f"{where} printed None:\n{text[:4000]}"


def _flowable_text(flowable):
    if isinstance(flowable, str):
        return flowable
    if hasattr(flowable, "getPlainText"):
        try:
            return flowable.getPlainText()
        except Exception:
            pass
    parts = []
    if hasattr(flowable, "text"):
        parts.append(str(flowable.text))
    if hasattr(flowable, "_cellvalues"):
        for row in flowable._cellvalues:
            for cell in row:
                if isinstance(cell, list):
                    parts.extend(_flowable_text(item) for item in cell)
                else:
                    parts.append(_flowable_text(cell))
    return " ".join(parts)


def _assert_pdf_response(response, label):
    assert response.status_code == 200, f"{label}: {response.get_data(as_text=True)[:1000]}"
    assert response.data.startswith(b"%PDF"), f"{label} did not return a PDF"
    assert len(response.data) > 100


def test_no_project_choice_shows_without_projects_and_live_summary_follows_it(app, client, admin_user):
    _login(client, admin_user)
    client_model = ClientFactory(name="No Projects Client", created_by=admin_user.id)
    db.session.add(client_model)
    db.session.commit()
    client_entry = _entry(admin_user, client_model)
    db.session.add(client_entry)
    db.session.commit()

    page = client.get(f"/invoices/new?client_id={client_model.id}")
    assert page.status_code == 200
    html_text = page.get_data(as_text=True)
    assert "No project" in html_text
    no_project_input = re.search(r"<input[^>]*name=\"no_project\"[^>]*>", html_text)
    assert no_project_input is not None
    assert 'type="checkbox"' in no_project_input.group(0)
    assert 'value="1"' in no_project_input.group(0)
    assert "This client has no projects you can invoice." in html_text

    start, end = _period()
    preview = client.post(
        "/invoices/step-1/summary",
        json={
            "client_id": client_model.id,
            "period": "custom",
            "period_start": start.isoformat(),
            "period_end": end.isoformat(),
            "projects_touched": True,
            "project_ids": [],
            "no_project": True,
            "hours_layout": "person",
            "line_template": "{note}",
            "currency_code": "EUR",
        },
    )
    assert preview.status_code == 200, preview.get_data(as_text=True)
    payload = preview.get_json()
    assert payload["project_ids"] == []
    assert payload["client_entries"] is True
    assert Decimal(payload["hours"]) == Decimal("2.00")
    assert 'name="no_project"' in payload["html"]["projects"]
    assert "checked" in re.search(r"<input[^>]*name=\"no_project\"[^>]*>", payload["html"]["projects"]).group(0)
    assert "Project costs" not in payload["html"]["summary"]

    source = (TEMPLATES / "new.html").read_text(encoding="utf-8")
    assert "no_project: !!(form.querySelector('.js-no-project:checked'))" in source
    assert "form.querySelectorAll('.js-project').forEach(function (cb) { cb.checked = false; })" in source
    assert "if (t.classList.contains('js-project') && t.checked)" in source
    assert "if (noProject) noProject.checked = false;" in source


def test_no_project_create_ignores_project_boxes_and_collects_only_client_hours(app, authenticated_client, admin_user):
    business_client = ClientFactory(name="Client Hours Client", created_by=admin_user.id)
    db.session.add(business_client)
    db.session.flush()
    project = ProjectFactory(name="Ignored Project", client_id=business_client.id, created_by=admin_user.id)
    db.session.add(project)
    db.session.flush()
    client_entry = _entry(admin_user, business_client, note="Client-only work")
    project_entry = _entry(admin_user, business_client, project, note="Project work")
    db.session.add_all([client_entry, project_entry])
    db.session.commit()

    invoice = _create_no_project_bill(authenticated_client, admin_user, business_client, project)
    assert set(InvoiceTimeService.invoice_entry_ids(invoice)) == {client_entry.id}
    assert InvoiceTimeService.invoice_entry_ids(invoice).count(project_entry.id) == 0
    assert any(line.description == "Client-only work" for line in invoice.items)


def test_no_project_still_needs_a_client_or_no_project_flag(authenticated_client, user):
    business_client = ClientFactory(name="Guard Client", created_by=user.id)
    db.session.add(business_client)
    db.session.commit()

    neither = authenticated_client.post(
        "/invoices/new",
        data=_step_one_form(business_client, no_project=False, project_ids=[], hours_layout="none"),
    )
    assert neither.status_code == 400
    assert "Select at least one project" in neither.get_data(as_text=True)

    no_client = authenticated_client.post(
        "/invoices/new",
        data={"no_project": "1", "period": "this_month", "hours_layout": "none"},
    )
    assert no_client.status_code == 400
    assert "Choose a client" in _visible_text(no_client.get_data(as_text=True))


def test_client_scope_controls_who_can_create_a_no_project_bill(
    app, client, scope_restricted_user, test_client, user, admin_user
):
    hidden = ClientFactory(name="Hidden Client", created_by=user.id)
    db.session.add(hidden)
    db.session.commit()

    _login(client, scope_restricted_user)
    denied = client.post(
        "/invoices/new",
        data=_step_one_form(hidden, no_project=True, project_ids=[], hours_layout="none"),
    )
    assert denied.status_code == 400
    assert "Choose a client" in denied.get_data(as_text=True)

    allowed = client.post(
        "/invoices/new",
        data=_step_one_form(test_client, no_project=True, project_ids=[], hours_layout="none"),
    )
    assert allowed.status_code == 302, allowed.get_data(as_text=True)[:4000]
    invoice = Invoice.query.filter_by(client_id=test_client.id, created_by=scope_restricted_user.id).one()
    assert invoice.project_id is None

    other_viewer = User(username="no_project_other_viewer", email="other-viewer@example.com", role="user")
    other_viewer.is_active = True
    db.session.add(other_viewer)
    db.session.commit()
    assert not other_viewer.is_admin, list(other_viewer.roles)
    assert invoice.created_by == scope_restricted_user.id
    assert invoice.created_by != other_viewer.id
    other_client = app.test_client()
    _login(other_client, other_viewer)
    other_user_view = other_client.get(f"/invoices/{invoice.id}")
    assert other_user_view.status_code == 302
    assert other_user_view.headers["Location"].endswith("/invoices")

    admin_client = app.test_client()
    _login(admin_client, admin_user)
    admin_view = admin_client.get(f"/invoices/{invoice.id}")
    assert admin_view.status_code == 200


def test_small_no_project_bill_works_on_every_page_export_portal_and_pdf_writer(
    app, authenticated_client, user, test_client, project
):
    """One typed line, a client-only hours line, a second tax and no project."""
    business_client = ClientFactory(name="Small No Project Client", created_by=user.id)
    db.session.add(business_client)
    db.session.flush()
    ignored_project = ProjectFactory(name="Ignored Box Project", client_id=business_client.id, created_by=user.id)
    db.session.add(ignored_project)
    db.session.flush()
    entry = _entry(user, business_client, note="Client hours line")
    db.session.add(entry)
    db.session.commit()

    invoice = _create_no_project_bill(authenticated_client, user, business_client, ignored_project)
    _add_typed_line(authenticated_client, invoice)
    db.session.expire_all()
    invoice = Invoice.query.get(invoice.id)
    assert invoice.project_id is None
    assert invoice.tax2_rate is not None
    assert invoice.tax_lines()
    assert len(invoice.tax_lines()) == 2

    draft = authenticated_client.get(f"/invoices/{invoice.id}")
    assert draft.status_code == 200
    draft_html = draft.get_data(as_text=True)
    assert 'id="draftTaxRows" class="divide-y divide-border-light dark:divide-border-dark"' in draft_html
    assert "Second tax" in draft_html
    _assert_no_none(_visible_text(draft_html), "draft page")

    full = authenticated_client.get(f"/invoices/{invoice.id}?view=full")
    assert full.status_code == 200
    _assert_no_none(_visible_text(full.get_data(as_text=True)), "full draft page")

    step_one = authenticated_client.get(f"/invoices/{invoice.id}/step-1")
    assert step_one.status_code == 200
    step_one_html = step_one.get_data(as_text=True)
    no_project = re.search(r"<input[^>]*name=\"no_project\"[^>]*>", step_one_html)
    assert no_project is not None
    assert "checked" in no_project.group(0)
    assert "No project" in step_one_html

    duplicate = authenticated_client.get(f"/invoices/{invoice.id}/duplicate")
    assert duplicate.status_code == 302
    duplicate_id = int(duplicate.headers["Location"].rstrip("/").rsplit("/", 1)[-1])
    duplicate_invoice = Invoice.query.get(duplicate_id)
    assert duplicate_invoice.project_id is None
    duplicate_page = authenticated_client.get(f"/invoices/{duplicate_invoice.id}")
    assert duplicate_page.status_code == 200
    _assert_no_none(_visible_text(duplicate_page.get_data(as_text=True)), "duplicate draft page")

    deleted = authenticated_client.post(f"/invoices/{duplicate_invoice.id}/delete")
    assert deleted.status_code == 302
    assert Invoice.query.get(duplicate_invoice.id) is None

    issued = authenticated_client.post(f"/invoices/{invoice.id}/status", data={"new_status": "issued"})
    assert issued.status_code == 200, issued.get_data(as_text=True)
    assert issued.get_json()["success"] is True
    db.session.expire_all()
    invoice = Invoice.query.get(invoice.id)

    for path, label in (
        (f"/invoices/{invoice.id}", "issued bill page"),
        (f"/invoices/{invoice.id}/edit", "issued edit page"),
        ("/invoices", "invoice list"),
    ):
        response = authenticated_client.get(path)
        assert response.status_code == 200, f"{label}: {response.get_data(as_text=True)[:2000]}"
        _assert_no_none(_visible_text(response.get_data(as_text=True)), label)

    csv_response = authenticated_client.get(f"/invoices/{invoice.id}/export/csv")
    assert csv_response.status_code == 200
    csv_text = csv_response.get_data(as_text=True)
    assert "Typed fixed fee" in csv_text
    assert "Second tax" in csv_text
    _assert_no_none(csv_text, "CSV export")

    settings = Settings.get_settings()
    main_html = InvoicePDFGenerator(invoice, settings)._generate_html()
    assert "Typed fixed fee" in main_html
    assert '<div class="section-title">Project</div>' not in main_html
    _assert_no_none(_visible_text(main_html), "main PDF HTML")
    main_pdf = InvoicePDFGenerator(invoice, settings).generate_pdf()
    assert main_pdf.startswith(b"%PDF") and len(main_pdf) > 100

    fallback = InvoicePDFGeneratorFallback(invoice, settings)
    story_text = " ".join(_flowable_text(item) for item in fallback._build_story())
    assert "Typed fixed fee" in story_text
    assert "Project:" not in story_text
    _assert_no_none(story_text, "fallback PDF story")
    fallback_pdf = fallback.generate_pdf()
    assert fallback_pdf.startswith(b"%PDF") and len(fallback_pdf) > 100

    custom_html = render_invoice_html(builtin_source("simple"), invoice, settings)
    assert "Typed fixed fee" in custom_html
    _assert_no_none(_visible_text(custom_html), "HTML PDF writer")

    route_pdf = authenticated_client.get(f"/invoices/{invoice.id}/export/pdf")
    _assert_pdf_response(route_pdf, "PDF export route")

    portal_user = User(username="no_project_portal", email="no-project-portal@example.com", role="user")
    portal_user.is_active = True
    portal_user.client_portal_enabled = True
    portal_user.client_id = business_client.id
    portal_user.set_password("password123")
    business_client.portal_enabled = True
    db.session.add(portal_user)
    db.session.commit()
    _login(authenticated_client, portal_user)

    for path, label in (
        ("/client-portal/invoices", "client portal invoice list"),
        (f"/client-portal/invoices/{invoice.id}", "client portal bill page"),
    ):
        response = authenticated_client.get(path)
        assert response.status_code == 200, f"{label}: {response.get_data(as_text=True)[:2000]}"
        _assert_no_none(_visible_text(response.get_data(as_text=True)), label)
    portal_pdf = authenticated_client.get(f"/client-portal/invoices/{invoice.id}/pdf")
    _assert_pdf_response(portal_pdf, "client portal PDF")

    _login(authenticated_client, user)
    reissued = authenticated_client.post(
        f"/invoices/{invoice.id}/correct", data={"action": "reissue", "reason": "Check no project reissue"}
    )
    assert reissued.status_code == 302, reissued.get_data(as_text=True)[:2000]
    reissued_id = int(reissued.headers["Location"].rstrip("/").rsplit("/", 1)[-1])
    db.session.expire_all()
    reissued_invoice = Invoice.query.get(reissued_id)
    assert reissued_invoice.project_id is None
    reissued_page = authenticated_client.get(f"/invoices/{reissued_invoice.id}")
    assert reissued_page.status_code == 200
    _assert_no_none(_visible_text(reissued_page.get_data(as_text=True)), "reissue draft page")

    issued_again = authenticated_client.post(f"/invoices/{reissued_invoice.id}/status", data={"new_status": "issued"})
    assert issued_again.status_code == 200, issued_again.get_data(as_text=True)
    cancelled = authenticated_client.post(
        f"/invoices/{reissued_invoice.id}/correct", data={"action": "cancel", "reason": "Done with the check"}
    )
    assert cancelled.status_code == 302, cancelled.get_data(as_text=True)[:2000]
    cancelled_page = authenticated_client.get(f"/invoices/{reissued_invoice.id}")
    assert cancelled_page.status_code == 200
    _assert_no_none(_visible_text(cancelled_page.get_data(as_text=True)), "cancelled bill page")


def test_pdf_context_uses_empty_project_for_saved_templates_and_admin_preview(
    app, admin_authenticated_client, admin_user, monkeypatch
):
    business_client = ClientFactory(name="Preview No Project Client", created_by=admin_user.id)
    db.session.add(business_client)
    db.session.flush()
    invoice = Invoice(
        invoice_number="INV-NO-PROJECT-PREVIEW",
        project_id=None,
        client_name=business_client.name,
        due_date=date.today() + timedelta(days=30),
        created_by=admin_user.id,
        client_id=business_client.id,
        tax_rate=Decimal("0"),
    )
    db.session.add(invoice)
    db.session.flush()
    db.session.add(
        InvoiceItem(
            invoice_id=invoice.id,
            description="Preview line",
            quantity=Decimal("1"),
            unit_price=Decimal("100"),
        )
    )
    db.session.commit()
    invoice.calculate_totals()
    db.session.commit()

    template_text = (
        "Project: {{ invoice.project.name }} / {{ invoice.project.code }} / "
        "{{ invoice.project.description }} / {{ invoice.project.billing_ref }}"
    )
    real_context = InvoicePDFGenerator(invoice, Settings.get_settings())._prepare_template_context()
    real_text = render_sandboxed_string(template_text, autoescape=False, **real_context)
    assert real_text == "Project:  /  /  / "
    assert "None" not in real_text

    strict_text = render_invoice_html(template_text, invoice, strict=True)
    assert strict_text == "Project:  /  /  / "

    template_json = {
        "page": {
            "size": "A4",
            "margin": {"top": 20, "right": 20, "bottom": 20, "left": 20},
            "width": 210,
            "height": 297,
        },
        "elements": [
            {
                "type": "text",
                "x": 50,
                "y": 50,
                "text": template_text,
                "width": 400,
                "style": {"font": "Helvetica", "size": 12, "color": "#000000", "align": "left"},
            }
        ],
        "styles": {"default": {"font": "Helvetica", "size": 10, "color": "#000000"}},
    }
    captured = {}

    class CapturingRenderer:
        def __init__(self, template_json_arg, context, page_size):
            captured["context"] = context
            self._renderer = ReportLabTemplateRenderer(template_json_arg, context, page_size)

        def render_to_bytes(self):
            return self._renderer.render_to_bytes()

    monkeypatch.setattr("app.utils.pdf_generator_reportlab.ReportLabTemplateRenderer", CapturingRenderer)
    preview = admin_authenticated_client.post(
        "/admin/pdf-layout/preview",
        data={
            "html": "",
            "css": "",
            "template_json": json.dumps(template_json),
            "page_size": "A4",
            "invoice_id": invoice.id,
        },
    )
    _assert_pdf_response(preview, "admin PDF preview")
    assert "context" in captured
    preview_text = render_sandboxed_string(template_text, autoescape=False, **captured["context"])
    assert preview_text == "Project:  /  /  / "
    assert "None" not in preview_text


def test_limited_user_gets_no_projectless_hours_of_others(app, client, user, scope_restricted_user):
    """A user who sees only some projects can make the bill, but other people's direct hours stay hidden."""
    from app.models import UserClient
    from app.services import InvoiceService

    business = ClientFactory()
    db.session.add(UserClient(user_id=scope_restricted_user.id, client_id=business.id))
    db.session.add(_entry(user, business, note="Hidden work"))
    db.session.commit()
    _login(client, scope_restricted_user)
    client.post("/invoices/new", data=_step_one_form(business))
    invoice = Invoice.query.filter_by(client_id=business.id).one()
    assert invoice.project_id is None
    assert "Hidden work" not in client.get(f"/invoices/{invoice.id}").get_data(as_text=True)
    assert InvoiceItem.query.filter_by(invoice_id=invoice.id).count() == 0
    result = InvoiceService().create_client_unbilled_invoice(business.id, scope_restricted_user.id)
    assert result["error"] == "no_unbilled_entries"


def test_direct_hours_of_two_clients_stay_apart_and_keep_their_own_name(app, client, admin_user):
    """Reports give each client its own row; a one-click bill does not print another project's name."""
    from io import BytesIO

    from openpyxl import load_workbook

    from app.services import InvoiceService
    from app.services.reporting_service import ReportingService

    one, two = ClientFactory(name="Direct One"), ClientFactory(name="Direct Two")
    project = ProjectFactory(name="Big Project", client_id=one.id)
    db.session.add_all(
        [
            _entry(admin_user, one, project, hours=5),
            _entry(admin_user, one, hours=3),
            _entry(admin_user, two, hours=2),
        ]
    )
    db.session.commit()
    start, end = _period()

    rows = [r for r in InvoiceService().get_unbilled_report()["projects"] if r["project_id"] is None]
    assert {r["client_id"]: r["hours"] for r in rows} == {one.id: 3.0, two.id: 2.0}

    report = ReportingService().get_project_report_data(
        datetime.combine(start, time.min), datetime.combine(end, time.max), can_view_all=True
    )
    direct = [r for r in report["projects_data"] if r["id"] is None]
    assert {r["client"]: r["total_hours"] for r in direct} == {"Direct One": 3.0, "Direct Two": 2.0}

    _login(client, admin_user)
    response = client.get(f"/reports/unpaid-hours/export/excel?start_date={start}&end_date={end}")
    assert response.status_code == 200
    sheet = load_workbook(BytesIO(response.data))["Summary"]
    lines = {(r[0], r[1]): r[2] for r in sheet.iter_rows(min_row=4, values_only=True)}
    assert lines[("Direct One", "No project")] == 3
    assert lines[("Direct Two", "No project")] == 2

    result = InvoiceService().create_client_unbilled_invoice(one.id, admin_user.id)
    lines = InvoiceItem.query.filter_by(invoice_id=result["invoice_id"]).all()
    assert {float(line.quantity): "Big Project" in line.description for line in lines} == {5.0: True, 3.0: False}


def test_service_adds_only_this_clients_direct_hours(app, client, admin_user, user):
    from app.services import InvoiceService

    one, two = ClientFactory(), ClientFactory()
    mine, other = _entry(admin_user, one), _entry(admin_user, two)
    db.session.add_all([mine, other])
    db.session.commit()
    _login(client, admin_user)
    client.post("/invoices/new", data=_step_one_form(one, hours_layout="none"))
    invoice = Invoice.query.filter_by(client_id=one.id).one()
    add = InvoiceService().add_time_entries_to_invoice
    assert add(invoice.id, admin_user.id, [other.id], is_admin=True)["error"] == "no_entries"
    assert add(invoice.id, admin_user.id, [mine.id, other.id], is_admin=True)["success"] is True
    assert set(InvoiceTimeService.invoice_entry_ids(invoice)) == {mine.id}
    invoice.created_by = user.id
    db.session.commit()
    assert add(invoice.id, user.id, [mine.id])["error"] == "no_entries"
