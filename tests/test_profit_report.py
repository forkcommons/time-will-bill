"""Profit report: real people costs, dated cost changes, unknown hours and admin-only access."""

import io
from datetime import date, datetime, time, timedelta
from decimal import Decimal

import pytest
from openpyxl import load_workbook

from app import db
from app.models import Expense, Invoice, Payment, Project, ProjectCost, Settings, TimeEntry, User, UserCostRate
from app.services.entry_cost_service import set_cost_rate
from app.services.metrics_service import MetricsService
from app.utils.timezone import utc_now_naive


def _enable_reports_module():
    settings = Settings.get_settings()
    disabled = list(settings.disabled_module_ids or [])
    if "reports" in disabled:
        settings.disabled_module_ids = [m for m in disabled if m != "reports"]
        db.session.add(settings)
        db.session.commit()


def _add_entry(user, project, start, *, hours, billable=True, paid=False):
    entry = TimeEntry(
        user_id=user.id,
        project_id=project.id,
        start_time=start,
        end_time=start + timedelta(hours=hours),
        duration_seconds=int(hours * 3600),
        billable=billable,
        paid=paid,
    )
    db.session.add(entry)
    return entry


def _non_empty_rows(ws):
    return [row for row in ws.iter_rows(values_only=True) if any(v not in (None, "") for v in row or [])]


def test_profit_report_matches_hand_calculation_for_page_excel_and_api(
    app, admin_authenticated_client, admin_user, user, project, test_client
):
    """2 billable h at 100 + 1 non-billable h, person costs 40/h, expense with tax and a project cost."""
    today = utc_now_naive().date()
    user_id, project_id, client_id, admin_id = user.id, project.id, test_client.id, admin_user.id

    with app.app_context():
        _enable_reports_module()
        user = db.session.get(User, user_id)
        project = db.session.get(Project, project_id)
        project.hourly_rate = Decimal("100.00")
        db.session.commit()

        set_cost_rate(user_id, Decimal("40"), None)

        # 2 billable hours late on the last day (the query must include the whole last day)
        _add_entry(user, project, datetime.combine(today, time(22, 0)), hours=2, billable=True)
        # 1 not-billable hour
        _add_entry(user, project, datetime.combine(today, time(9, 0)), hours=1, billable=False)
        db.session.add(
            Expense(
                user_id=user_id,
                title="Taxi",
                category="travel",
                amount=Decimal("50.00"),
                expense_date=today,
                project_id=project_id,
                tax_amount=Decimal("10.00"),
            )
        )
        db.session.add(
            ProjectCost(
                project_id=project_id,
                user_id=user_id,
                description="Hosting",
                category="software",
                amount=Decimal("25.00"),
                cost_date=today,
                billable=False,
            )
        )
        invoice = Invoice(
            invoice_number="INV-PROFIT-1",
            project_id=project_id,
            client_name="Test Client Corp",
            due_date=today + timedelta(days=30),
            created_by=admin_id,
            client_id=client_id,
            currency_code="EUR",
        )
        db.session.add(invoice)
        db.session.flush()
        db.session.add(
            Payment(
                invoice_id=invoice.id,
                amount=Decimal("150.00"),
                payment_date=today,
                method="bank_transfer",
                status="completed",
            )
        )
        db.session.commit()
        project_name = project.name

    start_date = (today - timedelta(days=1)).isoformat()
    end_date = today.isoformat()

    # By hand: 2*100 = 200 work value, 3*40 = 120 people cost, 50+10 tax = 60 expense, 25 other cost,
    # profit = 200 - 120 - 60 - 25 = -5, profit % = -2.5%.
    api_resp = admin_authenticated_client.get("/api/analytics/profitability?days=30")
    assert api_resp.status_code == 200
    api_row = next(r for r in api_resp.get_json()["projects"] if r["project_id"] == project_id)
    assert api_row["work_value"] == pytest.approx(200.0)
    assert api_row["revenue"] == pytest.approx(150.0)
    assert api_row["labor_cost"] == pytest.approx(120.0)
    assert api_row["expenses"] == pytest.approx(60.0)
    assert api_row["project_costs"] == pytest.approx(25.0)
    assert api_row["total_cost"] == pytest.approx(205.0)
    assert api_row["margin"] == pytest.approx(-5.0)
    assert api_row["margin_percent"] == pytest.approx(-2.5)
    assert api_row["unknown_cost_hours"] == pytest.approx(0.0)

    page_resp = admin_authenticated_client.get(f"/reports/profit?start_date={start_date}&end_date={end_date}")
    assert page_resp.status_code == 200
    html = page_resp.get_data(as_text=True)
    assert project_name in html
    for value in ("200.00", "150.00", "120.00", "60.00", "25.00", "-5.00", "-2.5%"):
        assert value in html
    assert "hours have no known cost, so the real profit is lower" not in html

    excel_resp = admin_authenticated_client.get(
        f"/reports/profit/export/excel?start_date={start_date}&end_date={end_date}"
    )
    assert excel_resp.status_code == 200
    assert "spreadsheetml.sheet" in (excel_resp.headers.get("Content-Type") or "")
    workbook = load_workbook(io.BytesIO(excel_resp.data))
    rows = _non_empty_rows(workbook.active)
    project_row = next(row for row in rows if row[0] == project_name)
    assert float(project_row[1]) == pytest.approx(200.0)
    assert float(project_row[2]) == pytest.approx(150.0)
    assert float(project_row[3]) == pytest.approx(120.0)
    assert float(project_row[4]) == pytest.approx(60.0)
    assert float(project_row[5]) == pytest.approx(25.0)
    assert float(project_row[6]) == pytest.approx(-5.0)
    assert float(project_row[7]) == pytest.approx(-2.5)

    totals_row = next(row for row in rows if row[0] == "TOTALS")
    assert float(totals_row[1]) == pytest.approx(api_row["work_value"])
    assert float(totals_row[4]) == pytest.approx(api_row["expenses"])
    assert float(totals_row[6]) == pytest.approx(api_row["margin"])


def test_dated_cost_change_only_changes_its_own_dates(app, user, project):
    user_id, project_id = user.id, project.id
    with app.app_context():
        _enable_reports_module()
        user = db.session.get(User, user_id)
        project = db.session.get(Project, project_id)
        project.hourly_rate = Decimal("100.00")
        db.session.commit()

        set_cost_rate(user_id, Decimal("20"), date(2026, 1, 1))
        february = _add_entry(user, project, datetime(2026, 2, 10, 9, 0), hours=2, billable=True, paid=True)
        march = _add_entry(user, project, datetime(2026, 3, 10, 9, 0), hours=2, billable=True)
        db.session.commit()
        february_id, march_id = february.id, march.id

        service = MetricsService()
        feb_before = service.profitability_by_project(date(2026, 2, 1), date(2026, 2, 28))
        mar_before = service.profitability_by_project(date(2026, 3, 1), date(2026, 3, 31))
        assert feb_before[0]["labor_cost"] == pytest.approx(40.0)
        assert mar_before[0]["labor_cost"] == pytest.approx(40.0)

        original_bill_rate = db.session.get(TimeEntry, february_id).billable_rate

        # New cost row from 1 March: only March hours change, billed hours keep their bill price.
        changed = set_cost_rate(user_id, Decimal("50"), date(2026, 3, 1))
        assert changed == 1
        assert db.session.get(TimeEntry, march_id).cost_rate == Decimal("50.0000")
        assert db.session.get(TimeEntry, february_id).cost_rate == Decimal("20.0000")
        assert db.session.get(TimeEntry, february_id).billable_rate == original_bill_rate

        feb_after = service.profitability_by_project(date(2026, 2, 1), date(2026, 2, 28))
        mar_after = service.profitability_by_project(date(2026, 3, 1), date(2026, 3, 31))
        assert feb_after[0]["labor_cost"] == pytest.approx(40.0)
        assert feb_after[0]["work_value"] == pytest.approx(200.0)
        assert mar_after[0]["labor_cost"] == pytest.approx(100.0)
        assert mar_after[0]["work_value"] == pytest.approx(200.0)


def test_profit_report_flags_hours_without_known_cost(app, admin_authenticated_client, user, project):
    today = utc_now_naive().date()
    user_id, project_id = user.id, project.id
    with app.app_context():
        _enable_reports_module()
        user = db.session.get(User, user_id)
        project = db.session.get(Project, project_id)
        project.hourly_rate = Decimal("100.00")
        db.session.commit()

        _add_entry(user, project, datetime.combine(today, time(10, 0)), hours=2, billable=True)
        db.session.commit()
        assert UserCostRate.query.filter_by(user_id=user_id).count() == 0

    start_date = (today - timedelta(days=1)).isoformat()
    end_date = today.isoformat()

    api_resp = admin_authenticated_client.get("/api/analytics/profitability?days=30")
    assert api_resp.status_code == 200
    row = next(r for r in api_resp.get_json()["projects"] if r["project_id"] == project_id)
    assert row["work_value"] == pytest.approx(200.0)
    assert row["labor_cost"] == pytest.approx(0.0)
    assert row["unknown_cost_hours"] == pytest.approx(2.0)

    page_resp = admin_authenticated_client.get(f"/reports/profit?start_date={start_date}&end_date={end_date}")
    assert page_resp.status_code == 200
    assert "2.00 hours have no known cost, so the real profit is lower" in page_resp.get_data(as_text=True)


def test_normal_user_refused_on_profit_page_excel_and_api(app, authenticated_client, user, project):
    with app.app_context():
        _enable_reports_module()

    assert authenticated_client.get("/reports/profit").status_code == 403
    assert authenticated_client.get("/reports/profit/export/excel").status_code == 403
    api_resp = authenticated_client.get("/api/analytics/profitability?days=30")
    assert api_resp.status_code == 403
    assert api_resp.get_json()["error"] == "Admin only"

    index_resp = authenticated_client.get("/reports")
    assert index_resp.status_code == 200
    assert "/reports/profit" not in index_resp.get_data(as_text=True)


def test_admin_sees_profit_link_on_reports_index(app, admin_authenticated_client):
    with app.app_context():
        _enable_reports_module()

    index_resp = admin_authenticated_client.get("/reports")
    assert index_resp.status_code == 200
    assert "/reports/profit" in index_resp.get_data(as_text=True)


def test_profit_totals_do_not_add_different_currencies(app, admin_authenticated_client, user, project):
    today = utc_now_naive().date()
    user_id, project_id = user.id, project.id
    with app.app_context():
        _enable_reports_module()
        user = db.session.get(User, user_id)
        project = db.session.get(Project, project_id)
        project.hourly_rate = Decimal("100.00")
        db.session.commit()
        _add_entry(user, project, datetime.combine(today, time(9, 0)), hours=1, billable=True)
        db.session.add(
            Expense(
                user_id=user_id,
                title="Flight",
                category="travel",
                amount=Decimal("30.00"),
                expense_date=today,
                project_id=project_id,
                currency_code="USD",
            )
        )
        db.session.commit()

    start_date = (today - timedelta(days=1)).isoformat()
    end_date = today.isoformat()
    page_resp = admin_authenticated_client.get(f"/reports/profit?start_date={start_date}&end_date={end_date}")
    assert page_resp.status_code == 200
    assert "Mixed currencies" in page_resp.get_data(as_text=True)

    excel_resp = admin_authenticated_client.get(
        f"/reports/profit/export/excel?start_date={start_date}&end_date={end_date}"
    )
    assert excel_resp.status_code == 200
    workbook = load_workbook(io.BytesIO(excel_resp.data))
    totals_row = next(row for row in _non_empty_rows(workbook.active) if row[0] == "TOTALS")
    assert totals_row[1] == "Mixed currencies"
    assert totals_row[6] == "Mixed currencies"


def test_profit_report_includes_no_project_row_on_page_excel_api_and_totals(
    app, admin_authenticated_client, user, project
):
    today = utc_now_naive().date()
    user_id, project_id = user.id, project.id
    with app.app_context():
        _enable_reports_module()
        user = db.session.get(User, user_id)
        project = db.session.get(Project, project_id)
        project.hourly_rate = Decimal("100.00")
        db.session.commit()
        set_cost_rate(user_id, Decimal("40"), None)

        _add_entry(user, project, datetime.combine(today, time(9, 0)), hours=1, billable=True)
        db.session.add(
            TimeEntry(
                user_id=user_id,
                start_time=datetime.combine(today, time(10, 0)),
                end_time=datetime.combine(today, time(12, 0)),
                duration_seconds=7200,
                billable=True,
                billable_rate=Decimal("100.00"),
                source="auto",
            )
        )
        db.session.add(
            Expense(
                user_id=user_id,
                title="Unassigned taxi",
                category="travel",
                amount=Decimal("50.00"),
                expense_date=today,
                project_id=None,
                tax_amount=Decimal("10.00"),
            )
        )
        db.session.commit()

    start_date = (today - timedelta(days=1)).isoformat()
    end_date = today.isoformat()

    api_resp = admin_authenticated_client.get("/api/analytics/profitability?days=30")
    assert api_resp.status_code == 200
    no_project_row = next(r for r in api_resp.get_json()["projects"] if r["project_id"] is None)
    assert no_project_row["project_name"] == "No project"
    assert no_project_row["work_value"] == pytest.approx(200.0)
    assert no_project_row["labor_cost"] == pytest.approx(80.0)
    assert no_project_row["expenses"] == pytest.approx(60.0)
    assert no_project_row["unknown_cost_hours"] == pytest.approx(0.0)
    assert no_project_row["margin"] == pytest.approx(60.0)

    page_resp = admin_authenticated_client.get(f"/reports/profit?start_date={start_date}&end_date={end_date}")
    assert page_resp.status_code == 200
    html = page_resp.get_data(as_text=True)
    assert "No project" in html
    assert "Project None" not in html
    assert "/projects/None" not in html

    excel_resp = admin_authenticated_client.get(
        f"/reports/profit/export/excel?start_date={start_date}&end_date={end_date}"
    )
    assert excel_resp.status_code == 200
    rows = _non_empty_rows(load_workbook(io.BytesIO(excel_resp.data)).active)
    excel_row = next(row for row in rows if row[0] == "No project")
    assert float(excel_row[1]) == pytest.approx(200.0)
    assert float(excel_row[3]) == pytest.approx(80.0)
    assert float(excel_row[4]) == pytest.approx(60.0)
    assert float(excel_row[6]) == pytest.approx(60.0)
    totals_row = next(row for row in rows if row[0] == "TOTALS")
    project_work = sum(
        float(row[1]) for row in rows if row[0] not in ("TOTALS", None) and isinstance(row[1], (int, float))
    )
    assert float(totals_row[1]) == pytest.approx(project_work)
    assert float(totals_row[1]) >= 300.0


def test_payments_received_counts_only_completed_payments(app, admin_authenticated_client, user, project):
    today = utc_now_naive().date()
    project_id = project.id
    with app.app_context():
        _enable_reports_module()
        project = db.session.get(Project, project_id)
        invoice = Invoice(
            invoice_number="INV-PAY-STATUS",
            project_id=project_id,
            client_name="Test Client Corp",
            due_date=today + timedelta(days=30),
            created_by=user.id,
            client_id=project.client_id,
            currency_code="EUR",
        )
        db.session.add(invoice)
        db.session.flush()
        for status, amount in (
            ("completed", "100.00"),
            ("pending", "40.00"),
            ("failed", "20.00"),
            ("refunded", "10.00"),
        ):
            db.session.add(
                Payment(
                    invoice_id=invoice.id,
                    amount=Decimal(amount),
                    payment_date=today,
                    method="bank_transfer",
                    status=status,
                )
            )
        db.session.commit()
        project_name = project.name

    start_date = (today - timedelta(days=1)).isoformat()
    end_date = today.isoformat()

    api_resp = admin_authenticated_client.get("/api/analytics/profitability?days=30")
    assert api_resp.status_code == 200
    row = next(r for r in api_resp.get_json()["projects"] if r["project_id"] == project_id)
    assert row["revenue"] == pytest.approx(100.0)

    page_resp = admin_authenticated_client.get(f"/reports/profit?start_date={start_date}&end_date={end_date}")
    assert page_resp.status_code == 200
    html = page_resp.get_data(as_text=True)
    assert "100.00" in html
    assert "170.00" not in html

    excel_resp = admin_authenticated_client.get(
        f"/reports/profit/export/excel?start_date={start_date}&end_date={end_date}"
    )
    rows = _non_empty_rows(load_workbook(io.BytesIO(excel_resp.data)).active)
    excel_row = next(row for row in rows if row[0] == project_name)
    assert float(excel_row[2]) == pytest.approx(100.0)


def test_single_non_app_currency_is_not_treated_as_mixed(app, admin_authenticated_client, user, project):
    today = utc_now_naive().date()
    user_id, project_id = user.id, project.id
    with app.app_context():
        _enable_reports_module()
        db.session.add(
            Expense(
                user_id=user_id,
                title="Flight",
                category="travel",
                amount=Decimal("30.00"),
                expense_date=today,
                project_id=project_id,
                currency_code="USD",
            )
        )
        db.session.add(
            Expense(
                user_id=user_id,
                title="Zero pound",
                category="travel",
                amount=Decimal("0.00"),
                expense_date=today,
                project_id=project_id,
                currency_code="GBP",
            )
        )
        db.session.commit()

    start_date = (today - timedelta(days=1)).isoformat()
    end_date = today.isoformat()

    page_resp = admin_authenticated_client.get(f"/reports/profit?start_date={start_date}&end_date={end_date}")
    assert page_resp.status_code == 200
    html = page_resp.get_data(as_text=True)
    assert "Mixed currencies" not in html

    excel_resp = admin_authenticated_client.get(
        f"/reports/profit/export/excel?start_date={start_date}&end_date={end_date}"
    )
    totals_row = next(
        row for row in _non_empty_rows(load_workbook(io.BytesIO(excel_resp.data)).active) if row[0] == "TOTALS"
    )
    assert float(totals_row[4]) == pytest.approx(30.0)
    assert float(totals_row[6]) == pytest.approx(-30.0)


def test_row_with_mixed_currencies_flags_profit_and_total_cost(app, admin_authenticated_client, user, project):
    today = utc_now_naive().date()
    user_id, project_id = user.id, project.id
    with app.app_context():
        _enable_reports_module()
        user = db.session.get(User, user_id)
        project = db.session.get(Project, project_id)
        project.hourly_rate = Decimal("100.00")
        db.session.commit()
        set_cost_rate(user_id, Decimal("40"), None)
        _add_entry(user, project, datetime.combine(today, time(9, 0)), hours=2, billable=True)
        db.session.add(
            Expense(
                user_id=user_id,
                title="Flight",
                category="travel",
                amount=Decimal("30.00"),
                expense_date=today,
                project_id=project_id,
                currency_code="USD",
            )
        )
        db.session.commit()
        project_name = project.name

    start_date = (today - timedelta(days=1)).isoformat()
    end_date = today.isoformat()

    api_resp = admin_authenticated_client.get("/api/analytics/profitability?days=30")
    assert api_resp.status_code == 200
    row = next(r for r in api_resp.get_json()["projects"] if r["project_id"] == project_id)
    assert row["work_value"] == pytest.approx(200.0)
    assert row["labor_cost"] == pytest.approx(80.0)
    assert row["expenses"] == pytest.approx(30.0)
    assert row["mixed_currencies"] is True
    assert row["total_cost"] is None
    assert row["margin"] is None
    assert row["margin_percent"] is None

    page_resp = admin_authenticated_client.get(f"/reports/profit?start_date={start_date}&end_date={end_date}")
    assert page_resp.status_code == 200
    html = page_resp.get_data(as_text=True)
    assert "Mixed currencies" in html
    assert "90.00" not in html

    excel_resp = admin_authenticated_client.get(
        f"/reports/profit/export/excel?start_date={start_date}&end_date={end_date}"
    )
    rows = _non_empty_rows(load_workbook(io.BytesIO(excel_resp.data)).active)
    excel_row = next(row for row in rows if row[0] == project_name)
    assert float(excel_row[1]) == pytest.approx(200.0)
    assert float(excel_row[3]) == pytest.approx(80.0)
    assert excel_row[6] == "Mixed currencies"
    totals_row = next(row for row in rows if row[0] == "TOTALS")
    assert totals_row[6] == "Mixed currencies"


def test_profit_default_dates_use_local_app_date_for_page_and_api(app, admin_authenticated_client, monkeypatch):
    from datetime import timezone as dt_timezone

    from app.utils import timezone as tz_module

    with app.app_context():
        _enable_reports_module()
        settings = Settings.get_settings()
        settings.timezone = "America/Denver"
        db.session.commit()
    db.session.expire_all()

    fixed_utc = datetime(2026, 3, 1, 2, 0, tzinfo=dt_timezone.utc)
    monkeypatch.setattr(tz_module, "utc_now", lambda: fixed_utc)

    api_resp = admin_authenticated_client.get("/api/analytics/profitability")
    assert api_resp.status_code == 200
    assert api_resp.get_json()["end_date"] == "2026-02-28"

    page_resp = admin_authenticated_client.get("/reports/profit")
    assert page_resp.status_code == 200
    html = page_resp.get_data(as_text=True)
    assert 'name="end_date" id="end_date" value="2026-02-28"' in html
    assert 'name="start_date" id="start_date" value="2026-01-29"' in html
