"""Save and refill the hourly rate snapshot on time entries.

``TimeEntry.billable_rate`` holds the hourly rate chosen when an entry is created or
reassigned. A missing rate (NULL) is worked out live from the settings, as before.
The session hook in ``app.models.time_entry`` calls ``save_rates_before_flush``; the
owner actions call ``fill_missing_rates`` and ``reprice_unbilled``.
"""

from __future__ import annotations

import logging
from datetime import date, datetime
from decimal import ROUND_HALF_UP, Decimal, InvalidOperation
from types import SimpleNamespace
from typing import Any, Dict, Iterable, List, Optional, Sequence, Set

import sqlalchemy as sa
from sqlalchemy import inspect as sa_inspect
from sqlalchemy.orm import Session, joinedload
from sqlalchemy.orm.attributes import NO_VALUE, PASSIVE_NO_INITIALIZE

from app import db

logger = logging.getLogger(__name__)

BATCH_SIZE = 500
MONEY_STEP = Decimal("0.01")
ZERO = Decimal("0")

_TRACKED_SCALARS = ("project_id", "client_id", "task_id", "user_id")
_TRACKED_RELATIONSHIPS = ("project", "client", "task", "user")
_RELATIONSHIP_FK = {"project": "project_id", "client": "client_id", "task": "task_id", "user": "user_id"}


# ---------------------------------------------------------------------------
# Rate resolution (same configured precedence as the invoice reader)
# ---------------------------------------------------------------------------


def _pending_project_with_client(project, session):
    """A pending project cannot lazy-load its client before it has an id; resolve that client."""
    if (
        project is None
        or project.id is not None
        or project.hourly_rate
        or getattr(project, "client_obj", None) is not None
    ):
        return project
    if session is None or project.client_id is None:
        return project
    from app.models import Client

    client = session.get(Client, project.client_id)
    if client is None:
        return project
    return SimpleNamespace(id=project.id, hourly_rate=project.hourly_rate, client_obj=client, _source_project=project)


def _configured_rate(project, client, user_id, start_time, session=None, task=None):
    """Configured rate for an entry target, using the invoice resolver's rule."""
    from app.utils.invoice_time_entry_items import resolve_configured_entry_rate

    project = _pending_project_with_client(project, session)
    target = SimpleNamespace(project=project, client=client, user_id=user_id, start_time=start_time, task=task)
    return resolve_configured_entry_rate(target)


def _bill_rate(rate):
    """Rate as a bill line keeps it (2 decimals, half up)."""
    return Decimal(str(rate)).quantize(MONEY_STEP, rounding=ROUND_HALF_UP)


def _billable_hours(entry) -> Decimal:
    """Hours of a billable entry, rounded per entry the way invoices round quantities."""
    from app.utils.invoice_time_entry_items import round_quantity

    seconds = entry.duration_seconds or 0
    if not entry.billable or not seconds:
        return ZERO
    return round_quantity(Decimal(str(seconds)) / Decimal("3600"))


def _normalized_task_id(task_id):
    """Task id as the integer used by the lookup dict when it is a numeric string."""
    if isinstance(task_id, str):
        candidate = task_id.strip()
        if candidate.isdigit():
            return int(candidate)
    return task_id


def _same_saved_rate(saved, task_rate) -> bool:
    """True when a saved entry price is the same money as a task's own price."""
    if saved is None or task_rate is None:
        return False
    try:
        return Decimal(str(saved)) == Decimal(str(task_rate))
    except (InvalidOperation, TypeError, ValueError):
        return False


def _task_identity(task):
    if task is None:
        return None
    task_id = getattr(task, "id", None)
    if task_id is not None:
        return ("task", task_id)
    return ("task-new", id(task))


def _rate_cache_key(project, client, user_id, on_date, task=None):
    task_key = _task_identity(task)
    if project is not None:
        project_key = ("project", project.id if project.id is not None else id(project))
        return (project_key, task_key, user_id, on_date)
    if client is not None:
        client_key = ("client", client.id if client.id is not None else id(client))
    else:
        client_key = ("client", None)
    return (client_key, task_key, user_id, on_date)


def _cached_configured_rate(project, client, user_id, start_time, cache, session=None, task=None):
    on_date = start_time.date() if start_time else None
    key = _rate_cache_key(project, client, user_id, on_date, task)
    if key not in cache:
        cache[key] = _configured_rate(project, client, user_id, start_time, session, task)
    return cache[key]


# ---------------------------------------------------------------------------
# Effective values and change detection for entries in a flush
# ---------------------------------------------------------------------------


def _effective_project(entry, state, session):
    from app.models import Project

    rel_hist = state.get_history("project", PASSIVE_NO_INITIALIZE)
    if rel_hist.has_changes():
        if rel_hist.added:
            return rel_hist.added[0]
        return entry.__dict__.get("project")
    fk_hist = state.get_history("project_id", PASSIVE_NO_INITIALIZE)
    if fk_hist.has_changes():
        project_id = fk_hist.added[0] if fk_hist.added else entry.project_id
        return session.get(Project, project_id) if project_id is not None else None
    if "project" in entry.__dict__:
        return entry.__dict__["project"]
    if entry.project_id is not None:
        return session.get(Project, entry.project_id)
    return None


def _effective_task(entry, state, session, tasks_by_id=None):
    from app.models import Task

    rel_hist = state.get_history("task", PASSIVE_NO_INITIALIZE)
    if rel_hist.has_changes():
        if rel_hist.added:
            return rel_hist.added[0]
        return entry.__dict__.get("task")
    fk_hist = state.get_history("task_id", PASSIVE_NO_INITIALIZE)
    if fk_hist.has_changes():
        task_id = _normalized_task_id(fk_hist.added[0] if fk_hist.added else entry.task_id)
        if task_id is None:
            return None
        if tasks_by_id is not None:
            return tasks_by_id.get(task_id)
        return session.get(Task, task_id)
    if "task" in entry.__dict__:
        return entry.__dict__["task"]
    if entry.task_id is not None:
        task_id = _normalized_task_id(entry.task_id)
        if tasks_by_id is not None:
            return tasks_by_id.get(task_id)
        return session.get(Task, task_id)
    return None


def _tasks_by_id_for_entries(session, entries):
    task_ids = {
        _normalized_task_id(getattr(entry, "task_id", None))
        for entry in entries
        if getattr(entry, "task_id", None) is not None
    }
    task_ids.discard(None)
    if not task_ids:
        return {}
    from app.models import Task

    with session.no_autoflush:
        return {task.id: task for task in Task.query.filter(Task.id.in_(task_ids)).all()}


def _old_task_for_change(entry, state, session):
    """Return the task an entry is moving away from, or None when the task did not change."""
    from app.models import Task

    rel_hist = state.get_history("task", PASSIVE_NO_INITIALIZE)
    fk_hist = state.get_history("task_id", PASSIVE_NO_INITIALIZE)
    rel_changed = rel_hist.has_changes()
    fk_changed = fk_hist.has_changes()
    if not rel_changed and not fk_changed:
        return None

    old_obj = None
    old_id = NO_VALUE
    new_obj = None
    new_id = entry.task_id
    if rel_changed:
        if rel_hist.deleted:
            old_obj = rel_hist.deleted[0]
            old_id = getattr(old_obj, "id", None)
        else:
            old_id = None
        if rel_hist.added:
            new_obj = rel_hist.added[0]
            new_id = getattr(new_obj, "id", None)
        else:
            new_id = None
    elif fk_changed:
        if fk_hist.deleted:
            old_id = fk_hist.deleted[0]
        else:
            old_id = state.committed_state.get("task_id", NO_VALUE)
        if old_id is NO_VALUE and entry.id is not None:
            old_row = _old_scalar_row(entry, session)
            if old_row is not None:
                old_id = old_row.task_id
        new_id = fk_hist.added[0] if fk_hist.added else entry.task_id

    if old_obj is None and old_id is not NO_VALUE and old_id is not None:
        old_obj = session.get(Task, _normalized_task_id(old_id))
    if old_obj is None:
        return None
    if new_obj is not None and old_obj is new_obj:
        return None
    if old_id is not NO_VALUE and old_id is not None and _normalized_task_id(old_id) == _normalized_task_id(new_id):
        return None
    return old_obj


def _effective_client(entry, state, session):
    from app.models import Client

    rel_hist = state.get_history("client", PASSIVE_NO_INITIALIZE)
    if rel_hist.has_changes():
        if rel_hist.added:
            return rel_hist.added[0]
        return entry.__dict__.get("client")
    fk_hist = state.get_history("client_id", PASSIVE_NO_INITIALIZE)
    if fk_hist.has_changes():
        client_id = fk_hist.added[0] if fk_hist.added else entry.client_id
        return session.get(Client, client_id) if client_id is not None else None
    if "client" in entry.__dict__:
        return entry.__dict__["client"]
    if entry.client_id is not None:
        return session.get(Client, entry.client_id)
    return None


def _effective_user_id(entry, state):
    rel_hist = state.get_history("user", PASSIVE_NO_INITIALIZE)
    if rel_hist.has_changes():
        if rel_hist.added:
            user = rel_hist.added[0]
            return user.id if user is not None else None
        user = entry.__dict__.get("user")
        return user.id if user is not None else None
    fk_hist = state.get_history("user_id", PASSIVE_NO_INITIALIZE)
    if fk_hist.has_changes():
        return fk_hist.added[0] if fk_hist.added else entry.user_id
    if entry.user_id is not None:
        return entry.user_id
    user = entry.__dict__.get("user")
    return user.id if user is not None else None


def _old_scalar_row(entry, session):
    from app.models import TimeEntry

    with session.no_autoflush:
        return session.execute(
            sa.select(
                TimeEntry.project_id,
                TimeEntry.client_id,
                TimeEntry.task_id,
                TimeEntry.user_id,
                TimeEntry.start_time,
            ).where(TimeEntry.id == entry.id)
        ).first()


def _tracked_change(entry, state, session) -> bool:
    """True when a field that decides the rate changed on this entry."""
    scalar_hists = {name: state.get_history(name, PASSIVE_NO_INITIALIZE) for name in _TRACKED_SCALARS + ("start_time",)}
    rel_hists = {name: state.get_history(name, PASSIVE_NO_INITIALIZE) for name in _TRACKED_RELATIONSHIPS}
    if not any(hist.has_changes() for hist in scalar_hists.values()) and not any(
        hist.has_changes() for hist in rel_hists.values()
    ):
        return False

    committed = state.committed_state
    need_row = any(
        hist.has_changes() and not hist.deleted and committed.get(name, NO_VALUE) is NO_VALUE
        for name, hist in scalar_hists.items()
    ) or any(hist.has_changes() and not hist.deleted for hist in rel_hists.values())
    old_row = _old_scalar_row(entry, session) if need_row and entry.id is not None else None

    def old_value(name, hist):
        if hist.deleted:
            return hist.deleted[0]
        value = committed.get(name, NO_VALUE)
        if value is not NO_VALUE:
            return value
        if old_row is not None:
            return getattr(old_row, name)
        return NO_VALUE

    for name in _TRACKED_SCALARS:
        hist = scalar_hists[name]
        if not hist.has_changes():
            continue
        # The client does not decide the price of an entry that stays on its project
        if name == "client_id" and entry.project_id is not None:
            continue
        old = old_value(name, hist)
        new = hist.added[0] if hist.added else getattr(entry, name)
        if name == "task_id" and old is not NO_VALUE:
            old = _normalized_task_id(old)
            new = _normalized_task_id(new)
        if old is NO_VALUE or old != new:
            return True

    start_hist = scalar_hists["start_time"]
    if start_hist.has_changes():
        old = old_value("start_time", start_hist)
        new = start_hist.added[0] if start_hist.added else entry.start_time
        old_date = old.date() if isinstance(old, (datetime, date)) else old
        new_date = new.date() if isinstance(new, (datetime, date)) else new
        if old is NO_VALUE or old_date != new_date:
            return True

    # Relationship assignments update the foreign key only at flush time, after
    # scalar history has been inspected, so compare the related object's id.
    for name, hist in rel_hists.items():
        if not hist.has_changes() or (name == "client" and entry.project_id is not None):
            continue
        new_obj = hist.added[0] if hist.added else entry.__dict__.get(name)
        new_id = getattr(new_obj, "id", None) if new_obj is not None else None
        if hist.deleted:
            old_obj = hist.deleted[0]
            if old_obj is new_obj:
                continue
            old_id = getattr(old_obj, "id", None) if old_obj is not None else None
        elif old_row is not None:
            old_id = getattr(old_row, _RELATIONSHIP_FK[name])
        else:
            return True
        if old_id is None and new_id is None:
            if new_obj is None:
                continue
            return True
        if old_id is not None and old_id == new_id:
            continue
        return True

    return False


# ---------------------------------------------------------------------------
# Billed entries
# ---------------------------------------------------------------------------


def _active_invoice_entry_ids(session: Session, entry_ids: Iterable[int]) -> Set[int]:
    """IDs of entries on an active invoice link (draft or issued), including pending links."""
    from app.models import InvoiceTimeLink

    ids = sorted({int(entry_id) for entry_id in entry_ids if entry_id is not None})
    if not ids:
        return set()
    from app.services.invoice_time_service import InvoiceTimeService

    found: Set[int] = set()
    with session.no_autoflush:
        for start in range(0, len(ids), BATCH_SIZE):
            chunk = ids[start : start + BATCH_SIZE]
            query = InvoiceTimeService.active_entry_ids_query()
            if hasattr(query, "with_session"):
                query = query.with_session(session)
            rows = query.filter(InvoiceTimeLink.time_entry_id.in_(chunk)).all()
            found.update(row[0] for row in rows)
    for link in session.new:
        if not isinstance(link, InvoiceTimeLink) or link.released_at is not None:
            continue
        entry_id = link.time_entry_id
        if entry_id is None:
            entry = link.__dict__.get("time_entry")
            entry_id = getattr(entry, "id", None)
        if entry_id in ids:
            found.add(entry_id)
    return found


# ---------------------------------------------------------------------------
# Session writer
# ---------------------------------------------------------------------------


def _explicit_rate_set(state) -> bool:
    return state.get_history("billable_rate", PASSIVE_NO_INITIALIZE).has_changes()


def save_rates_before_flush(session: Session) -> None:
    """Save the configured rate on new or reassigned time entries before a flush.

    Billed entries keep their rate, explicit rates are never touched, and a failed
    lookup leaves the entry saveable (the rate stays as it was).
    """
    try:
        from app.models import TimeEntry

        to_resolve = []
        for entry in list(session.new):
            if not isinstance(entry, TimeEntry):
                continue
            if entry.billable_rate is not None:
                continue
            to_resolve.append((entry, True))

        dirty_with_ids: List[Any] = []
        for entry in list(session.dirty):
            if not isinstance(entry, TimeEntry) or entry in session.deleted:
                continue
            state = sa_inspect(entry)
            if _explicit_rate_set(state) or entry.paid:
                continue
            if not _tracked_change(entry, state, session):
                continue
            to_resolve.append((entry, False))
            if entry.id is not None:
                dirty_with_ids.append(entry)

        if not to_resolve:
            return

        active_ids = _active_invoice_entry_ids(session, [entry.id for entry in dirty_with_ids])
        if active_ids:
            to_resolve = [(entry, is_new) for entry, is_new in to_resolve if is_new or entry.id not in active_ids]
        if not to_resolve:
            return

        cache: Dict[tuple, Any] = {}
        tasks_by_id = _tasks_by_id_for_entries(session, [entry for entry, _is_new in to_resolve])
        with session.no_autoflush:
            for entry, is_new in to_resolve:
                try:
                    state = sa_inspect(entry)
                    project = _effective_project(entry, state, session)
                    client = _effective_client(entry, state, session) if project is None else None
                    user_id = _effective_user_id(entry, state)
                    task = _effective_task(entry, state, session, tasks_by_id)
                    rate = _cached_configured_rate(project, client, user_id, entry.start_time, cache, session, task)
                    if is_new:
                        if rate.found:
                            entry.billable_rate = rate.rate
                    elif rate.found:
                        entry.billable_rate = rate.rate
                    elif any(
                        state.get_history(name, PASSIVE_NO_INITIALIZE).has_changes()
                        for name in ("project_id", "project", "client_id", "client")
                    ):
                        # Moved to a place without a price: the old price does not belong there
                        entry.billable_rate = None
                    else:
                        old_task = _old_task_for_change(entry, state, session)
                        if old_task is not None and _same_saved_rate(old_task.hourly_rate, entry.billable_rate):
                            # The saved price came from the task being left, not from this placement
                            entry.billable_rate = None
                except Exception:
                    logger.warning(
                        "Could not resolve the saved rate for time entry %s",
                        getattr(entry, "id", None),
                        exc_info=True,
                    )
    except Exception:
        logger.warning("Could not save time entry rates before flush", exc_info=True)


# ---------------------------------------------------------------------------
# Owner actions
# ---------------------------------------------------------------------------


def _empty_result() -> Dict[str, Any]:
    return {
        "checked": 0,
        "changed": 0,
        "no_rate": 0,
        "skipped_billed": 0,
        "old_amount": ZERO,
        "new_amount": ZERO,
    }


def _finish_amounts(result: Dict[str, Any]) -> Dict[str, Any]:
    result["old_amount"] = Decimal(result["old_amount"]).quantize(MONEY_STEP, rounding=ROUND_HALF_UP)
    result["new_amount"] = Decimal(result["new_amount"]).quantize(MONEY_STEP, rounding=ROUND_HALF_UP)
    return result


def fill_missing_rates(dry_run: bool = False, project_id: Optional[int] = None) -> Dict[str, Any]:
    """Pin the configured rate on unbilled entries that have no saved rate.

    Only entries whose ``billable_rate`` is NULL are checked; billed entries are
    left alone. ``dry_run`` makes no changes and reports what would be done.
    """
    from app.models import TimeEntry

    result = _empty_result()
    session = db.session
    cache: Dict[tuple, Any] = {}
    last_id = 0
    try:
        while True:
            with session.no_autoflush:
                query = (
                    session.query(TimeEntry)
                    .options(joinedload(TimeEntry.task))
                    .filter(
                        TimeEntry.id > last_id,
                        TimeEntry.billable_rate.is_(None),
                    )
                )
                if project_id is not None:
                    query = query.filter(TimeEntry.project_id == project_id)
                batch = query.order_by(TimeEntry.id.asc()).limit(BATCH_SIZE).all()
                if not batch:
                    break
                last_id = batch[-1].id
                active_ids = _active_invoice_entry_ids(session, [entry.id for entry in batch])
                for entry in batch:
                    result["checked"] += 1
                    if entry.paid or entry.id in active_ids:
                        result["skipped_billed"] += 1
                        continue
                    state = sa_inspect(entry)
                    project = _effective_project(entry, state, session)
                    client = _effective_client(entry, state, session) if project is None else None
                    user_id = _effective_user_id(entry, state)
                    task = _effective_task(entry, state, session)
                    configured = _cached_configured_rate(
                        project, client, user_id, entry.start_time, cache, session, task
                    )
                    if not configured.found:
                        result["no_rate"] += 1
                        continue
                    hours = _billable_hours(entry)
                    new_rate = _bill_rate(configured.rate)
                    if hours:
                        result["old_amount"] += hours * new_rate
                        result["new_amount"] += hours * new_rate
                    result["changed"] += 1
                    if not dry_run:
                        entry.billable_rate = configured.rate
            if not dry_run and batch:
                session.flush()
        if not dry_run:
            session.commit()
        return _finish_amounts(result)
    except Exception:
        if not dry_run:
            session.rollback()
        raise


def reprice_unbilled(project_id: int, dry_run: bool = False) -> Dict[str, Any]:
    """Give every unbilled entry of one project the configured price of today's settings.

    Each entry's own date decides which dated override applies. Entries on a draft
    invoice or paid count as billed and keep their rate. A missing configured rate
    is reported as ``no_rate`` and leaves any saved rate untouched.
    """
    from app.models import TimeEntry

    result = _empty_result()
    session = db.session
    cache: Dict[tuple, Any] = {}
    last_id = 0
    try:
        while True:
            with session.no_autoflush:
                batch = (
                    session.query(TimeEntry)
                    .options(joinedload(TimeEntry.task))
                    .filter(TimeEntry.id > last_id, TimeEntry.project_id == project_id)
                    .order_by(TimeEntry.id.asc())
                    .limit(BATCH_SIZE)
                    .all()
                )
                if not batch:
                    break
                last_id = batch[-1].id
                active_ids = _active_invoice_entry_ids(session, [entry.id for entry in batch])
                for entry in batch:
                    result["checked"] += 1
                    if entry.paid or entry.id in active_ids:
                        result["skipped_billed"] += 1
                        continue
                    state = sa_inspect(entry)
                    project = _effective_project(entry, state, session)
                    client = _effective_client(entry, state, session) if project is None else None
                    user_id = _effective_user_id(entry, state)
                    task = _effective_task(entry, state, session)
                    configured = _cached_configured_rate(
                        project, client, user_id, entry.start_time, cache, session, task
                    )
                    hours = _billable_hours(entry)
                    if configured.found:
                        new_rate = _bill_rate(configured.rate)
                        old_rate = _bill_rate(entry.billable_rate) if entry.billable_rate is not None else new_rate
                        if hours:
                            result["old_amount"] += hours * old_rate
                            result["new_amount"] += hours * new_rate
                        stored = Decimal(str(entry.billable_rate)) if entry.billable_rate is not None else None
                        if stored is None or stored != configured.rate:
                            result["changed"] += 1
                            if not dry_run:
                                entry.billable_rate = configured.rate
                    else:
                        result["no_rate"] += 1
            if not dry_run and batch:
                session.flush()
        if not dry_run:
            session.commit()
        return _finish_amounts(result)
    except Exception:
        if not dry_run:
            session.rollback()
        raise


def reprice_moved_entries(entry_ids: Sequence[int], project_id: Optional[int]) -> None:
    """Reapply the configured rate after a bulk project move that skipped the listener.

    Entries on an active invoice or marked paid keep their rate.
    """
    from app.models import Client, Project, TimeEntry

    ids = [int(entry_id) for entry_id in entry_ids if entry_id is not None]
    if not ids:
        return
    session = db.session
    cache: Dict[tuple, Any] = {}
    try:
        project = session.get(Project, project_id) if project_id is not None else None
        with session.no_autoflush:
            for start in range(0, len(ids), BATCH_SIZE):
                chunk = ids[start : start + BATCH_SIZE]
                batch = TimeEntry.query.options(joinedload(TimeEntry.task)).filter(TimeEntry.id.in_(chunk)).all()
                active_ids = _active_invoice_entry_ids(session, [entry.id for entry in batch])
                for entry in batch:
                    if entry.paid or entry.id in active_ids:
                        continue
                    try:
                        client = None
                        if project is None and entry.client_id is not None:
                            client = session.get(Client, entry.client_id)
                        state = sa_inspect(entry)
                        task = _effective_task(entry, state, session)
                        rate = _cached_configured_rate(
                            project, client, entry.user_id, entry.start_time, cache, session, task
                        )
                        entry.billable_rate = rate.rate if rate.found else None
                    except Exception:
                        logger.warning(
                            "Could not resolve the saved rate for moved time entry %s",
                            getattr(entry, "id", None),
                            exc_info=True,
                        )
    except Exception:
        logger.warning("Could not reprice time entries moved by a task change", exc_info=True)
