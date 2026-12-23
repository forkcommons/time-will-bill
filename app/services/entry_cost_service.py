"""Hourly people costs and saved cost snapshots on time entries."""

from __future__ import annotations

import logging
from bisect import bisect_right
from dataclasses import dataclass
from datetime import date, datetime, time
from decimal import ROUND_HALF_UP, Decimal, InvalidOperation
from typing import Any, Dict, Iterable, Optional, Tuple, Union

import sqlalchemy as sa
from sqlalchemy.orm import Session
from sqlalchemy.orm.attributes import PASSIVE_NO_INITIALIZE

from app import db

logger = logging.getLogger(__name__)
ZERO = Decimal("0")
COST_STEP = Decimal("0.0001")
MAX_COST_RATE = Decimal("99999999.9999")
GroupKey = Union[str, Tuple[str, ...]]


@dataclass(frozen=True)
class CostTotal:
    """Labour cost and hours for a group of finished time entries."""

    cost: Decimal = ZERO
    hours: Decimal = ZERO
    unknown_hours: Decimal = ZERO


def _decimal(value: Any) -> Optional[Decimal]:
    if value is None:
        return None
    if isinstance(value, Decimal):
        return value
    try:
        return Decimal(str(value))
    except (InvalidOperation, TypeError, ValueError):
        return None


def _entry_date(value: Any) -> Optional[date]:
    if value is None:
        return None
    if isinstance(value, datetime):
        return value.date()
    if isinstance(value, date):
        return value
    return None


def _resolve_cost_for(session: Session, user_id: Optional[int], on_date: Optional[date]) -> Optional[Decimal]:
    """Resolve a person's cost for a date from their dated rows, then the undated row."""
    if user_id is None:
        return None
    from app.models import UserCostRate

    dated_candidates: list[tuple[date, Decimal]] = []
    undated_rate: Optional[Decimal] = None
    with session.no_autoflush:
        if on_date is not None:
            row = (
                session.query(UserCostRate)
                .filter(
                    UserCostRate.user_id == user_id,
                    UserCostRate.start_date.isnot(None),
                    UserCostRate.start_date <= on_date,
                )
                .order_by(UserCostRate.start_date.desc())
                .first()
            )
            if row is not None:
                rate = _decimal(row.cost_rate)
                if rate is not None:
                    dated_candidates.append((row.start_date, rate))
        row = (
            session.query(UserCostRate)
            .filter(UserCostRate.user_id == user_id, UserCostRate.start_date.is_(None))
            .first()
        )
        if row is not None:
            undated_rate = _decimal(row.cost_rate)

    for obj in list(session.new) + list(session.dirty):
        if not isinstance(obj, UserCostRate) or obj.user_id != user_id or obj in session.deleted:
            continue
        rate = _decimal(obj.cost_rate)
        if rate is None:
            continue
        if obj.start_date is None:
            undated_rate = rate
        elif on_date is not None and obj.start_date <= on_date:
            dated_candidates.append((obj.start_date, rate))
    if dated_candidates:
        latest_date = max(item[0] for item in dated_candidates)
        # Prefer the in-session value when the same start date is both in the database and changed now.
        for start_date, rate in reversed(dated_candidates):
            if start_date == latest_date:
                return rate
    return undated_rate


def resolve_entry_cost(entry) -> Optional[Decimal]:
    """Saved cost first, else the person's row for the entry date, else their undated row."""
    saved = _decimal(getattr(entry, "cost_rate", None))
    if saved is not None:
        return saved
    return _resolve_cost_for(
        db.session,
        getattr(entry, "user_id", None),
        _entry_date(getattr(entry, "start_time", None)),
    )


def _group_names(group_by: Optional[GroupKey]) -> Optional[Tuple[str, ...]]:
    if group_by is None:
        return None
    names = (group_by,) if isinstance(group_by, str) else tuple(group_by)
    if not names:
        return None
    columns = _time_entry_model().__table__.columns
    for name in names:
        if name not in ("day", "month") and name not in columns:
            raise ValueError(f"Unknown TimeEntry column for grouping: {name}")
    return names


def _time_entry_model():
    from app.models import TimeEntry

    return TimeEntry


def _group_column(name: str):
    time_entry = _time_entry_model()
    return time_entry.start_time if name in ("day", "month") else getattr(time_entry, name)


def _group_value(name: str, value: Any) -> Any:
    if value is None or name not in ("day", "month"):
        return value
    day = value.date() if hasattr(value, "date") else value
    return day.replace(day=1) if name == "month" else day


def _cost_rows_by_user(
    session: Session, user_ids: Iterable[int]
) -> Dict[int, Tuple[Optional[Decimal], list[Tuple[date, Decimal]]]]:
    from app.models import UserCostRate

    ids = sorted({user_id for user_id in user_ids if user_id is not None})
    if not ids:
        return {}
    rows = (
        session.query(UserCostRate.user_id, UserCostRate.start_date, UserCostRate.cost_rate)
        .filter(UserCostRate.user_id.in_(ids))
        .order_by(UserCostRate.user_id, UserCostRate.start_date)
        .all()
    )
    dated: Dict[int, list[Tuple[date, Decimal]]] = {}
    undated: Dict[int, Decimal] = {}
    for user_id, start_date, cost_rate in rows:
        rate = _decimal(cost_rate)
        if rate is None:
            continue
        if start_date is None:
            undated[user_id] = rate
        else:
            dated.setdefault(user_id, []).append((start_date, rate))
    return {user_id: (undated.get(user_id), dated.get(user_id, [])) for user_id in ids}


def _cost_from_bulk(
    user_id: Optional[int],
    on_date: Optional[date],
    cost_rows: Dict[int, Tuple[Optional[Decimal], list[Tuple[date, Decimal]]]],
) -> Optional[Decimal]:
    undated, dated = cost_rows.get(user_id, (None, []))
    if on_date is not None and dated:
        dates = [item[0] for item in dated]
        index = bisect_right(dates, on_date) - 1
        if index >= 0:
            return dated[index][1]
    return undated


def labor_cost(query, group_by: Optional[GroupKey] = None) -> Union[CostTotal, Dict[Any, CostTotal]]:
    """All finished entries in ``query`` count, billable or not, using saved or live cost."""
    names = _group_names(group_by)
    time_entry = _time_entry_model()
    columns = [
        time_entry.id,
        time_entry.user_id,
        time_entry.start_time,
        time_entry.duration_seconds,
        time_entry.cost_rate,
    ]
    for name in names or ():
        columns.append(_group_column(name))
    session = query.session
    rows = query.filter(time_entry.end_time.isnot(None)).with_entities(*columns).order_by(None).all()
    cost_rows = _cost_rows_by_user(session, [row[1] for row in rows])
    totals: Dict[Any, CostTotal] = {}
    for raw in rows:
        user_id = raw[1]
        start_time = raw[2]
        duration_seconds = raw[3]
        saved_cost = _decimal(raw[4])
        cost = saved_cost if saved_cost is not None else _cost_from_bulk(user_id, _entry_date(start_time), cost_rows)
        from app.utils.invoice_time_entry_items import round_quantity

        hours = round_quantity(Decimal(str(duration_seconds or 0)) / Decimal("3600"))
        if cost is None:
            row_cost = ZERO
            unknown_hours = hours
        else:
            row_cost = hours * cost
            unknown_hours = ZERO
        if names is None:
            previous = totals.get(None, CostTotal())
            totals[None] = CostTotal(
                previous.cost + row_cost,
                previous.hours + hours,
                previous.unknown_hours + unknown_hours,
            )
        else:
            key_values = tuple(_group_value(name, raw[5 + i]) for i, name in enumerate(names))
            key = key_values[0] if len(names) == 1 else key_values
            previous = totals.get(key, CostTotal())
            totals[key] = CostTotal(
                previous.cost + row_cost,
                previous.hours + hours,
                previous.unknown_hours + unknown_hours,
            )
    if names is None:
        return totals.get(None, CostTotal())
    return totals


def _normalise_rate(rate: Any) -> Decimal:
    value = _decimal(rate)
    if value is None:
        raise ValueError("Cost rate must be a number")
    if not value.is_finite() or value < ZERO:
        raise ValueError("Cost rate cannot be negative")
    try:
        rounded = value.quantize(COST_STEP, rounding=ROUND_HALF_UP)
    except InvalidOperation as exc:
        raise ValueError("Cost per hour cannot exceed 99999999.9999.") from exc
    if rounded > MAX_COST_RATE:
        raise ValueError("Cost per hour cannot exceed 99999999.9999.")
    return rounded


def _normalise_start_date(value: Any) -> Optional[date]:
    if value is None or value == "":
        return None
    if isinstance(value, datetime):
        return value.date()
    if isinstance(value, date):
        return value
    return date.fromisoformat(str(value))


def _start_of_day(value: date) -> datetime:
    return datetime.combine(value, time.min)


def _window_bounds(
    session: Session,
    user_id: int,
    start_date: Optional[date],
    *,
    exclude_id: Optional[int] = None,
) -> Tuple[Optional[datetime], Optional[datetime]]:
    from app.models import UserCostRate

    query = session.query(UserCostRate.start_date).filter(
        UserCostRate.user_id == user_id,
        UserCostRate.start_date.isnot(None),
    )
    if exclude_id is not None:
        query = query.filter(UserCostRate.id != exclude_id)
    next_start: Optional[date]
    if start_date is None:
        next_start = query.order_by(UserCostRate.start_date.asc()).limit(1).scalar()
        lower = None
    else:
        next_start = (
            query.filter(UserCostRate.start_date > start_date).order_by(UserCostRate.start_date.asc()).limit(1).scalar()
        )
        lower = _start_of_day(start_date)
    upper = _start_of_day(next_start) if next_start is not None else None
    return lower, upper


def _entries_in_window(query, lower: Optional[datetime], upper: Optional[datetime]):
    from app.models import TimeEntry

    query = query.filter(TimeEntry.start_time.isnot(None))
    if lower is not None:
        query = query.filter(TimeEntry.start_time >= lower)
    if upper is not None:
        query = query.filter(TimeEntry.start_time < upper)
    return query


def _entry_rate_change_query(
    session: Session,
    user_id: int,
    lower: Optional[datetime],
    upper: Optional[datetime],
    target_rate: Optional[Decimal],
):
    from app.models import TimeEntry

    query = _entries_in_window(session.query(TimeEntry), lower, upper).filter(TimeEntry.user_id == user_id)
    if target_rate is None:
        return query.filter(TimeEntry.cost_rate.isnot(None))
    return query.filter(sa.or_(TimeEntry.cost_rate.is_(None), TimeEntry.cost_rate != target_rate))


def set_cost_rate(user_id: int, rate: Any, start_date: Any, dry_run: bool = False) -> int:
    """Add or change a person's cost row and pin matching entries to that rate."""
    from app.models import TimeEntry, UserCostRate

    value = _normalise_rate(rate)
    day = _normalise_start_date(start_date)
    session = db.session
    try:
        with session.no_autoflush:
            row = (
                session.query(UserCostRate)
                .filter(UserCostRate.user_id == user_id, UserCostRate.start_date == day)
                .first()
            )
            lower, upper = _window_bounds(session, user_id, day, exclude_id=row.id if row else None)
            query = _entry_rate_change_query(session, user_id, lower, upper, value)
            changed_count = query.with_entities(TimeEntry.id).count()
            if dry_run:
                return changed_count
            if row is None:
                row = UserCostRate(user_id=user_id, cost_rate=value, start_date=day)
                session.add(row)
            else:
                row.cost_rate = value
            if changed_count:
                query.update(
                    {TimeEntry.cost_rate: value, TimeEntry.updated_at: TimeEntry.updated_at},
                    synchronize_session=False,
                )
            session.commit()
            return changed_count
    except Exception:
        if not dry_run:
            session.rollback()
        raise


def delete_cost_rate(row_id: int, dry_run: bool = False) -> int:
    """Remove a cost row and update entries in its date window to the remaining rule."""
    from app.models import TimeEntry, UserCostRate

    session = db.session
    try:
        with session.no_autoflush:
            row = session.get(UserCostRate, row_id)
            if row is None:
                return 0
            lower, upper = _window_bounds(session, row.user_id, row.start_date, exclude_id=row.id)
            remaining = _cost_rows_by_user(session, [row.user_id])
            undated, dated = remaining.get(row.user_id, (None, []))
            target_rate = None if row.start_date is None else undated
            if row.start_date is not None:
                previous = [item for item in dated if item[0] < row.start_date]
                if previous:
                    target_rate = previous[-1][1]
            query = _entry_rate_change_query(session, row.user_id, lower, upper, target_rate)
            changed_count = query.with_entities(TimeEntry.id).count()
            if dry_run:
                return changed_count
            session.delete(row)
            if changed_count:
                query.update(
                    {TimeEntry.cost_rate: target_rate, TimeEntry.updated_at: TimeEntry.updated_at},
                    synchronize_session=False,
                )
            session.commit()
            return changed_count
    except Exception:
        if not dry_run:
            session.rollback()
        raise


def _effective_user_id(entry, state) -> Optional[int]:
    rel_hist = state.get_history("user", PASSIVE_NO_INITIALIZE)
    if rel_hist.has_changes():
        if rel_hist.added:
            user = rel_hist.added[0]
            return getattr(user, "id", None)
        user = entry.__dict__.get("user")
        return getattr(user, "id", None)
    fk_hist = state.get_history("user_id", PASSIVE_NO_INITIALIZE)
    if fk_hist.has_changes():
        return fk_hist.added[0] if fk_hist.added else entry.user_id
    if entry.user_id is not None:
        return entry.user_id
    user = entry.__dict__.get("user")
    return getattr(user, "id", None)


def _effective_start_time(entry, state):
    hist = state.get_history("start_time", PASSIVE_NO_INITIALIZE)
    if hist.has_changes():
        return hist.added[0] if hist.added else entry.start_time
    return entry.start_time


def _tracks_cost_identity(entry, state) -> bool:
    user_hist = state.get_history("user_id", PASSIVE_NO_INITIALIZE)
    user_rel_hist = state.get_history("user", PASSIVE_NO_INITIALIZE)
    start_hist = state.get_history("start_time", PASSIVE_NO_INITIALIZE)
    if not (user_hist.has_changes() or user_rel_hist.has_changes() or start_hist.has_changes()):
        return False
    if start_hist.has_changes():
        old = start_hist.deleted[0] if start_hist.deleted else state.committed_state.get("start_time")
        new = start_hist.added[0] if start_hist.added else entry.start_time
        if _entry_date(old) == _entry_date(new):
            return False
    return True


def save_costs_before_flush(session: Session) -> None:
    """Save resolved costs on new entries and recompute when person or date changes."""
    try:
        from app.models import TimeEntry

        for entry in list(session.new):
            if not isinstance(entry, TimeEntry):
                continue
            if getattr(entry, "_cost_rate_explicit", False) or entry.cost_rate is not None:
                continue
            try:
                entry.cost_rate = _resolve_cost_for(session, entry.user_id, _entry_date(entry.start_time))
            except Exception:
                logger.warning(
                    "Could not resolve the cost for new time entry %s",
                    getattr(entry, "id", None),
                    exc_info=True,
                )

        for entry in list(session.dirty):
            if not isinstance(entry, TimeEntry) or entry in session.deleted:
                continue
            state = sa.inspect(entry)
            if state.get_history("cost_rate", PASSIVE_NO_INITIALIZE).has_changes():
                continue
            if not _tracks_cost_identity(entry, state):
                continue
            try:
                user_id = _effective_user_id(entry, state)
                on_date = _entry_date(_effective_start_time(entry, state))
                entry.cost_rate = _resolve_cost_for(session, user_id, on_date)
            except Exception:
                logger.warning(
                    "Could not resolve the cost for time entry %s",
                    getattr(entry, "id", None),
                    exc_info=True,
                )
    except Exception:
        logger.warning("Could not save time entry costs before flush", exc_info=True)
