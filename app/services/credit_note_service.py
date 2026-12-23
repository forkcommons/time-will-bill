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
    def _billed_lines(invoice: Any) -> List[Dict[str, Any]]:
        """Everything the bill charges, in print order: lines, then extra goods, then expenses.

        Goods and expenses use the bill's own tax rate, as in ``Invoice._tax_source``.
        """
        lines = [
            {
                "item_id": item.id,
                "description": item.description,
                "quantity": Decimal(str(item.quantity or 0)),
                "unit_price": Decimal(str(item.unit_price or 0)),
                "net": Decimal(str(item.line_net)),
                "tax_rate": item.tax_rate,
                "tax2_applies": bool(getattr(item, "tax2_applies", True)),
                "vat_category": item.vat_category,
            }
            for item in sorted(invoice.items, key=lambda x: (x.position or 0, x.id))
        ]
        others = [
            (good.name, good.quantity, good.unit_price, good.total_amount)
            for good in sorted(invoice.extra_goods, key=lambda x: x.id)
        ] + [
            (expense.title, 1, expense.total_amount, expense.total_amount)
            for expense in sorted(invoice.expenses, key=lambda x: x.id)
        ]
        for description, quantity, unit_price, net in others:
            lines.append(
                {
                    "item_id": None,
                    "description": description,
                    "quantity": Decimal(str(quantity or 0)),
                    "unit_price": Decimal(str(unit_price or 0)),
                    "net": Decimal(str(net or 0)),
                    "tax_rate": None,
                    "tax2_applies": True,
                    "vat_category": None,
                }
            )
        return lines

    @classmethod
    def _add_credit_note_lines(
        cls, cn: Any, invoice: Any, credit_quantities: Optional[Dict[int, Decimal]] = None
    ) -> None:
        """Credit the whole bill, or only the bill lines in *credit_quantities* (item id -> quantity).

        Each credited line carries its share of the line discount and of the bill discount.
        """
        from app.models.payments import CreditNoteItem

        cent = Decimal("0.01")
        lines = cls._billed_lines(invoice)
        combined_net = sum((line["net"] for line in lines), Decimal("0"))
        bill_discount = Decimal(str(invoice.discount_amount or 0))
        if not bill_discount:
            bill_discount = combined_net * Decimal(str(invoice.discount_percent or 0)) / 100
        keep_ratio = Decimal("1") - bill_discount / combined_net if combined_net else Decimal("1")

        if credit_quantities is not None:
            lines = [line for line in lines if line["item_id"] in credit_quantities]
        for line in lines:
            raw = line["net"] * keep_ratio
            if credit_quantities is not None and line["quantity"]:
                wanted = credit_quantities[line["item_id"]] or line["quantity"]
                raw = raw * wanted / line["quantity"]
                line["quantity"] = wanted
            line["raw"] = raw
            line["credit"] = raw.quantize(cent, rounding=ROUND_HALF_UP)

        if credit_quantities is None and lines:
            # The lines must add up to the bill. The largest line takes the odd cent.
            target = (combined_net - bill_discount).quantize(cent, rounding=ROUND_HALF_UP)
            stored = Decimal(str(invoice.subtotal or 0)).quantize(cent, rounding=ROUND_HALF_UP)
            if abs(stored - target) <= cent:
                target = stored
            largest = max(lines, key=lambda line: abs(line["raw"]))
            largest["credit"] += target - sum((line["credit"] for line in lines), Decimal("0"))

        for pos, line in enumerate(lines):
            gross = (line["quantity"] * line["unit_price"]).quantize(cent, rounding=ROUND_HALF_UP)
            item = CreditNoteItem(
                credit_note_id=cn.id,
                description=line["description"],
                quantity=line["quantity"],
                unit_price=line["unit_price"],
                tax_rate=line["tax_rate"],
                tax2_applies=line["tax2_applies"],
                vat_category=line["vat_category"],
                discount_amount=gross - line["credit"],
                position=pos,
                invoice_item_id=line["item_id"],
            )
            item.total_amount = line["credit"]
            db.session.add(item)

    # ------------------------------------------------------------------
    # Public API
    # ------------------------------------------------------------------

    @classmethod
    def create_full_credit(
        cls, invoice: Any, user_id: int, reason: Optional[str] = None, auto_issue: bool = True
    ) -> Any:
        """Create a full credit note for *invoice* covering its lines, extra goods and expenses.

        When *auto_issue* is True (default) the credit note is immediately issued and
        the invoice status is set to 'cancelled' because the credit covers the full amount.
        """
        cn = cls._make_credit_note(invoice, user_id, reason)
        db.session.add(cn)
        db.session.flush()  # get cn.id

        cls._add_credit_note_lines(cn, invoice)
        db.session.flush()

        cn.calculate_totals()
        if invoice.subtotal is not None and cn.subtotal == invoice.subtotal:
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
