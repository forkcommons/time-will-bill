"""End-to-end tests for fetching, downloading files, and loading a Harvest export."""

from __future__ import annotations

import json
import re
import shutil
import tempfile
from collections.abc import Iterator
from decimal import Decimal
from pathlib import Path
from typing import Any
from urllib.parse import SplitResult, parse_qs, quote, unquote, urlsplit

import pytest

from app.models import (
    Client,
    Contact,
    Expense,
    ExpenseCategory,
    HarvestImportMap,
    Invoice,
    Payment,
    Project,
    ProjectFee,
    RateOverride,
    Task,
    TimeEntry,
    User,
)
from app.routes.expenses import get_receipt_upload_folder
from app.services.harvest_move.fetch import fetch_all
from app.services.harvest_move.files import fetch_files
from app.services.harvest_move.load import load_export

FIXTURE_FOLDER = Path(__file__).parent / "fixtures" / "harvest_move"
API_BASE = "https://api.harvestapp.com/v2"
FILE_BASE = "https://example.harvestapp.com"
ACCOUNT_ID = "acct-demo-001"
TOKEN = "test-harvest-token"
PDF_BYTES = b"%PDF-1.7\n1 0 obj\n<<>>\nendobj\n"
PNG_BYTES = b"\x89PNG\r\n\x1a\nreceipt-image"
RESOURCE_NAMES = (
    "company",
    "users",
    "billable_rates",
    "cost_rates",
    "clients",
    "contacts",
    "projects",
    "user_assignments",
    "task_assignments",
    "tasks",
    "roles",
    "time_entries",
    "expense_categories",
    "expenses",
    "invoices",
    "invoice_payments",
    "estimates",
    "pto_types",
    "pto_balances",
)
LIST_ENDPOINTS = {
    "/v2/users": "users",
    "/v2/contacts": "contacts",
    "/v2/projects": "projects",
    "/v2/user_assignments": "user_assignments",
    "/v2/task_assignments": "task_assignments",
    "/v2/tasks": "tasks",
    "/v2/roles": "roles",
    "/v2/expense_categories": "expense_categories",
    "/v2/expenses": "expenses",
    "/v2/invoices": "invoices",
    "/v2/estimates": "estimates",
    "/v2/pto/types": "pto_types",
    "/v2/pto/balances": "pto_balances",
}


def _read_fixture(name: str) -> Any:
    return json.loads(
        (FIXTURE_FOLDER / f"{name}.json").read_text(encoding="utf-8"),
        parse_float=Decimal,
    )


def _read_export_json(path: Path) -> Any:
    return json.loads(path.read_text(encoding="utf-8"), parse_float=Decimal)


def _json_text(value: Any) -> str:
    if value is None:
        return "null"
    if isinstance(value, bool):
        return "true" if value else "false"
    if isinstance(value, Decimal):
        if not value.is_finite():
            raise ValueError("Non-finite decimal is not valid JSON")
        return str(value)
    if isinstance(value, int):
        return str(value)
    if isinstance(value, float):
        return json.dumps(value, allow_nan=False)
    if isinstance(value, str):
        return json.dumps(value, ensure_ascii=False)
    if isinstance(value, (list, tuple)):
        return "[" + ",".join(_json_text(item) for item in value) + "]"
    if isinstance(value, dict):
        items = [f"{json.dumps(str(key), ensure_ascii=False)}:{_json_text(item)}" for key, item in value.items()]
        return "{" + ",".join(items) + "}"
    raise TypeError(f"Unsupported JSON value: {type(value).__name__}")


def _without_parent(row: dict[str, Any], parent_key: str) -> dict[str, Any]:
    return {key: value for key, value in row.items() if key != parent_key}


def _group_rows_by_parent(
    rows: list[dict[str, Any]],
    parent_key: str,
) -> dict[str, list[dict[str, Any]]]:
    grouped: dict[str, list[dict[str, Any]]] = {}
    for row in rows:
        grouped.setdefault(str(row[parent_key]), []).append(_without_parent(row, parent_key))
    return grouped


class FakeResponse:
    def __init__(
        self,
        status_code: int = 200,
        *,
        body: bytes = b"",
        json_payload: str | None = None,
        headers: dict[str, str] | None = None,
    ) -> None:
        self.status_code = status_code
        self._body = body
        self._json_payload = json_payload
        self.headers = headers or {}
        self.closed = False

    def json(self, **kwargs: Any) -> Any:
        if self._json_payload is None:
            raise ValueError("Response has no JSON body")
        return json.loads(self._json_payload, **kwargs)

    def iter_content(self, chunk_size: int = 1) -> Iterator[bytes]:
        if self._body:
            yield self._body

    def close(self) -> None:
        self.closed = True


def _json_response(payload: Any) -> FakeResponse:
    return FakeResponse(json_payload=_json_text(payload))


class FakeHarvestSession:
    # URLs served with the same shapes fetch.py requests:
    # - api.harvestapp.com/v2/users/me and /v2/company
    # - /v2/users?per_page=2000 and /v2/users/<id>/(billable_rates|cost_rates)?per_page=2000
    # - /v2/clients and /v2/time_entries, each split over ?per_page=2000 and a
    #   links.next URL at ?per_page=2000&page=2
    # - /v2/contacts, /v2/projects, /v2/user_assignments, /v2/task_assignments, /v2/tasks,
    #   /v2/roles, /v2/expense_categories, /v2/expenses, /v2/invoices, /v2/estimates,
    #   /v2/pto/types and /v2/pto/balances, each with per_page=2000
    # - /v2/invoices/<id>/payments?per_page=2000
    # - example.harvestapp.com/client/invoices/<client_key>.pdf and
    #   example.harvestapp.com/receipts/<expense_id>.png
    # Unknown /v2 paths, including unserved optional resources, return 404.

    def __init__(self) -> None:
        self.calls: list[dict[str, Any]] = []
        served: dict[str, Any] = {name: _read_fixture(name) for name in RESOURCE_NAMES}

        company = dict(served["company"])
        company["base_uri"] = FILE_BASE
        served["company"] = company

        expenses = [dict(row) for row in served["expenses"]]
        receipt_expense = expenses[0]
        receipt_id = str(receipt_expense["id"])
        receipt_expense["receipt"] = {
            "url": f"{FILE_BASE}/receipts/{receipt_id}.png",
            "file_name": "rail-fare.png",
            "file_size": len(PNG_BYTES),
            "content_type": "image/png",
        }
        served["expenses"] = expenses

        raw_billable_rates = served["billable_rates"]
        raw_cost_rates = served["cost_rates"]
        raw_payments = served["invoice_payments"]
        self.billable_rates_by_user = _group_rows_by_parent(raw_billable_rates, "_user_id")
        self.cost_rates_by_user = _group_rows_by_parent(raw_cost_rates, "_user_id")
        self.payments_by_invoice = _group_rows_by_parent(raw_payments, "_invoice_id")
        served["billable_rates"] = [row for rows in self.billable_rates_by_user.values() for row in rows]
        served["cost_rates"] = [row for rows in self.cost_rates_by_user.values() for row in rows]
        served["invoice_payments"] = [row for rows in self.payments_by_invoice.values() for row in rows]
        self.served = served
        self._admin_user = next(row for row in served["users"] if "administrator" in (row.get("access_roles") or []))

    def get(self, url: str, **kwargs: Any) -> FakeResponse:
        parsed = urlsplit(url)
        if parsed.hostname not in {"api.harvestapp.com", "example.harvestapp.com"}:
            raise AssertionError(f"Unexpected URL outside the fake Harvest hosts: {url}")
        self.calls.append({"url": url, **kwargs})
        if parsed.hostname == "api.harvestapp.com":
            return self._api_response(parsed)
        return self._file_response(parsed.path)

    def close(self) -> None:
        return

    def _api_response(self, parsed: SplitResult) -> FakeResponse:
        path = parsed.path
        if path == "/v2/users/me":
            return _json_response(self._admin_user)
        if path == "/v2/company":
            return _json_response(self.served["company"])
        if path in ("/v2/clients", "/v2/time_entries"):
            resource = path.rsplit("/", 1)[-1]
            page = 2 if parse_qs(parsed.query).get("page") == ["2"] else 1
            return self._paged_response(resource, page)

        user_rates = re.fullmatch(r"/v2/users/([^/]+)/(billable_rates|cost_rates)", path)
        if user_rates is not None:
            user_id = unquote(user_rates.group(1))
            resource = user_rates.group(2)
            by_user = self.billable_rates_by_user if resource == "billable_rates" else self.cost_rates_by_user
            return self._list_response(resource, by_user.get(user_id, []))

        payment_match = re.fullmatch(r"/v2/invoices/([^/]+)/payments", path)
        if payment_match is not None:
            invoice_id = unquote(payment_match.group(1))
            return self._list_response(
                "invoice_payments",
                self.payments_by_invoice.get(invoice_id, []),
            )

        resource = LIST_ENDPOINTS.get(path)
        if resource is not None:
            return self._list_response(resource, self.served[resource])

        return FakeResponse(404, json_payload='{"error":"not found"}')

    def _file_response(self, path: str) -> FakeResponse:
        for invoice in self.served["invoices"]:
            client_key = quote(str(invoice["client_key"]), safe="")
            if path == f"/client/invoices/{client_key}.pdf":
                return FakeResponse(body=PDF_BYTES, headers={"Content-Type": "application/pdf"})
        for expense in self.served["expenses"]:
            receipt = expense.get("receipt")
            if not isinstance(receipt, dict) or not receipt.get("url"):
                continue
            if path == urlsplit(str(receipt["url"])).path:
                return FakeResponse(body=PNG_BYTES, headers={"Content-Type": "image/png"})
        return FakeResponse(404)

    def _paged_response(self, resource: str, page: int) -> FakeResponse:
        rows = self.served[resource]
        split = len(rows) // 2
        page_rows = rows[:split] if page == 1 else rows[split:]
        next_link = f"{API_BASE}/{resource}?per_page=2000&page=2" if page == 1 else None
        return self._list_response(resource, page_rows, next_link)

    @staticmethod
    def _list_response(
        list_key: str,
        rows: list[dict[str, Any]],
        next_link: str | None = None,
    ) -> FakeResponse:
        return _json_response({list_key: rows, "links": {"next": next_link}})


def _linked_id(value: Any) -> str | None:
    if not isinstance(value, dict) or value.get("id") is None:
        return None
    return str(value["id"])


def _expected_rate_count(
    served: dict[str, Any],
    billable_rates_by_user: dict[str, list[dict[str, Any]]],
    project_ids: set[str],
    user_ids: set[str],
) -> int:
    assignments_by_project: dict[str, list[dict[str, Any]]] = {}
    for assignment in served["user_assignments"]:
        project_id = _linked_id(assignment.get("project"))
        if project_id is not None:
            assignments_by_project.setdefault(project_id, []).append(assignment)

    count = 0
    for project in served["projects"]:
        project_id = str(project["id"])
        if project_id not in project_ids:
            continue
        if str(project.get("bill_by") or "").casefold() != "people":
            continue
        for assignment in assignments_by_project.get(project_id, []):
            user_id = _linked_id(assignment.get("user"))
            if user_id not in user_ids:
                continue
            if bool(assignment.get("use_default_rates")):
                count += len(billable_rates_by_user.get(user_id, []))
            elif assignment.get("hourly_rate") is not None:
                count += 1
    return count


def _expected_fee_count(projects: list[dict[str, Any]]) -> int:
    count = 0
    for project in projects:
        if not project.get("is_fixed_fee"):
            continue
        schedule = str(project.get("fee_schedule") or "").strip().casefold()
        parts = [part for part in (project.get("milestones") or []) if isinstance(part, dict)]
        if schedule == "single":
            count += 1
        elif schedule in ("monthly", "milestone") or parts:
            count += len(parts)
        elif project.get("fee") is not None:
            count += 1
    return count


def _expected_created_counts(
    session: FakeHarvestSession,
    local_admin_email: str,
) -> dict[str, int]:
    served = session.served
    user_ids = {str(row["id"]) for row in served["users"]}
    client_ids = {str(row["id"]) for row in served["clients"]}
    project_ids = {str(row["id"]) for row in served["projects"] if _linked_id(row.get("client")) in client_ids}
    projects = [row for row in served["projects"] if str(row["id"]) in project_ids]

    task_pairs: set[tuple[str, str]] = set()
    for row in [*served["task_assignments"], *served["time_entries"]]:
        project_id = _linked_id(row.get("project"))
        task_id = _linked_id(row.get("task"))
        if project_id in project_ids and task_id is not None:
            task_pairs.add((project_id, task_id))

    invoice_ids = {str(row["id"]) for row in served["invoices"] if _linked_id(row.get("client")) in client_ids}
    admin_email = local_admin_email.casefold()
    return {
        "users": sum(1 for row in served["users"] if str(row.get("email") or "").strip().casefold() != admin_email),
        "clients": len(client_ids),
        "contacts": sum(1 for row in served["contacts"] if _linked_id(row.get("client")) in client_ids),
        "projects": len(project_ids),
        "tasks": len(task_pairs),
        "rates": _expected_rate_count(
            served,
            session.billable_rates_by_user,
            project_ids,
            user_ids,
        ),
        "time_entries": sum(
            1
            for row in served["time_entries"]
            if not row.get("is_running")
            and _linked_id(row.get("user")) in user_ids
            and _linked_id(row.get("project")) in project_ids
        ),
        "expense_categories": len(
            {
                str(row.get("name") or "").strip().casefold()
                for row in served["expense_categories"]
                if str(row.get("name") or "").strip()
            }
        ),
        "expenses": sum(1 for row in served["expenses"] if row.get("spent_date")),
        "invoices": len(invoice_ids),
        "payments": sum(
            len(rows) for invoice_id, rows in session.payments_by_invoice.items() if invoice_id in invoice_ids
        ),
        "fees": _expected_fee_count(projects),
    }


def _loaded_counts() -> dict[str, int]:
    return {
        "users": User.query.count(),
        "clients": Client.query.count(),
        "contacts": Contact.query.count(),
        "projects": Project.query.count(),
        "tasks": Task.query.count(),
        "rates": RateOverride.query.count(),
        "time_entries": TimeEntry.query.count(),
        "expense_categories": ExpenseCategory.query.count(),
        "expenses": Expense.query.count(),
        "invoices": Invoice.query.count(),
        "payments": Payment.query.count(),
        "fees": ProjectFee.query.count(),
        "maps": HarvestImportMap.query.count(),
    }


@pytest.fixture
def work_dir() -> Iterator[Path]:
    directory = Path(tempfile.mkdtemp(prefix="harvest-e2e-test-"))
    try:
        yield directory
    finally:
        shutil.rmtree(directory, ignore_errors=True)


def test_fetch_files_and_load_export_end_to_end(app, admin_user, work_dir: Path) -> None:
    app.config["UPLOAD_FOLDER"] = str(work_dir / "uploads")
    export_dir = work_dir / "export"
    session = FakeHarvestSession()
    served = session.served

    manifest = fetch_all(
        ACCOUNT_ID,
        TOKEN,
        export_dir,
        session=session,
        sleep=lambda _seconds: None,
    )

    assert manifest["format"] == 1
    assert manifest["account_id"] == ACCOUNT_ID
    assert manifest["company"] == served["company"]["name"]
    assert manifest["complete"] is True
    assert set(manifest["resources"]) == set(RESOURCE_NAMES)
    for name in RESOURCE_NAMES:
        rows = served[name]
        expected_count = 1 if name == "company" else len(rows)
        assert manifest["resources"][name] == {
            "file": f"{name}.json",
            "count": expected_count,
            "available": True,
            "error": None,
        }

    exported_company = _read_export_json(export_dir / "company.json")
    assert isinstance(exported_company, dict)
    assert exported_company["base_uri"] == FILE_BASE

    exported_billable_rates = _read_export_json(export_dir / "billable_rates.json")
    exported_cost_rates = _read_export_json(export_dir / "cost_rates.json")
    exported_payments = _read_export_json(export_dir / "invoice_payments.json")
    assert {str(row["_user_id"]) for row in exported_billable_rates} == set(session.billable_rates_by_user)
    assert {str(row["_user_id"]) for row in exported_cost_rates} == set(session.cost_rates_by_user)
    assert {str(row["_invoice_id"]) for row in exported_payments} == set(session.payments_by_invoice)

    assert '"amount":100.00' in (export_dir / "billable_rates.json").read_text(encoding="utf-8")
    assert '"amount":146.30' in (export_dir / "invoice_payments.json").read_text(encoding="utf-8")
    assert '"total_cost":42.50' in (export_dir / "expenses.json").read_text(encoding="utf-8")

    receipt_expenses = [
        row for row in served["expenses"] if isinstance(row.get("receipt"), dict) and row["receipt"].get("url")
    ]
    file_result = fetch_files(export_dir, session=session, sleep=lambda _seconds: None)
    assert file_result == {
        "invoice_pdfs": {"saved": len(served["invoices"]), "failed": 0, "skipped": 0},
        "receipts": {"saved": len(receipt_expenses), "failed": 0, "skipped": 0},
    }

    file_index = _read_export_json(export_dir / "files.json")
    assert file_index["complete"] is True
    for invoice in served["invoices"]:
        invoice_id = str(invoice["id"])
        pdf_path = f"files/invoices/{invoice_id}.pdf"
        assert file_index["invoice_pdfs"][invoice_id] == {"path": pdf_path, "error": None}
        assert (export_dir / pdf_path).read_bytes() == PDF_BYTES
    assert len(receipt_expenses) == 1
    receipt_id = str(receipt_expenses[0]["id"])
    receipt_path = f"files/receipts/{receipt_id}.png"
    assert file_index["receipts"][receipt_id] == {
        "path": receipt_path,
        "error": None,
        "original_name": receipt_expenses[0]["receipt"]["file_name"],
    }
    assert (export_dir / receipt_path).read_bytes() == PNG_BYTES

    report = load_export(export_dir, admin_user.id)
    # Only the company base URI and receipt metadata differ from the fixture files, so loading
    # this fetched folder should create the same rows as loading the fixture folder directly.
    expected_created = _expected_created_counts(session, admin_user.email)
    assert report["ok"] is True
    assert report["saved"] is True
    assert report["created"] == expected_created

    assert RateOverride.query.count() == expected_created["rates"]
    assert HarvestImportMap.query.filter_by(kind="rate_override").count() == expected_created["rates"]
    rate_user_id = next(
        user_id
        for user_id, rows in session.billable_rates_by_user.items()
        if rows and session.cost_rates_by_user.get(user_id)
    )
    rate_user_map = HarvestImportMap.query.filter_by(kind="user", harvest_id=rate_user_id).one()
    assert [row["amount"] for row in rate_user_map.data["billable_rates"]] == [
        str(row["amount"]) for row in session.billable_rates_by_user[rate_user_id]
    ]
    assert [row["amount"] for row in rate_user_map.data["cost_rates"]] == [
        str(row["amount"]) for row in session.cost_rates_by_user[rate_user_id]
    ]

    assert Payment.query.count() == expected_created["payments"]
    payment_invoice_id, payment_rows = next(
        (invoice_id, rows) for invoice_id, rows in session.payments_by_invoice.items() if rows
    )
    payment = Payment.query.one()
    invoice_map = HarvestImportMap.query.filter_by(
        kind="invoice",
        harvest_id=payment_invoice_id,
    ).one()
    assert payment.amount == payment_rows[0]["amount"]
    assert payment.invoice_id == invoice_map.local_id

    for invoice in served["invoices"]:
        invoice_id = str(invoice["id"])
        invoice_map = HarvestImportMap.query.filter_by(
            kind="invoice",
            harvest_id=invoice_id,
        ).one()
        assert invoice_map.data["pdf_path"] == f"files/invoices/{invoice_id}.pdf"

    assert report["receipts"]["copied"] == 1
    assert report["receipts"]["copied_ids"] == [receipt_id]
    assert report["receipts"]["missing"] == 0
    expense = Expense.query.one()
    assert expense.receipt_path is not None
    copied_receipt = Path(get_receipt_upload_folder()) / Path(expense.receipt_path).name
    assert copied_receipt.read_bytes() == PNG_BYTES

    assert report["not_loaded"] == {
        "roles": len(served["roles"]),
        "estimates": len(served["estimates"]),
        "pto_types": len(served["pto_types"]),
        "pto_balances": len(served["pto_balances"]),
    }

    counts_before = _loaded_counts()
    map_keys_before = sorted((row.kind, row.harvest_id, row.local_id) for row in HarvestImportMap.query.all())
    upload_dir = Path(get_receipt_upload_folder())
    copied_files_before = sorted(path.name for path in upload_dir.iterdir())

    second = load_export(export_dir, admin_user.id)
    running_count = sum(1 for row in served["time_entries"] if row.get("is_running"))
    expected_already = {**expected_created, "users": len(served["users"])}
    assert second["ok"] is True
    assert second["saved"] is True
    assert all(count == 0 for count in second["created"].values())
    assert second["already_there"] == expected_already
    assert second["skipped"]["time_entries"] == running_count
    assert second["receipts"]["copied"] == 0
    assert second["warnings"] == []
    assert _loaded_counts() == counts_before
    assert sorted((row.kind, row.harvest_id, row.local_id) for row in HarvestImportMap.query.all()) == map_keys_before
    assert sorted(path.name for path in upload_dir.iterdir()) == copied_files_before


def test_cli_harvest_fetch_files_only_needs_no_token_and_calls_files(
    runner,
    work_dir: Path,
    monkeypatch,
) -> None:
    export_dir = work_dir / "export"
    shutil.copytree(FIXTURE_FOLDER, export_dir)
    calls: list[tuple[Path, Any]] = []

    from app.services.harvest_move import fetch as fetch_module
    from app.services.harvest_move import files as files_module

    def fail_fetch_all(*_args: Any, **_kwargs: Any) -> Any:
        raise AssertionError("fetch_all must not be called when --files-only is set")

    def fake_fetch_files(out_dir: Path, *, progress: Any = None) -> dict[str, Any]:
        calls.append((Path(out_dir), progress))
        return {
            "invoice_pdfs": {"saved": 4, "failed": 0, "skipped": 0},
            "receipts": {"saved": 1, "failed": 0, "skipped": 0},
        }

    monkeypatch.delenv("HARVEST_TOKEN", raising=False)
    monkeypatch.delenv("HARVEST_ACCOUNT_ID", raising=False)
    monkeypatch.setattr(fetch_module, "fetch_all", fail_fetch_all)
    monkeypatch.setattr(files_module, "fetch_files", fake_fetch_files)

    result = runner.invoke(args=["harvest-fetch", "--files-only", "--out", str(export_dir)])

    assert result.exit_code == 0, result.output
    assert [folder for folder, _progress in calls] == [export_dir]
    assert "Harvest files saved: invoice PDFs 4, receipts 1." in result.output
