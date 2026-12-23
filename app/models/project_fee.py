from datetime import datetime

from app import db


class ProjectFee(db.Model):
    """A fixed fee, milestone or monthly amount on a fixed fee project."""

    __tablename__ = "project_fees"
    __table_args__ = (db.CheckConstraint("amount >= 0", name="ck_project_fees_amount_non_negative"),)

    id = db.Column(db.Integer, primary_key=True)
    project_id = db.Column(db.Integer, db.ForeignKey("projects.id", ondelete="CASCADE"), nullable=False, index=True)
    name = db.Column(db.String(200), nullable=False)
    fee_date = db.Column(db.Date, nullable=False, index=True)
    amount = db.Column(db.Numeric(12, 2), nullable=False)
    # Set together when the fee is put on a draft bill line; both empty means not billed
    invoice_id = db.Column(db.Integer, db.ForeignKey("invoices.id", ondelete="SET NULL"), nullable=True, index=True)
    invoice_item_id = db.Column(
        db.Integer, db.ForeignKey("invoice_items.id", ondelete="SET NULL"), nullable=True, index=True
    )
    created_by = db.Column(db.Integer, db.ForeignKey("users.id", ondelete="SET NULL"), nullable=True)
    created_at = db.Column(db.DateTime, default=datetime.utcnow, nullable=False)

    def __repr__(self):
        return f"<ProjectFee {self.name} ({self.amount} on {self.fee_date})>"

    @property
    def is_billed(self) -> bool:
        """A fee is billed once it is on an invoice line, whatever the invoice's status."""
        return self.invoice_item_id is not None
