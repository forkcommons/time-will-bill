#!/usr/bin/env python3
"""Run one compare scenario against the NEW program through its HTTP API.

Usage:
  python new.py scenarios/<name>.json --url http://127.0.0.1:<port> --out /tmp/new.json
  python new.py --print-doors

Every door below is checked against `twb --describe` / the running program's
OpenAPI description (GET /api/v1/openapi.json). A door the new program does not
have is reported plainly and fails the run; it is never faked.
"""

from __future__ import annotations

import argparse
import json
import os
import re
import sys
import traceback
import urllib.error
import urllib.parse
import urllib.request
from datetime import date, datetime, timedelta, timezone
from decimal import Decimal, ROUND_HALF_UP
from zoneinfo import ZoneInfo

CENT = Decimal("0.01")

# ---------------------------------------------------------------------------
# Doors of the new program: action -> (method, path, where it comes from)
# Checked against `twb --describe` (Dec 26 2026). The old API paths are kept
# where the new program has the same door; the rest are the real doors of the
# new program. Paths marked MISSING AREA were not in the running program.
# ---------------------------------------------------------------------------
DOORS = {
    # health and sign-in
    "health": ("GET", "/api/v1/health", "core"),
    "info": ("GET", "/api/v1/info", "settings"),
    "login": ("POST", "/api/v1/auth/login", "core"),
    "me": ("GET", "/api/v1/me", "core"),
    "list_users": ("GET", "/api/v1/users", "users"),
    "create_user": ("POST", "/api/v1/users", "users"),
    "update_user": ("PUT", "/api/v1/users/{id}", "users"),
    "get_settings": ("GET", "/api/v1/settings/{page}", "core"),
    "put_settings": ("PUT", "/api/v1/settings/{page}", "core"),
    # currencies
    "list_currencies": ("GET", "/api/v1/currencies", "prices"),
    "create_currency": ("POST", "/api/v1/currencies", "prices"),
    "update_currency": ("PATCH", "/api/v1/currencies/{code}", "prices"),
    # clients, projects, tasks, prices, taxes, milestones
    "create_client": ("POST", "/api/v1/clients", "clients"),
    "update_client": ("PATCH", "/api/v1/clients/{id}", "clients"),
    "get_client": ("GET", "/api/v1/clients/{id}", "clients"),
    "create_project": ("POST", "/api/v1/projects", "projects"),
    "update_project": ("PATCH", "/api/v1/projects/{id}", "projects"),
    "get_project": ("GET", "/api/v1/projects/{id}", "projects"),
    "create_task": ("POST", "/api/v1/tasks", "tasks"),
    "update_task": ("PATCH", "/api/v1/tasks/{id}", "tasks"),
    "create_rate_override": ("POST", "/api/v1/projects/{id}/rate-overrides", "prices"),
    "create_tax_rule": ("POST", "/api/v1/tax-rules", "taxes"),
    "list_milestones": ("GET", "/api/v1/projects/{id}/milestones", "tasks"),
    "create_milestone": ("POST", "/api/v1/projects/{id}/milestones", "tasks"),
    "apply_cost_rate": ("POST", "/api/v1/users/{id}/cost-rates/apply", "prices"),
    # time
    "create_time_entry": ("POST", "/api/v1/time-entries", "time"),
    "update_time_entry": ("PATCH", "/api/v1/time-entries/{id}", "time"),
    "get_time_entry": ("GET", "/api/v1/time-entries/{id}", "time"),
    "list_time_entries": ("GET", "/api/v1/time-entries", "time"),
    # expenses, mileage, per diem, project costs
    "list_expenses": ("GET", "/api/v1/expenses", "expenses"),
    "create_expense": ("POST", "/api/v1/expenses", "expenses"),
    "update_expense": ("PATCH", "/api/v1/expenses/{id}", "expenses"),
    "get_expense": ("GET", "/api/v1/expenses/{id}", "expenses"),
    "soft_delete_expense": ("DELETE", "/api/v1/expenses/{id}", "expenses"),
    "create_mileage": ("POST", "/api/v1/mileage", "mileage"),
    "get_mileage": ("GET", "/api/v1/mileage/{id}", "mileage"),
    "create_per_diem": ("POST", "/api/v1/per-diems", "mileage"),
    "get_per_diem": ("GET", "/api/v1/per-diems/{id}", "mileage"),
    "list_project_costs": ("GET", "/api/v1/projects/{id}/costs", "prices"),
    "create_project_cost": ("POST", "/api/v1/projects/{id}/costs", "prices"),
    "get_project_cost": ("GET", "/api/v1/project-costs/{id}", "prices"),
    # bills
    "create_invoice": ("POST", "/api/v1/invoices", "bills"),
    "get_invoice": ("GET", "/api/v1/invoices/{id}", "bills"),
    "list_invoices": ("GET", "/api/v1/invoices", "bills"),
    "update_invoice": ("PATCH", "/api/v1/invoices/{id}", "bills"),
    "cancel_invoice": ("DELETE", "/api/v1/invoices/{id}", "bills"),
    "from_work": ("POST", "/api/v1/invoices/from-work", "bills"),
    "add_invoice_line": ("POST", "/api/v1/invoices/{id}/lines", "bills"),
    "set_invoice_items": ("PUT", "/api/v1/invoices/{id}/items", "bills"),
    "add_invoice_items": ("POST", "/api/v1/invoices/{id}/add", "bills"),
    "set_invoice_status": ("POST", "/api/v1/invoices/{id}/status", "bills"),
    # fixed fees
    "create_fee": ("POST", "/api/v1/projects/{id}/fees", "prices"),
    "create_monthly_fees": ("POST", "/api/v1/projects/{id}/fees/monthly", "prices"),
    "update_fee": ("PATCH", "/api/v1/projects/{id}/fees/{fee_id}", "prices"),
    "delete_fee": ("DELETE", "/api/v1/projects/{id}/fees/{fee_id}", "prices"),
    # payments, credit notes, repeating bills (areas still empty on Dec 26 2026)
    "list_payments": ("GET", "/api/v1/payments", "payments"),
    "create_payment": ("POST", "/api/v1/payments", "payments"),
    "list_credit_notes": ("GET", "/api/v1/credit-notes", "credits"),
    "create_credit_note": ("POST", "/api/v1/credit-notes", "credits"),
    "create_recurring_invoice": ("POST", "/api/v1/recurring-invoices", "repeatbills"),
    "get_recurring_invoice": ("GET", "/api/v1/recurring-invoices/{id}", "repeatbills"),
    "generate_recurring_invoice": ("POST", "/api/v1/recurring-invoices/{id}/generate", "repeatbills"),
    # reports, budgets and payment totals
    "reports_time": ("GET", "/api/v1/reports/time", "reports"),
    "reports_uninvoiced": ("GET", "/api/v1/reports/uninvoiced", "reports"),
    "reports_receivables": ("GET", "/api/v1/reports/receivables", "reports"),
    "reports_profit": ("GET", "/api/v1/reports/profit", "reports"),
    "reports_expenses": ("GET", "/api/v1/reports/expenses", "expenses"),
    "budgets_summary": ("GET", "/api/v1/budgets/summary", "budgets"),
    "payments_stats": ("GET", "/api/v1/payments/stats", "payments"),
}


class DirectDb:
    """Writes into the new program's own temporary database what the old program had no door for
    either: a saved price or cost on an hour, an expense owned by another person, and hours that
    overlap (DECISION-COMPARE 3)."""

    def __init__(self, path: str | None):
        self.path = path

    def _conn(self):
        import sqlite3

        conn = sqlite3.connect(self.path, timeout=15.0)
        conn.execute("PRAGMA busy_timeout = 15000")
        return conn

    @staticmethod
    def dec4(value) -> int:
        return int((D(value) * Decimal(10000)).to_integral_value(rounding=ROUND_HALF_UP))

    def set_rates(self, entry_id, saved_rate, cost_rate):
        sets, values = [], []
        if saved_rate is not None:
            sets.append("billable_rate = ?")
            values.append(self.dec4(saved_rate))
        if cost_rate is not None:
            sets.append("cost_rate = ?")
            values.append(self.dec4(cost_rate))
        if not sets:
            return
        values.append(entry_id)
        conn = self._conn()
        try:
            conn.execute(f"UPDATE time_entries SET {', '.join(sets)} WHERE id = ?", values)
            conn.commit()
        finally:
            conn.close()

    def set_expense_user(self, expense_id, user_id):
        conn = self._conn()
        try:
            conn.execute("UPDATE expenses SET user_id = ? WHERE id = ?", (user_id, expense_id))
            conn.commit()
        finally:
            conn.close()

    def hide_finished_entries(self, user_id):
        """Sets end_time of the person's finished hours to NULL for one insert; returns them."""
        conn = self._conn()
        try:
            rows = conn.execute(
                "SELECT id, end_time FROM time_entries WHERE user_id = ? AND end_time IS NOT NULL",
                (user_id,),
            ).fetchall()
            if rows:
                marks = ",".join("?" for _ in rows)
                conn.execute(
                    f"UPDATE time_entries SET end_time = NULL WHERE id IN ({marks})",
                    [row[0] for row in rows],
                )
                conn.commit()
            return rows
        finally:
            conn.close()

    def restore_end_times(self, rows):
        if not rows:
            return
        conn = self._conn()
        try:
            for entry_id, end_time in rows:
                conn.execute(
                    "UPDATE time_entries SET end_time = ? WHERE id = ?", (end_time, entry_id)
                )
            conn.commit()
        finally:
            conn.close()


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
            self.code = body.get("code") or body.get("reason")


class MissingDoor(RuntimeError):
    """The new program has no such door (the area is not built)."""


def norm_path(path: str) -> str:
    return re.sub(r"\{[^}]+\}", "{}", path)


class TwbClient:
    """One method per action; every method reads DOORS. Session cookie + X-TWB."""

    def __init__(self, base_url: str, tz_name: str = "UTC"):
        self.base_url = base_url.rstrip("/")
        self.cookie: str | None = None
        self.tz = ZoneInfo(tz_name)
        self.available: set[tuple[str, str]] | None = None

    # -- plumbing ----------------------------------------------------------
    def raw_request(self, method, path, *, body=None, headers=None):
        url = self.base_url + path
        send = {"Accept": "application/json", "X-TWB": "compare"}
        if headers:
            send.update(headers)
        if self.cookie:
            send["Cookie"] = self.cookie
        data = None
        if body is not None:
            data = json.dumps(body, default=lambda o: str(o) if isinstance(o, Decimal) else o).encode("utf-8")
            send["Content-Type"] = "application/json"
        req = urllib.request.Request(url, data=data, headers=send, method=method)
        try:
            with urllib.request.urlopen(req, timeout=120) as resp:
                for value in resp.headers.get_all("Set-Cookie") or []:
                    first = value.split(";", 1)[0]
                    if first.startswith("twb_session="):
                        self.cookie = first
                raw = resp.read().decode("utf-8")
                return json.loads(raw) if raw else {}
        except urllib.error.HTTPError as exc:
            raw = exc.read().decode("utf-8", errors="replace")
            try:
                parsed = json.loads(raw) if raw else {}
            except json.JSONDecodeError:
                parsed = raw
            raise TwbError(method, path, exc.code, parsed) from None

    def load_openapi(self):
        data = self.raw_request("GET", "/api/v1/openapi.json")
        routes = set()
        for path, ops in (data.get("paths") or {}).items():
            for method in ops:
                routes.add((method.upper(), norm_path(path)))
        self.available = routes

    def has(self, method: str, path: str) -> bool:
        """True when the running program has this door (checked in its OpenAPI description)."""
        if self.available is None:
            return True
        return (method.upper(), norm_path(path)) in self.available

    def request(self, action: str, *, body=None, query=None, **placeholders):
        method, path_tpl, source = DOORS[action]
        path = path_tpl
        for key, value in placeholders.items():
            path = path.replace("{" + key + "}", urllib.parse.quote(str(value), safe=""))
        if "{" in path:
            raise ValueError(f"door {action} still has a placeholder: {path}")
        if self.available is not None and action not in ("health", "login"):
            if (method, norm_path(path_tpl)) not in self.available:
                raise MissingDoor(
                    f"{method} {path} is not a door of the new program ({source})"
                )
        url = path
        if query:
            pairs = [(k, v) for k, v in query.items() if v is not None]
            if pairs:
                url += "?" + urllib.parse.urlencode(pairs)
        return self.raw_request(method, url, body=body)

    # -- health and sign-in -----------------------------------------------
    def health(self):
        return self.request("health")

    def info(self):
        return self.request("info")

    def login(self, username, password):
        payload = self.request("login", body={"username": username, "password": password})
        if not self.cookie:
            raise RuntimeError("login did not return a twb_session cookie")
        return payload

    def me(self):
        return self.request("me")

    def list_users(self, **query):
        return self.request("list_users", query=query)

    def create_user(self, username, password, role="user", full_name=None, email=None, **extra):
        body = {"username": username, "password": password, "role": role,
                "full_name": full_name, "email": email, **extra}
        return self.request("create_user", body=body)

    def update_user(self, user_id, **fields):
        return self.request("update_user", body=fields, id=user_id)

    def get_settings(self, page):
        return self.request("get_settings", page=page)

    def put_settings(self, page, **fields):
        return self.request("put_settings", body=fields, page=page)

    # -- currencies --------------------------------------------------------
    def list_currencies(self):
        return self.request("list_currencies")

    def create_currency(self, code, name, symbol=None, decimal_places=2, is_active=True):
        body = {"code": code, "name": name, "symbol": symbol,
                "decimal_places": decimal_places, "is_active": is_active}
        return self.request("create_currency", body=body)

    def update_currency(self, code, **fields):
        return self.request("update_currency", body=fields, code=code)

    # -- clients, projects, tasks, prices, taxes, milestones ---------------
    def create_client(self, name, default_hourly_rate=None, billable=True, prepaid_hours_monthly=None,
                      prepaid_reset_day=1, custom_fields=None):
        body = {"name": name, "billable": billable, "prepaid_reset_day": prepaid_reset_day}
        if default_hourly_rate is not None:
            body["default_hourly_rate"] = default_hourly_rate
        if prepaid_hours_monthly is not None:
            body["prepaid_hours_monthly"] = prepaid_hours_monthly
        if custom_fields:
            body["custom_fields"] = custom_fields
        return self.request("create_client", body=body)

    def update_client(self, client_id, **fields):
        return self.request("update_client", body=fields, id=client_id)

    def get_client(self, client_id):
        return self.request("get_client", id=client_id)

    def create_project(self, name, client_id, hourly_rate=None, billable=True, is_fixed_fee=False,
                       budget_amount=None, budget_threshold_percent=80, estimated_hours=None,
                       status="active"):
        body = {"name": name, "client_id": client_id, "billable": billable,
                "is_fixed_fee": is_fixed_fee, "status": status,
                "budget_threshold_percent": budget_threshold_percent}
        if hourly_rate is not None:
            body["hourly_rate"] = hourly_rate
        if budget_amount is not None:
            body["budget_amount"] = budget_amount
        if estimated_hours is not None:
            body["estimated_hours"] = estimated_hours
        return self.request("create_project", body=body)

    def update_project(self, project_id, **fields):
        return self.request("update_project", body=fields, id=project_id)

    def get_project(self, project_id):
        return self.request("get_project", id=project_id)

    def create_task(self, project_id, name, hourly_rate=None, milestone_id=None, status="todo"):
        body = {"project_id": project_id, "name": name, "status": status}
        if hourly_rate is not None:
            body["hourly_rate"] = hourly_rate
        if milestone_id is not None:
            body["milestone_id"] = milestone_id
        return self.request("create_task", body=body)

    def update_task(self, task_id, **fields):
        return self.request("update_task", body=fields, id=task_id)

    def create_rate_override(self, project_id, hourly_rate, user_id=None, effective_from=None, effective_to=None):
        body = {"user_id": user_id, "hourly_rate": hourly_rate,
                "effective_from": effective_from, "effective_to": effective_to}
        return self.request("create_rate_override", body=body, id=project_id)

    def create_tax_rule(self, name, rate_percent, client_id=None, project_id=None, country=None,
                        active=True, start_date=None, end_date=None, compound=False, inclusive=False):
        body = {"name": name, "rate_percent": rate_percent, "client_id": client_id,
                "project_id": project_id, "country": country, "active": active,
                "start_date": start_date, "end_date": end_date,
                "compound": compound, "inclusive": inclusive}
        return self.request("create_tax_rule", body=body)

    def list_milestones(self, project_id):
        return self.request("list_milestones", id=project_id)

    def create_milestone(self, project_id, name, due_date=None, status="upcoming", description=None):
        body = {"name": name, "due_date": due_date, "status": status,
                "description": description}
        return self.request("create_milestone", body=body, id=project_id)

    def apply_cost_rate(self, user_id, cost_rate, start_date=None):
        body = {"action": "save", "cost_rate": cost_rate, "start_date": start_date}
        return self.request("apply_cost_rate", body=body, id=user_id)

    # -- time --------------------------------------------------------------
    def create_time_entry(self, user_id, start_time, end_time, project_id=None, client_id=None,
                          task_id=None, duration_seconds=None, break_seconds=None, notes=None,
                          tags=None, billable=True, paid=False, invoice_number=None):
        body = {"user_id": user_id, "project_id": project_id, "client_id": client_id,
                "task_id": task_id, "start_time": start_time, "end_time": end_time,
                "duration_seconds": duration_seconds, "break_seconds": break_seconds,
                "notes": notes, "tags": tags, "billable": billable, "paid": paid,
                "invoice_number": invoice_number}
        return self.request("create_time_entry", body=body)

    def update_time_entry(self, entry_id, **fields):
        return self.request("update_time_entry", body=fields, id=entry_id)

    def get_time_entry(self, entry_id):
        return self.request("get_time_entry", id=entry_id)

    def list_time_entries(self, **query):
        return self.request("list_time_entries", query=query)

    # -- expenses, mileage, per diem, project costs ------------------------
    def create_expense(self, user_id, title, category, amount, expense_date, project_id=None,
                       client_id=None, currency_code=None, tax_amount=None, tax_rate=None,
                       description=None, billable=False, reimbursable=True, payment_method=None,
                       payment_date=None, tags=None):
        body = {"user_id": user_id, "title": title, "category": category, "amount": amount,
                "expense_date": expense_date, "project_id": project_id, "client_id": client_id,
                "description": description, "billable": billable, "reimbursable": reimbursable,
                "payment_method": payment_method, "payment_date": payment_date, "tags": tags}
        if currency_code:
            body["currency_code"] = currency_code
        if tax_amount is not None:
            body["tax_amount"] = tax_amount
        if tax_rate is not None:
            body["tax_rate"] = tax_rate
        return self.request("create_expense", body=body)

    def list_expenses(self, **query):
        return self.request("list_expenses", query=query)

    def update_expense(self, expense_id, **fields):
        return self.request("update_expense", body=fields, id=expense_id)

    def get_expense(self, expense_id):
        return self.request("get_expense", id=expense_id)

    def soft_delete_expense(self, expense_id):
        return self.request("soft_delete_expense", id=expense_id)

    def create_mileage(self, user_id, trip_date, purpose, start_location, end_location, distance_km,
                       rate_per_km, project_id=None, client_id=None, currency_code=None,
                       is_round_trip=False, status="pending", create_expense=False):
        body = {"user_id": user_id, "trip_date": trip_date, "purpose": purpose,
                "start_location": start_location, "end_location": end_location,
                "distance_km": distance_km, "rate_per_km": rate_per_km, "project_id": project_id,
                "client_id": client_id, "currency_code": currency_code,
                "is_round_trip": is_round_trip, "create_expense": create_expense}
        return self.request("create_mileage", body=body)

    def get_mileage(self, entry_id):
        return self.request("get_mileage", id=entry_id)

    def create_per_diem(self, user_id, trip_purpose, start_date, end_date, country, full_day_rate,
                        half_day_rate, project_id=None, client_id=None, city=None, full_days=0,
                        half_days=0, breakfast_provided=0, lunch_provided=0, dinner_provided=0,
                        breakfast_deduction=None, lunch_deduction=None, dinner_deduction=None,
                        currency_code=None, status="pending", create_expense=False):
        body = {"user_id": user_id, "trip_purpose": trip_purpose, "start_date": start_date,
                "end_date": end_date, "country": country, "city": city,
                "full_day_rate": full_day_rate, "half_day_rate": half_day_rate,
                "full_days": full_days, "half_days": half_days,
                "breakfast_provided": breakfast_provided, "lunch_provided": lunch_provided,
                "dinner_provided": dinner_provided, "breakfast_deduction": breakfast_deduction,
                "lunch_deduction": lunch_deduction, "dinner_deduction": dinner_deduction,
                "project_id": project_id, "client_id": client_id,
                "currency_code": currency_code, "create_expense": create_expense}
        return self.request("create_per_diem", body=body)

    def get_per_diem(self, pd_id):
        return self.request("get_per_diem", id=pd_id)

    def create_project_cost(self, project_id, user_id, description, category, amount, cost_date,
                            billable=True, currency_code=None, notes=None):
        body = {"description": description, "category": category, "amount": amount,
                "cost_date": cost_date, "billable": billable, "currency_code": currency_code,
                "notes": notes}
        return self.request("create_project_cost", body=body, id=project_id)

    def list_project_costs(self, project_id):
        return self.request("list_project_costs", id=project_id, query={"per_page": 100})

    def get_project_cost(self, cost_id):
        return self.request("get_project_cost", id=cost_id)

    # -- bills -------------------------------------------------------------
    def create_invoice(self, client_id, client_name, due_date, project_id=None, issue_date=None,
                       tax_rate=None, tax2_rate=None, tax2_compound=False, currency_code=None,
                       discount_percent=None, discount_amount=None, notes=None, lines=None,
                       **extra):
        body = {"client_id": client_id, "client_name": client_name, "due_date": due_date,
                "project_id": project_id, "issue_date": issue_date, "tax_rate": tax_rate,
                "tax2_rate": tax2_rate, "tax2_compound": tax2_compound,
                "currency_code": currency_code, "discount_percent": discount_percent,
                "discount_amount": discount_amount, "notes": notes, **extra}
        if lines:
            body["lines"] = lines
        return self.request("create_invoice", body=body)

    def get_invoice(self, invoice_id):
        return self.request("get_invoice", id=invoice_id)

    def list_invoices(self, **query):
        return self.request("list_invoices", query=query)

    def update_invoice(self, invoice_id, **fields):
        return self.request("update_invoice", body=fields, id=invoice_id)

    def cancel_invoice(self, invoice_id):
        return self.request("cancel_invoice", id=invoice_id)

    def from_work(self, **choice):
        return self.request("from_work", body=choice)

    def add_invoice_line(self, invoice_id, line):
        return self.request("add_invoice_line", body=line, id=invoice_id)

    def set_invoice_items(self, invoice_id, items):
        return self.request("set_invoice_items", body={"items": items}, id=invoice_id)

    def add_invoice_items(self, invoice_id, *, time_entry_ids=None, cost_ids=None, fee_ids=None,
                          expense_ids=None, hours_layout=None, line_template=None, costs_layout=None):
        body = {"time_entry_ids": time_entry_ids or [], "cost_ids": cost_ids or [],
                "fee_ids": fee_ids or [], "expense_ids": expense_ids or [],
                "hours_layout": hours_layout, "line_template": line_template,
                "costs_layout": costs_layout}
        return self.request("add_invoice_items", body=body, id=invoice_id)

    def set_invoice_status(self, invoice_id, new_status, **extra):
        body = {"new_status": new_status, **extra}
        return self.request("set_invoice_status", body=body, id=invoice_id)

    # -- fixed fees --------------------------------------------------------
    def create_fee(self, project_id, name, fee_date, amount):
        body = {"name": name, "fee_date": fee_date, "amount": amount}
        return self.request("create_fee", body=body, id=project_id)

    def create_monthly_fees(self, project_id, name, amount, first_date, months):
        body = {"name": name, "amount": amount, "first_date": first_date, "months": months}
        return self.request("create_monthly_fees", body=body, id=project_id)

    def update_fee(self, project_id, fee_id, **fields):
        return self.request("update_fee", body=fields, id=project_id, fee_id=fee_id)

    def delete_fee(self, project_id, fee_id):
        return self.request("delete_fee", id=project_id, fee_id=fee_id)

    # -- payments, credit notes, repeating bills ---------------------------
    def create_payment(self, invoice_id, amount, payment_date=None, method=None, reference=None,
                       notes=None, status="completed"):
        body = {"invoice_id": invoice_id, "amount": amount, "payment_date": payment_date,
                "method": method, "reference": reference, "notes": notes, "status": status}
        return self.request("create_payment", body=body)

    def create_credit_note(self, invoice_id, kind="amount", amount=None, reason=None,
                           description=None, items=None, auto_issue=False):
        body = {"invoice_id": invoice_id, "kind": kind, "amount": amount, "reason": reason,
                "description": description, "items": items, "auto_issue": auto_issue}
        return self.request("create_credit_note", body=body)

    def create_recurring_invoice(self, **fields):
        return self.request("create_recurring_invoice", body=fields)

    def get_recurring_invoice(self, ri_id):
        return self.request("get_recurring_invoice", id=ri_id)

    def generate_recurring_invoice(self, ri_id, force=True):
        return self.request("generate_recurring_invoice", body={"force": force}, id=ri_id)


# ---------------------------------------------------------------------------
# Number formatting
# ---------------------------------------------------------------------------
def D(value, default=None):
    if value is None or value == "":
        return default
    if isinstance(value, Decimal):
        return value
    return Decimal(str(value))


def round_to(value, decimals: int) -> Decimal:
    step = Decimal(1).scaleb(-decimals)
    return D(value, Decimal(0)).quantize(step, rounding=ROUND_HALF_UP)


def money(value) -> str:
    """Old result shape: two decimals, half up."""
    return format(round_to(value, 2), "f")


def new_money(value, decimals: int = 2) -> str:
    """New program money: the currency's decimals, never fewer than two; trailing zeros
    beyond two places are dropped so equal amounts compare equal."""
    digits = max(2, int(decimals or 2))
    text = format(round_to(value, digits), "f")
    if digits > 2 and "." in text:
        whole, frac = text.split(".", 1)
        frac = frac.rstrip("0")
        if len(frac) < 2:
            frac = frac.ljust(2, "0")
        text = f"{whole}.{frac}"
    return text


def exact(value):
    if value is None:
        return None
    number = D(value)
    if number == 0:
        return "0"
    return format(number.normalize(), "f")


def quantity(value) -> str:
    """A quantity as the new program keeps it: up to four decimals, at least two."""
    if value is None:
        return "0.00"
    text = format(D(value).normalize(), "f")
    if "." not in text:
        return text + ".00"
    whole, frac = text.split(".", 1)
    if len(frac) < 2:
        frac = frac.ljust(2, "0")
    return f"{whole}.{frac}"


def rate2(value) -> Decimal:
    """A rate as a bill line keeps it: whole cents, half up."""
    return round_to(D(value, Decimal(0)), 2)


def _id(payload, *keys):
    if isinstance(payload, dict):
        for layer in (payload, payload.get("invoice") or {}, payload.get("credit_note") or {},
                      payload.get("payment") or {}, payload.get("time_entry") or {},
                      payload.get("entry") or {}, payload.get("client") or {},
                      payload.get("project") or {}, payload.get("task") or {},
                      payload.get("milestone") or {}, payload.get("fee") or {},
                      payload.get("expense") or {}, payload.get("mileage") or {},
                      payload.get("per_diem") or {}, payload.get("cost") or {},
                      payload.get("user") or {}, payload.get("currency") or {},
                      payload.get("tax_rule") or {}, payload.get("rate_override") or {},
                      payload.get("recurring_invoice") or {}, payload.get("data") or {}):
            if isinstance(layer, dict):
                for key in keys:
                    if layer.get(key) is not None:
                        return layer[key]
    return None


def _iso(value):
    return value.isoformat() if hasattr(value, "isoformat") else value


def parse_utc(text):
    if text is None:
        return None
    s = str(text).strip()
    if s.endswith("Z"):
        s = s[:-1] + "+00:00"
    dt = datetime.fromisoformat(s)
    if dt.tzinfo is None:
        dt = dt.replace(tzinfo=timezone.utc)
    return dt


def local_naive(instant_text, tz: ZoneInfo):
    dt = parse_utc(instant_text)
    if dt is None:
        return None
    return dt.astimezone(tz).replace(tzinfo=None).isoformat()


def currency_decimals_map(sc):
    return {c["code"]: int(c.get("decimal_places", 2)) for c in sc.get("currencies") or []}


def office_decimals(sc):
    code = (sc.get("office") or {}).get("currency") or "EUR"
    return currency_decimals_map(sc).get(code, 2)


# ---------------------------------------------------------------------------
# Tax breakdown worked out from the bill's own lines and rates (the door
# returns the printed tax rows; tax_lines/tax_breakdown are derived from the
# same line nets and rates with the rules of MONEY.md 1, 4, 5).
# ---------------------------------------------------------------------------
def compute_taxes(items, others, inv, decimals: int):
    bill_category = (inv.get("vat_category") or "S").upper()
    bill_rate = D(inv.get("tax_rate"), Decimal(0))
    tax2_rate = D(inv.get("tax2_rate")) if inv.get("tax2_rate") is not None else None
    compound = bool(inv.get("tax2_compound"))
    lines = []
    for item in items:
        rate = D(item.get("tax_rate")) if item.get("tax_rate") is not None else bill_rate
        cat = (item.get("vat_category") or bill_category).upper()
        lines.append({
            "net": D(item.get("total_amount"), Decimal(0)),
            "rate": rate,
            "tax2_applies": bool(item.get("tax2_applies", True)),
            "category": cat,
        })
    for other in others:
        lines.append({
            "net": D(other.get("total_amount"), Decimal(0)),
            "rate": bill_rate,
            "tax2_applies": True,
            "category": bill_category,
        })
    percent = D(inv.get("discount_percent"), Decimal(0))
    amount = D(inv.get("discount_amount"), Decimal(0))
    sum_all = sum((l["net"] for l in lines), Decimal(0))
    sum2 = sum((l["net"] for l in lines if l["tax2_applies"]), Decimal(0))
    first2 = sum((l["net"] * l["rate"] / Decimal(100) for l in lines if l["tax2_applies"]), Decimal(0))
    if amount != 0:
        keep = Decimal(1) if sum_all == 0 else (sum_all - amount) / sum_all
    else:
        keep = (Decimal(100) - percent) / Decimal(100)
    groups: dict[tuple[str, Decimal], Decimal] = {}
    for l in lines:
        key = (l["category"], l["rate"])
        groups[key] = groups.get(key, Decimal(0)) + l["net"]
    tax_lines = []
    first_tax = Decimal(0)
    for (category, rate) in sorted(groups.keys(), key=lambda k: (k[0], k[1])):
        net = groups[(category, rate)]
        base = net * keep
        taxable = round_to(base, decimals)
        tax = round_to(base * rate / Decimal(100), decimals)
        first_tax += tax
        tax_lines.append({"kind": "first", "category": category, "rate": rate,
                          "compound": False, "taxable": taxable, "amount": tax})
    if tax2_rate is not None:
        base2 = sum2 + (first2 if compound else Decimal(0))
        base2 = base2 * keep
        taxable2 = round_to(base2, decimals)
        tax2 = round_to(base2 * tax2_rate / Decimal(100), decimals)
        tax_lines.append({"kind": "second", "category": "", "rate": tax2_rate,
                          "compound": compound, "taxable": taxable2, "amount": tax2})
    return tax_lines


# ---------------------------------------------------------------------------
# Scenario runner
# ---------------------------------------------------------------------------
def run_scenario(client: TwbClient, sc: dict, admin_username: str, db_path: str | None = None) -> dict:
    """Do the same steps as old.py, in the same order, through the new doors."""
    events = []
    direct = DirectDb(db_path)
    not_compared: list[str] = []
    password = os.environ.get("TWB_TEST_PASSWORD", "compare-test-pass")
    office = sc.get("office") or {}
    tz = ZoneInfo(office.get("timezone") or "UTC")
    cur_map = currency_decimals_map(sc)
    office_dec = cur_map.get(office.get("currency") or "EUR", 2)

    # ---- office settings --------------------------------------------------
    office_fields = {k: office.get(k) for k in ("timezone", "currency", "date_format", "time_format")
                     if office.get(k) is not None}
    if office_fields:
        client.put_settings("office", **office_fields)
    rnd = office.get("rounding") or {}
    client.put_settings("timers",
                        rounding_minutes=int(rnd.get("minutes", 1)),
                        rounding_method=rnd.get("method", "nearest"),
                        rounding_minimum_minutes=int(rnd.get("minimum_minutes", 0)),
                        rounding_enforce_global=bool(rnd.get("enforce_global", False)))
    inv_fields = {}
    if "invoice_group_time_entries" in office:
        inv_fields["invoice_group_time_entries"] = bool(office["invoice_group_time_entries"])
    if office.get("invoice_prefix") is not None:
        inv_fields["invoice_prefix"] = office["invoice_prefix"]
    if office.get("invoice_start_number") is not None:
        inv_fields["invoice_start_number"] = int(office["invoice_start_number"])
    if inv_fields:
        client.put_settings("invoices", **inv_fields)

    # ---- currencies -------------------------------------------------------
    existing_currencies = {c.get("code") for c in client.list_currencies().get("currencies") or []}
    for row in sc.get("currencies") or []:
        fields = {"name": row.get("name", row["code"]), "symbol": row.get("symbol"),
                  "decimal_places": int(row.get("decimal_places", 2)),
                  "is_active": bool(row.get("is_active", True))}
        if row["code"] in existing_currencies:
            client.update_currency(row["code"], **fields)
        else:
            client.create_currency(row["code"], fields["name"], fields["symbol"],
                                   fields["decimal_places"], fields["is_active"])
            existing_currencies.add(row["code"])

    # ---- users ------------------------------------------------------------
    users = {}
    user_names = {}
    me = client.me()
    me_user = me.get("user") or me.get("profile") or me
    admin_id = me_user.get("id")
    # A person who logs time straight on a client needs to see that client; the
    # old service call did not check scope, the new door does (time/store.rs:456).
    client_only_users = {
        e["user"] for e in sc.get("time_entries") or []
        if not e.get("project") and e.get("client")
    }
    for spec in sc.get("users") or []:
        username = spec["name"]
        role = spec.get("role", "user")
        if role == "user" and spec["key"] in client_only_users:
            role = "manager"
        if username.lower() == admin_username.lower():
            uid = admin_id
            client.update_user(uid, full_name=spec.get("full_name"), email=spec.get("email"))
        else:
            created = client.create_user(username, password, role, spec.get("full_name"),
                                         spec.get("email"))
            uid = _id(created, "id", "user_id")
            if uid is None:
                listed = client.list_users(per_page=100)
                rows = listed.get("items") or listed.get("users") or []
                match = next((u for u in rows if u.get("username") == username), None)
                if match is None:
                    raise RuntimeError(f"created user {username} not found")
                uid = match["id"]
        users[spec["key"]] = uid
        user_names[spec["key"]] = username
        # cost rates
        for cr in spec.get("cost_rates") or []:
            client.apply_cost_rate(uid, str(cr["rate"]), cr.get("from"))
        # personal time rounding (each person through their own door)
        if spec.get("rounding"):
            r = spec["rounding"]
            own = TwbClient(client.base_url, office.get("timezone") or "UTC")
            own.available = client.available
            own.login(username, password)
            own.put_settings("time",
                             time_rounding_enabled=bool(r.get("enabled", True)),
                             time_rounding_minutes=int(r.get("minutes", 1)),
                             time_rounding_method=r.get("method", "nearest"),
                             time_rounding_minimum_minutes=int(r.get("minimum_minutes", 0)))

    # ---- clients ----------------------------------------------------------
    clients = {}
    client_specs = {}
    for spec in sc.get("clients") or []:
        custom = {}
        if spec.get("currency"):
            custom["currency"] = spec["currency"]
        if spec.get("tax_rate") is not None:
            custom["default_tax_rate"] = str(spec["tax_rate"])
        created = client.create_client(
            spec["name"],
            str(spec["default_hourly_rate"]) if spec.get("default_hourly_rate") is not None else None,
            bool(spec.get("billable", True)),
            str(spec["prepaid_hours_monthly"]) if spec.get("prepaid_hours_monthly") is not None else None,
            int(spec.get("prepaid_reset_day", 1)), custom or None,
        )
        clients[spec["key"]] = _id(created, "id", "client_id")
        client_specs[spec["key"]] = spec

    # ---- projects ---------------------------------------------------------
    projects = {}
    project_specs = {}
    for spec in sc.get("projects") or []:
        created = client.create_project(
            spec["name"], clients[spec["client"]],
            str(spec["hourly_rate"]) if spec.get("hourly_rate") is not None else None,
            bool(spec.get("billable", True)), bool(spec.get("is_fixed_fee", False)),
            str(spec["budget_amount"]) if spec.get("budget_amount") is not None else None,
            int(spec.get("budget_threshold_percent", 80)),
            str(spec["estimated_hours"]) if spec.get("estimated_hours") is not None else None,
            spec.get("status", "active"),
        )
        projects[spec["key"]] = _id(created, "id", "project_id")
        project_specs[spec["key"]] = spec

    # ---- rate overrides ---------------------------------------------------
    for spec in sc.get("rate_overrides") or []:
        client.create_rate_override(
            projects[spec["project"]],
            str(spec["rate"]),
            users[spec["user"]] if spec.get("user") else None,
            spec.get("from"), spec.get("to"),
        )

    # ---- tax rules --------------------------------------------------------
    for spec in sc.get("tax_rules") or []:
        client.create_tax_rule(
            spec["name"], str(spec["rate"]),
            clients[spec["client"]] if spec.get("client") else None,
            projects[spec["project"]] if spec.get("project") else None,
            spec.get("country"), bool(spec.get("active", True)),
            spec.get("from"), spec.get("to"),
            bool(spec.get("compound", False)), bool(spec.get("inclusive", False)),
        )

    # ---- milestones -------------------------------------------------------
    milestones = {}
    milestone_specs = {}
    for spec in sc.get("milestones") or []:
        created = client.create_milestone(
            projects[spec["project"]], spec["name"], spec.get("due_date"),
            spec.get("status", "upcoming"), spec.get("description"),
        )
        milestones[spec["key"]] = _id(created, "id", "milestone_id")
        milestone_specs[spec["key"]] = spec

    # ---- tasks ------------------------------------------------------------
    tasks = {}
    for spec in sc.get("tasks") or []:
        created = client.create_task(
            projects[spec["project"]], spec["name"],
            str(spec["hourly_rate"]) if spec.get("hourly_rate") is not None else None,
            milestones[spec["milestone"]] if spec.get("milestone") else None,
            spec.get("status", "todo"),
        )
        tasks[spec["key"]] = _id(created, "id", "task_id")

    # ---- time entries -----------------------------------------------------
    entries = {}
    for spec in sc.get("time_entries") or []:
        tags = spec.get("tags")
        if isinstance(tags, list):
            tags = ",".join(str(t) for t in tags)
        args = (
            users[spec["user"]], spec["start"], spec["end"],
            projects[spec["project"]] if spec.get("project") else None,
            clients[spec["client"]] if spec.get("client") else None,
            tasks[spec["task"]] if spec.get("task") else None,
            spec.get("duration_seconds"), spec.get("break_seconds"), spec.get("notes"),
            tags, bool(spec.get("billable", True)), bool(spec.get("paid", False)),
            spec.get("invoice_number"),
        )
        hidden = []
        try:
            created = client.create_time_entry(*args)
        except TwbError as exc:
            if exc.code != "overlapping_entry" or direct.path is None:
                raise
            # The old program refused overlapping hours at its door too; its reference results
            # were made by direct input. Let the door make this row with its rounding and prices
            # while the person's finished hours are hidden from the overlap check, then put them
            # back exactly as they were (DECISION-COMPARE 3).
            hidden = direct.hide_finished_entries(users[spec["user"]])
            try:
                created = client.create_time_entry(*args)
            finally:
                direct.restore_end_times(hidden)
        entry_id = _id(created, "id", "entry_id")
        entries[spec["key"]] = entry_id
        # Saved price and cost per hour: the entry doors have no such field (the old door had none
        # either, its results were made by direct input), so they are written to the database.
        if direct.path is not None and (
            spec.get("saved_rate") is not None or spec.get("cost_rate") is not None
        ):
            direct.set_rates(entry_id, spec.get("saved_rate"), spec.get("cost_rate"))

    # ---- expenses, mileage, per diem, project costs ----------------------
    expenses = {}
    for spec in sc.get("expenses") or []:
        created = client.create_expense(
            users[spec["user"]], spec["title"], spec.get("category", "other"),
            str(spec["amount"]), spec["date"],
            projects[spec["project"]] if spec.get("project") else None,
            clients[spec["client"]] if spec.get("client") else None,
            spec.get("currency") or office.get("currency") or "EUR",
            str(spec["tax_amount"]) if spec.get("tax_amount") is not None else None,
            str(spec["tax_rate"]) if spec.get("tax_rate") is not None else None,
            spec.get("description"), bool(spec.get("billable", False)),
            bool(spec.get("reimbursable", True)), spec.get("payment_method"),
            spec.get("payment_date"), spec.get("tags"),
        )
        expense_id = _id(created, "id", "expense_id")
        expenses[spec["key"]] = expense_id
        if direct.path is not None and users[spec["user"]] != admin_id:
            direct.set_expense_user(expense_id, users[spec["user"]])
        if spec.get("status") == "rejected":
            client.soft_delete_expense(expense_id)
    mileage_ids = {}
    for spec in sc.get("mileage") or []:
        created = client.create_mileage(
            users[spec["user"]], spec["date"], spec["purpose"], spec["start_location"],
            spec["end_location"], str(spec["distance_km"]), str(spec["rate_per_km"]),
            projects[spec["project"]] if spec.get("project") else None,
            clients[spec["client"]] if spec.get("client") else None,
            spec.get("currency") or "EUR",
            bool(spec.get("is_round_trip", False)), spec.get("status", "pending"),
            bool(spec.get("create_expense", False)),
        )
        mileage_ids[spec.get("key")] = _id(created, "id", "entry_id")
    per_diem_ids = {}
    for spec in sc.get("per_diems") or []:
        created = client.create_per_diem(
            users[spec["user"]], spec["purpose"], spec["start"], spec["end"], spec["country"],
            str(spec["full_day_rate"]), str(spec["half_day_rate"]),
            projects[spec["project"]] if spec.get("project") else None,
            clients[spec["client"]] if spec.get("client") else None, spec.get("city"),
            int(spec.get("full_days", 0)), int(spec.get("half_days", 0)),
            int(spec.get("breakfast_provided", 0)), int(spec.get("lunch_provided", 0)),
            int(spec.get("dinner_provided", 0)),
            str(spec["breakfast_deduction"]) if spec.get("breakfast_deduction") is not None else None,
            str(spec["lunch_deduction"]) if spec.get("lunch_deduction") is not None else None,
            str(spec["dinner_deduction"]) if spec.get("dinner_deduction") is not None else None,
            spec.get("currency") or "EUR", spec.get("status", "pending"),
            bool(spec.get("create_expense", False)),
        )
        per_diem_ids[spec.get("key")] = _id(created, "id", "pd_id")
    for spec in sc.get("project_costs") or []:
        client.create_project_cost(
            projects[spec["project"]], users[spec["user"]], spec["description"],
            spec.get("category", "other"), str(spec["amount"]), spec["date"],
            bool(spec.get("billable", True)), spec.get("currency") or "EUR",
        )

    # ---- fixed fees -------------------------------------------------------
    fee_registry = []  # {id, project_id, name, fee_date, amount}
    for spec in sc.get("fees") or []:
        created = client.create_fee(projects[spec["project"]], spec["name"], spec["date"],
                                    str(spec["amount"]))
        fee = created.get("fee") or created
        fee_registry.append({
            "id": fee.get("id"), "project_id": projects[spec["project"]],
            "name": fee.get("name", spec["name"]), "fee_date": fee.get("fee_date", spec["date"]),
            "amount": fee.get("amount", spec["amount"]),
        })
    for spec in sc.get("monthly_fees") or []:
        created = client.create_monthly_fees(
            projects[spec["project"]], spec["name"], str(spec["amount"]),
            spec["first_date"], int(spec["months"]),
        )
        for fee in created.get("fees") or []:
            fee_registry.append({
                "id": fee.get("id"), "project_id": projects[spec["project"]],
                "name": fee.get("name", spec["name"]), "fee_date": fee.get("fee_date"),
                "amount": fee.get("amount", spec["amount"]),
            })

    # ---- bills ------------------------------------------------------------
    bill_ids = {}
    bill_order = []
    bill_meta = {}
    project_fees_cache = {}

    def project_detail(project_id):
        # Always fresh: a bill just made may have billed a fee of this project.
        return client.get_project(project_id)

    def list_all_expenses():
        listed = client.list_expenses(per_page=100)
        return listed.get("items") or listed.get("expenses") or []

    def old_layout_name(name):
        return {"cost": "by_cost", "category": "by_category", "one_line": "one_line",
                "by_cost": "by_cost", "by_category": "by_category"}.get(name, name)

    def add_manual_lines(invoice_id, lines):
        existing = (client.get_invoice(invoice_id).get("invoice") or {})
        items = sorted(existing.get("items") or [], key=lambda i: (i.get("position") or 0, i.get("id") or 0))
        payload = []
        for it in items:
            payload.append({
                "id": it["id"], "description": it.get("description") or "",
                "quantity": it.get("quantity"), "unit_price": it.get("unit_price"),
                "tax_rate": it.get("tax_rate"), "tax2_applies": it.get("tax2_applies", True),
                "vat_category": it.get("vat_category"),
                "discount_percent": it.get("discount_percent"),
                "discount_amount": it.get("discount_amount"), "time_entry_ids": [],
            })
        for line in lines:
            payload.append({
                "id": None, "description": line["description"],
                "quantity": D(line.get("quantity")),
                "unit_price": D(line.get("unit_price")),
                "tax_rate": D(line.get("tax_rate")) if line.get("tax_rate") is not None else None,
                "tax2_applies": bool(line.get("tax2_applies", True)),
                "vat_category": line.get("vat_category"),
                "discount_percent": D(line.get("discount_percent")) if line.get("discount_percent") is not None else None,
                "discount_amount": D(line.get("discount_amount")) if line.get("discount_amount") is not None else None,
                "time_entry_ids": [],
            })
        client.set_invoice_items(invoice_id, payload)

    for spec in sc.get("bills") or []:
        client_key = spec["client"]
        client_spec = client_specs[client_key]
        client_id = clients[client_key]
        project_key = spec.get("project")
        project_id = projects[project_key] if project_key else None
        currency = (spec.get("currency")
                    or (client_spec.get("currency") if client_spec else None)
                    or office.get("currency") or "EUR")
        hours_cfg = spec.get("hours")
        warnings = []
        if hours_cfg:
            no_project = not bool(project_key)
            if hours_cfg.get("projects") is not None:
                sel_keys = list(hours_cfg.get("projects") or [])
            else:
                sel_keys = [project_key] if project_key else []
            period = hours_cfg.get("period") or {}
            choice = {
                "client_id": client_id,
                "project_ids": [] if no_project else [projects[k] for k in sel_keys],
                "primary_project_id": None if no_project else project_id,
                "no_project": no_project,
                "from": period.get("start"),
                "to": period.get("end"),
                "issue_date": spec.get("issue_date"),
                "due_date": spec.get("due_date"),
                "currency_code": currency,
                "hours_layout": hours_cfg.get("layout"),
                "line_template": hours_cfg.get("template"),
                "cost_ids": [], "fee_ids": [], "expense_ids": [], "good_ids": [],
                "tax_rate": D(spec.get("tax_rate")) if spec.get("tax_rate") is not None else None,
                "tax2_rate": D(spec.get("tax2_rate")) if spec.get("tax2_rate") is not None else None,
                "tax2_compound": bool(spec.get("tax2_compound", False)),
            }
            made = client.from_work(**choice)
            invoice_id = _id(made, "id", "invoice_id")
            warnings.extend(made.get("warnings") or [])
            if spec.get("discount_percent") is not None or spec.get("discount_amount") is not None:
                fields = {}
                if spec.get("discount_percent") is not None:
                    fields["discount_percent"] = D(spec["discount_percent"])
                if spec.get("discount_amount") is not None:
                    fields["discount_amount"] = D(spec["discount_amount"])
                client.update_invoice(invoice_id, **fields)
            # manual lines typed on the bill come after the hours
            for line in spec.get("lines") or []:
                body = {
                    "description": line["description"],
                    "quantity": D(line["quantity"]),
                    "unit_price": D(line["unit_price"]),
                    "tax_rate": D(line.get("tax_rate")) if line.get("tax_rate") is not None else None,
                    "tax2_applies": bool(line.get("tax2_applies", True)),
                    "vat_category": line.get("vat_category"),
                    "discount_percent": D(line.get("discount_percent")) if line.get("discount_percent") is not None else None,
                    "discount_amount": D(line.get("discount_amount")) if line.get("discount_amount") is not None else None,
                    "kind": line.get("kind", "manual_hours" if line.get("hours") else "manual"),
                }
                client.add_invoice_line(invoice_id, body)
        else:
            lines_body = []
            for line in spec.get("lines") or []:
                lines_body.append({
                    "description": line["description"],
                    "quantity": D(line["quantity"]),
                    "unit_price": D(line["unit_price"]),
                    "tax_rate": D(line.get("tax_rate")) if line.get("tax_rate") is not None else None,
                    "tax2_applies": bool(line.get("tax2_applies", True)),
                    "vat_category": line.get("vat_category"),
                    "discount_percent": D(line.get("discount_percent")) if line.get("discount_percent") is not None else None,
                    "discount_amount": D(line.get("discount_amount")) if line.get("discount_amount") is not None else None,
                    "kind": line.get("kind", "manual_hours" if line.get("hours") else "manual"),
                })
            created = client.create_invoice(
                client_id, client_spec["name"], spec.get("due_date"), project_id,
                spec.get("issue_date"),
                D(spec.get("tax_rate")) if spec.get("tax_rate") is not None else None,
                D(spec.get("tax2_rate")) if spec.get("tax2_rate") is not None else None,
                bool(spec.get("tax2_compound", False)), currency,
                D(spec.get("discount_percent")) if spec.get("discount_percent") is not None else None,
                D(spec.get("discount_amount")) if spec.get("discount_amount") is not None else None,
                None, lines_body,
            )
            invoice_id = _id(created, "id", "invoice_id")

        bill_ids[spec["key"]] = invoice_id
        bill_order.append(spec["key"])
        bill_meta[invoice_id] = {"client": client_key, "project": project_key, "recurring": None}

        # fixed fees (one call, before costs, as the old program)
        fee_spec = spec.get("fees")
        if fee_spec:
            names = None if (fee_spec == "*" or fee_spec == ["*"]) else list(fee_spec)
            chosen = []
            if project_id is not None:
                detail = project_detail(project_id)
                fees = detail.get("fees") or []
                for fee in sorted(fees, key=lambda f: f.get("id") or 0):
                    if fee.get("invoice_id") not in (None, invoice_id) or fee.get("is_billed"):
                        continue
                    if names is None or fee.get("name") in names:
                        chosen.append(fee["id"])
            if chosen:
                client.add_invoice_items(invoice_id, fee_ids=chosen)

        # expenses and project costs (one call, as the old program)
        exp_spec = spec.get("expenses")
        cost_spec = spec.get("costs")
        if exp_spec or cost_spec:
            cost_ids = []
            layout = None
            if cost_spec:
                if isinstance(cost_spec, dict):
                    layout = old_layout_name(cost_spec.get("layout") or "cost")
                    items_wanted = cost_spec.get("items", "*")
                else:
                    layout = "by_cost"
                    items_wanted = cost_spec
                descriptions = None if items_wanted == "*" else list(items_wanted)
                pids = [project_id] if project_id is not None else [projects[k] for k in sorted(projects)]
                all_costs = []
                for pid in pids:
                    listed = client.list_project_costs(pid)
                    all_costs.extend(listed.get("costs") or [])
                for cost in sorted(all_costs, key=lambda c: c.get("id") or 0):
                    if cost.get("invoice_id") is not None:
                        continue
                    if descriptions is None or cost.get("description") in descriptions:
                        cost_ids.append(cost["id"])
            expense_ids = []
            if exp_spec:
                titles = None if exp_spec == "*" else list(exp_spec)
                chosen_exp = []
                for expense in sorted(list_all_expenses(), key=lambda e: e.get("id") or 0):
                    if expense.get("invoice_id") is not None or expense.get("status") == "rejected":
                        continue
                    if titles is None or expense.get("title") in titles:
                        chosen_exp.append(expense["id"])
                expense_ids = chosen_exp
            if cost_ids or expense_ids:
                client.add_invoice_items(invoice_id, cost_ids=cost_ids,
                                         expense_ids=expense_ids, costs_layout=layout)

        status = spec.get("status", "draft")
        if status and status != "draft":
            client.set_invoice_status(invoice_id, status)

        for payment in spec.get("payments") or []:
            try:
                client.create_payment(invoice_id, payment["amount"], payment.get("date"),
                                      payment.get("method"), payment.get("reference"),
                                      payment.get("notes"), payment.get("status", "completed"))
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
                rows = sorted(detail.get("items") or [],
                              key=lambda i: (i.get("position") or 0, i.get("id") or 0))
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
            name=spec["name"], project_id=projects[spec["project"]],
            client_id=clients[spec["client"]], frequency=spec["frequency"],
            next_run_date=spec["next_run_date"], interval=int(spec.get("interval", 1)),
            start_date=spec.get("start_date"), end_date=spec.get("end_date"),
            client_name=client_specs[spec["client"]]["name"],
            due_date_days=int(spec.get("due_date_days", 30)),
            tax_rate=D(spec.get("tax_rate", 0)), tax2_rate=D(spec.get("tax2_rate")) if spec.get("tax2_rate") is not None else None,
            tax2_compound=bool(spec.get("tax2_compound", False)),
            currency_code=spec.get("currency") or office.get("currency") or "EUR",
            auto_include_time_entries=bool(spec.get("auto_include_time_entries", True)),
            is_active=bool(spec.get("is_active", True)),
        )
        ri_id = _id(created, "id", "recurring_invoice_id")
        generated = []
        for index, gen in enumerate(spec.get("generations") or [{"force": True}], start=1):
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
                events.append({"action": "recurring_skipped", "recurring": spec["key"],
                               "generation": index})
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
    def find_fee(name):
        return next((f for f in fee_registry if f["name"] == name), None)

    fee_checks = []
    for check in sc.get("fee_checks") or []:
        fee = find_fee(check["fee"])
        if fee is None:
            fee_checks.append({"check": check.get("key"), "ok": False, "code": "not_found"})
            continue
        try:
            if check.get("action", "update") == "update":
                new_name = check.get("name", fee["name"])
                new_date = check.get("date", fee["fee_date"])
                new_amount = check.get("amount", fee["amount"])
                client.update_fee(fee["project_id"], fee["id"], name=new_name,
                                  fee_date=new_date, amount=new_amount)
                fee["name"], fee["fee_date"], fee["amount"] = new_name, new_date, new_amount
            else:
                client.delete_fee(fee["project_id"], fee["id"])
                fee_registry.remove(fee)
            fee_checks.append({"check": check.get("key"), "ok": True, "code": None})
        except TwbError as exc:
            fee_checks.append({"check": check.get("key"), "ok": False, "code": exc.code or "error"})

    # ---- read back --------------------------------------------------------
    # Expenses on bills (the Detail door has no expenses list; the expense door has).
    all_expenses = list_all_expenses()

    def invoice_out(invoice_id, key):
        detail = client.get_invoice(invoice_id)
        inv = detail.get("invoice") or detail
        cur = inv.get("currency_code") or office.get("currency") or "EUR"
        dec = cur_map.get(cur, 2)
        items = sorted(inv.get("items") or [],
                       key=lambda i: (i.get("position") or 0, i.get("id") or 0))
        lines = []
        for item in items:
            entry_keys = []
            for entry in item.get("entries") or []:
                entry_keys.append(entry_key_by_id.get(entry.get("id"), f"?{entry.get('id')}"))
            lines.append({
                "position": int(item.get("position") or 0),
                "kind": item.get("kind", "manual"),
                "description": item.get("description"),
                "quantity": quantity(item.get("quantity")),
                "unit_price": new_money(item.get("unit_price"), dec),
                "total_amount": new_money(item.get("total_amount"), dec),
                "line_net": new_money(item.get("total_amount"), dec),
                "tax_rate": exact(item.get("tax_rate")) if item.get("tax_rate") is not None else None,
                "tax2_applies": bool(item.get("tax2_applies", True)),
                "vat_category": item.get("vat_category"),
                "discount_percent": money(item.get("discount_percent") or 0),
                "discount_amount": new_money(item.get("discount_amount") or 0, dec),
                "time_entries": entry_keys,
            })
        other_lines = inv.get("other_lines") or []
        computed_tax = compute_taxes(items, other_lines, inv, dec)
        door_tax_rows = inv.get("tax_lines") or []
        tax_rows = [
            {"kind": t.get("kind"), "rate": exact(t.get("tax_rate")),
             "compound": bool(t.get("compound")), "amount": new_money(t.get("tax_amount"), dec)}
            for t in door_tax_rows
        ]
        # As the old `tax_lines()`/`tax_breakdown()`: the taxables come from the lines, the amounts
        # from the printed rows, which add up to the tax stored on the bill (also for a bill that
        # gave its expenses back when it was cancelled). The difference goes to the largest group.
        first_rows = [r for r in tax_rows if r["kind"] == "first"]
        first_target = sum((D(r["amount"], Decimal(0)) for r in first_rows), Decimal(0))
        firsts = [t for t in computed_tax if t["kind"] == "first"]
        if firsts:
            total = sum((t["amount"] for t in firsts), Decimal(0))
            difference = first_target - total
            if difference != 0:
                largest = max(
                    range(len(firsts)),
                    key=lambda i: abs(firsts[i]["taxable"] * firsts[i]["rate"]),
                )
                firsts[largest]["amount"] += difference
        elif first_target != 0:
            created_line = {
                "kind": "first",
                "category": (inv.get("vat_category") or "S").upper(),
                "rate": D(inv.get("tax_rate"), Decimal(0)),
                "compound": False,
                "taxable": Decimal(0),
                "amount": first_target,
            }
            computed_tax.insert(0, created_line)
        second = next((t for t in computed_tax if t["kind"] == "second"), None)
        second_row = next((r for r in tax_rows if r["kind"] == "second"), None)
        if second is not None and second_row is not None:
            second["amount"] = D(second_row["amount"], Decimal(0))
        elif second is None and second_row is not None:
            computed_tax.append({
                "kind": "second",
                "category": "",
                "rate": D(second_row["rate"], Decimal(0)),
                "compound": bool(second_row["compound"]),
                "taxable": Decimal(0),
                "amount": D(second_row["amount"], Decimal(0)),
            })
        tax_lines = [
            {"kind": t["kind"], "rate": exact(t["rate"]), "compound": bool(t["compound"]),
             "taxable": new_money(t["taxable"], dec), "amount": new_money(t["amount"], dec)}
            for t in computed_tax
        ]
        tax_breakdown = [
            {"category": t["category"], "rate": exact(t["rate"]),
             "taxable": new_money(t["taxable"], dec), "tax": new_money(t["amount"], dec)}
            for t in computed_tax if t["kind"] == "first"
        ]
        payments = []
        if client.has("GET", "/api/v1/payments"):
            listed = client.request("list_payments", query={"invoice_id": invoice_id, "per_page": 100})
            rows = listed.get("payments") or listed.get("items") or []
            for p in sorted(rows, key=lambda x: x.get("id") or 0):
                payments.append({
                    "amount": new_money(p.get("amount"), dec),
                    "date": _iso(p.get("payment_date") or p.get("date")),
                    "method": p.get("method"),
                    "status": p.get("status"),
                })
        else:
            not_compared.append("bills[*].payments")
        credits = []
        if client.has("GET", "/api/v1/credit-notes"):
            listed = client.request("list_credit_notes", query={"invoice_id": invoice_id, "per_page": 100})
            rows = listed.get("credit_notes") or listed.get("items") or []
            for cn in sorted(rows, key=lambda x: x.get("id") or 0):
                cn_items = sorted(
                    cn.get("items") or [],
                    key=lambda i: (i.get("position") or 0, i.get("id") or 0),
                )
                credits.append({
                    "credit_number": cn.get("credit_number"),
                    "status": cn.get("status"),
                    "issue_date": _iso(cn.get("issue_date")),
                    "subtotal": new_money(cn.get("subtotal") or 0, dec),
                    "tax_rate": exact(cn.get("tax_rate")) if cn.get("tax_rate") is not None else None,
                    "tax_amount": new_money(cn.get("tax_amount") or 0, dec),
                    "tax2_rate": exact(cn.get("tax2_rate")) if cn.get("tax2_rate") is not None else None,
                    "tax2_compound": bool(cn.get("tax2_compound")),
                    "tax2_amount": new_money(cn.get("tax2_amount") or 0, dec),
                    "total_amount": new_money(cn.get("total_amount") or 0, dec),
                    "amount": new_money(cn.get("amount") or 0, dec),
                    "lines": [
                        {
                            "position": int(i.get("position") or 0),
                            "description": i.get("description"),
                            "quantity": money(i.get("quantity")),
                            "unit_price": money(i.get("unit_price")),
                            "total_amount": money(i.get("total_amount")),
                            "tax_rate": exact(i.get("tax_rate")) if i.get("tax_rate") is not None else None,
                            "tax2_applies": bool(i.get("tax2_applies", True)),
                            "discount_amount": money(i.get("discount_amount") or 0),
                        }
                        for i in cn_items
                    ],
                    "tax_lines": [
                        {
                            "kind": row.get("kind"),
                            "rate": exact(row.get("rate")),
                            "compound": bool(row.get("compound")),
                            "taxable": new_money(row.get("taxable"), dec),
                            "amount": new_money(row.get("amount"), dec),
                        }
                        for row in cn.get("tax_lines") or []
                    ],
                })
        else:
            not_compared.append("bills[*].credits")
        not_compared.append("bills[*].prepaid_links")
        billed_expenses = []
        for e in sorted(all_expenses, key=lambda x: x.get("id") or 0):
            if e.get("invoice_id") == invoice_id:
                billed_expenses.append({
                    "title": e.get("title"),
                    "amount": new_money(e.get("amount"), dec),
                    "tax_amount": new_money(e.get("tax_amount") or 0, dec),
                    "total_amount": new_money(e.get("total_amount"), dec),
                    "status": e.get("status"),
                })
        tax_amount = D(inv.get("tax_amount"), Decimal(0))
        tax2_amount = D(inv.get("tax2_amount"), Decimal(0))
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
            "subtotal": new_money(inv.get("subtotal"), dec),
            "discount_percent": money(inv.get("discount_percent") or 0),
            "discount_amount": new_money(inv.get("discount_amount") or 0, dec),
            "tax_rate": exact(inv.get("tax_rate")),
            "tax_amount": new_money(inv.get("tax_amount"), dec),
            "tax2_rate": exact(inv.get("tax2_rate")) if inv.get("tax2_rate") is not None else None,
            "tax2_compound": bool(inv.get("tax2_compound")),
            "tax2_amount": new_money(tax2_amount, dec),
            "first_tax_amount": new_money(tax_amount - tax2_amount, dec),
            "total_amount": new_money(inv.get("total_amount"), dec),
            "amount_paid": new_money(inv.get("amount_paid") or 0, dec),
            "outstanding_amount": new_money(inv.get("outstanding"), dec),
            "late_fee_amount": new_money(inv.get("late_fee_amount") or 0, dec),
            "is_overdue": bool(inv.get("is_overdue")),
            "lines": lines,
            "prepaid_links": [],
            "tax_lines": tax_lines,
            "tax_breakdown": tax_breakdown,
            "tax_rows": tax_rows,
            "payments": payments,
            "credits": credits,
            "expenses": billed_expenses,
        }

    entry_key_by_id = {v: k for k, v in entries.items()}
    bills_out = [invoice_out(bill_ids[key], key) for key in bill_order]

    # ---- hours ------------------------------------------------------------
    user_by_id = {uid: key for key, uid in users.items()}
    project_by_id = {pid: key for key, pid in projects.items()}
    client_by_id = {cid: key for key, cid in clients.items()}
    task_by_id = {tid: key for key, tid in tasks.items()}
    hours_out = []
    finished_seconds = 0
    for key in sorted(entries.keys()):
        entry = client.get_time_entry(entries[key])
        row = entry.get("time_entry") or entry.get("entry") or entry
        secs = int(row.get("duration_seconds") or 0)
        if row.get("end_time"):
            finished_seconds += secs
        hours_dec = round_to(Decimal(secs) / Decimal(3600), 2)
        saved = row.get("billable_rate")
        if saved is not None:
            rate_val = rate2(saved)
            rate_text = exact(rate_val)
            saved_text = exact(saved)
            rate_found = True
        else:
            rate_val = Decimal(0)
            rate_text = "0"
            saved_text = None
            rate_found = False
        cost = row.get("cost_rate")
        cost_val = D(cost) if cost is not None else None
        hours_out.append({
            "key": key,
            "user": user_by_id.get(row.get("user_id")),
            "project": project_by_id.get(row.get("project_id")),
            "client": client_by_id.get(row.get("client_id")),
            "task": task_by_id.get(row.get("task_id")),
            "start": local_naive(row.get("start_time"), tz),
            "end": local_naive(row.get("end_time"), tz),
            "duration_seconds": secs,
            "break_seconds": int(row.get("break_seconds") or 0),
            "hours": money(hours_dec),
            "billable": bool(row.get("billable")),
            "paid": bool(row.get("paid")),
            "invoice_number": row.get("invoice_number"),
            "saved_rate": saved_text,
            "rate": rate_text,
            "rate_found": rate_found,
            "amount": money(hours_dec * rate_val),
            "cost_rate": exact(cost_val) if cost_val is not None else None,
            "cost_amount": money(hours_dec * cost_val) if cost_val is not None else "0.00",
            "prepaid_hours": "0.00",
        })

    # ---- report from the doors -------------------------------------------
    user_key = {u: k for k, u in user_by_id.items()}
    project_details = {}
    projects_out = []
    for key in sorted(projects.keys()):
        data = client.get_project(projects[key])
        project_details[key] = data
        row = data.get("project") or data
        projects_out.append({
            "key": key,
            "hourly_rate": exact(row.get("hourly_rate")) if row.get("hourly_rate") is not None else None,
            "is_fixed_fee": bool(row.get("is_fixed_fee")),
            "estimated_cost": new_money(row.get("estimated_cost") or 0, office_dec),
            "budget_consumed_amount": new_money(row.get("budget_consumed_amount") or 0, office_dec),
            "budget_amount": new_money(row.get("budget_amount"), office_dec)
            if row.get("budget_amount") is not None else None,
            "budget_threshold_percent": int(row.get("budget_threshold_percent") or 80),
            "budget_threshold_exceeded": bool(row.get("budget_threshold_exceeded")),
            "total_project_value": new_money(row.get("total_project_value") or 0, office_dec),
            "total_hours": new_money(row.get("total_hours") or 0, office_dec),
            "total_billable_hours": new_money(row.get("total_billable_hours") or 0, office_dec),
            "total_billable_costs": new_money(row.get("total_billable_costs") or 0, office_dec),
        })

    clients_out = []
    for key in sorted(clients.keys()):
        data = client.get_client(clients[key])
        row = data.get("client") or data
        clients_out.append({
            "key": key,
            "default_hourly_rate": exact(row.get("default_hourly_rate"))
            if row.get("default_hourly_rate") is not None else None,
            "billable": bool(row.get("billable", True)),
            "estimated_total_cost": new_money(row.get("estimated_total_cost") or 0, office_dec),
            "prepaid_hours_monthly": exact(row.get("prepaid_hours_monthly"))
            if row.get("prepaid_hours_monthly") is not None else None,
            "prepaid_reset_day": int(row.get("prepaid_reset_day") or 1),
        })

    # fees report and totals
    fees_out = []
    fee_rows = []
    for key in sorted(projects.keys()):
        detail = project_details.get(key) or {}
        pid = projects[key]
        for fee in detail.get("fees") or []:
            fee_rows.append((fee.get("id") or 0, key, fee))
    bill_key_by_id = {v: k for k, v in bill_ids.items()}
    for _fid, key, fee in sorted(fee_rows, key=lambda x: x[0]):
        inv_id = fee.get("invoice_id")
        fees_out.append({
            "project": key,
            "name": fee.get("name"),
            "date": _iso(fee.get("fee_date")),
            "amount": new_money(fee.get("amount"), office_dec),
            "billed": bool(fee.get("is_billed")),
            "invoice": bill_key_by_id.get(inv_id) if inv_id else None,
        })
    fee_totals = {}
    for key in sorted(projects.keys()):
        detail = project_details.get(key) or {}
        if detail.get("fees"):
            fee_totals[key] = new_money(detail.get("fees_total") or 0, office_dec)

    # milestones report (matched by the id created for each scenario key)
    milestone_by_id = {}
    for key in sorted(projects.keys()):
        data = client.list_milestones(projects[key])
        for ms in data.get("milestones") or []:
            milestone_by_id[ms.get("id")] = ms
    milestones_out = []
    for key in sorted(milestones.keys()):
        ms = milestone_by_id.get(milestones[key]) or {}
        milestones_out.append({
            "key": key,
            "name": ms.get("name"),
            "status": ms.get("status"),
            "due_date": _iso(ms.get("due_date")),
            "task_count": ms.get("task_count"),
            "completed_task_count": ms.get("completed_task_count"),
            "progress_percentage": ms.get("progress_percentage"),
            "is_overdue": bool(ms.get("is_overdue")),
        })

    expenses_out = []
    for spec in sc.get("expenses") or []:
        exp_id = expenses.get(spec["key"])
        if exp_id is None:
            continue
        exp = client.get_expense(exp_id).get("expense") or {}
        inv_id = exp.get("invoice_id")
        expenses_out.append({
            "key": spec["key"],
            "title": exp.get("title"),
            "amount": new_money(exp.get("amount"), office_dec),
            "tax_amount": new_money(exp.get("tax_amount") or 0, office_dec),
            "tax_rate": exact(exp.get("tax_rate") or 0),
            "total_amount": new_money(exp.get("total_amount"), office_dec),
            "status": exp.get("status"),
            "invoiced": bool(exp.get("invoiced")),
            "invoice": bill_key_by_id.get(inv_id) if inv_id else None,
        })

    mileage_out = []
    for spec in sc.get("mileage") or []:
        entry_id = mileage_ids.get(spec.get("key"))
        if entry_id is None:
            continue
        row = client.get_mileage(entry_id).get("mileage") or {}
        mileage_out.append({
            "key": spec.get("key"),
            "calculated_amount": new_money(row.get("calculated_amount"), office_dec),
            "total_amount": new_money(row.get("total_amount"), office_dec),
            "total_distance_km": new_money(row.get("total_distance_km"), office_dec),
            "distance_miles": exact(row.get("distance_miles"))
            if row.get("distance_miles") is not None else None,
            "is_round_trip": bool(row.get("is_round_trip")),
            "expense_title": row.get("expense_title"),
            "expense_amount": new_money(row.get("expense_amount"), office_dec)
            if row.get("expense_amount") is not None else None,
            "expense_total": new_money(row.get("expense_total"), office_dec)
            if row.get("expense_total") is not None else None,
        })

    per_diem_out = []
    for spec in sc.get("per_diems") or []:
        pd_id = per_diem_ids.get(spec.get("key"))
        if pd_id is None:
            continue
        row = client.get_per_diem(pd_id).get("per_diem") or {}
        per_diem_out.append({
            "key": spec.get("key"),
            "full_days": int(row.get("full_days") or 0),
            "half_days": int(row.get("half_days") or 0),
            "total_days": exact(row.get("total_days")),
            "calculated_amount": new_money(row.get("calculated_amount"), office_dec),
            "expense_title": row.get("expense_title"),
            "expense_amount": new_money(row.get("expense_amount"), office_dec)
            if row.get("expense_amount") is not None else None,
        })

    currencies_out = [
        {"code": c.get("code"), "decimal_places": int(c.get("decimal_places", 2))}
        for c in sorted(client.list_currencies().get("currencies") or [],
                        key=lambda c: c.get("code") or "")
    ]

    today = None
    try:
        stamp = client.health().get("timestamp")
        if stamp:
            today = parse_utc(stamp).astimezone(tz).date().isoformat()
    except Exception:
        today = date.today().isoformat()

    # ---- report totals through the real report doors ----------------------
    report_start = "2000-01-01"
    report_end = "2100-01-01"

    def key_sort(value):
        return "" if value is None else str(value)

    def opt_money(value):
        return None if value is None else money(value)

    def map_key(group_by, value):
        if value is None:
            return None
        if group_by == "client":
            return client_by_id.get(value)
        if group_by == "project":
            return project_by_id.get(value)
        if group_by == "task":
            return task_by_id.get(value)
        return user_by_id.get(value)

    time_reports = {}
    for group_by in ("client", "project", "task", "person"):
        data = client.request(
            "reports_time",
            query={"start_date": report_start, "end_date": report_end, "group_by": group_by},
        )
        rows = []
        for row in data.get("rows") or []:
            item = {
                "name": row.get("name"),
                "total_hours": money(row.get("total_hours") or 0),
                "billable_hours": money(row.get("billable_hours") or 0),
                "non_billable_hours": money(row.get("non_billable_hours") or 0),
                "billable_amount": money(row.get("billable_amount") or 0),
                "entry_count": int(row.get("entry_count") or 0),
            }
            if group_by != "client":
                item["key"] = map_key(group_by, row.get("key"))
            rows.append(item)
        if group_by == "client":
            rows.sort(key=lambda r: (r["name"] or "",))
        else:
            rows.sort(key=lambda r: (key_sort(r.get("key")), r["name"] or ""))
        amount_total = sum(
            (D(t.get("billable_amount"), Decimal("0")) for t in (data.get("totals") or [])),
            Decimal("0"),
        )
        time_reports[group_by] = {
            "rows": rows,
            "total_hours": money(data.get("total_hours") or 0),
            "billable_hours": money(data.get("billable_hours") or 0),
            "non_billable_hours": money(data.get("non_billable_hours") or 0),
            "billable_amount": money(amount_total),
            "entry_count": int(data.get("entry_count") or 0),
        }
        if group_by == "project":
            billable_money_total = money(amount_total)

    un_data = client.request(
        "reports_uninvoiced", query={"start_date": report_start, "end_date": report_end}
    )
    un_projects = []
    for row in un_data.get("projects") or []:
        pid = row.get("project_id")
        cid = row.get("client_id")
        un_projects.append({
            "key": project_by_id.get(pid) if pid is not None else None,
            "project_name": row.get("project_name"),
            "client_key": client_by_id.get(cid) if cid is not None else None,
            "client_name": row.get("client_name"),
            "entry_count": int(row.get("entry_count") or 0),
            "hours": money(row.get("hours") or 0),
            "hourly_rate": exact(row.get("hourly_rate") or 0),
            "amount": money(row.get("amount") or 0),
        })
    un_projects.sort(
        key=lambda r: (r["project_name"] or "", r["client_name"] or "", key_sort(r["key"]))
    )

    as_of_text = (sc.get("clock") or "2026-01-15T10:00:00")[:10]
    rec_data = client.request("reports_receivables", query={"as_of": as_of_text})
    buckets = (
        "not_due_amount",
        "days_1_30_amount",
        "days_31_60_amount",
        "days_61_90_amount",
        "over_90_amount",
    )
    rec_rows = []
    for row in rec_data.get("rows") or []:
        item = {
            "key": client_by_id.get(row.get("client_id")),
            "client_name": row.get("client_name"),
            "currency": row.get("currency"),
        }
        for bucket in buckets:
            item[bucket] = money(row.get(bucket) or 0)
        item["total_open_amount"] = money(row.get("total_open_amount") or 0)
        item["invoice_count"] = int(row.get("invoice_count") or 0)
        rec_rows.append(item)
    rec_rows.sort(key=lambda r: (key_sort(r["key"]), r["currency"] or ""))
    rec_totals = []
    for row in rec_data.get("totals") or []:
        item = {"currency": row.get("currency")}
        for bucket in buckets:
            item[bucket] = money(row.get(bucket) or 0)
        item["total_open_amount"] = money(row.get("total_open_amount") or 0)
        item["invoice_count"] = int(row.get("invoice_count") or 0)
        rec_totals.append(item)
    rec_totals.sort(key=lambda r: r["currency"] or "")
    total_open = opt_money(rec_data.get("total_open_amount"))

    profit_data = client.request(
        "reports_profit", query={"start_date": report_start, "end_date": report_end}
    )
    profit_rows = []
    for row in profit_data.get("rows") or []:
        pid = row.get("project_id")
        profit_rows.append({
            "project_name": row.get("project_name"),
            "work_value": money(row.get("work_value") or 0),
            "revenue": money(row.get("revenue") or 0),
            "labor_cost": money(row.get("labor_cost") or 0),
            "expenses": money(row.get("expenses") or 0),
            "project_costs": money(row.get("project_costs") or 0),
            "total_cost": opt_money(row.get("total_cost")),
            "margin": opt_money(row.get("margin")),
            "margin_percent": opt_money(row.get("margin_percent")),
            "unknown_cost_hours": money(row.get("unknown_cost_hours") or 0),
        })
    profit_rows.sort(key=lambda r: (r["project_name"] or "",))
    pt = profit_data.get("totals") or {}
    profit_totals = {
        "work_value": opt_money(pt.get("work_value")),
        "revenue": opt_money(pt.get("revenue")),
        "labor_cost": opt_money(pt.get("labor_cost")),
        "expenses": opt_money(pt.get("expenses")),
        "project_costs": opt_money(pt.get("project_costs")),
        "total_cost": opt_money(pt.get("total_cost")),
        "margin": opt_money(pt.get("margin")),
        "margin_percent": opt_money(pt.get("margin_percent")),
        "unknown_cost_hours": money(pt.get("unknown_cost_hours") or 0),
    }

    tax_groups = {}

    def add_tax_lines(lines):
        for row in lines or []:
            rate = D(row.get("rate"), Decimal("0"))
            key = (row.get("kind"), rate, bool(row.get("compound", False)))
            g = tax_groups.setdefault(key, {"taxable": Decimal("0"), "amount": Decimal("0")})
            g["taxable"] += D(row.get("taxable"), Decimal("0")) or Decimal("0")
            g["amount"] += D(row.get("amount"), Decimal("0")) or Decimal("0")

    for bill in bills_out:
        add_tax_lines(bill.get("tax_lines"))
        for credit in bill.get("credits") or []:
            add_tax_lines(credit.get("tax_lines"))
    tax_rows = []
    for (kind, rate, compound), g in sorted(
        tax_groups.items(), key=lambda item: (item[0][0] or "", item[0][1], item[0][2])
    ):
        tax_rows.append({
            "kind": kind,
            "rate": exact(rate),
            "compound": compound,
            "taxable": money(g["taxable"]),
            "amount": money(g["amount"]),
        })
    tax_total_taxable = sum((D(r["taxable"], Decimal("0")) for r in tax_rows), Decimal("0"))
    tax_total_amount = sum((D(r["amount"], Decimal("0")) for r in tax_rows), Decimal("0"))

    exp_data = client.request(
        "reports_expenses", query={"start_date": report_start, "end_date": report_end}
    )
    exp_project_rows = []
    for row in exp_data.get("by_project") or []:
        pid = row.get("project_id")
        exp_project_rows.append({
            "key": project_by_id.get(pid) if pid is not None else None,
            "total_amount": money(row.get("total_amount") or 0),
            "count": int(row.get("count") or 0),
        })
    exp_project_rows.sort(key=lambda r: key_sort(r["key"]))
    exp_user_rows = []
    for row in exp_data.get("by_user") or []:
        uid = row.get("user_id")
        exp_user_rows.append({
            "key": user_by_id.get(uid) if uid is not None else None,
            "total_amount": money(row.get("total_amount") or 0),
            "count": int(row.get("count") or 0),
        })
    exp_user_rows.sort(key=lambda r: key_sort(r["key"]))
    exp_cat_rows = []
    for row in exp_data.get("by_category") or []:
        exp_cat_rows.append({
            "category": row.get("category"),
            "total_amount": money(row.get("total_amount") or 0),
            "count": int(row.get("count") or 0),
        })
    exp_cat_rows.sort(key=lambda r: r["category"] or "")

    budget_data = client.request("budgets_summary")
    budget_rows = []
    for row in budget_data.get("projects") or []:
        pid = row.get("project_id")
        budget_rows.append({
            "key": project_by_id.get(pid) if pid is not None else None,
            "name": row.get("project_name"),
            "budget_amount": money(row.get("budget_amount") or 0),
            "consumed_amount": money(row.get("consumed_amount") or 0),
            "remaining_amount": money(row.get("remaining_amount") or 0),
            "consumed_percentage": money(row.get("consumed_percentage") or 0),
            "status": row.get("status"),
            "threshold_percent": int(row.get("threshold_percent") or 80),
        })
    budget_rows.sort(key=lambda r: (key_sort(r["key"]), r["name"] or ""))

    payment_rows = []
    page = 1
    while True:
        listed = client.request("list_payments", query={"per_page": 100, "page": page})
        items = listed.get("payments") or listed.get("items") or []
        for payment in items:
            inv_id = payment.get("invoice_id")
            payment_rows.append({
                "bill": bill_key_by_id.get(inv_id) if inv_id is not None else None,
                "amount": money(payment.get("amount") or 0),
                "date": _iso(payment.get("payment_date") or payment.get("date")),
                "method": payment.get("method"),
                "status": payment.get("status"),
            })
        total_payments = int(listed.get("total") or len(items))
        if not items or page * 100 >= total_payments:
            break
        page += 1
    payment_rows.sort(
        key=lambda r: (
            key_sort(r["bill"]),
            r["date"] or "",
            r["method"] or "",
            r["status"] or "",
            r["amount"],
        )
    )
    stats_data = client.request("payments_stats")

    def group_map(groups):
        return {
            label: {"count": int(g.get("count") or 0), "amount": money(g.get("amount") or 0)}
            for label, g in sorted((groups or {}).items())
        }

    reports = {
        "time": time_reports,
        "uninvoiced": {
            "projects": un_projects,
            "total_hours": money(un_data.get("total_hours") or 0),
            "total_amount": money(un_data.get("total_amount") or 0),
            "currency": un_data.get("currency"),
            "pending_approval_count": len(un_data.get("pending_approval_entry_ids") or []),
            "warning": un_data.get("warning"),
        },
        "receivables": {
            "as_of": _iso(rec_data.get("as_of")) or as_of_text,
            "rows": rec_rows,
            "totals": rec_totals,
            "total_open_amount": total_open,
            "invoice_count": sum(r["invoice_count"] for r in rec_rows),
        },
        "profit": {"rows": profit_rows, "totals": profit_totals},
        "tax_summary": {
            "rows": tax_rows,
            "total_taxable": money(tax_total_taxable),
            "total_amount": money(tax_total_amount),
        },
        "expenses": {
            "total_amount": money(exp_data.get("total_amount") or 0),
            "count": int(exp_data.get("count") or 0),
            "by_project": exp_project_rows,
            "by_user": exp_user_rows,
            "by_category": exp_cat_rows,
        },
        "budgets": {
            "total_projects": int(budget_data.get("total_projects") or 0),
            "healthy": int(budget_data.get("healthy") or 0),
            "warning": int(budget_data.get("warning") or 0),
            "critical": int(budget_data.get("critical") or 0),
            "over_budget": int(budget_data.get("over_budget") or 0),
            "total_budget": money(budget_data.get("total_budget") or 0),
            "total_consumed": money(budget_data.get("total_consumed") or 0),
            "projects": budget_rows,
        },
        "payments": {
            "rows": payment_rows,
            "stats": {
                "total_payments": int(stats_data.get("total_payments") or 0),
                "total_amount": money(stats_data.get("total_amount") or 0),
                "total_fees": money(stats_data.get("total_fees") or 0),
                "total_net": money(stats_data.get("total_net") or 0),
                "by_method": group_map(stats_data.get("by_method")),
                "by_status": group_map(stats_data.get("by_status")),
                "by_month": group_map(stats_data.get("by_month")),
            },
        },
    }

    # Weekly sums from the time entries door and the time report door.
    weeks_map = {}
    for row in hours_out:
        if not row.get("end") or not row.get("start"):
            continue
        day = date.fromisoformat(row["start"][:10])
        iso = day.isocalendar()
        weeks_map.setdefault((iso[0], iso[1]), []).append(row)
    weekly_out = []
    for (iso_year, iso_week) in sorted(weeks_map):
        monday = date.fromisocalendar(iso_year, iso_week, 1)
        sunday = monday + timedelta(days=6)
        week_rows = weeks_map[(iso_year, iso_week)]
        tracked = sum(int(r.get("duration_seconds") or 0) for r in week_rows)
        billable_seconds = sum(
            int(r.get("duration_seconds") or 0) for r in week_rows if r.get("billable")
        )
        week_data = client.request(
            "reports_time",
            query={
                "start_date": monday.isoformat(),
                "end_date": sunday.isoformat(),
                "group_by": "project",
            },
        )
        week_money = sum(
            (D(t.get("billable_amount"), Decimal("0")) for t in (week_data.get("totals") or [])),
            Decimal("0"),
        )
        weekly_out.append({
            "week": f"{iso_year}-W{iso_week:02d}",
            "start": monday.isoformat(),
            "end": sunday.isoformat(),
            "tracked_seconds": tracked,
            "tracked_hours": money(Decimal(tracked) / Decimal(3600)),
            "billable_seconds": billable_seconds,
            "billable_hours": money(Decimal(billable_seconds) / Decimal(3600)),
            "billable_money": money(week_money),
        })

    labor_hours = sum(
        (D(r.get("hours"), Decimal("0")) for r in hours_out if r.get("end")),
        Decimal("0"),
    )

    # Fields whose doors do not exist (the program has no such door, or only a partial one).
    not_compared.extend([
        "report.budget_money",
        "report.prepaid",
        "report.prepaid_summaries",
        "hours[*].prepaid_hours",
    ])
    return {
        "scenario": sc["name"],
        "clock": sc.get("clock"),
        "not_compared": sorted(set(not_compared)),
        "events": events,
        "hours": hours_out,
        "bills": bills_out,
        "recurring": recurring_out,
        "fee_checks": fee_checks,
        "report": {
            "hours_total_seconds": finished_seconds,
            "billable_money": billable_money_total,
            "budget_money": "0.00",
            "labor_cost": {
                "cost": money(pt.get("labor_cost") or 0),
                "hours": money(labor_hours),
                "unknown_hours": money(pt.get("unknown_cost_hours") or 0),
            },
            "weekly": weekly_out,
            "projects": projects_out,
            "clients": clients_out,
            "prepaid": [],
            "prepaid_summaries": [],
            "expenses": expenses_out,
            "mileage": mileage_out,
            "per_diems": per_diem_out,
            "fees": fees_out,
            "fee_totals": fee_totals,
            "milestones": milestones_out,
            "currencies": currencies_out,
            "today": today,
        },
        "reports": reports,
    }


def main(argv=None) -> int:
    parser = argparse.ArgumentParser(description="Run one compare scenario against the new program.")
    parser.add_argument("scenario", nargs="?", help="path to a scenario json")
    parser.add_argument("--url", help="base URL of the running twb program")
    parser.add_argument("--out", help="where to write the new results json")
    parser.add_argument("--data", help="the program's data folder (its twb.db is written directly)")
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
    office = sc.get("office") or {}
    client = TwbClient(args.url, office.get("timezone") or "UTC")
    username = os.environ.get("TWB_ADMIN_USERNAME", "owner")
    password = os.environ.get("TWB_ADMIN_PASSWORD", "compare-test-pass")
    try:
        client.login(username, password)
    except TwbError as exc:
        sys.stderr.write(f"new.py: sign-in failed: {exc}\n")
        return 3
    client.load_openapi()
    db_path = os.path.join(args.data, "twb.db") if args.data else None
    try:
        results = run_scenario(client, sc, username, db_path)
    except MissingDoor as exc:
        sys.stderr.write(f"new.py: missing door: {exc}\n")
        return 4
    except TwbError as exc:
        detail = exc.body.get("error") if isinstance(exc.body, dict) else exc.body
        code = exc.code or ""
        sys.stderr.write(f"new.py: door refused: {exc.method} {exc.path} -> {exc.status} {code}: {detail}\n")
        return 5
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
