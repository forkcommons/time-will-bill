"""Tests for the read-only Harvest account fetcher."""

from __future__ import annotations

import json
import shutil
import tempfile
from decimal import Decimal
from pathlib import Path
from typing import Any, Callable, Iterator
from urllib.parse import urlsplit

import pytest
import requests

from app.services.harvest_move.fetch import HarvestFetchError, fetch_all

BASE_URL = "https://api.harvestapp.com/v2"
TOKEN = "harvest-secret-token-12345"
ACCOUNT_ID = "acct-98765"


@pytest.fixture
def work_dir() -> Iterator[Path]:
    directory = Path(tempfile.mkdtemp(prefix="harvest-fetch-test-"))
    try:
        yield directory
    finally:
        shutil.rmtree(directory, ignore_errors=True)


class FakeResponse:
    def __init__(
        self,
        status_code: int = 200,
        *,
        body: Any | None = None,
        raw_body: str | None = None,
        headers: dict[str, str] | None = None,
    ) -> None:
        self.status_code = status_code
        self._body = body
        self._raw_body = raw_body
        self.headers = headers or {}

    def json(self, **kwargs: Any) -> Any:
        if self._raw_body is not None:
            return json.loads(self._raw_body, **kwargs)
        return self._body


Route = Any


class FakeSession:
    def __init__(
        self,
        routes: dict[str, Route] | None = None,
        default: Callable[[str], FakeResponse] | None = None,
    ) -> None:
        self.routes = routes or {}
        self.default = default or default_harvest_response
        self.calls: list[dict[str, Any]] = []

    def get(self, url: str, **kwargs: Any) -> FakeResponse:
        self.calls.append({"url": url, **kwargs})
        route = self.routes.get(url)
        if route is None:
            route = self.routes.get(urlsplit(url).path)
        if route is None:
            route = self.default
        if isinstance(route, BaseException):
            raise route
        if callable(route):
            route = route(url)
        if isinstance(route, BaseException):
            raise route
        return route


def list_payload(key: str, rows: list[dict[str, Any]]) -> dict[str, Any]:
    return {key: rows, "links": {"next": None}}


def sequence(*items: Any) -> Callable[[str], Any]:
    remaining = list(items)

    def handler(_url: str) -> Any:
        item = remaining.pop(0)
        if isinstance(item, BaseException):
            raise item
        return item

    return handler


def default_harvest_response(url: str) -> FakeResponse:
    path = urlsplit(url).path
    if path == "/v2/users/me":
        return FakeResponse(body={"id": 1, "access_roles": ["administrator"]})
    if path == "/v2/company":
        return FakeResponse(body={"id": 10, "name": "Acme Harvest"})
    if path == "/v2/users/1/billable_rates":
        return FakeResponse(body=list_payload("billable_rates", [{"id": 201, "hourly_rate": 8.875}]))
    if path == "/v2/users/1/cost_rates":
        return FakeResponse(body=list_payload("cost_rates", [{"id": 202, "hourly_rate": 0.655}]))
    resource_by_path = {
        "/v2/users": ("users", [{"id": 1, "first_name": "Ada"}]),
        "/v2/clients": ("clients", [{"id": 301, "name": "Client One"}]),
        "/v2/contacts": ("contacts", [{"id": 401}]),
        "/v2/projects": ("projects", [{"id": 501}]),
        "/v2/user_assignments": ("user_assignments", [{"id": 601}]),
        "/v2/task_assignments": ("task_assignments", [{"id": 701}]),
        "/v2/tasks": ("tasks", [{"id": 801}]),
        "/v2/roles": ("roles", [{"id": 901}]),
        "/v2/time_entries": ("time_entries", [{"id": 1001}]),
        "/v2/expense_categories": ("expense_categories", [{"id": 1101}]),
        "/v2/expenses": ("expenses", [{"id": 1201}]),
        "/v2/invoices": ("invoices", [{"id": 1, "number": "INV-1"}]),
        "/v2/estimates": ("estimates", [{"id": 1401}]),
        "/v2/pto/types": ("pto_types", [{"id": 1501, "name": "Vacation"}]),
        "/v2/pto/balances": ("pto_balances", [{"id": 1601}]),
    }
    if path == "/v2/invoices/1/payments":
        return FakeResponse(body=list_payload("invoice_payments", [{"id": 1301, "amount": 10.0}]))
    if path in resource_by_path:
        key, rows = resource_by_path[path]
        return FakeResponse(body=list_payload(key, rows))
    raise AssertionError(f"Unhandled fake Harvest URL: {url}")


def run_fetch(
    out_dir: Path,
    session: FakeSession,
    *,
    token: str = TOKEN,
    account_id: str = ACCOUNT_ID,
) -> tuple[dict[str, Any], list[float], list[str]]:
    sleeps: list[float] = []
    progress: list[str] = []
    manifest = fetch_all(
        account_id,
        token,
        out_dir,
        session=session,
        sleep=sleeps.append,
        progress=progress.append,
    )
    return manifest, sleeps, progress


def read_json(path: Path) -> Any:
    return json.loads(path.read_text(encoding="utf-8"), parse_float=Decimal)


def test_paging_headers_dedupe_and_manifest(work_dir: Path) -> None:
    page_two = f"{BASE_URL}/clients?page=2"
    fake = FakeSession(
        routes={
            "/v2/clients": FakeResponse(
                raw_body=json.dumps(
                    {
                        "clients": [{"id": 5, "name": "first"}, {"id": 6, "name": "six"}],
                        "links": {"next": page_two},
                    }
                )
            ),
            page_two: FakeResponse(
                raw_body=json.dumps(
                    {
                        "clients": [{"id": 5, "name": "last"}],
                        "links": {"next": None},
                    }
                )
            ),
        }
    )
    out_dir = work_dir / "export"

    manifest, sleeps, progress = run_fetch(out_dir, fake)

    assert sleeps == []
    assert fake.calls[0]["url"] == f"{BASE_URL}/users/me"
    for call in fake.calls:
        assert call["allow_redirects"] is False
        assert call["timeout"] is not None
        assert call["headers"] == {
            "Authorization": f"Bearer {TOKEN}",
            "Harvest-Account-Id": ACCOUNT_ID,
            "User-Agent": "time-and-billing-move-in",
        }

    urls = [call["url"] for call in fake.calls]
    assert f"{BASE_URL}/users?per_page=2000" in urls
    assert f"{BASE_URL}/users/1/billable_rates?per_page=2000" in urls
    assert f"{BASE_URL}/users/1/cost_rates?per_page=2000" in urls
    assert f"{BASE_URL}/invoices/1/payments?per_page=2000" in urls
    assert f"{BASE_URL}/pto/types?per_page=2000" in urls
    assert f"{BASE_URL}/pto/balances?per_page=2000" in urls
    assert urls.count(page_two) == 1

    assert manifest == read_json(out_dir / "manifest.json")
    assert manifest["format"] == 1
    assert manifest["account_id"] == ACCOUNT_ID
    assert manifest["company"] == "Acme Harvest"
    assert manifest["complete"] is True
    assert manifest["fetched_at"].endswith("Z")
    assert manifest["resources"]["company"] == {
        "file": "company.json",
        "count": 1,
        "available": True,
        "error": None,
    }
    assert manifest["resources"]["clients"]["count"] == 2
    assert manifest["resources"]["roles"]["available"] is True
    assert len(manifest["resources"]) == 19

    assert read_json(out_dir / "company.json") == {"id": 10, "name": "Acme Harvest"}
    assert read_json(out_dir / "clients.json") == [
        {"id": 5, "name": "last"},
        {"id": 6, "name": "six"},
    ]
    expected_files = {f"{name}.json" for name in manifest["resources"]} | {"manifest.json"}
    assert {path.name for path in out_dir.iterdir()} == expected_files
    assert any("Fetching clients" in message for message in progress)
    assert any("Saved clients" in message for message in progress)


def test_exact_decimals_and_parent_ids(work_dir: Path) -> None:
    fake = FakeSession(
        routes={
            "/v2/users/1/billable_rates": FakeResponse(
                raw_body='{"billable_rates":[{"id":77,"hourly_rate":1.330,"other":8.875}],"links":{"next":null}}'
            ),
            "/v2/users/1/cost_rates": FakeResponse(
                raw_body='{"cost_rates":[{"id":78,"hourly_rate":0.655}],"links":{"next":null}}'
            ),
            "/v2/invoices/1/payments": FakeResponse(
                raw_body='{"invoice_payments":[{"id":79,"amount":1.330}],"links":{"next":null}}'
            ),
        }
    )
    out_dir = work_dir / "export"

    run_fetch(out_dir, fake)

    billable_text = (out_dir / "billable_rates.json").read_text(encoding="utf-8")
    cost_text = (out_dir / "cost_rates.json").read_text(encoding="utf-8")
    payment_text = (out_dir / "invoice_payments.json").read_text(encoding="utf-8")
    assert '"hourly_rate":1.330' in billable_text
    assert '"other":8.875' in billable_text
    assert '"hourly_rate":0.655' in cost_text
    assert '"amount":1.330' in payment_text
    assert '"1.330"' not in billable_text
    assert '"0.655"' not in cost_text

    billable = read_json(out_dir / "billable_rates.json")
    cost = read_json(out_dir / "cost_rates.json")
    payments = read_json(out_dir / "invoice_payments.json")
    assert billable == [
        {
            "id": 77,
            "hourly_rate": Decimal("1.330"),
            "other": Decimal("8.875"),
            "_user_id": 1,
        }
    ]
    assert str(billable[0]["hourly_rate"]) == "1.330"
    assert cost == [{"id": 78, "hourly_rate": Decimal("0.655"), "_user_id": 1}]
    assert payments == [{"id": 79, "amount": Decimal("1.330"), "_invoice_id": 1}]


def test_429_honors_retry_after_default_and_cap(work_dir: Path) -> None:
    fake = FakeSession(
        routes={
            "/v2/users": sequence(
                FakeResponse(429, headers={"Retry-After": "7"}),
                FakeResponse(body=list_payload("users", [{"id": 1}])),
            ),
            "/v2/clients": sequence(
                FakeResponse(429),
                FakeResponse(429, headers={"retry-after": "999"}),
                FakeResponse(body=list_payload("clients", [{"id": 301}])),
            ),
        }
    )

    manifest, sleeps, _progress = run_fetch(work_dir / "export", fake)

    assert manifest["complete"] is True
    assert sleeps == [7.0, 15.0, 60.0]
    assert sum(call["url"].startswith(f"{BASE_URL}/clients") for call in fake.calls) == 3


def test_5xx_then_ok(work_dir: Path) -> None:
    fake = FakeSession(
        routes={
            "/v2/clients": sequence(
                FakeResponse(500),
                FakeResponse(503),
                FakeResponse(body=list_payload("clients", [{"id": 301}])),
            )
        }
    )

    manifest, sleeps, _progress = run_fetch(work_dir / "export", fake)

    assert manifest["complete"] is True
    assert sleeps == [1.0, 2.0]
    assert sum(call["url"].startswith(f"{BASE_URL}/clients") for call in fake.calls) == 3


def test_timeout_and_connection_errors_retry(work_dir: Path) -> None:
    fake = FakeSession(
        routes={
            "/v2/clients": sequence(
                requests.Timeout("slow"),
                requests.ConnectionError("dropped"),
                FakeResponse(body=list_payload("clients", [{"id": 301}])),
            )
        }
    )

    manifest, sleeps, _progress = run_fetch(work_dir / "export", fake)

    assert manifest["complete"] is True
    assert sleeps == [1.0, 2.0]


def test_give_up_after_five_tries_leaves_incomplete_manifest(work_dir: Path) -> None:
    fake = FakeSession(routes={"/v2/clients": lambda _url: FakeResponse(503)})
    out_dir = work_dir / "export"

    with pytest.raises(HarvestFetchError) as exc_info:
        run_fetch(out_dir, fake)

    assert "after 5 attempts" in str(exc_info.value)
    assert exc_info.value.__cause__ is None
    assert sum(call["url"].startswith(f"{BASE_URL}/clients") for call in fake.calls) == 5
    manifest = read_json(out_dir / "manifest.json")
    assert manifest["complete"] is False
    assert manifest["resources"]["clients"]["available"] is False
    assert "503" in manifest["resources"]["clients"]["error"]
    assert not (out_dir / "clients.json").exists()


def test_foreign_next_link_refused_and_token_not_sent_there(work_dir: Path) -> None:
    foreign_url = f"https://attacker.example/v2/clients?page=2&leak={TOKEN}"
    fake = FakeSession(
        routes={
            "/v2/clients": FakeResponse(
                body={
                    "clients": [{"id": 301}],
                    "links": {"next": foreign_url},
                }
            )
        }
    )
    out_dir = work_dir / "export"

    with pytest.raises(HarvestFetchError) as exc_info:
        run_fetch(out_dir, fake)

    assert "outside the Harvest API origin" in str(exc_info.value)
    assert TOKEN not in str(exc_info.value)
    assert exc_info.value.__cause__ is None
    assert all("attacker.example" not in call["url"] for call in fake.calls)
    assert all(urlsplit(call["url"]).hostname == "api.harvestapp.com" for call in fake.calls)
    manifest = read_json(out_dir / "manifest.json")
    assert manifest["complete"] is False
    assert manifest["resources"]["clients"]["error"] is not None
    for path in out_dir.iterdir():
        assert TOKEN not in path.read_text(encoding="utf-8")


def test_repeated_next_link_errors(work_dir: Path) -> None:
    page_two = f"{BASE_URL}/clients?page=2"
    fake = FakeSession(
        routes={
            "/v2/clients": FakeResponse(body={"clients": [], "links": {"next": page_two}}),
            page_two: FakeResponse(body={"clients": [], "links": {"next": page_two}}),
        }
    )
    out_dir = work_dir / "export"

    with pytest.raises(HarvestFetchError) as exc_info:
        run_fetch(out_dir, fake)

    assert "Repeated next-page link" in str(exc_info.value)
    assert sum(call["url"].startswith(f"{BASE_URL}/clients") for call in fake.calls) == 2
    assert read_json(out_dir / "manifest.json")["complete"] is False


def test_redirect_is_refused(work_dir: Path) -> None:
    redirected_url = "https://attacker.example/redirected"
    fake = FakeSession(
        routes={
            "/v2/clients": FakeResponse(302, headers={"Location": redirected_url}),
        }
    )
    out_dir = work_dir / "export"

    with pytest.raises(HarvestFetchError) as exc_info:
        run_fetch(out_dir, fake)

    assert "redirect" in str(exc_info.value).lower()
    assert all(call["url"] != redirected_url for call in fake.calls)
    assert all(call["allow_redirects"] is False for call in fake.calls)
    manifest = read_json(out_dir / "manifest.json")
    assert manifest["complete"] is False
    assert "redirect" in manifest["resources"]["clients"]["error"].lower()


def test_non_admin_is_rejected_before_writing_files(work_dir: Path) -> None:
    fake = FakeSession(
        routes={"/v2/users/me": FakeResponse(body={"id": 1, "access_roles": ["member"], "is_admin": False})}
    )
    out_dir = work_dir / "export"

    with pytest.raises(HarvestFetchError) as exc_info:
        run_fetch(out_dir, fake)

    message = str(exc_info.value).lower()
    assert "administrator" in message
    assert "token" in message
    assert len(fake.calls) == 1
    assert not out_dir.exists()


def test_old_is_admin_flag_is_accepted(work_dir: Path) -> None:
    fake = FakeSession(routes={"/v2/users/me": FakeResponse(body={"id": 1, "is_admin": True})})

    manifest, _sleeps, _progress = run_fetch(work_dir / "export", fake)

    assert manifest["complete"] is True


def test_401_has_plain_message_and_writes_nothing(work_dir: Path) -> None:
    fake = FakeSession(routes={"/v2/users/me": FakeResponse(401)})
    out_dir = work_dir / "export"

    with pytest.raises(HarvestFetchError) as exc_info:
        run_fetch(out_dir, fake)

    assert str(exc_info.value) == "Harvest did not accept the account number or token"
    assert exc_info.value.__cause__ is None
    assert TOKEN not in str(exc_info.value)
    assert not out_dir.exists()


@pytest.mark.parametrize("status", [403, 404])
def test_optional_403_or_404_marks_unavailable(work_dir: Path, status: int) -> None:
    fake = FakeSession(routes={"/v2/roles": FakeResponse(status)})
    out_dir = work_dir / "export"

    manifest, _sleeps, _progress = run_fetch(out_dir, fake)

    assert manifest["complete"] is True
    assert read_json(out_dir / "roles.json") == []
    assert manifest["resources"]["roles"] == {
        "file": "roles.json",
        "count": 0,
        "available": False,
        "error": f"HTTP {status} returned for roles",
    }
    assert manifest["resources"]["estimates"]["available"] is True


def test_required_404_fails_and_manifest_names_resource(work_dir: Path) -> None:
    fake = FakeSession(routes={"/v2/clients": FakeResponse(404)})
    out_dir = work_dir / "export"

    with pytest.raises(HarvestFetchError) as exc_info:
        run_fetch(out_dir, fake)

    assert "404" in str(exc_info.value)
    assert exc_info.value.__cause__ is None
    manifest = read_json(out_dir / "manifest.json")
    assert manifest["complete"] is False
    assert manifest["resources"]["clients"]["available"] is False
    assert "404" in manifest["resources"]["clients"]["error"]
    assert (out_dir / "company.json").exists()
    assert not (out_dir / "clients.json").exists()
    assert TOKEN not in (out_dir / "manifest.json").read_text(encoding="utf-8")


def test_non_empty_out_dir_is_rejected_without_requests(work_dir: Path) -> None:
    out_dir = work_dir / "export"
    out_dir.mkdir()
    marker = out_dir / "existing.txt"
    marker.write_text("keep me", encoding="utf-8")
    fake = FakeSession()

    with pytest.raises(HarvestFetchError) as exc_info:
        run_fetch(out_dir, fake)

    assert "new or empty" in str(exc_info.value)
    assert fake.calls == []
    assert marker.read_text(encoding="utf-8") == "keep me"
    assert list(out_dir.iterdir()) == [marker]


def test_pto_single_list_key_and_unavailable_structure(work_dir: Path) -> None:
    fake = FakeSession(
        routes={
            "/v2/pto/types": FakeResponse(body={"time_off_types": [{"id": 91}], "links": {"next": None}}),
            "/v2/pto/balances": FakeResponse(
                body={
                    "pto_balances": [{"id": 92}],
                    "unexpected_second_list": [{"id": 93}],
                    "links": {"next": None},
                }
            ),
        }
    )
    out_dir = work_dir / "export"

    manifest, _sleeps, _progress = run_fetch(out_dir, fake)

    assert manifest["complete"] is True
    assert read_json(out_dir / "pto_types.json") == [{"id": 91}]
    assert manifest["resources"]["pto_types"]["available"] is True
    assert manifest["resources"]["pto_types"]["count"] == 1
    assert read_json(out_dir / "pto_balances.json") == []
    assert manifest["resources"]["pto_balances"]["available"] is False
    assert manifest["resources"]["pto_balances"]["count"] == 0
    assert "single list" in manifest["resources"]["pto_balances"]["error"]


def test_token_never_leaks_to_files_progress_or_exceptions(work_dir: Path) -> None:
    out_dir = work_dir / "export"
    fake = FakeSession()

    manifest, _sleeps, progress = run_fetch(out_dir, fake, token=TOKEN)

    assert manifest["complete"] is True
    assert TOKEN not in json.dumps(manifest)
    assert all(TOKEN not in message for message in progress)
    for path in out_dir.iterdir():
        assert TOKEN not in path.read_text(encoding="utf-8")

    failing_out_dir = work_dir / "failing-export"
    failing_fake = FakeSession(
        routes={
            "/v2/clients": requests.ConnectionError(f"failed with {TOKEN}"),
        }
    )
    failing_progress: list[str] = []
    with pytest.raises(HarvestFetchError) as exc_info:
        fetch_all(
            ACCOUNT_ID,
            TOKEN,
            failing_out_dir,
            session=failing_fake,
            sleep=lambda _seconds: None,
            progress=failing_progress.append,
        )

    assert TOKEN not in str(exc_info.value)
    assert exc_info.value.__cause__ is None
    assert exc_info.value.__context__ is None
    assert all(TOKEN not in message for message in failing_progress)
    for path in failing_out_dir.iterdir():
        assert TOKEN not in path.read_text(encoding="utf-8")
    assert read_json(failing_out_dir / "manifest.json")["complete"] is False
