from datetime import date, datetime, timedelta
from decimal import Decimal

import pytest

from app import db
from app.models import ApiToken, Client, Invoice, InvoiceTimeLink, Payment, Project, TimeEntry, User
from app.services.invoice_service import InvoiceService
from app.services.invoice_step_one_service import BillingPeriod, InvoiceStepOneService, StepOneSelection
from app.services.reporting_service import ReportingService


def _entry(
    user_id,
    *,
    client_id=None,
    project_id=None,
    start=datetime(2026, 1, 10, 9),
    hours=1,
    billable=True,
):
    seconds = int(Decimal(str(hours)) * 3600)
    entry = TimeEntry(
        user_id=user_id,
        project_id=project_id,
        client_id=client_id,
        start_time=start,
        end_time=start + timedelta(seconds=seconds),
        duration_seconds=seconds,
        billable=billable,
    )
    db.session.add(entry)
    return entry


def test_non_admin_payment_on_project_hours_is_counted_once(app, user, test_client, project):
    """One payment stays one payment even when the project has several hour entries."""
    owner = User(username="invoice-owner", email="invoice-owner@example.com", role="user")
    owner.is_active = True
    db.session.add(owner)
    db.session.flush()

    invoice = Invoice(
        invoice_number="INV-NO-DOUBLE",
        project_id=project.id,
        client_id=test_client.id,
        client_name=test_client.name,
        due_date=date.today(),
        created_by=owner.id,
        status="draft",
    )
    db.session.add(invoice)
    db.session.flush()
    db.session.add(
        Payment(
            invoice_id=invoice.id,
            amount=Decimal("100.00"),
            payment_date=date.today(),
            status="completed",
            method="bank_transfer",
        )
    )
    for offset in range(3):
        _entry(user.id, project_id=project.id, client_id=test_client.id, start=datetime(2026, 1, 10 + offset, 9))
    db.session.commit()

    summary = ReportingService().get_reports_summary(user_id=user.id, is_admin=False)

    assert summary["summary"]["total_payments"] == 100.0
    assert summary["summary"]["payment_count"] == 1


def test_invoice_service_creates_without_project_and_rejects_bad_ids(app, user, test_client):
    other_client = Client(name="Other Client", email="other-client@example.com")
    db.session.add(other_client)
    db.session.flush()
    other_project = Project(name="Other Project", client_id=other_client.id, status="active")
    db.session.add(other_project)
    db.session.commit()

    result = InvoiceService().create_invoice(
        project_id=None,
        client_id=test_client.id,
        client_name=test_client.name,
        due_date=date.today(),
        created_by=user.id,
    )
    assert result["success"] is True
    assert result["invoice"].project_id is None

    bad_client = InvoiceService().create_invoice(
        project_id=None,
        client_id=999999,
        client_name="Missing",
        due_date=date.today(),
        created_by=user.id,
    )
    assert bad_client["success"] is False
    assert bad_client["error"] in {"invalid_client", "not_found"}

    wrong_client = InvoiceService().create_invoice(
        project_id=other_project.id,
        client_id=test_client.id,
        client_name=test_client.name,
        due_date=date.today(),
        created_by=user.id,
    )
    assert wrong_client["success"] is False
    assert wrong_client["error"] == "invalid_project"


def test_api_creates_invoice_without_project_and_checks_client(app, client, user, test_client, project):
    token, plain = ApiToken.create_token(
        user_id=user.id,
        name="No project invoice",
        scopes="read:invoices,write:invoices,read:clients,read:projects",
    )
    db.session.add(token)
    db.session.commit()
    headers = {"Authorization": f"Bearer {plain}", "Content-Type": "application/json"}
    due = (date.today() + timedelta(days=14)).isoformat()

    response = client.post(
        "/api/v1/invoices",
        headers=headers,
        json={"client_id": test_client.id, "client_name": test_client.name, "due_date": due},
    )
    assert response.status_code == 201, response.get_json()
    assert response.get_json()["invoice"]["project_id"] is None

    bad = client.post(
        "/api/v1/invoices",
        headers=headers,
        json={"client_id": 999999, "client_name": "Missing", "due_date": due},
    )
    assert bad.status_code == 404


def test_step_one_no_project_collects_only_client_hours_and_draft_selection_handles_none(
    app, user, test_client, project
):
    direct = _entry(user.id, client_id=test_client.id, project_id=None)
    on_project = _entry(user.id, client_id=test_client.id, project_id=project.id)
    db.session.commit()

    service = InvoiceStepOneService()
    selection = StepOneSelection(
        client=test_client,
        project_ids=[project.id],
        period=BillingPeriod("all"),
        no_project=True,
    )

    assert service.primary_project(selection, [project]) is None
    assert service.collect(selection) == [direct]

    invoice = Invoice(
        invoice_number="INV-MIXED-LINKS",
        project_id=None,
        client_id=test_client.id,
        client_name=test_client.name,
        due_date=date.today(),
        created_by=user.id,
        status="draft",
    )
    db.session.add(invoice)
    db.session.flush()
    db.session.add_all(
        [
            InvoiceTimeLink(time_entry_id=direct.id, invoice_id=invoice.id, hours=Decimal("1.0000")),
            InvoiceTimeLink(time_entry_id=on_project.id, invoice_id=invoice.id, hours=Decimal("1.0000")),
        ]
    )
    db.session.commit()

    draft = service.draft_selection(invoice)
    assert draft.no_project is True
    assert None not in draft.project_ids
    assert project.id in draft.project_ids


def test_projectless_client_hours_are_unbilled_reportable_and_create_a_no_project_invoice(app, admin_user, test_client):
    entry = _entry(admin_user.id, client_id=test_client.id, project_id=None, hours="1.5")
    db.session.commit()

    service = InvoiceService()
    preview = service.get_client_unbilled_invoice_preview(test_client.id)
    assert preview["entry_count"] == 1
    assert preview["blocked_reason"] is None
    assert preview["total_hours"] == 1.5

    unbilled = service.get_unbilled_report(client_id=test_client.id)
    row = next(row for row in unbilled["projects"] if row["project_id"] is None)
    assert row["project_name"] == "No project"
    assert row["client_id"] == test_client.id
    assert row["entry_ids"] == [entry.id]

    created = service.create_client_unbilled_invoice(test_client.id, admin_user.id)
    assert created["success"] is True, created
    assert created["invoice"].project_id is None
    assert created["item_count"] == 1


def test_project_and_unpaid_reports_include_no_project_hours(app, user, test_client):
    _entry(user.id, client_id=test_client.id, project_id=None, hours=2)
    db.session.commit()
    start = datetime(2026, 1, 1)
    end = datetime(2026, 1, 31, 23, 59, 59)

    project_report = ReportingService().get_project_report_data(start_dt=start, end_dt=end, can_view_all=True)
    row = next(row for row in project_report["projects_data"] if row["id"] is None)
    assert row["name"] == "No project"
    assert row["total_hours"] == 2.0
    assert project_report["summary"]["total_hours"] == 2.0

    unpaid = ReportingService().get_unpaid_hours_report_data(start_dt=start, end_dt=end, can_view_all=True)
    client_row = next(row for row in unpaid["client_data"] if row["client"].id == test_client.id)
    assert client_row["total_hours"] == 2.0
    assert client_row["projects"][0]["project"].name == "No project"
    assert client_row["projects"][0]["project_name"] == "No project"
