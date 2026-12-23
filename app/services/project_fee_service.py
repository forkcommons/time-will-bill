"""Fixed fees on projects: add, change, bill on a draft and free again.

Plain functions that flush but never commit; the caller owns the transaction.
"""

from __future__ import annotations

import calendar
from datetime import date, datetime
from decimal import ROUND_HALF_UP, Decimal, InvalidOperation
from typing import Dict, List, Optional, Sequence

from sqlalchemy import func, or_

from app import db
from app.models import InvoiceItem, Project, ProjectFee

MONEY = Decimal("0.01")
MAX_FEE_NAME = 200
MAX_FEE_AMOUNT = Decimal("9999999999.99")
MAX_MONTHLY_FEES = 60


class FeeError(ValueError):
    """A fee change or billing that is not allowed, with a code for callers."""

    def __init__(self, code: str, message: str):
        super().__init__(message)
        self.code = code
        self.message = message


def _clean_name(name) -> str:
    value = "" if name is None else str(name).strip()
    if not value:
        raise FeeError("invalid_name", "A fee needs a name.")
    if len(value) > MAX_FEE_NAME:
        raise FeeError("invalid_name", f"A fee name can be at most {MAX_FEE_NAME} characters.")
    return value


def _clean_date(value) -> date:
    if isinstance(value, datetime):
        return value.date()
    if isinstance(value, date):
        return value
    raise FeeError("invalid_date", "A fee needs a date.")


def _clean_amount(value) -> Decimal:
    if value is None or isinstance(value, bool):
        raise FeeError("invalid_amount", "A fee needs an amount of zero or more.")
    try:
        amount = Decimal(str(value).strip())
    except (InvalidOperation, TypeError, ValueError):
        raise FeeError("invalid_amount", "A fee needs an amount of zero or more.") from None
    if not amount.is_finite() or amount < 0:
        raise FeeError("invalid_amount", "A fee needs an amount of zero or more.")
    if amount > MAX_FEE_AMOUNT:
        raise FeeError("invalid_amount", "This amount is too large.")
    return amount.quantize(MONEY, rounding=ROUND_HALF_UP)


def create_fee(project: Project, name, fee_date, amount, user_id: Optional[int]) -> ProjectFee:
    """Add one unbilled fee to ``project``."""
    if project.id is None:
        db.session.flush()
    fee = ProjectFee(
        project_id=project.id,
        name=_clean_name(name),
        fee_date=_clean_date(fee_date),
        amount=_clean_amount(amount),
        created_by=user_id,
    )
    db.session.add(fee)
    db.session.flush()
    return fee


def create_monthly_fees(project: Project, name, amount, first_date, months, user_id: Optional[int]) -> List[ProjectFee]:
    """Add one fee a month for ``months`` (1 to 60), on the same day; the month's last day if it is shorter."""
    if isinstance(months, bool) or not isinstance(months, int):
        raise FeeError("invalid_months", "Choose a number of months between 1 and 60.")
    if not 1 <= months <= MAX_MONTHLY_FEES:
        raise FeeError("invalid_months", "Choose a number of months between 1 and 60.")
    clean_name = _clean_name(name)
    clean_amount = _clean_amount(amount)
    start = _clean_date(first_date)
    if project.id is None:
        db.session.flush()
    fees: List[ProjectFee] = []
    for offset in range(months):
        index = start.month - 1 + offset
        year = start.year + index // 12
        month = index % 12 + 1
        day = min(start.day, calendar.monthrange(year, month)[1])
        fee = ProjectFee(
            project_id=project.id,
            name=clean_name,
            fee_date=date(year, month, day),
            amount=clean_amount,
            created_by=user_id,
        )
        db.session.add(fee)
        fees.append(fee)
    db.session.flush()
    return fees


def _locked_fee(fee: ProjectFee) -> ProjectFee:
    """Read the fee again under a row lock, so a fee just put on another bill is seen as billed."""
    fee_id = getattr(fee, "id", None)
    if fee_id is None:
        return fee
    locked = ProjectFee.query.filter(ProjectFee.id == fee_id).populate_existing().with_for_update().one_or_none()
    return locked if locked is not None else fee


def update_fee(fee: ProjectFee, name, fee_date, amount) -> ProjectFee:
    """Change an unbilled fee; a billed fee stays as its bill line is."""
    locked = _locked_fee(fee)
    if locked.is_billed:
        raise FeeError("fee_billed", "This fee is on a bill. Take it off the draft bill to change it.")
    clean_name = _clean_name(name)
    clean_date = _clean_date(fee_date)
    clean_amount = _clean_amount(amount)
    locked.name = clean_name
    locked.fee_date = clean_date
    locked.amount = clean_amount
    db.session.flush()
    return locked


def delete_fee(fee: ProjectFee) -> None:
    """Delete an unbilled fee; a billed fee must be taken off its bill first."""
    locked = _locked_fee(fee)
    if locked.is_billed:
        raise FeeError("fee_billed", "This fee is on a bill. Take it off the draft bill to delete it.")
    db.session.delete(locked)
    db.session.flush()


def project_has_billed_fee(project) -> bool:
    """Whether a fee of ``project`` is on a bill, which stops the project being deleted."""
    project_id = project if isinstance(project, int) else getattr(project, "id", None)
    if project_id is None:
        return False
    return (
        db.session.query(ProjectFee.id)
        .filter(ProjectFee.project_id == project_id, ProjectFee.invoice_item_id.isnot(None))
        .first()
        is not None
    )


def set_fixed_fee(project: Project, value: bool) -> Project:
    """Turn fixed fee billing on or off. A project with a billed fee cannot go back to hourly."""
    value = bool(value)
    if not value and project.is_fixed_fee:
        billed = (
            ProjectFee.query.filter(
                ProjectFee.project_id == project.id,
                ProjectFee.invoice_item_id.isnot(None),
            )
            .order_by(ProjectFee.id.asc())
            .first()
        )
        if billed is not None:
            raise FeeError(
                "has_billed_fees",
                "This project has a fee on a bill. Take the fee off its bill before billing the project hourly.",
            )
    project.is_fixed_fee = value
    db.session.flush()
    return project


def _ids(values) -> List[int]:
    if values is None:
        return []
    if isinstance(values, (int, str)):
        values = [values]
    ids: List[int] = []
    for value in values:
        try:
            number = int(value)
        except (TypeError, ValueError):
            continue
        if number not in ids:
            ids.append(number)
    return ids


def unbilled_fees(project_ids, include_invoice=None) -> List[ProjectFee]:
    """Unbilled fees of fixed fee projects, oldest first.

    With ``include_invoice`` the fees already on that draft's lines are offered too, so a saved
    draft still shows what it bills.
    """
    ids = _ids(project_ids)
    if not ids:
        return []
    conditions = [ProjectFee.invoice_item_id.is_(None)]
    if include_invoice is not None:
        invoice_id = include_invoice if isinstance(include_invoice, int) else getattr(include_invoice, "id", None)
        if invoice_id is not None:
            conditions.append(ProjectFee.invoice_id == invoice_id)
    return (
        ProjectFee.query.join(Project, Project.id == ProjectFee.project_id)
        .filter(
            ProjectFee.project_id.in_(ids),
            Project.is_fixed_fee.is_(True),
            or_(*conditions),
        )
        .order_by(ProjectFee.fee_date.asc(), ProjectFee.id.asc())
        .all()
    )


def add_fees_to_invoice(invoice, fee_ids) -> List[InvoiceItem]:
    """Put each fee on one ordinary line of a draft bill and recalculate it.

    The fee rows are locked so two bills cannot take the same fee. Raises ``FeeError`` with
    ``not_draft``, ``not_found``, ``fee_billed``, ``wrong_client`` or ``not_fixed_fee``.
    """
    if invoice is None:
        raise FeeError("not_found", "Invoice not found.")
    if (invoice.status or "draft") != "draft":
        raise FeeError("not_draft", "Fees can only be added to a draft bill.")
    ids = _ids(fee_ids)
    if not ids:
        return []
    db.session.flush()
    # populate_existing: read the row again after the lock, not the copy loaded before it
    fees = (
        ProjectFee.query.filter(ProjectFee.id.in_(ids))
        .order_by(ProjectFee.id.asc())
        .populate_existing()
        .with_for_update()
        .all()
    )
    fees_by_id = {fee.id: fee for fee in fees}
    if len(fees_by_id) != len(ids):
        raise FeeError("not_found", "One or more fees were not found.")
    ordered = [fees_by_id[fee_id] for fee_id in ids]
    for fee in ordered:
        if fee.invoice_item_id is not None:
            raise FeeError("fee_billed", f"The fee '{fee.name}' is already on a bill.")
        project = fee.project
        if project is None or project.client_id != invoice.client_id:
            raise FeeError("wrong_client", f"The fee '{fee.name}' belongs to another client's project.")
        if not project.is_fixed_fee:
            raise FeeError("not_fixed_fee", f"The project of the fee '{fee.name}' is billed by the hour.")
    positions = [item.position or 0 for item in invoice.items.all()]
    next_position = max(positions) + 1 if positions else 0
    items: List[InvoiceItem] = []
    for index, fee in enumerate(ordered):
        item = InvoiceItem(
            invoice_id=invoice.id,
            description=f"{fee.project.name}: {fee.name}",
            quantity=Decimal("1"),
            unit_price=fee.amount,
            tax_rate=None,
            tax2_applies=True,
            vat_category=None,
            discount_percent=Decimal("0"),
            discount_amount=Decimal("0"),
            position=next_position + index,
        )
        db.session.add(item)
        items.append(item)
    db.session.flush()
    for fee, item in zip(ordered, items):
        fee.invoice_id = invoice.id
        fee.invoice_item_id = item.id
    invoice.calculate_totals()
    db.session.flush()
    return items


def release_line_fees(item_ids) -> int:
    """Free the fees billed by these invoice lines (or any that are left behind)."""
    ids = _ids(item_ids)
    if not ids:
        return 0
    fees = ProjectFee.query.filter(ProjectFee.invoice_item_id.in_(ids)).all()
    for fee in fees:
        fee.invoice_id = None
        fee.invoice_item_id = None
    db.session.flush()
    return len(fees)


def release_invoice_fees(invoice) -> int:
    """Free every fee of a bill that is being deleted or cancelled."""
    invoice_id = invoice if isinstance(invoice, int) else getattr(invoice, "id", None)
    if invoice_id is None:
        return 0
    fee_filter = ProjectFee.invoice_id == invoice_id
    item_rows = db.session.query(InvoiceItem.id).filter(InvoiceItem.invoice_id == invoice_id).all()
    item_ids = [row[0] for row in item_rows]
    if item_ids:
        fee_filter = or_(fee_filter, ProjectFee.invoice_item_id.in_(item_ids))
    fees = ProjectFee.query.filter(fee_filter).all()
    for fee in fees:
        fee.invoice_id = None
        fee.invoice_item_id = None
    db.session.flush()
    return len(fees)


def move_fees(old_to_new_item: Dict[int, InvoiceItem], new_invoice) -> int:
    """Point fees billed by old lines at the copies on a reissued draft before the old bill is cancelled."""
    if not old_to_new_item or new_invoice is None:
        return 0
    db.session.flush()
    fees = ProjectFee.query.filter(ProjectFee.invoice_item_id.in_(list(old_to_new_item))).all()
    moved = 0
    for fee in fees:
        new_item = old_to_new_item.get(fee.invoice_item_id)
        if new_item is None:
            continue
        fee.invoice_id = new_invoice.id
        fee.invoice_item_id = new_item.id
        moved += 1
    db.session.flush()
    return moved


def fees_total_by_project(start_day, end_day, project_ids: Optional[Sequence[int]] = None) -> Dict[int, Decimal]:
    """Sum fees dated in the period (inclusive) by project, billed or not, for fixed fee projects only."""
    query = (
        db.session.query(ProjectFee.project_id, func.sum(ProjectFee.amount))
        .join(Project, Project.id == ProjectFee.project_id)
        .filter(
            Project.is_fixed_fee.is_(True),
            ProjectFee.fee_date >= start_day,
            ProjectFee.fee_date <= end_day,
        )
    )
    if project_ids is not None:
        ids = _ids(project_ids)
        if not ids:
            return {}
        query = query.filter(ProjectFee.project_id.in_(ids))
    totals = query.group_by(ProjectFee.project_id).all()
    return {project_id: Decimal(str(total or 0)).quantize(MONEY) for project_id, total in totals}


__all__ = [
    "FeeError",
    "MAX_MONTHLY_FEES",
    "add_fees_to_invoice",
    "create_fee",
    "create_monthly_fees",
    "delete_fee",
    "fees_total_by_project",
    "move_fees",
    "project_has_billed_fee",
    "release_invoice_fees",
    "release_line_fees",
    "set_fixed_fee",
    "unbilled_fees",
    "update_fee",
]
