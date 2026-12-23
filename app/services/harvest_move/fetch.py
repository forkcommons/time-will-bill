"""Read-only Harvest account export used by the move-in importer."""

from __future__ import annotations

import contextlib
import json
import math
import os
import tempfile
import time
from datetime import datetime, timezone
from decimal import Decimal
from pathlib import Path
from typing import Any, Callable
from urllib.parse import quote, urljoin, urlsplit

import requests

USER_AGENT = "time-and-billing-move-in"
PER_PAGE = 2000
REQUEST_TIMEOUT = 30
MAX_ATTEMPTS = 5
RETRY_DELAYS = (1, 2, 4, 8)
DEFAULT_RETRY_AFTER = 15.0
MAX_RETRY_AFTER = 60.0
AUTH_ERROR = "Harvest did not accept the account number or token"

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
OPTIONAL_RESOURCES = frozenset(
    {
        "roles",
        "estimates",
        "expenses",
        "expense_categories",
        "cost_rates",
        "pto_types",
        "pto_balances",
    }
)
RETRYABLE_REQUEST_ERRORS = (
    requests.Timeout,
    requests.ConnectionError,
    TimeoutError,
    ConnectionError,
)


class HarvestFetchError(Exception):
    """Raised when a Harvest account cannot be exported completely."""


class _ResourceUnavailable(HarvestFetchError):
    """Raised internally when an optional or flexible Harvest resource is unavailable."""


def fetch_all(
    account_id: str,
    token: str,
    out_dir: Path,
    *,
    base_url: str = "https://api.harvestapp.com/v2",
    session: Any = None,
    sleep: Callable[[float], None] = time.sleep,
    progress: Callable[[str], None] | None = None,
) -> dict[str, Any]:
    """Save every accessible Harvest resource for an administrator token without modifying Harvest."""
    destination = Path(out_dir)
    _ensure_empty_destination(destination)

    normalized_base = base_url.rstrip("/")
    base_origin = _url_origin(normalized_base)
    if base_origin is None:
        raise HarvestFetchError("Invalid Harvest API base URL")

    headers = {
        "Authorization": f"Bearer {token}",
        "Harvest-Account-Id": str(account_id),
        "User-Agent": USER_AGENT,
    }

    owned_session = session is None
    client = requests.Session() if owned_session else session
    try:
        current_user = _get_json(
            _join_url(normalized_base, "users/me"),
            resource="current user",
            client=client,
            headers=headers,
            sleep=sleep,
            base_origin=base_origin,
            optional=False,
        )
        if not _is_administrator(current_user):
            raise HarvestFetchError("An administrator token is needed to fetch this Harvest account")

        _create_destination(destination)
        return _fetch_resources(
            account_id=str(account_id),
            out_dir=destination,
            base_url=normalized_base,
            base_origin=base_origin,
            client=client,
            headers=headers,
            sleep=sleep,
            progress=progress,
        )
    finally:
        if owned_session:
            _close_quietly(client)


def _fetch_resources(
    *,
    account_id: str,
    out_dir: Path,
    base_url: str,
    base_origin: tuple[str, str, int],
    client: Any,
    headers: dict[str, str],
    sleep: Callable[[float], None],
    progress: Callable[[str], None] | None,
) -> dict[str, Any]:
    manifest: dict[str, Any] = {
        "format": 1,
        "account_id": account_id,
        "company": None,
        "fetched_at": _utc_now(),
        "complete": False,
        "resources": {
            name: {"file": f"{name}.json", "count": 0, "available": False, "error": None} for name in RESOURCE_NAMES
        },
    }
    manifest_path = out_dir / "manifest.json"
    manifest_failed = False
    try:
        _atomic_write_json(manifest_path, manifest)
    except Exception:
        manifest_failed = True
    if manifest_failed:
        raise HarvestFetchError("Could not write the Harvest export manifest") from None

    _report(progress, "Fetching company")
    company_failure: str | None = None
    try:
        company = _get_json(
            _join_url(base_url, "company"),
            resource="company",
            client=client,
            headers=headers,
            sleep=sleep,
            base_origin=base_origin,
            optional=False,
        )
        if not isinstance(company, dict):
            company_failure = "Harvest returned an invalid company response"
        else:
            _atomic_write_json(out_dir / "company.json", company)
            _set_resource(manifest, "company", count=1, available=True, error=None)
            company_name = company.get("name")
            manifest["company"] = company_name if isinstance(company_name, str) else None
    except HarvestFetchError as exc:
        company_failure = str(exc)
    except Exception:
        company_failure = "Unexpected failure while fetching company"
    if company_failure is not None:
        _record_failure(out_dir, manifest, "company", company_failure)
        raise HarvestFetchError(company_failure) from None
    _report(progress, "Saved company")

    users = _run_resource(
        out_dir=out_dir,
        manifest=manifest,
        name="users",
        optional=False,
        progress=progress,
        fetcher=lambda: _fetch_pages(
            _list_url(base_url, "users"),
            resource="users",
            list_key="users",
            client=client,
            headers=headers,
            sleep=sleep,
            base_origin=base_origin,
            optional=False,
        ),
    )

    _run_resource(
        out_dir=out_dir,
        manifest=manifest,
        name="billable_rates",
        optional=False,
        progress=progress,
        fetcher=lambda: _fetch_parent_children(
            users,
            resource="billable_rates",
            endpoint_suffix="billable_rates",
            list_key="billable_rates",
            parent_key="_user_id",
            base_url=base_url,
            base_origin=base_origin,
            client=client,
            headers=headers,
            sleep=sleep,
            optional=False,
        ),
    )
    _run_resource(
        out_dir=out_dir,
        manifest=manifest,
        name="cost_rates",
        optional=True,
        progress=progress,
        fetcher=lambda: _fetch_parent_children(
            users,
            resource="cost_rates",
            endpoint_suffix="cost_rates",
            list_key="cost_rates",
            parent_key="_user_id",
            base_url=base_url,
            base_origin=base_origin,
            client=client,
            headers=headers,
            sleep=sleep,
            optional=True,
        ),
    )

    for name in (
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
    ):
        _run_resource(
            out_dir=out_dir,
            manifest=manifest,
            name=name,
            optional=name in OPTIONAL_RESOURCES,
            progress=progress,
            fetcher=lambda resource_name=name: _fetch_pages(
                _list_url(base_url, resource_name),
                resource=resource_name,
                list_key=resource_name,
                client=client,
                headers=headers,
                sleep=sleep,
                base_origin=base_origin,
                optional=resource_name in OPTIONAL_RESOURCES,
            ),
        )

    invoices = _run_resource(
        out_dir=out_dir,
        manifest=manifest,
        name="invoices",
        optional=False,
        progress=progress,
        fetcher=lambda: _fetch_pages(
            _list_url(base_url, "invoices"),
            resource="invoices",
            list_key="invoices",
            client=client,
            headers=headers,
            sleep=sleep,
            base_origin=base_origin,
            optional=False,
        ),
    )
    _run_resource(
        out_dir=out_dir,
        manifest=manifest,
        name="invoice_payments",
        optional=False,
        progress=progress,
        fetcher=lambda: _fetch_parent_children(
            invoices,
            resource="invoice_payments",
            endpoint_suffix="payments",
            list_key="invoice_payments",
            parent_key="_invoice_id",
            base_url=base_url,
            base_origin=base_origin,
            client=client,
            headers=headers,
            sleep=sleep,
            optional=False,
        ),
    )

    _run_resource(
        out_dir=out_dir,
        manifest=manifest,
        name="estimates",
        optional=True,
        progress=progress,
        fetcher=lambda: _fetch_pages(
            _list_url(base_url, "estimates"),
            resource="estimates",
            list_key="estimates",
            client=client,
            headers=headers,
            sleep=sleep,
            base_origin=base_origin,
            optional=True,
        ),
    )

    for name, endpoint in (("pto_types", "pto/types"), ("pto_balances", "pto/balances")):
        _run_resource(
            out_dir=out_dir,
            manifest=manifest,
            name=name,
            optional=True,
            progress=progress,
            fetcher=lambda resource_name=name, path=endpoint: _fetch_pages(
                _list_url(base_url, path),
                resource=resource_name,
                list_key=resource_name,
                client=client,
                headers=headers,
                sleep=sleep,
                base_origin=base_origin,
                optional=True,
                flexible_list_key=True,
            ),
        )

    manifest["complete"] = True
    manifest["fetched_at"] = _utc_now()
    final_manifest_failed = False
    try:
        _atomic_write_json(manifest_path, manifest)
    except Exception:
        final_manifest_failed = True
    if final_manifest_failed:
        _record_failure(out_dir, manifest, "manifest", "Could not write the Harvest export manifest")
        raise HarvestFetchError("Could not write the Harvest export manifest") from None
    return manifest


def _run_resource(
    *,
    out_dir: Path,
    manifest: dict[str, Any],
    name: str,
    optional: bool,
    progress: Callable[[str], None] | None,
    fetcher: Callable[[], list[Any]],
) -> list[Any]:
    _report(progress, f"Fetching {name}")
    rows: list[Any] = []
    failure: str | None = None
    unavailable_reason: str | None = None
    try:
        rows = fetcher()
    except _ResourceUnavailable as exc:
        if optional:
            unavailable_reason = str(exc)
        else:
            failure = str(exc)
    except HarvestFetchError as exc:
        failure = str(exc)
    except Exception:
        failure = f"Unexpected failure while fetching {name}"

    if unavailable_reason is not None:
        unavailable_write_failed = False
        try:
            _atomic_write_json(out_dir / f"{name}.json", [])
        except Exception:
            unavailable_write_failed = True
        if unavailable_write_failed:
            failure = f"Unexpected failure while saving {name}"
        else:
            _set_resource(manifest, name, count=0, available=False, error=unavailable_reason)
            _report(progress, f"Saved {name} (unavailable)")
            return []

    if failure is not None:
        _record_failure(out_dir, manifest, name, failure)
        raise HarvestFetchError(failure) from None

    write_failed = False
    try:
        _atomic_write_json(out_dir / f"{name}.json", rows)
    except Exception:
        write_failed = True
    if write_failed:
        failure = f"Unexpected failure while saving {name}"
        _record_failure(out_dir, manifest, name, failure)
        raise HarvestFetchError(failure) from None

    _set_resource(manifest, name, count=len(rows), available=True, error=None)
    _report(progress, f"Saved {name}")
    return rows


def _fetch_parent_children(
    parents: list[Any],
    *,
    resource: str,
    endpoint_suffix: str,
    list_key: str,
    parent_key: str,
    base_url: str,
    base_origin: tuple[str, str, int],
    client: Any,
    headers: dict[str, str],
    sleep: Callable[[float], None],
    optional: bool,
) -> list[Any]:
    rows: list[Any] = []
    for parent in parents:
        if not isinstance(parent, dict) or "id" not in parent:
            raise HarvestFetchError(f"Harvest {resource} parent row is missing an id")
        parent_id = parent["id"]
        encoded_id = quote(str(parent_id), safe="")
        endpoint = f"{'users' if parent_key == '_user_id' else 'invoices'}/{encoded_id}/{endpoint_suffix}"
        child_rows = _fetch_pages(
            _list_url(base_url, endpoint),
            resource=resource,
            list_key=list_key,
            client=client,
            headers=headers,
            sleep=sleep,
            base_origin=base_origin,
            optional=optional,
        )
        for row in child_rows:
            if isinstance(row, dict):
                copied_row = dict(row)
                copied_row[parent_key] = parent_id
                rows.append(copied_row)
            else:
                rows.append(row)
    return _dedupe_by_id(rows)


def _fetch_pages(
    first_url: str,
    *,
    resource: str,
    list_key: str,
    client: Any,
    headers: dict[str, str],
    sleep: Callable[[float], None],
    base_origin: tuple[str, str, int],
    optional: bool,
    flexible_list_key: bool = False,
) -> list[Any]:
    rows: list[Any] = []
    visited_urls = {first_url}
    current_url = first_url
    while True:
        payload = _get_json(
            current_url,
            resource=resource,
            client=client,
            headers=headers,
            sleep=sleep,
            base_origin=base_origin,
            optional=optional,
        )
        page_rows = _extract_page_rows(payload, list_key, resource, flexible_list_key)
        rows.extend(page_rows)

        next_link = _get_next_link(payload, resource)
        if next_link is None:
            break
        next_url = urljoin(current_url, next_link)
        if _url_origin(next_url) != base_origin:
            raise HarvestFetchError(f"Refusing a next-page link outside the Harvest API origin for {resource}")
        if next_url in visited_urls:
            raise HarvestFetchError(f"Repeated next-page link while fetching {resource}")
        visited_urls.add(next_url)
        current_url = next_url
    return _dedupe_by_id(rows)


def _extract_page_rows(
    payload: Any,
    list_key: str,
    resource: str,
    flexible_list_key: bool,
) -> list[Any]:
    if not isinstance(payload, dict):
        if flexible_list_key:
            raise _ResourceUnavailable(f"Harvest returned an unexpected {resource} response")
        raise HarvestFetchError(f"Harvest returned an invalid {resource} response")
    if flexible_list_key:
        list_values = [value for value in payload.values() if isinstance(value, list)]
        if len(list_values) != 1:
            raise _ResourceUnavailable(f"Harvest returned no single list for {resource}")
        return list_values[0]
    list_value = payload.get(list_key)
    if not isinstance(list_value, list):
        raise HarvestFetchError(f"Harvest response for {resource} did not include a {list_key} list")
    return list_value


def _get_next_link(payload: dict[str, Any], resource: str) -> str | None:
    links = payload.get("links")
    if links is None:
        return None
    if not isinstance(links, dict):
        raise HarvestFetchError(f"Harvest returned invalid links for {resource}")
    next_link = links.get("next")
    if next_link is None:
        return None
    if not isinstance(next_link, str) or not next_link:
        raise HarvestFetchError(f"Harvest returned an invalid next-page link for {resource}")
    return next_link


def _dedupe_by_id(rows: list[Any]) -> list[Any]:
    deduped: list[Any] = []
    positions: dict[Any, int] = {}
    for row in rows:
        if isinstance(row, dict) and "id" in row:
            row_id = row["id"]
            try:
                previous_position = positions.get(row_id)
            except TypeError:
                deduped.append(row)
                continue
            if previous_position is not None:
                deduped[previous_position] = row
                continue
            positions[row_id] = len(deduped)
        deduped.append(row)
    return deduped


def _get_json(
    url: str,
    *,
    resource: str,
    client: Any,
    headers: dict[str, str],
    sleep: Callable[[float], None],
    base_origin: tuple[str, str, int],
    optional: bool,
) -> Any:
    response = _request_with_retries(
        url,
        resource=resource,
        client=client,
        headers=headers,
        sleep=sleep,
        base_origin=base_origin,
    )
    status_failed = False
    try:
        status = int(response.status_code)
    except Exception:
        status_failed = True
    if status_failed:
        raise HarvestFetchError(f"Harvest returned an invalid response for {resource}") from None

    if status == 401:
        raise HarvestFetchError(AUTH_ERROR)
    if status in (403, 404):
        if optional:
            raise _ResourceUnavailable(f"HTTP {status} returned for {resource}")
        raise HarvestFetchError(f"Harvest returned HTTP {status} while fetching {resource}")
    if 300 <= status < 400:
        raise HarvestFetchError(f"Harvest returned a redirect while fetching {resource}")
    if not 200 <= status < 300:
        raise HarvestFetchError(f"Harvest returned HTTP {status} while fetching {resource}")
    return _decode_json(response, resource)


def _request_with_retries(
    url: str,
    *,
    resource: str,
    client: Any,
    headers: dict[str, str],
    sleep: Callable[[float], None],
    base_origin: tuple[str, str, int],
) -> Any:
    if _url_origin(url) != base_origin:
        raise HarvestFetchError(f"Refusing a request outside the Harvest API origin for {resource}")

    for attempt in range(1, MAX_ATTEMPTS + 1):
        response: Any = None
        retry_delay: float | None = None
        failure: HarvestFetchError | None = None
        try:
            response = client.get(
                url,
                headers=headers,
                timeout=REQUEST_TIMEOUT,
                allow_redirects=False,
            )
        except RETRYABLE_REQUEST_ERRORS:
            if attempt == MAX_ATTEMPTS:
                failure = HarvestFetchError(f"Harvest request failed for {resource} after {MAX_ATTEMPTS} attempts")
            else:
                retry_delay = RETRY_DELAYS[attempt - 1]
        except Exception:
            failure = HarvestFetchError(f"Harvest request failed for {resource}")

        if failure is not None:
            raise failure from None
        if retry_delay is not None:
            _wait(retry_delay, sleep, resource)
            continue

        status_failed = False
        try:
            status = int(response.status_code)
        except Exception:
            status_failed = True
        if status_failed:
            raise HarvestFetchError(f"Harvest returned an invalid response for {resource}") from None

        if status == 429:
            if attempt == MAX_ATTEMPTS:
                raise HarvestFetchError(
                    f"Harvest rate limit was not cleared for {resource} after {MAX_ATTEMPTS} attempts"
                ) from None
            _wait(_retry_after_seconds(response), sleep, resource)
            continue
        if 500 <= status <= 599:
            if attempt == MAX_ATTEMPTS:
                raise HarvestFetchError(
                    f"Harvest request failed for {resource} after {MAX_ATTEMPTS} attempts (HTTP {status})"
                ) from None
            _wait(RETRY_DELAYS[attempt - 1], sleep, resource)
            continue
        return response

    raise HarvestFetchError(f"Harvest request failed for {resource}")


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


def _wait(seconds: float, sleep: Callable[[float], None], resource: str) -> None:
    interrupted = False
    try:
        sleep(seconds)
    except Exception:
        interrupted = True
    if interrupted:
        raise HarvestFetchError(f"Interrupted while waiting to retry {resource}") from None


def _decode_json(response: Any, resource: str) -> Any:
    fallback_needed = False
    decode_failed = False
    try:
        return response.json(parse_float=Decimal)
    except TypeError:
        fallback_needed = True
    except Exception:
        decode_failed = True
    if decode_failed or not fallback_needed:
        raise HarvestFetchError(f"Harvest returned invalid JSON for {resource}") from None

    raw_text = _response_text(response)
    if raw_text is not None:
        raw_decode_failed = False
        try:
            return json.loads(raw_text, parse_float=Decimal)
        except Exception:
            raw_decode_failed = True
        if raw_decode_failed:
            raise HarvestFetchError(f"Harvest returned invalid JSON for {resource}") from None

    plain_decode_failed = False
    try:
        return response.json()
    except Exception:
        plain_decode_failed = True
    if plain_decode_failed:
        raise HarvestFetchError(f"Harvest returned invalid JSON for {resource}") from None
    raise HarvestFetchError(f"Harvest returned invalid JSON for {resource}") from None


def _response_text(response: Any) -> str | None:
    try:
        text = getattr(response, "text", None)
    except Exception:
        text = None
    if isinstance(text, str):
        return text
    try:
        content = getattr(response, "content", None)
    except Exception:
        content = None
    if isinstance(content, (bytes, bytearray)):
        try:
            return bytes(content).decode("utf-8")
        except UnicodeDecodeError:
            return None
    return None


def _is_administrator(user: Any) -> bool:
    if not isinstance(user, dict):
        return False
    access_roles = user.get("access_roles")
    if isinstance(access_roles, list) and "administrator" in access_roles:
        return True
    return user.get("is_admin") is True


def _ensure_empty_destination(destination: Path) -> None:
    read_failed = False
    try:
        if not destination.exists():
            return
        if not destination.is_dir():
            raise HarvestFetchError("Harvest export destination must be a new or empty directory")
        try:
            next(destination.iterdir())
        except StopIteration:
            return
        raise HarvestFetchError("Harvest export destination must be a new or empty directory")
    except HarvestFetchError:
        raise
    except OSError:
        read_failed = True
    if read_failed:
        raise HarvestFetchError("Harvest export destination could not be read") from None


def _create_destination(destination: Path) -> None:
    create_failed = False
    try:
        if destination.exists():
            if not destination.is_dir() or any(destination.iterdir()):
                raise HarvestFetchError("Harvest export destination must be a new or empty directory")
            return
        destination.mkdir(parents=True, exist_ok=True)
    except HarvestFetchError:
        raise
    except OSError:
        create_failed = True
    if create_failed:
        raise HarvestFetchError("Harvest export destination could not be created") from None


def _set_resource(
    manifest: dict[str, Any],
    name: str,
    *,
    count: int,
    available: bool,
    error: str | None,
) -> None:
    manifest["resources"][name] = {
        "file": f"{name}.json",
        "count": count,
        "available": available,
        "error": error,
    }


def _record_failure(out_dir: Path, manifest: dict[str, Any], name: str, message: str) -> None:
    if name in manifest["resources"]:
        _set_resource(manifest, name, count=0, available=False, error=message)
    manifest["complete"] = False
    manifest["fetched_at"] = _utc_now()
    try:
        _atomic_write_json(out_dir / "manifest.json", manifest)
    except Exception:
        return


def _atomic_write_json(destination: Path, payload: Any) -> None:
    payload_text = _encode_json(payload)
    file_descriptor, temporary_name = tempfile.mkstemp(
        dir=destination.parent,
        prefix=f".{destination.name}.",
        suffix=".tmp",
    )
    temporary_path = Path(temporary_name)
    try:
        with os.fdopen(file_descriptor, "w", encoding="utf-8", newline="\n") as handle:
            handle.write(payload_text)
            handle.flush()
            os.fsync(handle.fileno())
        os.replace(temporary_path, destination)
    finally:
        with contextlib.suppress(OSError):
            temporary_path.unlink(missing_ok=True)


def _encode_json(value: Any) -> str:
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
        if not math.isfinite(value):
            raise ValueError("Non-finite number is not valid JSON")
        return json.dumps(value, allow_nan=False)
    if isinstance(value, str):
        return json.dumps(value, ensure_ascii=False)
    if isinstance(value, (list, tuple)):
        return "[" + ",".join(_encode_json(item) for item in value) + "]"
    if isinstance(value, dict):
        encoded_items = []
        for key, item in value.items():
            encoded_key = json.dumps(str(key), ensure_ascii=False)
            encoded_items.append(f"{encoded_key}:{_encode_json(item)}")
        return "{" + ",".join(encoded_items) + "}"
    raise TypeError("Unsupported JSON value type")


def _join_url(base_url: str, path: str) -> str:
    return f"{base_url}/{path.lstrip('/')}"


def _list_url(base_url: str, path: str) -> str:
    return f"{_join_url(base_url, path)}?per_page={PER_PAGE}"


def _url_origin(url: str) -> tuple[str, str, int] | None:
    try:
        parsed = urlsplit(url)
        scheme = parsed.scheme.lower()
        hostname = parsed.hostname
        port = parsed.port
    except ValueError:
        return None
    if scheme not in ("http", "https") or not hostname:
        return None
    if port is None:
        port = 443 if scheme == "https" else 80
    return scheme, hostname.lower(), port


def _utc_now() -> str:
    return datetime.now(timezone.utc).isoformat().replace("+00:00", "Z")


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
