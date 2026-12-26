#!/usr/bin/env python3
"""Run one compare scenario against the NEW program through its HTTP API.

Usage:
  python new.py scenarios/<name>.json --url http://127.0.0.1:<port> --out /tmp/new.json
  python new.py --print-doors

The new program (`twb`) does not exist yet. Everything below the doors table is
written so that only the marked GUESS places need checking once it does.

The doors table takes /api/v1 paths from the old API in parity/functions.csv
(kind API). Where the old program has no API door (it only had a web page), the
path is a clear guess and is marked GUESS.

Standard library only (urllib), so compare.py can run it with any Python 3.
"""

from __future__ import annotations

import argparse
import json
import os
import sys
import traceback
import urllib.error
import urllib.parse
import urllib.request
from datetime import date, datetime, timedelta
from decimal import Decimal, ROUND_HALF_UP

CENT = Decimal("0.01")

# ---------------------------------------------------------------------------
# Doors of the new program: action -> (method, path, where it comes from)
# A path may hold {placeholders} filled by the caller's keyword arguments.
# F-numbers are rows in parity/functions.csv (kind API).
# GUESS means the old API has no such door (it was a web page or service only).
# ---------------------------------------------------------------------------
DOORS = {
    # health and sign-in
    "health": ("GET", "/api/v1/health", "F00708"),
    "info": ("GET", "/api/v1/info", "F00709"),
    "login": ("POST", "/api/v1/auth/login", "F01632"),
    "me": ("GET", "/api/v1/users/me", "F01624"),
    "list_users": ("GET", "/api/v1/users", "F01623"),
    "create_user": ("POST", "/api/v1/users", "GUESS - old API v1 has GET /api/v1/users only"),
    "update_settings": ("PATCH", "/api/v1/settings", "GUESS - old API v1 has no settings door"),
    # currencies
    "list_currencies": ("GET", "/api/v1/currencies", "F05317"),
    "create_currency": ("POST", "/api/v1/currencies", "F05324"),
    "update_currency": ("PATCH", "/api/v1/currencies/{code}", "F05321"),
    # clients, projects, tasks, prices, taxes, milestones
    "create_client": ("POST", "/api/v1/clients", "F02314"),
    "update_client": ("PATCH", "/api/v1/clients/{client_id}", "F02312"),
    "get_client": ("GET", "/api/v1/clients/{client_id}", "F02306"),
    "create_project": ("POST", "/api/v1/projects", "F02813"),
    "update_project": ("PATCH", "/api/v1/projects/{project_id}", "F02811"),
    "get_project": ("GET", "/api/v1/projects/{project_id}", "F02806"),
    "create_task": ("POST", "/api/v1/tasks", "F03551"),
    "update_task": ("PATCH", "/api/v1/tasks/{task_id}", "F03549"),
    "create_rate_override": ("POST", "/api/v1/projects/{project_id}/rate-overrides", "F02815"),
    "create_tax_rule": ("POST", "/api/v1/tax-rules", "F08599"),
    "create_milestone": ("POST", "/api/v1/projects/{project_id}/milestones", "F02814"),
    # time
    "create_time_entry": ("POST", "/api/v1/time-entries", "F03973"),
    "update_time_entry": ("PATCH", "/api/v1/time-entries/{entry_id}", "F03963"),
    "get_time_entry": ("GET", "/api/v1/time-entries/{entry_id}", "F03958"),
    "list_time_entries": ("GET", "/api/v1/time-entries", "F03957"),
    # expenses, mileage, per diem, project costs
    "list_expenses": ("GET", "/api/v1/expenses", "F04613"),
    "create_expense": ("POST", "/api/v1/expenses", "F04618"),
    "update_expense": ("PATCH", "/api/v1/expenses/{expense_id}", "F04616"),
    "get_expense": ("GET", "/api/v1/expenses/{expense_id}", "F04614"),
    "create_mileage": ("POST", "/api/v1/mileage", "F04953"),
    "get_mileage": ("GET", "/api/v1/mileage/{entry_id}", "F04942"),
    "create_per_diem": ("POST", "/api/v1/per-diems", "F04955"),
    "get_per_diem": ("GET", "/api/v1/per-diems/{pd_id}", "F04945"),
    "list_project_costs": ("GET", "/api/v1/projects/{project_id}/costs", "F05320"),
    "create_project_cost": ("POST", "/api/v1/projects/{project_id}/costs", "F05326"),
    "get_project_cost": ("GET", "/api/v1/project-costs/{cost_id}", "F05319"),
    # bills
    "create_invoice": ("POST", "/api/v1/invoices", "F06024"),
    "get_invoice": ("GET", "/api/v1/invoices/{invoice_id}", "F06016"),
    "list_invoices": ("GET", "/api/v1/invoices", "F06015"),
    "update_invoice": ("PATCH", "/api/v1/invoices/{invoice_id}", "F06021"),
    "cancel_invoice": ("DELETE", "/api/v1/invoices/{invoice_id}", "F06012"),
    "add_invoice_hours": ("POST", "/api/v1/invoices/{invoice_id}/generate-from-time", "F06025"),
    "add_invoice_hours_step_one": (
        "POST",
        "/api/v1/invoices/{invoice_id}/hours",
        "GUESS - old step-one period/layout/prepaid door is a web route only",
    ),
    "set_invoice_items": ("PUT", "/api/v1/invoices/{invoice_id}/items", "F06031"),
    "add_invoice_fees": ("POST", "/api/v1/invoices/{invoice_id}/fees", "GUESS - old web /invoices/<id>/fees/add"),
    "add_invoice_costs": ("POST", "/api/v1/invoices/{invoice_id}/costs", "GUESS - old web /invoices/<id>/costs"),
    "add_invoice_expenses": ("POST", "/api/v1/invoices/{invoice_id}/expenses", "GUESS - old web /invoices/<id>/expenses"),
    "set_invoice_status": ("POST", "/api/v1/invoices/{invoice_id}/status", "GUESS - old web status routes"),
    # fixed fees
    "create_fee": ("POST", "/api/v1/projects/{project_id}/fees", "GUESS - old web /projects/<id>/fees"),
    "create_monthly_fees": ("POST", "/api/v1/projects/{project_id}/fees/monthly", "GUESS - old web /projects/<id>/fees/monthly"),
    "update_fee": ("PATCH", "/api/v1/projects/{project_id}/fees/{fee_id}", "GUESS - old web /projects/<id>/fees/<id>"),
    "delete_fee": ("DELETE", "/api/v1/projects/{project_id}/fees/{fee_id}", "GUESS - old web /projects/<id>/fees/<id>/delete"),
    # payments, credit notes, repeating bills
    "create_payment": ("POST", "/api/v1/payments", "F07563"),
    "list_payments": ("GET", "/api/v1/payments", "F07560"),
    "create_credit_note": ("POST", "/api/v1/credit-notes", "F07093"),
    "get_credit_note": ("GET", "/api/v1/credit-notes/{cn_id}", "F07089"),
    "list_credit_notes": ("GET", "/api/v1/credit-notes", "F07088"),
    "create_recurring_invoice": ("POST", "/api/v1/recurring-invoices", "F08426"),
    "get_recurring_invoice": ("GET", "/api/v1/recurring-invoices/{ri_id}", "F08421"),
    "generate_recurring_invoice": ("POST", "/api/v1/recurring-invoices/{ri_id}/generate", "F08427"),
    # reports
    "unbilled_report": ("GET", "/api/v1/reports/unbilled", "F08976"),
}
# NOTE: POST /api/v1/credit-notes in the old API makes an amount-only draft credit
# note (create_amount_credit, auto_issue=False). Full and partial credits were web
# routes there; the new door may take a "kind" body field. GUESS.
# NOTE: POST /api/v1/invoices/{id}/generate-from-time in the old API replaces the
# time lines from entry IDs. Step-one (period, layout, template, prepaid) was a web
# route; the new door may be called hours. GUESS.


class TwbError(RuntimeError):
    """A door answered with an error status."""

    def __init__(self, method, path, status, body):
        super().__init__(f"{method} {path} -> {status}: {body}")
        self.method = method
        self.path = path
        self.status = status
        self.body = body
        self.code = None
        if isinstance(body, dict):
            self.code = body.get("code")


class TwbClient:
    """One method per action; every method reads DOORS."""

    def __init__(self, base_url: str, token: str | None = None):
        self.base_url = base_url.rstrip("/")
        self.token = token

    # -- plumbing ----------------------------------------------------------
    def request(self, action: str, *, body=None, query=None, **placeholders):
        method, path_tpl, _source = DOORS[action]
        path = path_tpl
        for key, value in placeholders.items():
            path = path.replace("{" + key + "}", urllib.parse.quote(str(value), safe=""))
        if "{" in path:
            raise ValueError(f"door {action} still has a placeholder: {path}")
        url = self.base_url + path
        if query:
            pairs = [(k, v) for k, v in query.items() if v is not None]
            if pairs:
                url += "?" + urllib.parse.urlencode(pairs)
        data = None
        headers = {"Accept": "application/json", "X-TWB": "compare"}
        if self.token:
            headers["Authorization"] = f"Bearer {self.token}"
        if body is not None:
            data = json.dumps(body).encode("utf-8")
            headers["Content-Type"] = "application/json"
        req = urllib.request.Request(url, data=data, headers=headers, method=method)
        try:
            with urllib.request.urlopen(req, timeout=60) as resp:
                raw = resp.read().decode("utf-8")
                return json.loads(raw) if raw else {}
        except urllib.error.HTTPError as exc:
            raw = exc.read().decode("utf-8", errors="replace")
            try:
                parsed = json.loads(raw) if raw else {}
            except json.JSONDecodeError:
                parsed = raw
            raise TwbError(method, path, exc.code, parsed) from None

    # -- health and sign-in -----------------------------------------------
    def health(self):
        return self.request("health")

    def info(self):
        return self.request("info")

    def login(self, username, password):
        payload = self.request("login", body={"username": username, "password": password, "token": True})
        self.token = payload["token"]
        return self.token

    def me(self):
        return self.request("me")

    def list_users(self, **query):
        return self.request("list_users", query=query)

    def create_user(self, username, password, role="user", full_name=None, email=None, **extra):
        body = {"username": username, "password": password, "role": role, "full_name": full_name, "email": email, **extra}
        return self.request("create_user", body=body)

    def update_settings(self, **fields):
        return self.request("update_settings", body=fields)

    # -- currencies --------------------------------------------------------
    def list_currencies(self):
        return self.request("list_currencies")

    def create_currency(self, code, name, symbol=None, decimal_places=2, is_active=True):
        body = {"code": code, "name": name, "symbol": symbol, "decimal_places": decimal_places, "is_active": is_active}
        return self.request("create_currency", body=body)

    def update_currency(self, code, **fields):
        return self.request("update_currency", body=fields, code=code)

    # -- clients, projects, tasks, prices, taxes, milestones ---------------
    def create_client(self, name, default_hourly_rate=None, billable=True, prepaid_hours_monthly=None,
                      prepaid_reset_day=1, custom_fields=None, created_by=None, **extra):
        body = {"name": name, "default_hourly_rate": default_hourly_rate, "billable": billable,
                "prepaid_hours_monthly": prepaid_hours_monthly, "prepaid_reset_day": prepaid_reset_day,
                "custom_fields": custom_fields, "created_by": created_by, **extra}
        return self.request("create_client", body=body)

    def update_client(self, client_id, **fields):
        return self.request("update_client", body=fields, client_id=client_id)

    def get_client(self, client_id):
        return self.request("get_client", client_id=client_id)

    def create_project(self, name, client_id, hourly_rate=None, billable=True, is_fixed_fee=False,
                       budget_amount=None, budget_threshold_percent=80, estimated_hours=None,
                       status="active", created_by=None, **extra):
        body = {"name": name, "client_id": client_id, "hourly_rate": hourly_rate, "billable": billable,
                "is_fixed_fee": is_fixed_fee, "budget_amount": budget_amount,
                "budget_threshold_percent": budget_threshold_percent, "estimated_hours": estimated_hours,
                "status": status, "created_by": created_by, **extra}
        return self.request("create_project", body=body)

    def update_project(self, project_id, **fields):
        return self.request("update_project", body=fields, project_id=project_id)

    def get_project(self, project_id):
        return self.request("get_project", project_id=project_id)

    def create_task(self, project_id, name, hourly_rate=None, milestone_id=None, status="todo", created_by=None, **extra):
        body = {"project_id": project_id, "name": name, "hourly_rate": hourly_rate,
                "milestone_id": milestone_id, "status": status, "created_by": created_by, **extra}
        return self.request("create_task", body=body)

    def update_task(self, task_id, **fields):
        return self.request("update_task", body=fields, task_id=task_id)

    def create_rate_override(self, project_id, hourly_rate, user_id=None, effective_from=None, effective_to=None):
        body = {"user_id": user_id, "hourly_rate": hourly_rate,
                "effective_from": effective_from, "effective_to": effective_to}
        return self.request("create_rate_override", body=body, project_id=project_id)

    def create_tax_rule(self, name, rate_percent, client_id=None, project_id=None, country=None,
                        active=True, start_date=None, end_date=None, compound=False, inclusive=False):
        body = {"name": name, "rate_percent": rate_percent, "client_id": client_id, "project_id": project_id,
                "country": country, "active": active, "start_date": start_date, "end_date": end_date,
                "compound": compound, "inclusive": inclusive}
        return self.request("create_tax_rule", body=body)

    def create_milestone(self, project_id, name, due_date=None, status="upcoming", description=None, created_by=None):
        body = {"name": name, "due_date": due_date, "status": status,
                "description": description, "created_by": created_by}
        return self.request("create_milestone", body=body, project_id=project_id)

    # -- time --------------------------------------------------------------
    def create_time_entry(self, user_id, start_time, end_time, project_id=None, client_id=None,
                          task_id=None, duration_seconds=None, break_seconds=None, notes=None,
                          tags=None, billable=True, paid=False, invoice_number=None, **extra):
        body = {"user_id": user_id, "project_id": project_id, "client_id": client_id, "task_id": task_id,
                "start_time": start_time, "end_time": end_time, "duration_seconds": duration_seconds,
                "break_seconds": break_seconds, "notes": notes, "tags": tags, "billable": billable,
                "paid": paid, "invoice_number": invoice_number, **extra}
        return self.request("create_time_entry", body=body)

    def update_time_entry(self, entry_id, **fields):
        # Saved billable_rate / cost_rate are probably not writable through the normal
        # door (the old API hides them). GUESS if the new program allows them for admin.
        return self.request("update_time_entry", body=fields, entry_id=entry_id)

    def get_time_entry(self, entry_id):
        return self.request("get_time_entry", entry_id=entry_id)

    def list_time_entries(self, **query):
        return self.request("list_time_entries", query=query)

    # -- expenses, mileage, per diem, project costs ------------------------
    def create_expense(self, user_id, title, category, amount, expense_date, project_id=None, client_id=None,
                       currency_code=None, tax_amount=None, tax_rate=None, description=None,
                       billable=False, reimbursable=True, status=None, payment_method=None,
                       payment_date=None, tags=None, **extra):
        body = {"user_id": user_id, "title": title, "category": category, "amount": amount,
                "expense_date": expense_date, "project_id": project_id, "client_id": client_id,
                "currency_code": currency_code, "tax_amount": tax_amount, "tax_rate": tax_rate,
                "description": description, "billable": billable, "reimbursable": reimbursable,
                "status": status, "payment_method": payment_method, "payment_date": payment_date,
                "tags": tags, **extra}
        return self.request("create_expense", body=body)

    def list_expenses(self, **query):
        return self.request("list_expenses", query=query)

    def update_expense(self, expense_id, **fields):
        return self.request("update_expense", body=fields, expense_id=expense_id)

    def get_expense(self, expense_id):
        return self.request("get_expense", expense_id=expense_id)

    def create_mileage(self, user_id, trip_date, purpose, start_location, end_location, distance_km,
                       rate_per_km, project_id=None, client_id=None, currency_code=None,
                       is_round_trip=False, status="pending", create_expense=False, **extra):
        body = {"user_id": user_id, "trip_date": trip_date, "purpose": purpose,
                "start_location": start_location, "end_location": end_location,
                "distance_km": distance_km, "rate_per_km": rate_per_km, "project_id": project_id,
                "client_id": client_id, "currency_code": currency_code, "is_round_trip": is_round_trip,
                "status": status, "create_expense": create_expense, **extra}
        return self.request("create_mileage", body=body)

    def get_mileage(self, entry_id):
        return self.request("get_mileage", entry_id=entry_id)

    def create_per_diem(self, user_id, trip_purpose, start_date, end_date, country, full_day_rate,
                        half_day_rate, project_id=None, client_id=None, city=None, full_days=0,
                        half_days=0, breakfast_provided=0, lunch_provided=0, dinner_provided=0,
                        breakfast_deduction=None, lunch_deduction=None, dinner_deduction=None,
                        currency_code=None, status="pending", create_expense=False, **extra):
        body = {"user_id": user_id, "trip_purpose": trip_purpose, "start_date": start_date,
                "end_date": end_date, "country": country, "city": city, "full_day_rate": full_day_rate,
                "half_day_rate": half_day_rate, "full_days": full_days, "half_days": half_days,
                "breakfast_provided": breakfast_provided, "lunch_provided": lunch_provided,
                "dinner_provided": dinner_provided, "breakfast_deduction": breakfast_deduction,
                "lunch_deduction": lunch_deduction, "dinner_deduction": dinner_deduction,
                "project_id": project_id, "client_id": client_id, "currency_code": currency_code,
                "status": status, "create_expense": create_expense, **extra}
        return self.request("create_per_diem", body=body)

    def get_per_diem(self, pd_id):
        return self.request("get_per_diem", pd_id=pd_id)

    def create_project_cost(self, project_id, user_id, description, category, amount, cost_date,
                            billable=True, currency_code=None, notes=None):
        body = {"user_id": user_id, "description": description, "category": category, "amount": amount,
                "cost_date": cost_date, "billable": billable, "currency_code": currency_code, "notes": notes}
        return self.request("create_project_cost", body=body, project_id=project_id)

    def list_project_costs(self, project_id):
        return self.request("list_project_costs", project_id=project_id)

    def get_project_cost(self, cost_id):
        return self.request("get_project_cost", cost_id=cost_id)

    # -- bills -------------------------------------------------------------
    def create_invoice(self, client_id, client_name, due_date, project_id=None, issue_date=None,
                       tax_rate=None, tax2_rate=None, tax2_compound=False, currency_code=None,
                       discount_percent=None, discount_amount=None, notes=None, **extra):
        body = {"client_id": client_id, "client_name": client_name, "due_date": due_date,
                "project_id": project_id, "issue_date": issue_date, "tax_rate": tax_rate,
                "tax2_rate": tax2_rate, "tax2_compound": tax2_compound, "currency_code": currency_code,
                "discount_percent": discount_percent, "discount_amount": discount_amount,
                "notes": notes, **extra}
        return self.request("create_invoice", body=body)

    def get_invoice(self, invoice_id):
        return self.request("get_invoice", invoice_id=invoice_id)

    def list_invoices(self, **query):
        return self.request("list_invoices", query=query)

    def update_invoice(self, invoice_id, **fields):
        return self.request("update_invoice", body=fields, invoice_id=invoice_id)

    def cancel_invoice(self, invoice_id):
        return self.request("cancel_invoice", invoice_id=invoice_id)

    def add_invoice_hours(self, invoice_id, time_entry_ids, hours_layout=None, line_template=None,
                          replace_existing=True):
        body = {"time_entry_ids": time_entry_ids, "hours_layout": hours_layout,
                "line_template": line_template, "replace_existing": replace_existing}
        return self.request("add_invoice_hours", body=body, invoice_id=invoice_id)

    def add_invoice_hours_step_one(self, invoice_id, **selection):
        # GUESS: body mirrors StepOneSelection: client_id, project_ids, period, layout,
        # template, client_entries, no_project. Old API has no door for this.
        return self.request("add_invoice_hours_step_one", body=selection, invoice_id=invoice_id)

    def set_invoice_items(self, invoice_id, items):
        return self.request("set_invoice_items", body={"items": items}, invoice_id=invoice_id)

    def add_invoice_fees(self, invoice_id, fee_ids):
        return self.request("add_invoice_fees", body={"fee_ids": fee_ids}, invoice_id=invoice_id)

    def add_invoice_costs(self, invoice_id, cost_ids, layout="cost", expense_ids=None):
        body = {"cost_ids": cost_ids, "expense_ids": expense_ids or [], "layout": layout}
        return self.request("add_invoice_costs", body=body, invoice_id=invoice_id)

    def add_invoice_expenses(self, invoice_id, expense_ids):
        return self.request("add_invoice_expenses", body={"expense_ids": expense_ids}, invoice_id=invoice_id)

    def set_invoice_status(self, invoice_id, status, force=False):
        return self.request("set_invoice_status", body={"status": status, "force": force}, invoice_id=invoice_id)

    # -- fixed fees --------------------------------------------------------
    def create_fee(self, project_id, name, fee_date, amount, created_by=None):
        body = {"name": name, "fee_date": fee_date, "amount": amount, "created_by": created_by}
        return self.request("create_fee", body=body, project_id=project_id)

    def create_monthly_fees(self, project_id, name, amount, first_date, months, created_by=None):
        body = {"name": name, "amount": amount, "first_date": first_date, "months": months,
                "created_by": created_by}
        return self.request("create_monthly_fees", body=body, project_id=project_id)

    def update_fee(self, project_id, fee_id, **fields):
        return self.request("update_fee", body=fields, project_id=project_id, fee_id=fee_id)

    def delete_fee(self, project_id, fee_id):
        return self.request("delete_fee", project_id=project_id, fee_id=fee_id)

    # -- payments, credit notes, repeating bills ---------------------------
    def create_payment(self, invoice_id, amount, payment_date=None, method=None, reference=None,
                       notes=None, status="completed", currency=None):
        body = {"invoice_id": invoice_id, "amount": amount, "payment_date": payment_date,
                "method": method, "reference": reference, "notes": notes, "status": status,
                "currency": currency}
        return self.request("create_payment", body=body)

    def list_payments(self, **query):
        return self.request("list_payments", query=query)

    def create_credit_note(self, invoice_id, kind="amount", amount=None, reason=None,
                           description=None, items=None, auto_issue=False):
        # GUESS: old POST /api/v1/credit-notes makes an amount credit only (auto_issue
        # false). full/partial and auto_issue are additions from the old web routes.
        body = {"invoice_id": invoice_id, "kind": kind, "amount": amount, "reason": reason,
                "description": description, "items": items, "auto_issue": auto_issue}
        return self.request("create_credit_note", body=body)

    def get_credit_note(self, cn_id):
        return self.request("get_credit_note", cn_id=cn_id)

    def list_credit_notes(self, **query):
        return self.request("list_credit_notes", query=query)

    def create_recurring_invoice(self, name, project_id, client_id, frequency, next_run_date,
                                 interval=1, start_date=None, end_date=None, client_name=None,
                                 due_date_days=30, tax_rate=0, tax2_rate=None, tax2_compound=False,
                                 currency_code=None, auto_include_time_entries=True,
                                 auto_send=False, is_active=True, created_by=None):
        body = {"name": name, "project_id": project_id, "client_id": client_id, "frequency": frequency,
                "next_run_date": next_run_date, "interval": interval, "start_date": start_date,
                "end_date": end_date, "client_name": client_name, "due_date_days": due_date_days,
                "tax_rate": tax_rate, "tax2_rate": tax2_rate, "tax2_compound": tax2_compound,
                "currency_code": currency_code, "auto_include_time_entries": auto_include_time_entries,
                "auto_send": auto_send, "is_active": is_active, "created_by": created_by}
        return self.request("create_recurring_invoice", body=body)

    def get_recurring_invoice(self, ri_id):
        return self.request("get_recurring_invoice", ri_id=ri_id)

    def generate_recurring_invoice(self, ri_id, force=True):
        return self.request("generate_recurring_invoice", body={"force": force}, ri_id=ri_id)

    def unbilled_report(self, **query):
        return self.request("unbilled_report", query=query)


# ---------------------------------------------------------------------------
# Canonical result: the same shape as old.py writes.
# Field names follow the old API (invoice.to_dict, item.to_dict, time entry
# to_dict). Anything the old API does not return is marked GUESS.
# ---------------------------------------------------------------------------
def D(value, default=None):
    if value is None or value == "":
        return default
    return Decimal(str(value))


def money(value):
    if value is None:
        return "0.00"
    return format(Decimal(str(value)).quantize(CENT, rounding=ROUND_HALF_UP), "f")


def exact(value):
    if value is None:
        return None
    number = Decimal(str(value))
    if number == 0:
        return "0"
    return format(number.normalize(), "f")


def _id(payload, *keys):
    if isinstance(payload, dict):
        for layer in (payload, payload.get("invoice") or {}, payload.get("credit_note") or {},
                      payload.get("payment") or {}, payload.get("entry") or {}, payload.get("client") or {},
                      payload.get("project") or {}, payload.get("task") or {}, payload.get("fee") or {},
                      payload.get("expense") or {}, payload.get("mileage") or {}, payload.get("per_diem") or {},
                      payload.get("cost") or {}, payload.get("recurring_invoice") or {},
                      payload.get("data") or {}):
            if isinstance(layer, dict):
                for key in keys:
                    if layer.get(key) is not None:
                        return layer[key]
    return None


def _iso(value):
    return value.isoformat() if hasattr(value, "isoformat") else value


def run_scenario(client: TwbClient, sc: dict) -> dict:
    """Do the same steps as old.py, in the same order, through the API."""
    events = []
    # ---- office settings (GUESS: no old API v1 settings door) -------------
    office = sc.get("office") or {}
    settings_body = {
        "timezone": office.get("timezone"),
        "currency": office.get("currency"),
        "invoice_group_time_entries": office.get("invoice_group_time_entries"),
        "rounding_minutes": (office.get("rounding") or {}).get("minutes"),
        "rounding_method": (office.get("rounding") or {}).get("method"),
        "rounding_minimum_minutes": (office.get("rounding") or {}).get("minimum_minutes"),
        "rounding_enforce_global": (office.get("rounding") or {}).get("enforce_global"),
        "date_format": office.get("date_format"),
    }
    try:
        client.update_settings(**{k: v for k, v in settings_body.items() if v is not None})
    except TwbError as exc:
        events.append({"action": "settings", "ok": False, "error": exc.code or str(exc.status)})

    # ---- currencies -------------------------------------------------------
    for row in sc.get("currencies") or []:
        client.create_currency(row["code"], row.get("name", row["code"]), row.get("symbol"),
                               int(row.get("decimal_places", 2)), bool(row.get("is_active", True)))

    # ---- users ------------------------------------------------------------
    users = {}
    for spec in sc.get("users") or []:
        try:
            created = client.create_user(
                spec["name"], os.environ.get("TWB_TEST_PASSWORD", "compare-test-pass"),
                spec.get("role", "user"), spec.get("full_name"), spec.get("email"),
                rounding=spec.get("rounding") or {}, cost_rates=spec.get("cost_rates") or [],
            )
        except TwbError:
            # An admin may already exist (owner). Look it up.
            listed = client.list_users()
            rows = listed.get("items") or listed.get("users") or []
            match = next((u for u in rows if u.get("username") == spec["name"]), None)
            if match is None:
                raise
            created = match
        users[spec["key"]] = _id(created, "id", "user_id")

    # ---- clients ----------------------------------------------------------
    clients = {}
    for spec in sc.get("clients") or []:
        custom = {}
        if spec.get("currency"):
            custom["currency"] = spec["currency"]
        if spec.get("tax_rate") is not None:
            custom["default_tax_rate"] = str(spec["tax_rate"])
        created = client.create_client(
            spec["name"], spec.get("default_hourly_rate"), bool(spec.get("billable", True)),
            spec.get("prepaid_hours_monthly"), spec.get("prepaid_reset_day", 1), custom or None,
        )
        clients[spec["key"]] = _id(created, "id", "client_id")

    # ---- projects ---------------------------------------------------------
    projects = {}
    for spec in sc.get("projects") or []:
        created = client.create_project(
            spec["name"], clients[spec["client"]], spec.get("hourly_rate"),
            bool(spec.get("billable", True)), bool(spec.get("is_fixed_fee", False)),
            spec.get("budget_amount"), spec.get("budget_threshold_percent", 80),
            spec.get("estimated_hours"), spec.get("status", "active"),
        )
        projects[spec["key"]] = _id(created, "id", "project_id")

    # ---- rate overrides ---------------------------------------------------
    for spec in sc.get("rate_overrides") or []:
        client.create_rate_override(
            projects[spec["project"]], spec["rate"],
            users[spec["user"]] if spec.get("user") else None,
            spec.get("from"), spec.get("to"),
        )

    # ---- tax rules --------------------------------------------------------
    for spec in sc.get("tax_rules") or []:
        client.create_tax_rule(
            spec["name"], spec["rate"],
            clients[spec["client"]] if spec.get("client") else None,
            projects[spec["project"]] if spec.get("project") else None,
            spec.get("country"), bool(spec.get("active", True)), spec.get("from"), spec.get("to"),
            bool(spec.get("compound", False)), bool(spec.get("inclusive", False)),
        )

    # ---- milestones -------------------------------------------------------
    milestones = {}
    for spec in sc.get("milestones") or []:
        created = client.create_milestone(
            projects[spec["project"]], spec["name"], spec.get("due_date"),
            spec.get("status", "upcoming"), spec.get("description"),
        )
        milestones[spec["key"]] = _id(created, "id", "milestone_id")

    # ---- tasks ------------------------------------------------------------
    tasks = {}
    for spec in sc.get("tasks") or []:
        created = client.create_task(
            projects[spec["project"]], spec["name"], spec.get("hourly_rate"),
            milestones[spec["milestone"]] if spec.get("milestone") else None,
            spec.get("status", "todo"),
        )
        tasks[spec["key"]] = _id(created, "id", "task_id")

    # ---- time entries -----------------------------------------------------
    entries = {}
    for spec in sc.get("time_entries") or []:
        created = client.create_time_entry(
            users[spec["user"]], spec["start"], spec["end"],
            projects[spec["project"]] if spec.get("project") else None,
            clients[spec["client"]] if spec.get("client") else None,
            tasks[spec["task"]] if spec.get("task") else None,
            spec.get("duration_seconds"), spec.get("break_seconds"), spec.get("notes"),
            spec.get("tags"), bool(spec.get("billable", True)), bool(spec.get("paid", False)),
            spec.get("invoice_number"),
        )
        entry_id = _id(created, "id", "entry_id")
        saved = {}
        if spec.get("saved_rate") is not None:
            saved["billable_rate"] = spec["saved_rate"]
        if spec.get("cost_rate") is not None:
            saved["cost_rate"] = spec["cost_rate"]
        if saved:
            # GUESS: normal API may hide or refuse rates; admin may set them here.
            try:
                client.update_time_entry(entry_id, **saved)
            except TwbError as exc:
                events.append({"action": "set_entry_rate", "entry": spec["key"], "ok": False,
                               "error": exc.code or str(exc.status)})
        entries[spec["key"]] = entry_id

    # ---- expenses, mileage, per diem, project costs ----------------------
    expenses = {}
    for spec in sc.get("expenses") or []:
        created = client.create_expense(
            users[spec["user"]], spec["title"], spec.get("category", "other"), spec["amount"],
            spec["date"], projects[spec["project"]] if spec.get("project") else None,
            clients[spec["client"]] if spec.get("client") else None, spec.get("currency"),
            spec.get("tax_amount"), spec.get("tax_rate"), spec.get("description"),
            bool(spec.get("billable", False)), bool(spec.get("reimbursable", True)),
            spec.get("status"), spec.get("payment_method"), spec.get("payment_date"), spec.get("tags"),
        )
        expenses[spec["key"]] = _id(created, "id", "expense_id")
    mileage_ids = {}
    for spec in sc.get("mileage") or []:
        created = client.create_mileage(
            users[spec["user"]], spec["date"], spec["purpose"], spec["start_location"],
            spec["end_location"], spec["distance_km"], spec["rate_per_km"],
            projects[spec["project"]] if spec.get("project") else None,
            clients[spec["client"]] if spec.get("client") else None, spec.get("currency"),
            bool(spec.get("is_round_trip", False)), spec.get("status", "pending"),
            bool(spec.get("create_expense", False)),
        )
        mileage_ids[spec.get("key")] = _id(created, "id", "entry_id")
    per_diem_ids = {}
    for spec in sc.get("per_diems") or []:
        created = client.create_per_diem(
            users[spec["user"]], spec["purpose"], spec["start"], spec["end"], spec["country"],
            spec["full_day_rate"], spec["half_day_rate"],
            projects[spec["project"]] if spec.get("project") else None,
            clients[spec["client"]] if spec.get("client") else None, spec.get("city"),
            int(spec.get("full_days", 0)), int(spec.get("half_days", 0)),
            int(spec.get("breakfast_provided", 0)), int(spec.get("lunch_provided", 0)),
            int(spec.get("dinner_provided", 0)), spec.get("breakfast_deduction"),
            spec.get("lunch_deduction"), spec.get("dinner_deduction"), spec.get("currency"),
            spec.get("status", "pending"), bool(spec.get("create_expense", False)),
        )
        per_diem_ids[spec.get("key")] = _id(created, "id", "pd_id")
    for spec in sc.get("project_costs") or []:
        client.create_project_cost(
            projects[spec["project"]], users[spec["user"]], spec["description"],
            spec.get("category", "other"), spec["amount"], spec["date"],
            bool(spec.get("billable", True)), spec.get("currency"),
        )

    # ---- fixed fees -------------------------------------------------------
    fees = {}
    fee_by_name = {}
    fee_project = {}
    for spec in sc.get("fees") or []:
        created = client.create_fee(projects[spec["project"]], spec["name"], spec["date"], spec["amount"])
        fee_id = _id(created, "id", "fee_id")
        fees[spec["key"]] = fee_id
        fee_by_name.setdefault(spec["name"], []).append(fee_id)
        fee_project[spec["name"]] = projects[spec["project"]]
    for spec in sc.get("monthly_fees") or []:
        created = client.create_monthly_fees(
            projects[spec["project"]], spec["name"], spec["amount"], spec["first_date"], int(spec["months"]),
        )
        rows = created.get("fees") or created.get("items") or ([created] if created.get("id") else [])
        ids = [_id({"fee": row}, "id") for row in rows]
        fees[spec["key"]] = ids[0] if ids else None
        fee_by_name.setdefault(spec["name"], []).extend(ids)
        fee_project[spec["name"]] = projects[spec["project"]]

    # ---- bills ------------------------------------------------------------
    bill_ids = {}
    bill_order = []
    bill_meta = {}
    for spec in sc.get("bills") or []:
        project_id = projects[spec["project"]] if spec.get("project") else None
        client_id = clients[spec["client"]]
        created = client.create_invoice(
            client_id, _client_name(sc, spec["client"]), spec.get("due_date"),
            project_id, spec.get("issue_date"), spec.get("tax_rate"), spec.get("tax2_rate"),
            bool(spec.get("tax2_compound", False)), spec.get("currency"),
            spec.get("discount_percent"), spec.get("discount_amount"),
        )
        invoice_id = _id(created, "id", "invoice_id")
        bill_ids[spec["key"]] = invoice_id
        bill_order.append(spec["key"])
        bill_meta[invoice_id] = {"client": spec["client"], "project": spec.get("project"),
                                 "recurring": None}
        warnings = []
        hours_cfg = spec.get("hours")
        if hours_cfg:
            selection = {
                "client_id": client_id,
                "project_ids": [projects[k] for k in (hours_cfg.get("projects") or ([spec["project"]] if spec.get("project") else []))],
                "period": hours_cfg.get("period") or {},
                "layout": hours_cfg.get("layout"),
                "template": hours_cfg.get("template"),
                "client_entries": bool(hours_cfg.get("client_entries", not spec.get("project"))),
                "no_project": not bool(spec.get("project")),
            }
            result = client.add_invoice_hours_step_one(invoice_id, **selection)
            warnings.extend(result.get("warnings") or [])
        if spec.get("lines"):
            items = []
            for line in spec["lines"]:
                items.append({
                    "description": line["description"],
                    "quantity": line["quantity"],
                    "unit_price": line["unit_price"],
                    "tax_rate": line.get("tax_rate"),
                    "tax2_applies": bool(line.get("tax2_applies", True)),
                    "vat_category": line.get("vat_category"),
                    "discount_percent": line.get("discount_percent"),
                    "discount_amount": line.get("discount_amount"),
                    "kind": line.get("kind", "manual_hours" if line.get("hours") else "manual"),
                    "position": line.get("position"),
                })
            client.set_invoice_items(invoice_id, items)
        if spec.get("fees"):
            names = spec["fees"]
            if names == "*" or names == ["*"]:
                fee_ids = [fid for name, ids in fee_by_name.items()
                           if fee_project.get(name) == project_id for fid in ids]
            else:
                fee_ids = [fid for name in names for fid in fee_by_name.get(name, [])]
            if fee_ids:
                client.add_invoice_fees(invoice_id, fee_ids)
        cost_spec = spec.get("costs")
        exp_spec = spec.get("expenses")
        if cost_spec or exp_spec:
            cost_ids = []
            layout = "cost"
            if isinstance(cost_spec, dict):
                layout = cost_spec.get("layout") or "cost"
                wanted_costs = cost_spec.get("items", "*")
            else:
                wanted_costs = cost_spec or []
            if cost_spec and project_id is not None:
                listed = client.list_project_costs(project_id)
                costs_list = listed.get("costs") or listed.get("items") or []
                if wanted_costs not in ("*", ["*"]):
                    wanted_descriptions = set(wanted_costs)
                    costs_list = [c for c in costs_list if c.get("description") in wanted_descriptions]
                cost_ids = [c["id"] for c in costs_list if not c.get("invoice_id")]
            expense_ids = []
            if exp_spec:
                listed = client.list_expenses(per_page=100)
                exp_rows = listed.get("expenses") or listed.get("items") or []
                if exp_spec == "*" or exp_spec == ["*"]:
                    chosen = [e for e in exp_rows if not e.get("invoice_id")]
                else:
                    wanted_titles = set(exp_spec)
                    chosen = [e for e in exp_rows if not e.get("invoice_id")
                              and e.get("title") in wanted_titles]
                expense_ids = [e["id"] for e in chosen]
            client.add_invoice_costs(invoice_id, cost_ids, layout, expense_ids)
        if spec.get("status") and spec.get("status") != "draft":
            client.set_invoice_status(invoice_id, spec["status"])
        for payment in spec.get("payments") or []:
            try:
                client.create_payment(
                    invoice_id, payment["amount"], payment.get("date"), payment.get("method"),
                    payment.get("reference"), payment.get("notes"), payment.get("status", "completed"),
                )
                events.append({"action": "payment", "bill": spec["key"], "ok": True, "error": None})
            except TwbError as exc:
                events.append({"action": "payment", "bill": spec["key"], "ok": False,
                               "error": exc.code or "error"})
        for credit in spec.get("credits") or []:
            kind = credit.get("kind", "full")
            items = None
            if kind == "partial":
                items = []
                detail = client.get_invoice(invoice_id).get("invoice") or {}
                rows = sorted(detail.get("items") or [], key=lambda i: (i.get("position") or 0, i.get("id") or 0))
                for wanted in credit.get("items") or []:
                    target = wanted.get("line")
                    row = rows[int(target)] if not isinstance(target, str) else next(
                        (i for i in rows if i.get("description") == target), None)
                    items.append({"invoice_item_id": row["id"], "quantity": wanted.get("quantity")})
            created_cn = client.create_credit_note(
                invoice_id, kind, credit.get("amount"), credit.get("reason"),
                credit.get("description"), items, bool(credit.get("auto_issue", kind != "full")),
            )
            events.append({"action": "credit", "bill": spec["key"], "ok": True, "error": None,
                           "credit": _id(created_cn, "id", "credit_note_id")})
        if warnings:
            events.append({"action": "warnings", "bill": spec["key"], "warnings": warnings})

    # ---- recurring bills --------------------------------------------------
    recurring_out = []
    for spec in sc.get("recurring_bills") or []:
        created = client.create_recurring_invoice(
            spec["name"], projects[spec["project"]], clients[spec["client"]], spec["frequency"],
            spec["next_run_date"], int(spec.get("interval", 1)), spec.get("start_date"),
            spec.get("end_date"), _client_name(sc, spec["client"]), int(spec.get("due_date_days", 30)),
            spec.get("tax_rate", 0), spec.get("tax2_rate"), bool(spec.get("tax2_compound", False)),
            spec.get("currency"), bool(spec.get("auto_include_time_entries", True)),
            False, bool(spec.get("is_active", True)),
        )
        ri_id = _id(created, "id", "recurring_invoice_id")
        generated = []
        for index, gen in enumerate(spec.get("generations") or [{"force": True}], start=1):
            try:
                result = client.generate_recurring_invoice(ri_id, bool(gen.get("force", True)))
                inv = result.get("invoice") if isinstance(result, dict) else None
                if inv:
                    gkey = f"{spec['key']}#{index}"
                    gid = _id(inv, "id", "invoice_id")
                    bill_ids[gkey] = gid
                    bill_order.append(gkey)
                    bill_meta[gid] = {"client": spec["client"], "project": spec.get("project"),
                                      "recurring": spec["key"]}
                    generated.append(gkey)
                else:
                    events.append({"action": "recurring_skipped", "recurring": spec["key"], "generation": index})
            except TwbError:
                events.append({"action": "recurring_skipped", "recurring": spec["key"], "generation": index})
        final = client.get_recurring_invoice(ri_id)
        ri = final.get("recurring_invoice") or final
        recurring_out.append({
            "key": spec["key"],
            "frequency": ri.get("frequency"),
            "interval": ri.get("interval"),
            "next_run_date": _iso(ri.get("next_run_date")),
            "start_date": _iso(ri.get("start_date")),
            "generated": generated,
            "tax_rate": exact(ri.get("tax_rate")),
            "tax2_rate": exact(ri.get("tax2_rate")) if ri.get("tax2_rate") is not None else None,
            "tax2_compound": bool(ri.get("tax2_compound")),
        })

    # ---- fee checks -------------------------------------------------------
    fee_checks = []
    for check in sc.get("fee_checks") or []:
        key = next((k for k, v in fees.items() if k == check["fee"]), None)
        fee_id = fees.get(key)
        project_id = next((projects[s["project"]] for s in (sc.get("fees") or []) if s["key"] == key), None)
        try:
            if check.get("action", "update") == "update":
                fields = {k: check[k] for k in ("name", "date", "amount") if k in check}
                client.update_fee(project_id, fee_id, **fields)
            else:
                client.delete_fee(project_id, fee_id)
            fee_checks.append({"check": check.get("key"), "ok": True, "code": None})
        except TwbError as exc:
            fee_checks.append({"check": check.get("key"), "ok": False, "code": exc.code or "error"})

    # ---- read back (GUESS field names follow the old API) ----------------
    def invoice_out(invoice_id, key):
        detail = client.get_invoice(invoice_id)
        inv = detail.get("invoice") or detail
        items = sorted(inv.get("items") or [], key=lambda i: (i.get("position") or 0, i.get("id") or 0))
        lines = []
        for item in items:
            lines.append({
                "position": int(item.get("position") or 0),
                "kind": item.get("kind", "manual"),
                "description": item.get("description"),
                "quantity": money(item.get("quantity")),
                "unit_price": money(item.get("unit_price")),
                "total_amount": money(item.get("total_amount")),
                "line_net": money(item.get("line_net", item.get("total_amount"))),
                "tax_rate": exact(item.get("tax_rate")) if item.get("tax_rate") is not None else None,
                "tax2_applies": bool(item.get("tax2_applies", True)),
                "vat_category": item.get("vat_category"),
                "discount_percent": money(item.get("discount_percent") or 0),
                "discount_amount": money(item.get("discount_amount") or 0),
                "time_entries": item.get("time_entries") or [],
            })
        tax_lines = inv.get("tax_lines") or []
        return {
            "key": key,
            "invoice_number": inv.get("invoice_number"),
            "status": inv.get("status"),
            "payment_status": inv.get("payment_status"),
            "issue_date": _iso(inv.get("issue_date")),
            "due_date": _iso(inv.get("due_date")),
            "currency": inv.get("currency_code"),
            "client": (bill_meta.get(invoice_id) or {}).get("client"),
            "project": (bill_meta.get(invoice_id) or {}).get("project"),
            "recurring_invoice": (bill_meta.get(invoice_id) or {}).get("recurring"),
            "subtotal": money(inv.get("subtotal")),
            "discount_percent": money(inv.get("discount_percent") or 0),
            "discount_amount": money(inv.get("discount_amount") or 0),
            "tax_rate": exact(inv.get("tax_rate")),
            "tax_amount": money(inv.get("tax_amount")),
            "tax2_rate": exact(inv.get("tax2_rate")) if inv.get("tax2_rate") is not None else None,
            "tax2_compound": bool(inv.get("tax2_compound")),
            "tax2_amount": money(inv.get("tax2_amount") or 0),
            "first_tax_amount": money(D(inv.get("tax_amount") or 0) - D(inv.get("tax2_amount") or 0)),
            "total_amount": money(inv.get("total_amount")),
            "amount_paid": money(inv.get("amount_paid") or 0),
            "outstanding_amount": money(inv.get("outstanding_amount")),
            "late_fee_amount": money(inv.get("late_fee_amount") or 0),
            "is_overdue": bool(inv.get("is_overdue")),
            "lines": lines,
            "prepaid_links": inv.get("prepaid_links") or [],
            "tax_lines": [
                {"kind": t.get("kind"), "rate": exact(t.get("rate")),
                 "compound": bool(t.get("compound")), "taxable": money(t.get("taxable")),
                 "amount": money(t.get("amount"))}
                for t in tax_lines
            ],
            "tax_breakdown": [
                {"category": t.get("category", "S"), "rate": exact(t.get("rate")),
                 "taxable": money(t.get("taxable")), "tax": money(t.get("amount"))}
                for t in tax_lines if t.get("kind", "first") == "first"
            ],
            "tax_rows": _merged_tax_rows(tax_lines),
            "payments": [
                {"amount": money(p.get("amount")), "date": _iso(p.get("payment_date")),
                 "method": p.get("method"), "status": p.get("status")}
                for p in sorted(inv.get("payments") or [], key=lambda p: p.get("id") or 0)
            ],
            "credits": inv.get("credits") or [],
            "expenses": inv.get("expenses") or [],
        }

    bills_out = [invoice_out(bill_ids[key], key) for key in bill_order]

    # Hours: the old API hides the saved rate on a time entry, so ask the time entry.
    # GUESS: the new program may return rate/amount and prepaid_hours on the entry.
    user_by_id = {uid: key for key, uid in users.items()}
    project_by_id = {pid: key for key, pid in projects.items()}
    client_by_id = {cid: key for key, cid in clients.items()}
    task_by_id = {tid: key for key, tid in tasks.items()}
    hours_out = []
    for key in sorted(entries.keys()):
        entry = client.get_time_entry(entries[key])
        row = entry.get("time_entry") or entry.get("entry") or entry
        secs = int(row.get("duration_seconds") or 0)
        hours = (Decimal(secs) / Decimal("3600")).quantize(CENT, rounding=ROUND_HALF_UP)
        rate = row.get("rate", row.get("billable_rate"))
        prepaid = row.get("prepaid_hours", 0)
        hours_out.append({
            "key": key,
            "user": user_by_id.get(row.get("user_id")),
            "project": project_by_id.get(row.get("project_id")),
            "client": client_by_id.get(row.get("client_id")),
            "task": task_by_id.get(row.get("task_id")),
            "start": _iso(row.get("start_time")),
            "end": _iso(row.get("end_time")),
            "duration_seconds": secs,
            "break_seconds": int(row.get("break_seconds") or 0),
            "hours": money(hours),
            "billable": bool(row.get("billable")),
            "paid": bool(row.get("paid")),
            "invoice_number": row.get("invoice_number"),
            "saved_rate": exact(rate) if rate is not None else None,
            "rate": exact(rate or 0),
            "rate_found": row.get("rate_found", rate is not None),
            "amount": money(hours * D(rate or 0)),
            "cost_rate": None,
            "cost_amount": "0.00",
            "prepaid_hours": money(prepaid or 0),
        })

    return {
        "scenario": sc["name"],
        "clock": sc.get("clock"),
        "events": events,
        "hours": hours_out,
        "bills": bills_out,
        "recurring": recurring_out,
        "fee_checks": fee_checks,
        "report": {
            "hours_total_seconds": sum(h["duration_seconds"] for h in hours_out),
            # GUESS: no old API door for billable_money, budget_money, weekly sums,
            # labour cost, prepaid ledger/summaries, fee totals or milestones.
            "billable_money": "0.00",
            "budget_money": "0.00",
            "labor_cost": {"cost": "0.00", "hours": "0.00", "unknown_hours": "0.00"},
            "weekly": [],
            "projects": _projects_report(client, sc, projects),
            "clients": _clients_report(client, sc, clients),
            "prepaid": [],
            "prepaid_summaries": [],
            "expenses": _expenses_report(client, sc),
            "mileage": _mileage_report(client, sc, mileage_ids),
            "per_diems": _per_diem_report(client, sc, per_diem_ids),
            "fees": [],
            "fee_totals": {},
            "milestones": [],
            "currencies": _currencies_report(client),
            "today": None,
        },
    }


def _merged_tax_rows(tax_lines):
    """Printed tax rows: one per kind and rate, like app.utils.tax_rates.merge_tax_lines."""
    rows = {}
    for line in tax_lines:
        key = (line.get("kind", "first"), exact(line.get("rate")) or "0")
        row = rows.setdefault(key, {
            "kind": key[0], "rate": key[1],
            "compound": bool(line.get("compound")), "amount": Decimal("0.00"),
        })
        row["amount"] += D(line.get("amount"), Decimal("0.00"))
    return [{"kind": r["kind"], "rate": r["rate"], "compound": r["compound"], "amount": money(r["amount"])}
            for r in rows.values()]


def _projects_report(client, sc, projects):
    out = []
    for key in sorted(projects.keys()):
        data = client.get_project(projects[key])
        row = data.get("project") or data
        out.append({
            "key": key,
            "hourly_rate": exact(row.get("hourly_rate")) if row.get("hourly_rate") is not None else None,
            "is_fixed_fee": bool(row.get("is_fixed_fee")),
            "estimated_cost": money(row.get("estimated_cost") or 0),
            "budget_consumed_amount": money(row.get("budget_consumed_amount") or 0),
            "budget_amount": money(row.get("budget_amount")) if row.get("budget_amount") is not None else None,
            "budget_threshold_percent": int(row.get("budget_threshold_percent") or 80),
            "budget_threshold_exceeded": bool(row.get("budget_threshold_exceeded")),
            "total_project_value": money(row.get("total_project_value") or 0),
            "total_hours": money(row.get("total_hours") or 0),
            "total_billable_hours": money(row.get("total_billable_hours") or 0),
            "total_billable_costs": money(row.get("total_billable_costs") or 0),
        })
    return out


def _clients_report(client, sc, clients):
    out = []
    for key in sorted(clients.keys()):
        data = client.get_client(clients[key])
        row = data.get("client") or data
        out.append({
            "key": key,
            "default_hourly_rate": exact(row.get("default_hourly_rate"))
            if row.get("default_hourly_rate") is not None else None,
            "billable": bool(row.get("billable", True)),
            # GUESS: the old client JSON has no estimated_total_cost field.
            "estimated_total_cost": money(row.get("estimated_total_cost") or 0),
            "prepaid_hours_monthly": exact(row.get("prepaid_hours_monthly"))
            if row.get("prepaid_hours_monthly") is not None else None,
            "prepaid_reset_day": int(row.get("prepaid_reset_day") or 1),
        })
    return out


def _expenses_report(client, sc):
    out = []
    listed = client.list_expenses(per_page=100)
    rows = listed.get("expenses") or listed.get("items") or []
    for spec in sc.get("expenses") or []:
        match = next((e for e in rows if e.get("title") == spec["title"]), None)
        if match is None:
            continue
        e = client.get_expense(match["id"]).get("expense") or match
        out.append({
            "key": spec["key"],
            "title": e.get("title"),
            "amount": money(e.get("amount")),
            "tax_amount": money(e.get("tax_amount") or 0),
            "tax_rate": exact(e.get("tax_rate") or 0),
            "total_amount": money(e.get("total_amount")),
            "status": e.get("status"),
            "invoiced": bool(e.get("invoiced")),
            "invoice": e.get("invoice_id"),
        })
    return out


def _mileage_report(client, sc, mileage_ids):
    out = []
    for spec in sc.get("mileage") or []:
        entry_id = mileage_ids.get(spec.get("key"))
        if entry_id is None:
            continue
        data = client.get_mileage(entry_id)
        row = data.get("mileage") or data.get("entry") or data
        out.append({
            "key": spec.get("key"),
            "calculated_amount": money(row.get("calculated_amount")),
            "total_amount": money(row.get("total_amount")),
            "total_distance_km": money(row.get("total_distance_km")),
            "distance_miles": exact(row.get("distance_miles")) if row.get("distance_miles") else None,
            "is_round_trip": bool(row.get("is_round_trip")),
            "expense_title": row.get("expense_title"),
            "expense_amount": money(row.get("expense_amount")) if row.get("expense_amount") is not None else None,
            "expense_total": money(row.get("expense_total")) if row.get("expense_total") is not None else None,
        })
    return out


def _per_diem_report(client, sc, per_diem_ids):
    out = []
    for spec in sc.get("per_diems") or []:
        pd_id = per_diem_ids.get(spec.get("key"))
        if pd_id is None:
            continue
        data = client.get_per_diem(pd_id)
        row = data.get("per_diem") or data
        out.append({
            "key": spec.get("key"),
            "full_days": int(row.get("full_days") or 0),
            "half_days": int(row.get("half_days") or 0),
            "total_days": exact(row.get("total_days")),
            "calculated_amount": money(row.get("calculated_amount")),
            "expense_title": row.get("expense_title"),
            "expense_amount": money(row.get("expense_amount")) if row.get("expense_amount") is not None else None,
        })
    return out


def _currencies_report(client):
    data = client.list_currencies()
    rows = data.get("currencies") or data.get("items") or []
    return [{"code": c.get("code"), "decimal_places": int(c.get("decimal_places", 2))}
            for c in sorted(rows, key=lambda c: c.get("code") or "")]


def _client_name(sc, client_key):
    for spec in sc.get("clients") or []:
        if spec["key"] == client_key:
            return spec["name"]
    return client_key


def main(argv=None) -> int:
    parser = argparse.ArgumentParser(description="Run one compare scenario against the new program.")
    parser.add_argument("scenario", nargs="?", help="path to a scenario json")
    parser.add_argument("--url", help="base URL of the running twb program")
    parser.add_argument("--out", help="where to write the new results json")
    parser.add_argument("--print-doors", action="store_true", help="print the doors table and exit")
    args = parser.parse_args(argv)
    if args.print_doors:
        print(json.dumps({k: {"method": v[0], "path": v[1], "source": v[2]} for k, v in DOORS.items()},
                         indent=2))
        return 0
    if not args.scenario or not args.url or not args.out:
        parser.print_help()
        return 2
    with open(args.scenario, encoding="utf-8") as handle:
        sc = json.load(handle)
    client = TwbClient(args.url)
    username = os.environ.get("TWB_ADMIN_USERNAME", "owner")
    password = os.environ.get("TWB_ADMIN_PASSWORD", "compare-test-pass")
    try:
        client.login(username, password)
    except TwbError as exc:
        # The new program may use a different setup / sign-in flow. Say so plainly.
        sys.stderr.write(f"new.py: sign-in failed: {exc}\n")
        return 3
    try:
        results = run_scenario(client, sc)
    except Exception:
        traceback.print_exc()
        return 1
    os.makedirs(os.path.dirname(os.path.abspath(args.out)), exist_ok=True)
    with open(args.out, "w", encoding="utf-8", newline="\n") as handle:
        json.dump(results, handle, indent=2, sort_keys=True, ensure_ascii=False)
        handle.write("\n")
    print(f"ok {results['scenario']}: {len(results['hours'])} hours, {len(results['bills'])} bills, "
          f"{len(results['events'])} events")
    return 0


if __name__ == "__main__":
    sys.exit(main())
