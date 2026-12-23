"""Money totals for billable time entries using their resolved hourly rates."""

from __future__ import annotations

from decimal import Decimal
from types import SimpleNamespace
from typing import Any, Dict, Optional, Tuple, Union

from sqlalchemy import and_, exists, or_
from sqlalchemy.orm import Query, aliased

from app.models import Client, Invoice, InvoiceTimeLink, Project, TimeEntry
from app.utils.invoice_time_entry_items import round_quantity, resolve_entry_rate

ZERO = Decimal("0")
GroupKey = Union[str, Tuple[str, ...]]


def _group_names(group_by: Optional[GroupKey]) -> Optional[Tuple[str, ...]]:
    if group_by is None:
        return None
    names = (group_by,) if isinstance(group_by, str) else tuple(group_by)
    if not names:
        return None
    columns = TimeEntry.__table__.columns
    for name in names:
        if name not in ("day", "month") and name not in columns:
            raise ValueError(f"Unknown TimeEntry column for grouping: {name}")
    return names


def _group_column(name: str):
    if name in ("day", "month"):
        return TimeEntry.start_time
    return getattr(TimeEntry, name)


def _group_value(name: str, value: Any) -> Any:
    if value is None or name not in ("day", "month"):
        return value
    day = value.date() if hasattr(value, "date") else value
    if name == "month":
        return day.replace(day=1)
    return day


def _bulk_rates(rows) -> None:
    """Resolve configured rates in a fixed number of queries for all rows."""
    from app.services.invoice_step_one_service import RateTable

    missing = [row for row in rows if row.billable_rate is None]
    if not missing:
        for row in rows:
            row._entry_rate = resolve_entry_rate(SimpleNamespace(billable_rate=row.billable_rate))
        return

    project_ids = sorted({row.project_id for row in missing if row.project_id is not None})
    projects: Dict[int, SimpleNamespace] = {}
    project_client_ids: Dict[int, int] = {}
    client_ids = {row.client_id for row in missing if row.project_id is None and row.client_id is not None}
    if project_ids:
        for project_id, hourly_rate, client_id in (
            Project.query.with_entities(Project.id, Project.hourly_rate, Project.client_id)
            .filter(Project.id.in_(project_ids))
            .order_by(None)
            .all()
        ):
            projects[project_id] = SimpleNamespace(id=project_id, hourly_rate=hourly_rate, client_obj=None)
            if client_id is not None:
                project_client_ids[project_id] = client_id
                client_ids.add(client_id)

    clients: Dict[int, SimpleNamespace] = {}
    if client_ids:
        for client_id, default_rate in (
            Client.query.with_entities(Client.id, Client.default_hourly_rate)
            .filter(Client.id.in_(sorted(client_ids)))
            .order_by(None)
            .all()
        ):
            clients[client_id] = SimpleNamespace(id=client_id, default_hourly_rate=default_rate)

    for project_id, project in projects.items():
        project.client_obj = clients.get(project_client_ids.get(project_id))

    rate_table = RateTable(project_ids)
    for row in rows:
        if row.billable_rate is not None:
            row._entry_rate = resolve_entry_rate(SimpleNamespace(billable_rate=row.billable_rate))
            continue
        project = projects.get(row.project_id) if row.project_id is not None else None
        client = clients.get(row.client_id) if project is None else None
        target = SimpleNamespace(
            billable_rate=None,
            project=project,
            client=client,
            user_id=row.user_id,
            start_time=row.start_time,
            task_id=row.task_id,
        )
        row._entry_rate = rate_table(target)


def _billable_entry_filter(budget: bool):
    conditions = [TimeEntry.billable.is_(True)]
    if not budget:
        fixed_project, link, bill = aliased(Project), aliased(InvoiceTimeLink), aliased(Invoice)
        on_non_cancelled_invoice = exists().where(
            and_(
                link.time_entry_id == TimeEntry.id,
                link.released_at.is_(None),
                link.invoice_id == bill.id,
                bill.status != "cancelled",
            )
        )
        conditions.append(
            or_(
                TimeEntry.project_id.is_(None),
                ~exists().where(
                    and_(
                        fixed_project.id == TimeEntry.project_id,
                        fixed_project.is_fixed_fee.is_(True),
                    )
                ),
                on_non_cancelled_invoice,
            )
        )
    return and_(*conditions)


def _load_rows(query: Query, names: Optional[Tuple[str, ...]], budget: bool = False):
    base_columns = [
        TimeEntry.id,
        TimeEntry.project_id,
        TimeEntry.client_id,
        TimeEntry.task_id,
        TimeEntry.user_id,
        TimeEntry.start_time,
        TimeEntry.duration_seconds,
        TimeEntry.billable_rate,
    ]
    columns = list(base_columns)
    for name in names or ():
        columns.append(_group_column(name))
    raw_rows = query.filter(_billable_entry_filter(budget)).with_entities(*columns).order_by(None).all()
    rows = []
    for raw in raw_rows:
        row = SimpleNamespace(
            id=raw[0],
            project_id=raw[1],
            client_id=raw[2],
            task_id=raw[3],
            user_id=raw[4],
            start_time=raw[5],
            duration_seconds=raw[6],
            billable_rate=raw[7],
        )
        row._group_values = tuple(_group_value(name, raw[len(base_columns) + i]) for i, name in enumerate(names or ()))
        rows.append(row)
    return rows


def _entry_money_hours(row) -> Tuple[Decimal, Decimal]:
    hours = round_quantity(Decimal(str(row.duration_seconds or 0)) / Decimal("3600"))
    return hours * row._entry_rate.rate, hours


def billable_money(
    query: Query, group_by: Optional[GroupKey] = None, budget: bool = False
) -> Union[Decimal, Dict[Any, Decimal]]:
    """Total money of billable entries in ``query``, optionally grouped by TimeEntry columns.

    ``budget=True`` values every hour at its saved rate, including hours on fixed-fee projects.
    """
    names = _group_names(group_by)
    rows = _load_rows(query, names, budget=budget)
    _bulk_rates(rows)
    if names is None:
        return sum((_entry_money_hours(row)[0] for row in rows), ZERO)
    totals: Dict[Any, Decimal] = {}
    for row in rows:
        key_values = row._group_values
        key = key_values[0] if len(names) == 1 else key_values
        totals[key] = totals.get(key, ZERO) + _entry_money_hours(row)[0]
    return totals


def billable_money_and_hours(
    query: Query, group_by: Optional[GroupKey] = None, budget: bool = False
) -> Union[Tuple[Decimal, Decimal], Dict[Any, Tuple[Decimal, Decimal]]]:
    """Money and rounded billable hours of ``query``, optionally grouped by TimeEntry columns."""
    names = _group_names(group_by)
    rows = _load_rows(query, names, budget=budget)
    _bulk_rates(rows)
    if names is None:
        money = ZERO
        hours = ZERO
        for row in rows:
            row_money, row_hours = _entry_money_hours(row)
            money += row_money
            hours += row_hours
        return money, hours
    totals: Dict[Any, Tuple[Decimal, Decimal]] = {}
    for row in rows:
        key_values = row._group_values
        key = key_values[0] if len(names) == 1 else key_values
        row_money, row_hours = _entry_money_hours(row)
        old_money, old_hours = totals.get(key, (ZERO, ZERO))
        totals[key] = (old_money + row_money, old_hours + row_hours)
    return totals
