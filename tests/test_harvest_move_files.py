"""Tests for downloading Harvest invoice PDFs and expense receipts."""

from __future__ import annotations

import json
import shutil
import tempfile
from pathlib import Path
from typing import Any, Callable, Iterator

import pytest
import requests

from app.services.harvest_move.fetch import HarvestFetchError
from app.services.harvest_move.files import (
    BASE_URL_ERROR,
    SIGN_IN_ERROR,
    HarvestFilesError,
    fetch_files,
)

BASE_URI = "https://acme.harvestapp.com"
PDF_BYTES = b"%PDF-1.7\n1 0 obj\n<<>>\nendobj\n"
PNG_BYTES = b"\x89PNG\r\n\x1a\nreceipt-image"
JPEG_BYTES = b"\xff\xd8\xff\xe0receipt-image"
GIF_BYTES = b"GIF89a receipt-image"
WEBP_BYTES = b"RIFF\x10\x00\x00\x00WEBPreceipt"


@pytest.fixture
def work_dir() -> Iterator[Path]:
    directory = Path(tempfile.mkdtemp(prefix="harvest-files-test-"))
    try:
        yield directory
    finally:
        shutil.rmtree(directory, ignore_errors=True)


class FakeResponse:
    def __init__(
        self,
        status_code: int = 200,
        *,
        body: bytes = b"",
        chunks: list[bytes] | None = None,
        headers: dict[str, str] | None = None,
    ) -> None:
        self.status_code = status_code
        self._body = body
        self._chunks = chunks
        self.headers = headers or {}
        self.closed = False
        self.yielded = 0

    def iter_content(self, chunk_size: int = 1) -> Iterator[bytes]:
        chunks = self._chunks if self._chunks is not None else [self._body]
        for chunk in chunks:
            self.yielded += 1
            yield chunk

    def close(self) -> None:
        self.closed = True


Route = Any


class FakeSession:
    def __init__(
        self,
        routes: dict[str, Route] | None = None,
        default: Callable[[str], Any] | None = None,
    ) -> None:
        self.routes = routes or {}
        self.default = default
        self.calls: list[dict[str, Any]] = []

    def get(self, url: str, **kwargs: Any) -> FakeResponse:
        self.calls.append({"url": url, "kwargs": kwargs})
        route = self.routes.get(url, self.default)
        if route is None:
            raise AssertionError(f"Unexpected fake URL: {url}")
        if isinstance(route, list):
            route = route.pop(0)
        if callable(route):
            route = route(url)
        if isinstance(route, BaseException):
            raise route
        return route

    def close(self) -> None:
        return


def sequence(*items: Any) -> list[Any]:
    return list(items)


def write_export(
    folder: Path,
    *,
    invoices: list[dict[str, Any]] | None = None,
    expenses: list[dict[str, Any]] | None = None,
    base_uri: str = BASE_URI,
    complete: bool = True,
) -> None:
    folder.mkdir(parents=True, exist_ok=True)
    manifest = {
        "format": 1,
        "account_id": "123",
        "company": "Acme Harvest",
        "fetched_at": "2026-12-22T00:00:00Z",
        "complete": complete,
        "resources": {},
    }
    (folder / "manifest.json").write_text(json.dumps(manifest), encoding="utf-8")
    (folder / "company.json").write_text(
        json.dumps({"id": 10, "name": "Acme Harvest", "base_uri": base_uri}),
        encoding="utf-8",
    )
    (folder / "invoices.json").write_text(json.dumps(invoices or []), encoding="utf-8")
    (folder / "expenses.json").write_text(json.dumps(expenses or []), encoding="utf-8")


def invoice(row_id: Any, client_key: str = "invoice-private-key") -> dict[str, Any]:
    return {"id": row_id, "client_key": client_key}


def expense(
    row_id: Any, url: str | None = "https://files.example/receipt", file_name: str | None = "scan.pdf"
) -> dict[str, Any]:
    return {
        "id": row_id,
        "receipt": {
            "url": url,
            "file_name": file_name,
            "file_size": 123,
            "content_type": "application/octet-stream",
        },
    }


def read_json(path: Path) -> Any:
    return json.loads(path.read_text(encoding="utf-8"))


def test_good_pdf_and_png_receipt_are_saved_with_index(work_dir: Path) -> None:
    export_dir = work_dir / "export"
    write_export(
        export_dir,
        invoices=[invoice(101, "private-invoice-key")],
        expenses=[expense(201, "https://files.example/private-receipt-link", "scan.exe")],
    )
    pdf_url = f"{BASE_URI}/client/invoices/private-invoice-key.pdf"
    pdf_response = FakeResponse(body=PDF_BYTES)
    receipt_response = FakeResponse(body=PNG_BYTES)
    fake = FakeSession(
        routes={
            pdf_url: pdf_response,
            "https://files.example/private-receipt-link": receipt_response,
        }
    )
    progress: list[str] = []

    result = fetch_files(export_dir, session=fake, sleep=lambda _seconds: None, progress=progress.append)

    assert result == {
        "invoice_pdfs": {"saved": 1, "failed": 0, "skipped": 0},
        "receipts": {"saved": 1, "failed": 0, "skipped": 0},
    }
    index = read_json(export_dir / "files.json")
    assert index == {
        "invoice_pdfs": {"101": {"path": "files/invoices/101.pdf", "error": None}},
        "receipts": {
            "201": {
                "path": "files/receipts/201.png",
                "error": None,
                "original_name": "scan.exe",
            }
        },
        "complete": True,
    }
    assert (export_dir / "files/invoices/101.pdf").read_bytes() == PDF_BYTES
    assert (export_dir / "files/receipts/201.png").read_bytes() == PNG_BYTES
    assert pdf_response.closed is True
    assert receipt_response.closed is True
    assert sorted(path.name for path in (export_dir / "files/invoices").iterdir()) == ["101.pdf"]
    assert sorted(path.name for path in (export_dir / "files/receipts").iterdir()) == ["201.png"]
    assert any("Saved invoice PDF 101" in message for message in progress)
    assert any("Saved receipt 201" in message for message in progress)


@pytest.mark.parametrize(
    ("body", "expected_extension"),
    [
        (PDF_BYTES, ".pdf"),
        (PNG_BYTES, ".png"),
        (JPEG_BYTES, ".jpg"),
        (GIF_BYTES, ".gif"),
        (WEBP_BYTES, ".webp"),
    ],
)
def test_receipt_extension_comes_from_magic_bytes(
    work_dir: Path,
    body: bytes,
    expected_extension: str,
) -> None:
    export_dir = work_dir / "export"
    receipt_url = "https://files.example/receipt"
    write_export(export_dir, expenses=[expense(201, receipt_url, "hostile-name.exe")])
    fake = FakeSession(routes={receipt_url: FakeResponse(body=body)})

    result = fetch_files(export_dir, session=fake, sleep=lambda _seconds: None)

    expected_path = f"files/receipts/201{expected_extension}"
    index = read_json(export_dir / "files.json")
    assert result["receipts"] == {"saved": 1, "failed": 0, "skipped": 0}
    assert index["receipts"]["201"] == {
        "path": expected_path,
        "error": None,
        "original_name": "hostile-name.exe",
    }
    assert (export_dir / expected_path).read_bytes() == body


@pytest.mark.parametrize("status", [200, 401, 403])
def test_html_sign_in_page_is_not_saved(work_dir: Path, status: int) -> None:
    export_dir = work_dir / "export"
    receipt_url = "https://files.example/receipt"
    pdf_url = f"{BASE_URI}/client/invoices/private-key.pdf"
    write_export(
        export_dir,
        invoices=[invoice(101, "private-key")],
        expenses=[expense(201, receipt_url, "receipt.png")],
    )
    html = b"<!DOCTYPE html><html><body>Please sign in to Harvest</body></html>"
    fake = FakeSession(
        routes={
            pdf_url: FakeResponse(status, body=html),
            receipt_url: FakeResponse(status, body=html),
        }
    )

    result = fetch_files(export_dir, session=fake, sleep=lambda _seconds: None)

    index = read_json(export_dir / "files.json")
    assert result == {
        "invoice_pdfs": {"saved": 0, "failed": 1, "skipped": 0},
        "receipts": {"saved": 0, "failed": 1, "skipped": 0},
    }
    assert index["invoice_pdfs"]["101"] == {"path": None, "error": SIGN_IN_ERROR}
    assert index["receipts"]["201"] == {
        "path": None,
        "error": SIGN_IN_ERROR,
        "original_name": "receipt.png",
    }
    assert index["complete"] is False
    assert not (export_dir / "files/invoices/101.pdf").exists()
    assert not (export_dir / "files/receipts/201.png").exists()


def test_wrong_file_types_are_refused(work_dir: Path) -> None:
    export_dir = work_dir / "export"
    receipt_url = "https://files.example/receipt"
    pdf_url = f"{BASE_URI}/client/invoices/private-key.pdf"
    write_export(
        export_dir,
        invoices=[invoice(101, "private-key")],
        expenses=[expense(201, receipt_url, "image.png")],
    )
    fake = FakeSession(
        routes={
            pdf_url: FakeResponse(body=PNG_BYTES),
            receipt_url: FakeResponse(body=b"plain text, not a receipt"),
        }
    )

    result = fetch_files(export_dir, session=fake, sleep=lambda _seconds: None)

    index = read_json(export_dir / "files.json")
    assert result["invoice_pdfs"]["failed"] == 1
    assert result["receipts"]["failed"] == 1
    assert index["invoice_pdfs"]["101"]["path"] is None
    assert "PDF" in index["invoice_pdfs"]["101"]["error"]
    assert index["receipts"]["201"]["path"] is None
    assert "receipt" in index["receipts"]["201"]["error"].lower()
    assert index["complete"] is False
    assert not (export_dir / "files/invoices/101.pdf").exists()
    assert not list((export_dir / "files").rglob("*.tmp"))


def test_oversized_body_is_stopped_and_partial_file_deleted(work_dir: Path) -> None:
    export_dir = work_dir / "export"
    pdf_url = f"{BASE_URI}/client/invoices/private-key.pdf"
    write_export(export_dir, invoices=[invoice(101, "private-key")])
    megabyte = b"x" * (1024 * 1024)
    response = FakeResponse(chunks=[b"%PDF-"] + [megabyte] * 25 + [b"never-read"])
    fake = FakeSession(routes={pdf_url: response})

    result = fetch_files(export_dir, session=fake, sleep=lambda _seconds: None)

    index = read_json(export_dir / "files.json")
    assert result["invoice_pdfs"] == {"saved": 0, "failed": 1, "skipped": 0}
    assert index["invoice_pdfs"]["101"] == {"path": None, "error": "File exceeds the 25 MB limit"}
    assert index["complete"] is False
    assert response.yielded == 26
    assert response.closed is True
    assert list((export_dir / "files/invoices").iterdir()) == []


@pytest.mark.parametrize(
    "base_uri",
    [
        "http://acme.harvestapp.com",
        "https://evil.example",
        "https://harvestapp.com.evil.test",
        "https://127.0.0.1",
    ],
)
def test_bad_invoice_base_url_records_error_for_all_invoices(work_dir: Path, base_uri: str) -> None:
    export_dir = work_dir / "export"
    write_export(
        export_dir,
        invoices=[invoice(101, "first-key"), invoice(102, "second-key")],
        base_uri=base_uri,
    )
    fake = FakeSession()

    result = fetch_files(export_dir, session=fake, sleep=lambda _seconds: None)

    index = read_json(export_dir / "files.json")
    assert fake.calls == []
    assert result["invoice_pdfs"] == {"saved": 0, "failed": 2, "skipped": 0}
    assert index["invoice_pdfs"]["101"] == {"path": None, "error": BASE_URL_ERROR}
    assert index["invoice_pdfs"]["102"] == {"path": None, "error": BASE_URL_ERROR}
    assert index["complete"] is False


def test_http_receipt_link_is_refused_without_request(work_dir: Path) -> None:
    export_dir = work_dir / "export"
    write_export(export_dir, expenses=[expense(201, "http://files.example/receipt.pdf", "receipt.pdf")])
    fake = FakeSession()

    result = fetch_files(export_dir, session=fake, sleep=lambda _seconds: None)

    index = read_json(export_dir / "files.json")
    assert fake.calls == []
    assert result["receipts"] == {"saved": 0, "failed": 1, "skipped": 0}
    assert index["receipts"]["201"] == {
        "path": None,
        "error": "Receipt URL must use HTTPS",
        "original_name": "receipt.pdf",
    }
    assert index["complete"] is False


@pytest.mark.parametrize(
    "receipt_url",
    [
        "https://127.0.0.1/receipt.png",
        "https://[::1]/receipt.png",
        "https://localhost/receipt.png",
        "https://local/receipt.png",
        "https://user:pass@files.example/receipt.png",
    ],
)
def test_ip_localhost_single_label_and_userinfo_hosts_are_refused(
    work_dir: Path,
    receipt_url: str,
) -> None:
    export_dir = work_dir / "export"
    write_export(export_dir, expenses=[expense(201, receipt_url, "receipt.png")])
    fake = FakeSession()

    result = fetch_files(export_dir, session=fake, sleep=lambda _seconds: None)

    index = read_json(export_dir / "files.json")
    assert fake.calls == []
    assert result["receipts"] == {"saved": 0, "failed": 1, "skipped": 0}
    assert index["receipts"]["201"]["path"] is None
    assert index["receipts"]["201"]["error"] == "Receipt host is not allowed"
    assert index["complete"] is False


def test_redirect_to_http_is_refused(work_dir: Path) -> None:
    export_dir = work_dir / "export"
    receipt_url = "https://files.example/start"
    write_export(export_dir, expenses=[expense(201, receipt_url, "receipt.png")])
    fake = FakeSession(
        routes={
            receipt_url: FakeResponse(302, headers={"Location": "http://files.example/next.png"}),
        }
    )

    result = fetch_files(export_dir, session=fake, sleep=lambda _seconds: None)

    index = read_json(export_dir / "files.json")
    assert len(fake.calls) == 1
    assert result["receipts"] == {"saved": 0, "failed": 1, "skipped": 0}
    assert index["receipts"]["201"]["path"] is None
    assert "HTTPS" in index["receipts"]["201"]["error"]
    assert not (export_dir / "files/receipts/201.png").exists()


def test_up_to_three_https_redirects_are_allowed(work_dir: Path) -> None:
    export_dir = work_dir / "export"
    urls = [
        "https://files.example/start",
        "https://files.example/one",
        "https://cdn.example/two",
        "https://files.example/three",
    ]
    write_export(export_dir, expenses=[expense(201, urls[0], "receipt.png")])
    fake = FakeSession(
        routes={
            urls[0]: FakeResponse(301, headers={"Location": urls[1]}),
            urls[1]: FakeResponse(302, headers={"Location": urls[2]}),
            urls[2]: FakeResponse(307, headers={"Location": urls[3]}),
            urls[3]: FakeResponse(body=PNG_BYTES),
        }
    )

    result = fetch_files(export_dir, session=fake, sleep=lambda _seconds: None)

    assert [call["url"] for call in fake.calls] == urls
    assert result["receipts"] == {"saved": 1, "failed": 0, "skipped": 0}
    assert (export_dir / "files/receipts/201.png").read_bytes() == PNG_BYTES


def test_fourth_redirect_is_refused(work_dir: Path) -> None:
    export_dir = work_dir / "export"
    urls = [f"https://files.example/{index}" for index in range(5)]
    write_export(export_dir, expenses=[expense(201, urls[0], "receipt.png")])
    fake = FakeSession(
        routes={
            urls[0]: FakeResponse(302, headers={"Location": urls[1]}),
            urls[1]: FakeResponse(302, headers={"Location": urls[2]}),
            urls[2]: FakeResponse(302, headers={"Location": urls[3]}),
            urls[3]: FakeResponse(302, headers={"Location": urls[4]}),
            urls[4]: FakeResponse(body=PNG_BYTES),
        }
    )

    result = fetch_files(export_dir, session=fake, sleep=lambda _seconds: None)

    index = read_json(export_dir / "files.json")
    assert [call["url"] for call in fake.calls] == urls[:4]
    assert result["receipts"] == {"saved": 0, "failed": 1, "skipped": 0}
    assert index["receipts"]["201"]["error"] == "Too many redirects"
    assert index["complete"] is False


def test_429_then_ok_retries_and_honors_retry_after(work_dir: Path) -> None:
    export_dir = work_dir / "export"
    pdf_url = f"{BASE_URI}/client/invoices/private-key.pdf"
    write_export(export_dir, invoices=[invoice(101, "private-key")])
    fake = FakeSession(
        routes={
            pdf_url: sequence(
                FakeResponse(429, headers={"Retry-After": "3"}),
                FakeResponse(body=PDF_BYTES),
            )
        }
    )
    sleeps: list[float] = []

    result = fetch_files(export_dir, session=fake, sleep=sleeps.append)

    assert sleeps == [3.0]
    assert [call["url"] for call in fake.calls] == [pdf_url, pdf_url]
    assert result["invoice_pdfs"] == {"saved": 1, "failed": 0, "skipped": 0}
    assert (export_dir / "files/invoices/101.pdf").read_bytes() == PDF_BYTES


def test_5xx_and_timeouts_retry_then_succeed(work_dir: Path) -> None:
    export_dir = work_dir / "export"
    first_url = "https://files.example/first"
    second_url = "https://files.example/second"
    write_export(
        export_dir,
        expenses=[expense(201, first_url, "first.png"), expense(202, second_url, "second.png")],
    )
    fake = FakeSession(
        routes={
            first_url: sequence(
                FakeResponse(503),
                FakeResponse(502),
                FakeResponse(body=PNG_BYTES),
            ),
            second_url: sequence(
                requests.Timeout("slow"),
                TimeoutError("slow"),
                FakeResponse(body=PNG_BYTES),
            ),
        }
    )
    sleeps: list[float] = []

    result = fetch_files(export_dir, session=fake, sleep=sleeps.append)

    assert sleeps == [1.0, 2.0, 1.0, 2.0]
    assert result["receipts"] == {"saved": 2, "failed": 0, "skipped": 0}
    assert (export_dir / "files/receipts/201.png").exists()
    assert (export_dir / "files/receipts/202.png").exists()


def test_retries_stop_after_three_attempts(work_dir: Path) -> None:
    export_dir = work_dir / "export"
    receipt_url = "https://files.example/receipt"
    write_export(export_dir, expenses=[expense(201, receipt_url, "receipt.png")])
    fake = FakeSession(routes={receipt_url: [FakeResponse(503), FakeResponse(503), FakeResponse(503)]})
    sleeps: list[float] = []

    result = fetch_files(export_dir, session=fake, sleep=sleeps.append)

    index = read_json(export_dir / "files.json")
    assert len(fake.calls) == 3
    assert sleeps == [1.0, 2.0]
    assert result["receipts"] == {"saved": 0, "failed": 1, "skipped": 0}
    assert "after 3 attempts" in index["receipts"]["201"]["error"]
    assert index["complete"] is False


def test_second_call_skips_saved_and_retries_failed(work_dir: Path) -> None:
    export_dir = work_dir / "export"
    pdf_url = f"{BASE_URI}/client/invoices/private-key.pdf"
    receipt_url = "https://files.example/receipt"
    write_export(
        export_dir,
        invoices=[invoice(101, "private-key")],
        expenses=[expense(201, receipt_url, "receipt.png")],
    )
    first = FakeSession(
        routes={
            pdf_url: FakeResponse(body=PDF_BYTES),
            receipt_url: [FakeResponse(503), FakeResponse(503), FakeResponse(503)],
        }
    )

    first_result = fetch_files(export_dir, session=first, sleep=lambda _seconds: None)

    assert first_result == {
        "invoice_pdfs": {"saved": 1, "failed": 0, "skipped": 0},
        "receipts": {"saved": 0, "failed": 1, "skipped": 0},
    }
    assert read_json(export_dir / "files.json")["complete"] is False

    second = FakeSession(routes={receipt_url: FakeResponse(body=PNG_BYTES)})
    second_result = fetch_files(export_dir, session=second, sleep=lambda _seconds: None)

    assert [call["url"] for call in second.calls] == [receipt_url]
    assert second_result == {
        "invoice_pdfs": {"saved": 0, "failed": 0, "skipped": 1},
        "receipts": {"saved": 1, "failed": 0, "skipped": 0},
    }
    assert read_json(export_dir / "files.json") == {
        "invoice_pdfs": {"101": {"path": "files/invoices/101.pdf", "error": None}},
        "receipts": {
            "201": {
                "path": "files/receipts/201.png",
                "error": None,
                "original_name": "receipt.png",
            }
        },
        "complete": True,
    }


def test_no_auth_header_account_header_or_cookie_is_sent(work_dir: Path) -> None:
    export_dir = work_dir / "export"
    pdf_url = f"{BASE_URI}/client/invoices/private-key.pdf"
    receipt_url = "https://files.example/receipt"
    write_export(
        export_dir,
        invoices=[invoice(101, "private-key")],
        expenses=[expense(201, receipt_url, "receipt.png")],
    )
    fake = FakeSession(
        routes={
            pdf_url: FakeResponse(body=PDF_BYTES),
            receipt_url: FakeResponse(body=PNG_BYTES),
        }
    )

    fetch_files(export_dir, session=fake, sleep=lambda _seconds: None)

    assert len(fake.calls) == 2
    for call in fake.calls:
        kwargs = call["kwargs"]
        headers = kwargs["headers"]
        assert headers == {"User-Agent": "time-and-billing-move-in"}
        assert "Authorization" not in headers
        assert "Harvest-Account-Id" not in headers
        assert "Cookie" not in headers
        assert not kwargs.get("cookies")
        assert kwargs["allow_redirects"] is False
        assert kwargs["stream"] is True


def test_real_session_cookies_and_auth_are_not_forwarded(work_dir: Path) -> None:
    class RecordingAdapter(requests.adapters.BaseAdapter):
        def __init__(self) -> None:
            self.requests: list[requests.PreparedRequest] = []

        def send(self, request: requests.PreparedRequest, **_kwargs: Any) -> requests.Response:
            self.requests.append(request)
            response = requests.Response()
            response.status_code = 200
            response._content = PDF_BYTES
            response._content_consumed = True
            response.headers = {}
            response.url = request.url or ""
            response.request = request
            return response

        def close(self) -> None:
            return

    export_dir = work_dir / "export"
    pdf_url = f"{BASE_URI}/client/invoices/private-key.pdf"
    write_export(export_dir, invoices=[invoice(101, "private-key")])
    session = requests.Session()
    session.cookies.set("harvest_session", "cookie-secret")
    session.headers["Authorization"] = "Bearer secret-token"
    session.headers["Harvest-Account-Id"] = "account-secret"
    session.auth = ("username", "password")
    adapter = RecordingAdapter()
    session.mount("https://", adapter)

    result = fetch_files(export_dir, session=session, sleep=lambda _seconds: None)

    assert result["invoice_pdfs"] == {"saved": 1, "failed": 0, "skipped": 0}
    assert len(adapter.requests) == 1
    headers = adapter.requests[0].headers
    assert "Cookie" not in headers
    assert "Authorization" not in headers
    assert "Harvest-Account-Id" not in headers
    assert headers == {"User-Agent": "time-and-billing-move-in"}


def test_private_links_never_appear_in_index_or_progress(work_dir: Path) -> None:
    export_dir = work_dir / "export"
    client_key = "invoice-client-key-SECRET123"
    receipt_url = "https://files.example/receipt/SECRET456?signature=SECRET789"
    pdf_url = f"{BASE_URI}/client/invoices/{client_key}.pdf"
    write_export(
        export_dir,
        invoices=[invoice(101, client_key)],
        expenses=[expense(201, receipt_url, "receipt.pdf")],
    )
    fake = FakeSession(
        routes={
            pdf_url: FakeResponse(404),
            receipt_url: FakeResponse(404),
        }
    )
    progress: list[str] = []

    result = fetch_files(export_dir, session=fake, sleep=lambda _seconds: None, progress=progress.append)

    index_text = (export_dir / "files.json").read_text(encoding="utf-8")
    for private_value in (client_key, receipt_url, "SECRET456", "SECRET789", "signature"):
        assert private_value not in index_text
        assert all(private_value not in message for message in progress)
    assert result["invoice_pdfs"]["failed"] == 1
    assert result["receipts"]["failed"] == 1
    assert read_json(export_dir / "files.json")["complete"] is False


def test_hostile_ids_and_file_names_cannot_leave_the_folder(work_dir: Path) -> None:
    export_dir = work_dir / "export"
    receipt_url = "https://files.example/receipt"
    write_export(
        export_dir,
        invoices=[invoice("../invoice-escape", "private-key")],
        expenses=[
            expense("../../receipt-escape", "https://files.example/other", "../../evil.png"),
            expense(301, receipt_url, "../../payload.exe"),
        ],
    )
    fake = FakeSession(routes={receipt_url: FakeResponse(body=PNG_BYTES)})

    result = fetch_files(export_dir, session=fake, sleep=lambda _seconds: None)

    index = read_json(export_dir / "files.json")
    assert [call["url"] for call in fake.calls] == [receipt_url]
    assert result["invoice_pdfs"] == {"saved": 0, "failed": 1, "skipped": 0}
    assert result["receipts"] == {"saved": 1, "failed": 1, "skipped": 0}
    assert "../invoice-escape" not in index["invoice_pdfs"]
    assert "../../receipt-escape" not in index["receipts"]
    assert index["receipts"]["301"] == {
        "path": "files/receipts/301.png",
        "error": None,
        "original_name": "../../payload.exe",
    }
    assert (export_dir / "files/receipts/301.png").read_bytes() == PNG_BYTES
    assert sorted(path.name for path in work_dir.iterdir()) == ["export"]
    for path in export_dir.rglob("*"):
        assert path.resolve().is_relative_to(export_dir.resolve())
    assert not list(export_dir.rglob("*.tmp"))


def test_expenses_without_receipts_are_skipped(work_dir: Path) -> None:
    export_dir = work_dir / "export"
    no_receipt = {
        "id": 201,
        "receipt": {"url": None, "file_name": None, "file_size": None, "content_type": None},
    }
    write_export(export_dir, expenses=[no_receipt])
    fake = FakeSession()

    result = fetch_files(export_dir, session=fake, sleep=lambda _seconds: None)

    index = read_json(export_dir / "files.json")
    assert fake.calls == []
    assert result["receipts"] == {"saved": 0, "failed": 0, "skipped": 1}
    assert index["receipts"]["201"] == {"path": None, "error": None, "original_name": None}
    assert index["complete"] is True


def test_index_is_written_after_each_batch_of_25(work_dir: Path) -> None:
    export_dir = work_dir / "export"
    expenses = [expense(index, f"https://files.example/receipt-{index}", f"{index}.png") for index in range(1, 27)]
    write_export(export_dir, expenses=expenses)
    snapshots: list[dict[str, Any]] = []
    fake = FakeSession()

    def respond(_url: str) -> FakeResponse:
        if len(fake.calls) == 26:
            snapshots.append(read_json(export_dir / "files.json"))
        return FakeResponse(body=PNG_BYTES)

    fake.default = respond

    result = fetch_files(export_dir, session=fake, sleep=lambda _seconds: None)

    assert result["receipts"] == {"saved": 26, "failed": 0, "skipped": 0}
    assert len(snapshots) == 1
    assert len(snapshots[0]["receipts"]) == 25
    assert snapshots[0]["complete"] is False
    final_index = read_json(export_dir / "files.json")
    assert len(final_index["receipts"]) == 26
    assert final_index["complete"] is True


def test_incomplete_manifest_is_refused_before_requests(work_dir: Path) -> None:
    export_dir = work_dir / "export"
    write_export(export_dir, invoices=[invoice(101, "private-key")], complete=False)
    fake = FakeSession()

    with pytest.raises(HarvestFilesError) as exc_info:
        fetch_files(export_dir, session=fake, sleep=lambda _seconds: None)

    assert isinstance(exc_info.value, HarvestFetchError)
    assert "not complete" in str(exc_info.value).lower()
    assert fake.calls == []
    assert not (export_dir / "files.json").exists()
