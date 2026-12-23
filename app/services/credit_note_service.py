"""Credit Note Service — Phase 3.

Provides high-level operations for creating, issuing, and querying credit notes.
"""

from __future__ import annotations

from datetime import date
from decimal import ROUND_HALF_UP, Decimal
from typing import Any, Dict, List, Optional

from app import db


class CreditNoteService:
    """Business logic for credit notes."""

    # ------------------------------------------------------------------
    # Creation helpers
    # ------------------------------------------------------------------

    @staticmethod
    def _make_credit_note(invoice: Any, user_id: int, reason: Optional[str] = None) -> Any:
        """Create a bare (not-yet-committed) CreditNote linked to *invoice*."""
        from app.models.payments import CreditNote
        from app.utils.invoice_numbering import allocate_next_credit_note_number

        credit_number = allocate_next_credit_note_number()
        cn = CreditNote(
            invoice_id=invoice.id,
            credit_number=credit_number,
            amount=Decimal("0"),
            reason=reason or "",
            created_by=user_id,
            status="draft",
            currency_code=getattr(invoice, "currency_code", "EUR") or "EUR",
            tax_rate=getattr(invoice, "tax_rate", Decimal("0")) or Decimal("0"),
            tax2_rate=getattr(invoice, "tax2_rate", None),
            tax2_compound=bool(getattr(invoice, "tax2_compound", False)),
            vat_category=getattr(invoice, "vat_category", None),
            notes=reason,
        )
        return cn

    @staticmethod
    def _invoice_other_totals(invoice: Any) -> tuple[Decimal, Decimal]:
        """Return the invoice's extra-goods and expenses totals, as tax calculation does."""
        goods_total = Decimal("0")
        expenses_total = Decimal("0")
        try:
            goods_total = sum(
                (Decimal(str(good.total_amount or 0)) for good in invoice.extra_goods),
                Decimal("0"),
            )
        except Exception:
            pass
        try:
            expenses_total = sum(
                (Decimal(str(expense.total_amount or 0)) for expense in invoice.expenses),
                Decimal("0"),
            )
        except Exception:
            pass
        return goods_total, expenses_total

    @classmethod
    def _add_credit_note_lines(
        cls,
        cn: Any,
        invoice: Any,
        credit_quantities: Optional[Dict[int, Decimal]] = None,
        *,
        full_credit: bool = False,
    ) -> None:
        """Add invoice lines to *cn*, allocating bill and line discounts proportionally."""
        from app.models.payments import CreditNoteItem

        line_items = invoice.items.all() if hasattr(invoice.items, "all") else list(invoice.items or [])
        goods_total, expenses_total = cls._invoice_other_totals(invoice)

        item_nets: Dict[int, Decimal] = {}
        items_net = Decimal("0")
        for item in line_items:
            net = Decimal(str(item.line_net))
            item_nets[item.id] = net
            items_net += net

        combined_net = items_net + goods_total + expenses_total
        bill_discount = Decimal(str(invoice.discount_amount or 0))
        if not bill_discount:
            bill_discount_pct = Decimal(str(invoice.discount_percent or 0))
            if bill_discount_pct and combined_net:
                bill_discount = combined_net * (bill_discount_pct / 100)

        keep_ratio = Decimal("1")
        if bill_discount and combined_net:
            keep_ratio = Decimal("1") - (bill_discount / combined_net)

        records: List[Dict[str, Any]] = []
        for pos, item in enumerate(sorted(line_items, key=lambda x: getattr(x, "position", 0))):
            if credit_quantities is not None and item.id not in credit_quantities:
                continue
            if full_credit and not item.quantity:
                continue  # nothing was billed on this line

            original_qty = Decimal(str(item.quantity or 1))
            qty = original_qty
            if credit_quantities is not None:
                qty = credit_quantities[item.id] or original_qty

            item_net = item_nets[item.id]
            gross = qty * Decimal(str(item.unit_price or 0))
            preserve_copy = (
                not item.quantity
                or item_net <= 0
                or (not full_credit and not bill_discount and qty == Decimal(str(item.quantity)))
            )

            record: Dict[str, Any] = {
                "item": item,
                "qty": qty,
                "gross": gross,
                "preserve_copy": preserve_copy,
                "raw_net": None,
                "net": None,
            }
            if not preserve_copy:
                raw_net = (item_net * qty / Decimal(str(item.quantity))) * keep_ratio
                record["raw_net"] = raw_net
                record["net"] = raw_net.quantize(Decimal("0.01"), rounding=ROUND_HALF_UP)
            records.append(record)

        if full_credit:
            recomputed = [record for record in records if not record["preserve_copy"]]
            if recomputed:
                target = sum((record["raw_net"] for record in recomputed), Decimal("0")).quantize(
                    Decimal("0.01"), rounding=ROUND_HALF_UP
                )
                if len(recomputed) == len(records) and not goods_total and not expenses_total:
                    # Follow the cent the bill itself was stored with.
                    stored = Decimal(str(invoice.subtotal or 0)).quantize(Decimal("0.01"), rounding=ROUND_HALF_UP)
                    if abs(stored - target) <= Decimal("0.01"):
                        target = stored
                remainder = target - sum((record["net"] for record in recomputed), Decimal("0"))
                if remainder:
                    largest = max(recomputed, key=lambda record: record["raw_net"])
                    largest["net"] += remainder

        for pos, record in enumerate(records):
            item = record["item"]
            if record["preserve_copy"]:
                discount_percent = item.discount_percent
                discount_amount = item.discount_amount
            else:
                discount_percent = Decimal("0")
                discount_amount = record["gross"] - record["net"]
            cni = CreditNoteItem(
                credit_note_id=cn.id,
                description=item.description,
                quantity=record["qty"],
                unit_price=Decimal(str(item.unit_price or 0)),
                tax_rate=item.tax_rate,
                tax2_applies=bool(getattr(item, "tax2_applies", True)),
                vat_category=item.vat_category,
                discount_percent=discount_percent,
                discount_amount=discount_amount,
                position=pos,
                invoice_item_id=item.id,
            )
            db.session.add(cni)

    # ------------------------------------------------------------------
    # Public API
    # ------------------------------------------------------------------

    @classmethod
    def create_full_credit(
        cls, invoice: Any, user_id: int, reason: Optional[str] = None, auto_issue: bool = True
    ) -> Any:
        """Create a full credit note for *invoice* covering all line items.

        When *auto_issue* is True (default) the credit note is immediately issued and
        the invoice status is set to 'cancelled' because the credit covers the full amount.
        """
        cn = cls._make_credit_note(invoice, user_id, reason)
        db.session.add(cn)
        db.session.flush()  # get cn.id

        cls._add_credit_note_lines(cn, invoice, full_credit=True)
        db.session.flush()

        cn.calculate_totals()
        goods_total, expenses_total = cls._invoice_other_totals(invoice)
        if (
            not goods_total
            and not expenses_total
            and invoice.subtotal is not None
            and cn.subtotal == invoice.subtotal
        ):
            cn.subtotal = invoice.subtotal
            cn.tax_amount = invoice.tax_amount
            cn.tax2_amount = invoice.tax2_amount
            cn.total_amount = invoice.total_amount
            cn.amount = cn.total_amount

        if auto_issue:
            cls.issue_credit_note(cn)
            # Full credit → cancel the invoice
            if hasattr(invoice, "status"):
                from app.services import InvoiceService

                # Full credit cancels even when the invoice is paid (map would otherwise block it).
                InvoiceService().transition_status(invoice, "cancelled", actor_id=user_id, force=True)

        db.session.commit()
        cls._emit_created(cn)
        return cn

    @classmethod
    def create_partial_credit(
        cls,
        invoice: Any,
        user_id: int,
        item_specs: List[Dict[str, Any]],
        reason: Optional[str] = None,
        auto_issue: bool = False,
    ) -> Any:
        """Create a partial credit note for selected lines.

        *item_specs* is a list of dicts with keys:
          - ``invoice_item_id`` (int): source line item id
          - ``quantity`` (Decimal|float|str): quantity to credit (defaults to full line qty)
        """
        cn = cls._make_credit_note(invoice, user_id, reason)
        db.session.add(cn)
        db.session.flush()

        spec_map: Dict[int, Decimal] = {}
        for spec in item_specs:
            iid = int(spec["invoice_item_id"])
            qty = Decimal(str(spec.get("quantity", 0)))
            spec_map[iid] = qty

        cls._add_credit_note_lines(cn, invoice, spec_map)
        db.session.flush()
        cn.calculate_totals()

        if auto_issue:
            cls.issue_credit_note(cn)

        db.session.commit()
        cls._emit_created(cn)
        return cn

    @classmethod
    def create_amount_credit(
        cls,
        invoice: Any,
        user_id: int,
        amount: Any,
        reason: Optional[str] = None,
        description: Optional[str] = None,
        auto_issue: bool = False,
    ) -> Any:
        """Create a free-form single-line credit note for a given *amount*."""
        from app.models.payments import CreditNoteItem

        cn = cls._make_credit_note(invoice, user_id, reason)
        # Free-form amount is the total credit against outstanding (tax included /
        # no extra VAT layer), so keep tax_rate at 0 for this mode.
        cn.amount = Decimal(str(amount))
        cn.tax_rate = Decimal("0")
        cn.tax2_rate = None
        cn.tax2_compound = False
        cn.tax2_amount = Decimal("0")
        db.session.add(cn)
        db.session.flush()

        cni = CreditNoteItem(
            credit_note_id=cn.id,
            description=description or reason or "Credit",
            quantity=Decimal("1"),
            unit_price=Decimal(str(amount)),
            tax_rate=Decimal("0"),
            vat_category=cn.vat_category,
            position=0,
        )
        db.session.add(cni)
        db.session.flush()

        cn.calculate_totals()

        if auto_issue:
            cls.issue_credit_note(cn)

        db.session.commit()
        cls._emit_created(cn)
        return cn

    @staticmethod
    def _emit_created(cn: Any) -> None:
        try:
            from app.constants import WebhookEvent
            from app.utils.invoice_events import emit_credit_note_event

            emit_credit_note_event(WebhookEvent.CREDIT_NOTE_CREATED.value, cn)
        except Exception:
            pass

    @staticmethod
    def issue_credit_note(cn: Any) -> None:
        """Mark a credit note as issued and set issue_date if not already set."""
        cn.status = "issued"
        if not cn.issue_date:
            cn.issue_date = date.today()

    @staticmethod
    def recalculate_invoice_outstanding(invoice: Any) -> None:
        """Recompute invoice outstanding_amount (triggers existing property; nothing to store)."""
        # The outstanding_amount property on Invoice already sums credits dynamically.
        # This is a no-op hook for callers that want explicit recalculation semantics.
        _ = invoice.outstanding_amount

    @staticmethod
    def get_credits_for_invoice(invoice_id: int) -> List[Any]:
        from app.models.payments import CreditNote

        return CreditNote.query.filter_by(invoice_id=invoice_id).order_by(CreditNote.created_at.desc()).all()
