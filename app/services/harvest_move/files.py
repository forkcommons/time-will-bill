"""Download Harvest invoice PDFs and expense receipts for the move-in importer."""

from __future__ import annotations

import contextlib
import ipaddress
import json
import math
import os
import tempfile
import time
from decimal import Decimal
from pathlib import Path
from typing import Any, Callable
from urllib.parse import quote, urljoin, urlsplit

import requests

from .fetch import HarvestFetchError, _atomic_write_json

USER_AGENT = "time-and-billing-move-in"
REQUEST_TIMEOUT = 30
MAX_ATTEMPTS = 3
MAX_REDIRECTS = 3
RETRY_DELAYS = (1, 2)
DEFAULT_RETRY_AFTER = 15.0
MAX_RETRY_AFTER = 60.0
MAX_FILE_BYTES = 25 * 1024 * 1024
BATCH_SIZE = 25
READ_CHUNK_SIZE = 64 * 1024
PREFIX_BYTES = 512
ALLOWED_RECEIPT_EXTENSIONS = (".pdf", ".png", ".jpg", ".jpeg", ".gif", ".webp")

BASE_URL_ERROR = "Harvest base URL must be an HTTPS harvestapp.com address"
SIGN_IN_ERROR = "Harvest asked for a sign-in"
TOO_LARGE_ERROR = "File exceeds the 25 MB limit"
WRONG_INVOICE_TYPE_ERROR = "Downloaded file is not a PDF"
WRONG_RECEIPT_TYPE_ERROR = "Downloaded receipt is not a supported PDF or image"
DOWNLOAD_FAILED_ERROR = "File download failed"
RETRYABLE_REQUEST_ERRORS = (
    requests.Timeout,
    requests.ConnectionError,
    TimeoutError,
    ConnectionError,
)


class HarvestFilesError(HarvestFetchError):
    """Raised when Harvest files cannot be downloaded for the move-in."""


def fetch_files(
    folder: Path,
    *,
    session: Any = None,
    sleep: Callable[[float], None] = time.sleep,
    progress: Callable[[str], None] | None = None,
) -> dict[str, Any]:
    """Save invoice PDFs and expense receipts beside a complete Harvest JSON export."""
    export_dir = Path(folder)
    _require_complete_manifest(export_dir)
    invoices = _read_resource_rows(export_dir, "invoices")
    expenses = _read_resource_rows(export_dir, "expenses")

    base_uri, base_error = _load_company_base(export_dir)
    previous_invoice, previous_receipt = _load_previous_index(export_dir / "files.json")

    current_invoice_ids = _current_ids(invoices)
    current_receipt_ids = _current_ids(expenses)
    invoice_index = {
        key: value for key, value in previous_invoice.items() if key in current_invoice_ids and isinstance(value, dict)
    }
    receipt_index = {
        key: value for key, value in previous_receipt.items() if key in current_receipt_ids and isinstance(value, dict)
    }

    counts = {
        "invoice_pdfs": {"saved": 0, "failed": 0, "skipped": 0},
        "receipts": {"saved": 0, "failed": 0, "skipped": 0},
    }
    unindexed_failures = 0
    processed_since_flush = 0

    owned_session = session is None
    client = requests.Session() if owned_session else session
    try:

        def advance_batch() -> None:
            nonlocal processed_since_flush
            processed_since_flush += 1
            if processed_since_flush < BATCH_SIZE:
                return
            _write_index(export_dir, invoice_index, receipt_index, complete=False)
            processed_since_flush = 0

        _report(progress, "Downloading invoice PDFs")
        seen_invoice_ids: set[str] = set()
        for row in invoices:
            if not isinstance(row, dict):
                counts["invoice_pdfs"]["failed"] += 1
                unindexed_failures += 1
                _report(progress, "Could not save an invoice PDF")
                advance_batch()
                continue

            invoice_id = _valid_id(row.get("id"))
            if invoice_id is None:
                counts["invoice_pdfs"]["failed"] += 1
                unindexed_failures += 1
                _report(progress, "Could not save an invoice PDF with an invalid id")
                advance_batch()
                continue
            if invoice_id in seen_invoice_ids:
                continue
            seen_invoice_ids.add(invoice_id)

            existing_path = _existing_saved_path(export_dir, "invoice", invoice_id, invoice_index.get(invoice_id))
            if existing_path is not None:
                invoice_index[invoice_id] = {"path": existing_path, "error": None}
                counts["invoice_pdfs"]["skipped"] += 1
                _report(progress, f"Skipped saved invoice PDF {invoice_id}")
                advance_batch()
                continue

            if base_error is not None or base_uri is None:
                error = base_error or BASE_URL_ERROR
            else:
                client_key = row.get("client_key")
                if not isinstance(client_key, str) or not client_key.strip():
                    error = "Invoice is missing a client key"
                else:
                    try:
                        encoded_key = quote(client_key, safe="")
                    except Exception:
                        error = "Invalid invoice PDF URL"
                    else:
                        pdf_url = f"{base_uri}/client/invoices/{encoded_key}.pdf"
                        issue = _https_url_issue(pdf_url)
                        if issue is not None:
                            error = "Invalid invoice PDF URL"
                        else:
                            relative_path, download_error = _download_file(
                                export_dir,
                                pdf_url,
                                kind="invoice",
                                file_id=invoice_id,
                                client=client,
                                sleep=sleep,
                            )
                            if relative_path is not None:
                                invoice_index[invoice_id] = {"path": relative_path, "error": None}
                                counts["invoice_pdfs"]["saved"] += 1
                                _report(progress, f"Saved invoice PDF {invoice_id}")
                                advance_batch()
                                continue
                            error = download_error or DOWNLOAD_FAILED_ERROR

            invoice_index[invoice_id] = {"path": None, "error": error}
            counts["invoice_pdfs"]["failed"] += 1
            _report(progress, f"Could not save invoice PDF {invoice_id}")
            advance_batch()

        _report(progress, "Downloading expense receipts")
        seen_receipt_ids: set[str] = set()
        for row in expenses:
            if not isinstance(row, dict):
                counts["receipts"]["failed"] += 1
                unindexed_failures += 1
                _report(progress, "Could not save an expense receipt")
                advance_batch()
                continue

            expense_id = _valid_id(row.get("id"))
            receipt = row.get("receipt")
            invalid_metadata = receipt is not None and not isinstance(receipt, dict)
            receipt_data = receipt if isinstance(receipt, dict) else {}
            receipt_url = receipt_data.get("url")
            has_receipt = isinstance(receipt, dict) and receipt_url is not None
            raw_name = receipt_data.get("file_name")
            original_name = raw_name if isinstance(raw_name, str) else None

            if expense_id is None:
                if has_receipt or invalid_metadata:
                    counts["receipts"]["failed"] += 1
                    unindexed_failures += 1
                    _report(progress, "Could not save a receipt with an invalid id")
                else:
                    counts["receipts"]["skipped"] += 1
                advance_batch()
                continue
            if expense_id in seen_receipt_ids:
                continue
            seen_receipt_ids.add(expense_id)

            if invalid_metadata:
                receipt_index[expense_id] = {
                    "path": None,
                    "error": "Invalid receipt metadata",
                    "original_name": None,
                }
                counts["receipts"]["failed"] += 1
                _report(progress, f"Could not save receipt {expense_id}")
                advance_batch()
                continue

            if not has_receipt:
                receipt_index[expense_id] = {
                    "path": None,
                    "error": None,
                    "original_name": original_name,
                }
                counts["receipts"]["skipped"] += 1
                advance_batch()
                continue

            existing_path = _existing_saved_path(export_dir, "receipt", expense_id, receipt_index.get(expense_id))
            if existing_path is not None:
                receipt_index[expense_id] = {
                    "path": existing_path,
                    "error": None,
                    "original_name": original_name,
                }
                counts["receipts"]["skipped"] += 1
                _report(progress, f"Skipped saved receipt {expense_id}")
                advance_batch()
                continue

            error: str | None = None
            if not isinstance(receipt_url, str) or not receipt_url:
                error = "Invalid receipt URL"
            else:
                issue = _https_url_issue(receipt_url)
                if issue == "https":
                    error = "Receipt URL must use HTTPS"
                elif issue == "host":
                    error = "Receipt host is not allowed"
                elif issue is not None:
                    error = "Invalid receipt URL"

            if error is None:
                relative_path, download_error = _download_file(
                    export_dir,
                    receipt_url,
                    kind="receipt",
                    file_id=expense_id,
                    client=client,
                    sleep=sleep,
                )
                if relative_path is not None:
                    receipt_index[expense_id] = {
                        "path": relative_path,
                        "error": None,
                        "original_name": original_name,
                    }
                    counts["receipts"]["saved"] += 1
                    _report(progress, f"Saved receipt {expense_id}")
                    advance_batch()
                    continue
                error = download_error or DOWNLOAD_FAILED_ERROR

            receipt_index[expense_id] = {
                "path": None,
                "error": error,
                "original_name": original_name,
            }
            counts["receipts"]["failed"] += 1
            _report(progress, f"Could not save receipt {expense_id}")
            advance_batch()

        all_errors_cleared = unindexed_failures == 0 and _indexes_have_no_errors(invoice_index, receipt_index)
        _write_index(
            export_dir,
            invoice_index,
            receipt_index,
            complete=all_errors_cleared,
        )
        return counts
    finally:
        if owned_session:
            _close_quietly(client)


def _download_file(
    folder: Path,
    url: str,
    *,
    kind: str,
    file_id: str,
    client: Any,
    sleep: Callable[[float], None],
) -> tuple[str | None, str | None]:
    current_url = url
    redirects = 0
    while True:
        response, request_error = _request_with_retries(
            current_url,
            client=client,
            sleep=sleep,
        )
        if request_error is not None:
            return None, request_error

        try:
            status = _response_status(response)
            if status is None:
                return None, DOWNLOAD_FAILED_ERROR
            if 300 <= status < 400:
                location = _header_value(response, "Location")
                if not isinstance(location, str) or not location.strip():
                    return None, "Invalid redirect URL"
                if redirects >= MAX_REDIRECTS:
                    return None, "Too many redirects"
                try:
                    redirect_url = urljoin(current_url, location.strip())
                except Exception:
                    return None, "Invalid redirect URL"
                redirect_error = _redirect_url_error(redirect_url)
                if redirect_error is not None:
                    return None, redirect_error
                redirects += 1
                current_url = redirect_url
                continue
            if not 200 <= status < 300:
                if _response_looks_like_sign_in(response):
                    return None, SIGN_IN_ERROR
                return None, f"Download failed with HTTP {status}"
            return _save_response_body(folder, response, kind=kind, file_id=file_id)
        except Exception:
            return None, DOWNLOAD_FAILED_ERROR
        finally:
            _close_quietly(response)


def _request_with_retries(
    url: str,
    *,
    client: Any,
    sleep: Callable[[float], None],
) -> tuple[Any | None, str | None]:
    for attempt in range(1, MAX_ATTEMPTS + 1):
        try:
            response = _send_request(client, url)
        except RETRYABLE_REQUEST_ERRORS as exc:
            if attempt == MAX_ATTEMPTS:
                if isinstance(exc, (requests.Timeout, TimeoutError)):
                    return None, f"File download timed out after {MAX_ATTEMPTS} attempts"
                return None, f"File download failed after {MAX_ATTEMPTS} attempts"
            if not _wait(RETRY_DELAYS[attempt - 1], sleep):
                return None, "Interrupted while waiting to retry file download"
            continue
        except Exception:
            return None, DOWNLOAD_FAILED_ERROR

        status = _response_status(response)
        if status is None:
            _close_quietly(response)
            return None, DOWNLOAD_FAILED_ERROR

        if status == 429:
            retry_after = _retry_after_seconds(response)
            _close_quietly(response)
            if attempt == MAX_ATTEMPTS:
                return None, f"Download failed after {MAX_ATTEMPTS} attempts (HTTP 429)"
            if not _wait(retry_after, sleep):
                return None, "Interrupted while waiting to retry file download"
            continue

        if 500 <= status <= 599:
            _close_quietly(response)
            if attempt == MAX_ATTEMPTS:
                return None, f"Download failed after {MAX_ATTEMPTS} attempts (HTTP {status})"
            if not _wait(RETRY_DELAYS[attempt - 1], sleep):
                return None, "Interrupted while waiting to retry file download"
            continue

        return response, None

    return None, DOWNLOAD_FAILED_ERROR


def _send_request(client: Any, url: str) -> Any:
    if isinstance(client, requests.Session):
        prepared = requests.Request("GET", url, headers={"User-Agent": USER_AGENT}).prepare()
        return client.send(
            prepared,
            timeout=REQUEST_TIMEOUT,
            allow_redirects=False,
            stream=True,
        )
    return client.get(
        url,
        headers={"User-Agent": USER_AGENT},
        timeout=REQUEST_TIMEOUT,
        allow_redirects=False,
        stream=True,
    )


def _response_looks_like_sign_in(response: Any) -> bool:
    prefix = bytearray()
    try:
        for chunk in _iter_response_bytes(response):
            if not isinstance(chunk, (bytes, bytearray, memoryview)):
                return False
            data = bytes(chunk)
            if not data:
                continue
            prefix.extend(data[: PREFIX_BYTES - len(prefix)])
            if len(prefix) >= PREFIX_BYTES:
                break
    except Exception:
        return False
    return _looks_like_html(bytes(prefix))


def _save_response_body(
    folder: Path,
    response: Any,
    *,
    kind: str,
    file_id: str,
) -> tuple[str | None, str | None]:
    destination_dir = folder / "files" / ("invoices" if kind == "invoice" else "receipts")
    if not _ensure_directory(folder, destination_dir):
        return None, "Could not create file directory"

    temporary_path: Path | None = None
    try:
        descriptor, temporary_name = tempfile.mkstemp(
            dir=destination_dir,
            prefix=f".{file_id}.",
            suffix=".tmp",
        )
        temporary_path = Path(temporary_name)
        prefix = bytearray()
        total_bytes = 0
        with os.fdopen(descriptor, "wb") as handle:
            for chunk in _iter_response_bytes(response):
                if not isinstance(chunk, (bytes, bytearray, memoryview)):
                    return None, DOWNLOAD_FAILED_ERROR
                data = bytes(chunk)
                if not data:
                    continue
                total_bytes += len(data)
                if total_bytes > MAX_FILE_BYTES:
                    return None, TOO_LARGE_ERROR
                if len(prefix) < PREFIX_BYTES:
                    prefix.extend(data[: PREFIX_BYTES - len(prefix)])
                handle.write(data)
            handle.flush()
            os.fsync(handle.fileno())

        body_prefix = bytes(prefix)
        if _looks_like_html(body_prefix):
            return None, SIGN_IN_ERROR

        extension = _detect_extension(body_prefix)
        if kind == "invoice":
            if extension != ".pdf":
                return None, WRONG_INVOICE_TYPE_ERROR
            final_name = f"{file_id}.pdf"
        else:
            if extension is None:
                return None, WRONG_RECEIPT_TYPE_ERROR
            final_name = f"{file_id}{extension}"

        relative_path = f"files/{'invoices' if kind == 'invoice' else 'receipts'}/{final_name}"
        final_path = _contained_path(folder, relative_path)
        if final_path is None:
            return None, "Could not save downloaded file"
        os.replace(temporary_path, final_path)
        temporary_path = None
        return relative_path, None
    except Exception:
        return None, DOWNLOAD_FAILED_ERROR
    finally:
        if temporary_path is not None:
            with contextlib.suppress(OSError):
                temporary_path.unlink(missing_ok=True)


def _iter_response_bytes(response: Any) -> Any:
    iter_content = getattr(response, "iter_content", None)
    if callable(iter_content):
        for chunk in iter_content(READ_CHUNK_SIZE):
            yield chunk
        return

    raw = getattr(response, "raw", None)
    raw_read = getattr(raw, "read", None)
    if callable(raw_read):
        while True:
            chunk = raw_read(READ_CHUNK_SIZE)
            if not chunk:
                return
            yield chunk

    content = getattr(response, "content", None)
    if isinstance(content, (bytes, bytearray, memoryview)):
        yield content
        return
    raise ValueError("Response has no readable body")


def _detect_extension(prefix: bytes) -> str | None:
    if prefix.startswith(b"%PDF-"):
        return ".pdf"
    if prefix.startswith(b"\x89PNG\r\n\x1a\n"):
        return ".png"
    if prefix.startswith(b"\xff\xd8\xff"):
        return ".jpg"
    if prefix.startswith((b"GIF87a", b"GIF89a")):
        return ".gif"
    if len(prefix) >= 12 and prefix[:4] == b"RIFF" and prefix[8:12] == b"WEBP":
        return ".webp"
    return None


def _looks_like_html(prefix: bytes) -> bool:
    sample = prefix.lstrip(b"\xef\xbb\xbf \t\r\n").lower()
    if sample.startswith((b"<!doctype html", b"<html", b"<head", b"<body")):
        return True
    if sample.startswith(b"<?xml"):
        return b"<html" in sample
    if sample.startswith(b"<!--"):
        return b"<html" in sample or b"<!doctype html" in sample
    return False


def _require_complete_manifest(folder: Path) -> dict[str, Any]:
    try:
        manifest = _read_json(folder / "manifest.json")
    except Exception:
        raise HarvestFilesError("Harvest export manifest is missing or unreadable") from None
    if not isinstance(manifest, dict) or manifest.get("complete") is not True:
        raise HarvestFilesError("Harvest export is not complete")
    return manifest


def _read_resource_rows(folder: Path, name: str) -> list[Any]:
    path = folder / f"{name}.json"
    try:
        payload = _read_json(path)
    except FileNotFoundError:
        return []
    except Exception:
        raise HarvestFilesError(f"Could not read the {name} export") from None
    if not isinstance(payload, list):
        raise HarvestFilesError(f"Harvest export {name} is not a list")
    return payload


def _read_json(path: Path) -> Any:
    with path.open("r", encoding="utf-8") as handle:
        return json.load(handle, parse_float=Decimal)


def _load_company_base(folder: Path) -> tuple[str | None, str | None]:
    try:
        company = _read_json(folder / "company.json")
    except FileNotFoundError:
        return None, "Harvest company information is unavailable"
    except Exception:
        return None, BASE_URL_ERROR
    if not isinstance(company, dict):
        return None, "Harvest company information is unavailable"
    base_uri = company.get("base_uri")
    if not isinstance(base_uri, str) or not base_uri:
        return None, BASE_URL_ERROR
    issue = _https_url_issue(base_uri)
    if issue is not None or not _is_harvest_host(base_uri):
        return None, BASE_URL_ERROR
    return base_uri.rstrip("/"), None


def _load_previous_index(path: Path) -> tuple[dict[str, Any], dict[str, Any]]:
    try:
        payload = _read_json(path)
    except Exception:
        return {}, {}
    if not isinstance(payload, dict):
        return {}, {}
    invoice_pdfs = payload.get("invoice_pdfs")
    receipts = payload.get("receipts")
    return (
        invoice_pdfs if isinstance(invoice_pdfs, dict) else {},
        receipts if isinstance(receipts, dict) else {},
    )


def _current_ids(rows: list[Any]) -> set[str]:
    ids: set[str] = set()
    for row in rows:
        if not isinstance(row, dict):
            continue
        row_id = _valid_id(row.get("id"))
        if row_id is not None:
            ids.add(row_id)
    return ids


def _valid_id(value: Any) -> str | None:
    if isinstance(value, bool):
        return None
    if isinstance(value, int):
        return str(value) if value >= 0 else None
    if isinstance(value, str) and value and value.isascii() and value.isdigit():
        return value
    return None


def _existing_saved_path(
    folder: Path,
    kind: str,
    file_id: str,
    entry: Any,
) -> str | None:
    expected_paths = (
        [f"files/invoices/{file_id}.pdf"]
        if kind == "invoice"
        else [f"files/receipts/{file_id}{ext}" for ext in ALLOWED_RECEIPT_EXTENSIONS]
    )
    if isinstance(entry, dict):
        saved_path = entry.get("path")
        if isinstance(saved_path, str) and saved_path in expected_paths:
            full_path = _contained_path(folder, saved_path)
            if full_path is not None and _is_file(full_path):
                return saved_path

    for relative_path in expected_paths:
        full_path = _contained_path(folder, relative_path)
        if full_path is not None and _is_file(full_path):
            return relative_path
    return None


def _contained_path(folder: Path, relative_path: str) -> Path | None:
    try:
        base = folder.resolve()
        candidate = (base / Path(relative_path)).resolve()
        candidate.relative_to(base)
    except (OSError, ValueError, RuntimeError):
        return None
    return candidate


def _ensure_directory(folder: Path, destination: Path) -> bool:
    try:
        base = folder.resolve()
        destination.resolve().relative_to(base)
        destination.mkdir(parents=True, exist_ok=True)
        if not destination.is_dir():
            return False
        destination.resolve().relative_to(base)
        return True
    except (OSError, ValueError, RuntimeError):
        return False


def _is_file(path: Path) -> bool:
    try:
        return path.is_file()
    except OSError:
        return False


def _write_index(
    folder: Path,
    invoice_pdfs: dict[str, Any],
    receipts: dict[str, Any],
    *,
    complete: bool,
) -> None:
    payload = {
        "invoice_pdfs": invoice_pdfs,
        "receipts": receipts,
        "complete": complete,
    }
    try:
        _atomic_write_json(folder / "files.json", payload)
    except Exception:
        raise HarvestFilesError("Could not write the Harvest file index") from None


def _indexes_have_no_errors(invoice_pdfs: dict[str, Any], receipts: dict[str, Any]) -> bool:
    for entries in (invoice_pdfs, receipts):
        for entry in entries.values():
            if not isinstance(entry, dict) or entry.get("error") is not None:
                return False
    return True


def _https_url_issue(url: Any) -> str | None:
    if not isinstance(url, str) or not url:
        return "invalid"
    try:
        parsed = urlsplit(url)
        scheme = parsed.scheme.lower()
        hostname = parsed.hostname
        parsed.port
    except ValueError:
        return "invalid"
    if scheme != "https":
        return "https"
    if not parsed.netloc or not hostname:
        return "invalid"
    if parsed.username is not None or parsed.password is not None:
        return "host"

    host = hostname.rstrip(".").lower()
    if not host or "." not in host:
        return "host"
    if host == "localhost" or host.endswith(".localhost"):
        return "host"
    try:
        ipaddress.ip_address(host)
    except ValueError:
        return None
    return "host"


def _is_harvest_host(url: str) -> bool:
    try:
        host = (urlsplit(url).hostname or "").rstrip(".").lower()
    except ValueError:
        return False
    return host == "harvestapp.com" or host.endswith(".harvestapp.com")


def _redirect_url_error(url: str) -> str | None:
    issue = _https_url_issue(url)
    if issue == "https":
        return "Redirect URL must use HTTPS"
    if issue == "host":
        return "Redirect host is not allowed"
    if issue is not None:
        return "Invalid redirect URL"
    return None


def _response_status(response: Any) -> int | None:
    try:
        return int(response.status_code)
    except Exception:
        return None


def _retry_after_seconds(response: Any) -> float:
    raw_value = _header_value(response, "Retry-After")
    if raw_value is None:
        return DEFAULT_RETRY_AFTER
    try:
        seconds = float(str(raw_value).strip())
    except (TypeError, ValueError):
        return DEFAULT_RETRY_AFTER
    if not math.isfinite(seconds) or seconds < 0:
        return DEFAULT_RETRY_AFTER
    return min(seconds, MAX_RETRY_AFTER)


def _header_value(response: Any, name: str) -> Any:
    headers = getattr(response, "headers", None)
    if headers is None:
        return None
    try:
        value = headers.get(name)
        if value is not None:
            return value
        value = headers.get(name.lower())
        if value is not None:
            return value
        for key, candidate in headers.items():
            if str(key).lower() == name.lower():
                return candidate
    except Exception:
        return None
    return None


def _wait(seconds: float, sleep: Callable[[float], None]) -> bool:
    try:
        sleep(seconds)
    except Exception:
        return False
    return True


def _report(progress: Callable[[str], None] | None, message: str) -> None:
    if progress is None:
        return
    try:
        progress(message)
    except Exception:
        return


def _close_quietly(client: Any) -> None:
    try:
        client.close()
    except Exception:
        return
