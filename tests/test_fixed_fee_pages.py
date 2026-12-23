"""Fixed fees on the project pages, step 1 of a bill, the draft page and the PDF HTML."""

import re
import uuid
from datetime import date, datetime, timedelta
from decimal import Decimal

import pytest
from factories import ClientFactory, ProjectFactory, TimeEntryFactory, UserFactory
from flask import g

from app import db
from app.models import ApiToken, Invoice, InvoiceItem, Project, ProjectFee, TimeEntry
from app.services.invoice_step_one_service import InvoiceStepOneService, resolve_period
from app.services.project_fee_service import add_fees_to_invoice, set_fixed_fee

pytestmark = [pytest.mark.routes]

JSON = {"Accept": "application/json", "X-Requested-With": "XMLHttpRequest"}
LAST = resolve_period("last_month")


def _login(client, user):
    with client.session_transaction() as sess:
        sess["_user_id"] = str(user.id)
        sess["_fresh"] = True
    g.pop("_login_user", None)


@pytest.fixture
def user(admin_user):
    return admin_user


@pytest.fixture
def setup(app, user):
    cl = ClientFactory(name="Fee Client", default_hourly_rate=Decimal("100.00"))
    fixed = ProjectFactory(name="Website", client_id=cl.id, hourly_rate=Decimal("100.00"))
    hourly = ProjectFactory(name="Support", client_id=cl.id, hourly_rate=Decimal("80.00"))
    other_client = ClientFactory(name="Other Fee Client")
    other = ProjectFactory(name="Other Fee Project", client_id=other_client.id)
    colleague = UserFactory(username="fee-colleague", full_name="Colleague")
    db.session.commit()
    set_fixed_fee(fixed, True)
    set_fixed_fee(other, True)
    start = datetime.combine(LAST.start, datetime.min.time()).replace(hour=9)
    TimeEntryFactory(
        user_id=user.id,
        project_id=fixed.id,
        start_time=start,
        end_time=start + timedelta(hours=2),
        billable=True,
    )
    TimeEntryFactory(
        user_id=user.id,
        project_id=hourly.id,
        start_time=start,
        end_time=start + timedelta(hours=1),
        billable=True,
    )
    db.session.commit()

    def fee(project, name, day, amount):
        made = ProjectFee(project_id=project.id, name=name, fee_date=day, amount=Decimal(amount), created_by=user.id)
        db.session.add(made)
        db.session.commit()
        return made

    fees = {
        "deposit": fee(fixed, "Deposit", LAST.start + timedelta(days=2), "500.00"),
        "later": fee(fixed, "Retainer", LAST.end + timedelta(days=20), "300.00"),
    }
    return {
        "client": cl,
        "fixed": fixed,
        "hourly": hourly,
        "other_client": other_client,
        "other": other,
        "colleague": colleague,
        "fees": fees,
        "fee": fee,
    }


def _reload(obj):
    db.session.expire_all()
    return db.session.get(type(obj), obj.id)


def _project_form(project, billing):
    return {
        "name": project.name,
        "client_id": project.client_id,
        "billable": "on",
        "hourly_rate": "100.00",
        "billing_type": billing,
    }


def _fee_form(**extra):
    data = {"name": "Phase one", "fee_date": "2026-01-15", "amount": "1250.50"}
    data.update(extra)
    return data


def _monthly_form(**extra):
    data = {"name": "Monthly plan", "amount": "400.00", "first_date": "2026-01-31", "months": "3"}
    data.update(extra)
    return data


def _step_one_form(setup, *, projects=("fixed",), fees=None, seen=(), **extra):
    data = {
        "client_id": setup["client"].id,
        "period": "last_month",
        "project_ids": [setup[p].id for p in projects],
        "projects_touched": "1",
        "hours_layout": "none",
        "currency_code": "EUR",
        "tax_rate": "0",
    }
    if fees is not None or seen:
        period = resolve_period("last_month")
        data["expenses_costs_shown"] = "1"
        data["expenses_costs_scope"] = "%s|%s|%s|" % (
            period.start.isoformat(),
            period.end.isoformat(),
            ",".join(str(pid) for pid in sorted(data["project_ids"])),
        )
        data["fee_seen"] = [setup["fees"][n].id for n in seen]
        data["fee_ids"] = [setup["fees"][n].id for n in (fees or ())]
    data.update(extra)
    return data


def _create_invoice(client, setup, **kw):
    resp = client.post("/invoices/new", data=_step_one_form(setup, **kw))
    assert resp.status_code == 302, resp.get_data(as_text=True)[:2000]
    db.session.expire_all()
    return Invoice.query.order_by(Invoice.id.desc()).first()


def _summary(client, setup, **kw):
    data = _step_one_form(setup, **kw)
    resp = client.post("/invoices/step-1/summary", json=data)
    assert resp.status_code == 200, resp.get_data(as_text=True)[:2000]
    return resp.get_json()


def _ticked(html, fee):
    match = re.search(rf'<input type="checkbox"[^>]*name="fee_ids" value="{fee.id}"[^>]*>', html)
    assert match is not None, html
    return " checked" in match.group(0)


def _fee_lines(invoice):
    db.session.expire_all()
    return [
        item
        for item in Invoice.query.get(invoice.id).items.all()
        if item.description in ("Website: Deposit", "Website: Retainer")
    ]


def _checked_projects(html):
    return {
        int(value)
        for value in re.findall(
            r'<input type="checkbox" class="js-project" name="project_ids" value="(\d+)"[^>]*checked', html
        )
    }


def _project_with_a_billed_fee(user, setup, name="Delete Me"):
    project = ProjectFactory(name=name, client_id=setup["client"].id)
    set_fixed_fee(project, True)
    db.session.flush()
    fee = setup["fee"](project, "Phase", LAST.start, "100.00")
    invoice = Invoice(
        invoice_number=f"INV-DEL-{uuid.uuid4().hex[:8]}",
        project_id=project.id,
        client_name=setup["client"].name,
        due_date=date.today() + timedelta(days=30),
        created_by=user.id,
        client_id=setup["client"].id,
    )
    db.session.add(invoice)
    db.session.flush()
    add_fees_to_invoice(invoice, [fee.id])
    db.session.commit()
    return project, fee, invoice


# --- the project form ---------------------------------------------------------------------------


def test_project_form_creates_hourly_by_default_and_fixed_fee_when_chosen(client, user, setup):
    _login(client, user)
    data = {"name": "Hourly Project", "client_id": setup["client"].id, "billable": "on", "hourly_rate": "50.00"}
    resp = client.post("/projects/create", data=data)
    assert resp.status_code == 302, resp.get_data(as_text=True)[:1000]
    hourly = Project.query.filter_by(name="Hourly Project").one()
    assert hourly.is_fixed_fee is False

    resp = client.post("/projects/create", data=dict(data, name="Fixed Project", billing_type="fixed_fee"))
    assert resp.status_code == 302, resp.get_data(as_text=True)[:1000]
    fixed = Project.query.filter_by(name="Fixed Project").one()
    assert fixed.is_fixed_fee is True
    html = client.get(f"/projects/{fixed.id}").get_data(as_text=True)
    assert 'id="fixed-fees"' in html


def test_project_form_switches_both_ways(client, user, setup):
    _login(client, user)
    project = setup["hourly"]
    resp = client.post(f"/projects/{project.id}/edit", data=_project_form(project, "fixed_fee"))
    assert resp.status_code == 302, resp.get_data(as_text=True)[:1000]
    assert _reload(project).is_fixed_fee is True

    resp = client.post(f"/projects/{project.id}/edit", data=_project_form(project, "hourly"))
    assert resp.status_code == 302, resp.get_data(as_text=True)[:1000]
    assert _reload(project).is_fixed_fee is False

    html = client.get(f"/projects/{project.id}/edit").get_data(as_text=True)
    assert "How do you bill this project?" in html and "Fixed fee" in html and "By the hour" in html


def test_project_with_a_billed_fee_does_not_switch_to_hourly(client, user, setup):
    _login(client, user)
    invoice = _create_invoice(client, setup, fees=("deposit",), seen=("deposit",))
    assert _reload(setup["fees"]["deposit"]).invoice_item_id is not None
    resp = client.post(
        f"/projects/{setup['fixed'].id}/edit", data=_project_form(setup["fixed"], "hourly"), follow_redirects=True
    )
    text = resp.get_data(as_text=True)
    assert "This project has a fee on a bill" in text
    assert _reload(setup["fixed"]).is_fixed_fee is True
    # Nothing else on the form changed either
    assert _reload(setup["fixed"]).name == "Website"
    assert invoice.id is not None


# --- adding, changing and deleting fees -----------------------------------------------------------


def test_add_change_delete_a_fee(client, user, setup):
    _login(client, user)
    project = setup["fixed"]
    resp = client.post(f"/projects/{project.id}/fees", data=_fee_form(), follow_redirects=True)
    text = resp.get_data(as_text=True)
    assert "Fee added" in text and "Phase one" in text and "1250.50" in text
    fee = ProjectFee.query.filter_by(project_id=project.id, name="Phase one").one()
    assert fee.amount == Decimal("1250.50") and fee.fee_date == date(2026, 1, 15)
    assert fee.created_by == user.id

    resp = client.post(
        f"/projects/{project.id}/fees/{fee.id}",
        data={"name": "Phase one (revised)", "fee_date": "2026-02-01", "amount": "900.00"},
        follow_redirects=True,
    )
    assert "Fee saved" in resp.get_data(as_text=True)
    fee = _reload(fee)
    assert (fee.name, fee.fee_date, fee.amount) == ("Phase one (revised)", date(2026, 2, 1), Decimal("900.00"))

    resp = client.post(f"/projects/{project.id}/fees/{fee.id}/delete", follow_redirects=True)
    assert "Fee deleted" in resp.get_data(as_text=True)
    assert db.session.get(ProjectFee, fee.id) is None
    # The total follows what is left
    html = client.get(f"/projects/{project.id}").get_data(as_text=True)
    assert "data-fees-total>800.00<" in html


def test_monthly_fees_use_the_same_day_and_month_end(client, user, setup):
    _login(client, user)
    project = setup["fixed"]
    resp = client.post(f"/projects/{project.id}/fees/monthly", data=_monthly_form(), follow_redirects=True)
    assert "3 monthly fees added" in resp.get_data(as_text=True)
    rows = ProjectFee.query.filter_by(project_id=project.id, name="Monthly plan").order_by(ProjectFee.fee_date).all()
    assert [row.fee_date for row in rows] == [date(2026, 1, 31), date(2026, 2, 28), date(2026, 3, 31)]
    assert all(row.amount == Decimal("400.00") for row in rows)


@pytest.mark.parametrize("amount", ["-1", "abc", ""])
def test_a_negative_or_non_number_amount_saves_nothing(client, user, setup, amount):
    _login(client, user)
    project = setup["fixed"]
    before = ProjectFee.query.filter_by(project_id=project.id).count()
    resp = client.post(f"/projects/{project.id}/fees", data=_fee_form(amount=amount), follow_redirects=True)
    text = resp.get_data(as_text=True)
    assert "amount" in text.lower() and "number" in text.lower() or "negative" in text.lower()
    assert ProjectFee.query.filter_by(project_id=project.id).count() == before


def test_monthly_fee_count_must_be_between_1_and_60(client, user, setup):
    _login(client, user)
    project = setup["fixed"]
    before = ProjectFee.query.filter_by(project_id=project.id).count()
    resp = client.post(f"/projects/{project.id}/fees/monthly", data=_monthly_form(months="61"), follow_redirects=True)
    assert "1 to 60" in resp.get_data(as_text=True)
    assert ProjectFee.query.filter_by(project_id=project.id).count() == before


def test_a_fee_of_another_project_gives_404(client, user, setup):
    _login(client, user)
    deposit = setup["fees"]["deposit"]
    other = setup["other"]
    assert client.post(f"/projects/{other.id}/fees/{deposit.id}", data=_fee_form()).status_code == 404
    assert client.post(f"/projects/{other.id}/fees/{deposit.id}/delete").status_code == 404
    assert db.session.get(ProjectFee, deposit.id).name == "Deposit"


def test_fee_forms_need_the_project_edit_permission(client, user, setup):
    _login(client, setup["colleague"])
    project = setup["fixed"]
    resp = client.post(f"/projects/{project.id}/fees", data=_fee_form())
    assert resp.status_code == 403
    resp = client.post(f"/projects/{project.id}/fees/monthly", data=_monthly_form())
    assert resp.status_code == 403
    fee = setup["fees"]["deposit"]
    assert client.post(f"/projects/{project.id}/fees/{fee.id}", data=_fee_form()).status_code == 403
    assert client.post(f"/projects/{project.id}/fees/{fee.id}/delete").status_code == 403
    assert ProjectFee.query.filter_by(project_id=project.id, name="Phase one").first() is None


def test_project_page_shows_fees_only_for_a_fixed_fee_project(client, user, setup):
    _login(client, user)
    fixed, hourly = setup["fixed"], setup["hourly"]
    html = client.get(f"/projects/{fixed.id}").get_data(as_text=True)
    assert "Fixed fees" in html and "Not billed" in html and "Deposit" in html and "Retainer" in html
    assert "data-fees-total>800.00<" in html
    html = client.get(f"/projects/{hourly.id}").get_data(as_text=True)
    assert 'id="fixed-fees"' not in html

    _create_invoice(client, setup, fees=("deposit",), seen=("deposit", "later"))
    invoice = Invoice.query.order_by(Invoice.id.desc()).first()
    html = client.get(f"/projects/{fixed.id}").get_data(as_text=True)
    assert f"/invoices/{invoice.id}" in html and invoice.invoice_number in html
    assert "Not billed" in html  # the later fee


# --- step 1 of a bill -----------------------------------------------------------------------------


def test_step_one_shows_fees_ticked_by_the_end_of_the_period(client, user, setup):
    _login(client, user)
    res = _summary(client, setup, fees=("deposit",), seen=("deposit", "later"))
    fees_html = res["html"]["fees"]
    assert "Fixed fees" in fees_html
    assert _ticked(fees_html, setup["fees"]["deposit"]) is True
    assert _ticked(fees_html, setup["fees"]["later"]) is False
    assert res["fixed_fees"] is True
    # The project list says Fixed fee instead of the hour count
    assert "Fixed fee" in res["html"]["projects"]

    # No fixed fee project: no fees block at all
    other = _summary(client, setup, projects=("hourly",))
    assert other["fixed_fees"] is False and "Fixed fees" not in other["html"]["fees"]


def test_hours_on_a_fixed_fee_project_are_not_offered(client, user, setup):
    _login(client, user)
    invoice = _create_invoice(
        client,
        setup,
        projects=("fixed",),
        hours_layout="task",
        line_template="{task}",
        fees=(),
        seen=("deposit", "later"),
    )
    assert [item for item in invoice.items.all() if item.kind == "time"] == []
    # The same hours on an hourly project are offered
    invoice = _create_invoice(client, setup, projects=("hourly",), hours_layout="task", line_template="{task}", fees=())
    assert invoice.items.count() == 1


def test_creating_a_draft_bills_the_ticked_fee_and_leaves_a_later_one_unbilled(client, user, setup):
    _login(client, user)
    invoice = _create_invoice(client, setup, fees=("deposit",), seen=("deposit", "later"))
    lines = _fee_lines(invoice)
    assert len(lines) == 1
    line = lines[0]
    assert (line.description, line.quantity, Decimal(line.unit_price)) == (
        "Website: Deposit",
        Decimal("1"),
        Decimal("500.00"),
    )
    assert Decimal(str(invoice.total_amount)) == Decimal("500.00")
    deposit, later = _reload(setup["fees"]["deposit"]), _reload(setup["fees"]["later"])
    assert deposit.invoice_id == invoice.id and deposit.invoice_item_id == line.id
    assert later.invoice_id is None and later.invoice_item_id is None


def test_going_back_to_step_one_keeps_a_fee_once_and_frees_an_unticked_one(client, user, setup):
    _login(client, user)
    invoice = _create_invoice(client, setup, fees=("deposit",), seen=("deposit", "later"))
    line = _fee_lines(invoice)[0]
    resp = client.post(
        f"/invoices/{invoice.id}/step-1",
        data=_step_one_form(setup, fees=("deposit",), seen=("deposit", "later")),
    )
    assert resp.status_code == 302, resp.get_data(as_text=True)[:1000]
    lines = _fee_lines(invoice)
    assert len(lines) == 1 and lines[0].id == line.id

    # Untick the deposit, tick the later fee: the deposit is freed and its line removed
    resp = client.post(
        f"/invoices/{invoice.id}/step-1",
        data=_step_one_form(setup, fees=("later",), seen=("deposit", "later")),
    )
    assert resp.status_code == 302, resp.get_data(as_text=True)[:1000]
    lines = _fee_lines(invoice)
    assert [item.description for item in lines] == ["Website: Retainer"]
    assert Decimal(str(_reload(invoice).total_amount)) == Decimal("300.00")
    assert _reload(setup["fees"]["deposit"]).invoice_item_id is None
    assert _reload(setup["fees"]["later"]).invoice_item_id == lines[0].id


def test_fees_of_a_project_no_longer_selected_are_freed(client, user, setup):
    _login(client, user)
    invoice = _create_invoice(client, setup, fees=("deposit",), seen=("deposit", "later"))
    assert len(_fee_lines(invoice)) == 1
    resp = client.post(f"/invoices/{invoice.id}/step-1", data=_step_one_form(setup, projects=("hourly",), fees=()))
    assert resp.status_code == 302, resp.get_data(as_text=True)[:1000]
    assert _fee_lines(invoice) == []
    assert _reload(setup["fees"]["deposit"]).invoice_id is None
    assert Decimal(str(_reload(invoice).total_amount)) == Decimal("0.00")


# --- the draft page -------------------------------------------------------------------------------


def test_draft_page_shows_fee_lines_under_other_items_and_adds_and_removes_a_fee(client, user, setup):
    _login(client, user)
    invoice = _create_invoice(client, setup, fees=(), seen=("deposit", "later"))
    html = client.get(f"/invoices/{invoice.id}").get_data(as_text=True)
    assert "Fixed fees not billed yet" in html and f"/invoices/{invoice.id}/fees/add" in html
    assert "Deposit" in html.split('id="unbilledFees"', 1)[1]

    resp = client.post(f"/invoices/{invoice.id}/fees/add", data={"fee_id": setup["fees"]["deposit"].id}, headers=JSON)
    assert resp.status_code == 200, resp.get_data(as_text=True)[:1000]
    lines = _fee_lines(invoice)
    assert [item.description for item in lines] == ["Website: Deposit"]
    html = client.get(f"/invoices/{invoice.id}").get_data(as_text=True)
    other = html.split('id="other-items"', 1)[1]
    assert "Website: Deposit" in other and "500.00" in other
    assert "Fixed fees not billed yet" in other and "Retainer" in other.split('id="unbilledFees"', 1)[1]
    assert "Deposit" not in html.split('id="unbilledFees"', 1)[1]
    assert Decimal(str(_reload(invoice).total_amount)) == Decimal("500.00")

    # Removing the line frees the fee again
    line = lines[0]
    resp = client.post(f"/invoices/{invoice.id}/lines/{line.id}/delete", headers=JSON)
    assert resp.status_code == 200, resp.get_data(as_text=True)[:1000]
    fee = _reload(setup["fees"]["deposit"])
    assert fee.invoice_id is None and fee.invoice_item_id is None
    assert _fee_lines(invoice) == []
    html = client.get(f"/invoices/{invoice.id}").get_data(as_text=True)
    assert "Deposit" in html.split('id="unbilledFees"', 1)[1]
    assert Decimal(str(_reload(invoice).total_amount)) == Decimal("0.00")


def test_a_second_bill_does_not_offer_a_fee_already_billed(client, user, setup):
    _login(client, user)
    first = _create_invoice(client, setup, fees=("deposit",), seen=("deposit", "later"))
    assert len(_fee_lines(first)) == 1

    res = _summary(client, setup, fees=(), seen=("deposit", "later"))
    assert "Deposit" not in res["html"]["fees"]
    assert "Retainer" in res["html"]["fees"]

    second = _create_invoice(client, setup, fees=(), seen=("deposit", "later"))
    html = client.get(f"/invoices/{second.id}").get_data(as_text=True)
    assert "Fixed fees not billed yet" in html
    assert "Deposit" not in html.split('id="unbilledFees"', 1)[1]
    # Posting the billed fee to the second bill is refused
    resp = client.post(f"/invoices/{second.id}/fees/add", data={"fee_id": setup["fees"]["deposit"].id}, headers=JSON)
    assert resp.status_code == 400
    assert _reload(setup["fees"]["deposit"]).invoice_id == first.id


def test_fee_add_on_a_draft_needs_the_draft_owner_and_its_project(client, user, setup):
    _login(client, user)
    first = _create_invoice(client, setup, fees=(), seen=("deposit", "later"))
    other_fee = setup["fee"](setup["other"], "Elsewhere", date(2026, 1, 10), "999.00")
    resp = client.post(f"/invoices/{first.id}/fees/add", data={"fee_id": other_fee.id}, headers=JSON)
    assert resp.status_code == 404
    _login(client, setup["colleague"])
    resp = client.post(f"/invoices/{first.id}/fees/add", data={"fee_id": setup["fees"]["deposit"].id}, headers=JSON)
    assert resp.status_code in (400, 403)
    assert _reload(setup["fees"]["deposit"]).invoice_id is None


# --- the PDF HTML ---------------------------------------------------------------------------------


def test_pdf_html_shows_the_fee_lines_and_amounts(client, user, setup):
    from app.utils.pdf_generator import InvoicePDFGenerator

    _login(client, user)
    invoice = _create_invoice(client, setup, fees=("deposit",), seen=("deposit", "later"))
    db.session.expire_all()
    invoice = Invoice.query.get(invoice.id)
    html = InvoicePDFGenerator(invoice)._generate_html()
    assert "Website: Deposit" in html
    assert "500.00" in html
    # The later, unticked fee is not on the bill
    assert "Website: Retainer" not in html


def test_project_page_offers_the_fee_forms_to_who_can_edit(client, user, setup):
    _login(client, user)
    page = client.get(f"/projects/{setup['fixed'].id}").get_data(as_text=True)
    assert "Add monthly fees" in page
    assert f"/fees/{setup['fees']['deposit'].id}/delete" in page


# --- review faults -------------------------------------------------------------------------------


def test_a_draft_keeps_the_fee_of_another_project_when_step_one_is_saved(client, user, setup):
    _login(client, user)
    hourly, fixed = setup["hourly"], setup["fixed"]
    invoice = _create_invoice(client, setup, projects=("hourly", "fixed"), fees=("deposit",), seen=("deposit", "later"))
    assert invoice.project_id == hourly.id
    line = _fee_lines(invoice)[0]

    page = client.get(f"/invoices/{invoice.id}/step-1").get_data(as_text=True)
    checked = _checked_projects(page)
    assert fixed.id in checked
    posted = tuple(name for name, project in (("hourly", hourly), ("fixed", fixed)) if project.id in checked)
    resp = client.post(
        f"/invoices/{invoice.id}/step-1",
        data=_step_one_form(setup, projects=posted, fees=("deposit",), seen=("deposit", "later")),
    )
    assert resp.status_code == 302, resp.get_data(as_text=True)[:1000]
    deposit = _reload(setup["fees"]["deposit"])
    assert deposit.invoice_id == invoice.id and deposit.invoice_item_id == line.id
    assert [item.id for item in _fee_lines(invoice)] == [line.id]


def test_after_the_x_a_freed_fee_is_offered_only_while_its_project_is_still_on_the_bill(client, user, setup):
    _login(client, user)
    fixed = setup["fixed"]
    invoice = _create_invoice(client, setup, projects=("fixed",), fees=("deposit",), seen=("deposit", "later"))
    line = _fee_lines(invoice)[0]
    resp = client.post(f"/invoices/{invoice.id}/lines/{line.id}/delete", headers=JSON)
    assert resp.status_code == 200, resp.get_data(as_text=True)[:1000]
    assert _reload(setup["fees"]["deposit"]).invoice_item_id is None
    html = client.get(f"/invoices/{invoice.id}").get_data(as_text=True)
    # Website is still the draft's own project, so its freed fee is offered again
    assert "Fixed fees not billed yet" in html
    assert "Deposit" in html.split('id="unbilledFees"', 1)[1]

    # A bill on another project, with no other line of Website on it, does not offer the fee again
    second = _create_invoice(client, setup, projects=("hourly", "fixed"), fees=("deposit",), seen=("deposit", "later"))
    line = _fee_lines(second)[0]
    resp = client.post(f"/invoices/{second.id}/lines/{line.id}/delete", headers=JSON)
    assert resp.status_code == 200, resp.get_data(as_text=True)[:1000]
    html = client.get(f"/invoices/{second.id}").get_data(as_text=True)
    assert "Fixed fees not billed yet" not in html


def test_step_one_uses_an_edited_fee_lines_net_and_save_keeps_the_edit(client, user, setup):
    _login(client, user)
    invoice = _create_invoice(client, setup, projects=("fixed",), fees=("deposit",), seen=("deposit", "later"))
    line = _fee_lines(invoice)[0]
    resp = client.post(f"/invoices/{invoice.id}/lines/{line.id}", data={"unit_price": "800.00"}, headers=JSON)
    assert resp.status_code == 200, resp.get_data(as_text=True)[:1000]
    assert _reload(line).unit_price == Decimal("800.00")

    res = _summary(
        client, setup, invoice_id=invoice.id, projects=("fixed",), fees=("deposit",), seen=("deposit", "later")
    )
    summary_html = res["html"]["summary"]
    assert "data-summary-amount>800.00 EUR<" in summary_html
    assert "800.00 in fixed fees" in summary_html
    assert "500.00 in fixed fees" not in summary_html

    resp = client.post(
        f"/invoices/{invoice.id}/step-1",
        data=_step_one_form(setup, projects=("fixed",), fees=("deposit",), seen=("deposit", "later")),
    )
    assert resp.status_code == 302, resp.get_data(as_text=True)[:1000]
    kept = _reload(line)
    assert kept.unit_price == Decimal("800.00") and kept.quantity == Decimal("1")
    assert Decimal(str(_reload(invoice).total_amount)) == Decimal("800.00")


def test_recollect_keeps_hours_on_the_draft_when_their_project_becomes_fixed_fee(client, user, setup):
    _login(client, user)
    hourly = setup["hourly"]
    entry = TimeEntry.query.filter_by(project_id=hourly.id).one()
    invoice = _create_invoice(client, setup, projects=("hourly",), hours_layout="project")
    assert [item.kind for item in invoice.items.all()] == ["time"]

    set_fixed_fee(hourly, True)
    db.session.commit()
    # Another layout collects the hours again: the hours the draft already had stay available
    resp = client.post(
        f"/invoices/{invoice.id}/step-1",
        data=_step_one_form(setup, projects=("hourly",), hours_layout="person"),
    )
    assert resp.status_code == 302, resp.get_data(as_text=True)[:1000]
    invoice = _reload(invoice)
    time_lines = [item for item in invoice.items.all() if item.kind == "time"]
    assert len(time_lines) == 1
    assert Decimal(str(time_lines[0].quantity)) == Decimal("1.00")
    assert [link.time_entry_id for link in invoice.time_links.all()] == [entry.id]


@pytest.mark.parametrize("status", ["archived", "completed"])
def test_client_projects_offers_an_inactive_fixed_fee_project_only_while_it_has_an_unbilled_fee(
    client, user, setup, status
):
    _login(client, user)
    project = ProjectFactory(name=f"Dormant {status}", client_id=setup["client"].id, status=status)
    set_fixed_fee(project, True)
    db.session.commit()
    service = InvoiceStepOneService()
    assert project.id not in {p.id for p in service.client_projects(setup["client"], user)}

    fee = setup["fee"](project, "Final milestone", LAST.start, "250.00")
    assert project.id in {p.id for p in service.client_projects(setup["client"], user)}

    # Once the fee is on another bill, the inactive project with no hours is not offered again
    other = _create_invoice(client, setup, projects=("fixed",))
    add_fees_to_invoice(other, [fee.id])
    db.session.commit()
    assert project.id not in {p.id for p in service.client_projects(setup["client"], user)}


def test_a_new_bill_ticks_fixed_fee_projects_with_an_unbilled_fee_due_by_the_period_end(client, user, setup):
    _login(client, user)
    due = ProjectFactory(name="Due Retainer", client_id=setup["client"].id)
    late = ProjectFactory(name="Late Retainer", client_id=setup["client"].id)
    billed = ProjectFactory(name="Billed Retainer", client_id=setup["client"].id)
    for project in (due, late, billed):
        set_fixed_fee(project, True)
    db.session.commit()
    setup["fee"](due, "Monthly", LAST.end, "400.00")
    setup["fee"](late, "Next month", LAST.end + timedelta(days=1), "400.00")
    billed_fee = setup["fee"](billed, "Already billed", LAST.start, "300.00")
    other = _create_invoice(client, setup, projects=("hourly",))
    add_fees_to_invoice(other, [billed_fee.id])
    db.session.commit()

    html = client.get(f"/invoices/new?client_id={setup['client'].id}").get_data(as_text=True)
    checked = _checked_projects(html)
    assert due.id in checked
    assert late.id not in checked
    assert billed.id not in checked


def test_deleting_a_project_with_a_fee_on_a_bill_is_refused_every_way(client, user, setup, api_token):
    _login(client, user)
    project, _fee, _invoice = _project_with_a_billed_fee(user, setup)

    resp = client.post(f"/projects/{project.id}/delete", follow_redirects=True)
    assert resp.status_code == 200
    assert "Cannot delete project with a fee on a bill" in resp.get_data(as_text=True)
    assert db.session.get(Project, project.id) is not None

    resp = client.post("/projects/bulk-delete", data={"project_ids[]": [project.id]}, follow_redirects=True)
    assert resp.status_code == 200
    assert "Has a fee on a bill" in resp.get_data(as_text=True)
    assert db.session.get(Project, project.id) is not None

    _token, plain = api_token
    resp = client.delete(f"/api/v1/projects/{project.id}", headers={"Authorization": f"Bearer {plain}"})
    assert resp.status_code == 200  # the API archives; the project and its fee stay
    assert _reload(project).status == "archived"
    assert ProjectFee.query.filter_by(project_id=project.id).count() == 1


def test_fixed_fees_table_puts_space_between_amount_and_state(client, user, setup):
    _login(client, user)
    html = client.get(f"/projects/{setup['fixed'].id}").get_data(as_text=True)
    section = html.split('id="fixed-fees"', 1)[1]
    assert re.search(r'<th class="py-1 pl-4">\s*State\s*</th>', section)
    assert section.count('<td class="py-2 pl-4">') == 2
