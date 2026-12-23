from datetime import datetime

import sqlalchemy as sa

from app import db


class UserCostRate(db.Model):
    """A person's hourly cost, effective from a date or from the start."""

    __tablename__ = "user_cost_rates"

    id = db.Column(db.Integer, primary_key=True)
    user_id = db.Column(db.Integer, db.ForeignKey("users.id", ondelete="CASCADE"), nullable=False, index=True)
    cost_rate = db.Column(db.Numeric(12, 4), nullable=False)
    start_date = db.Column(db.Date, nullable=True)
    created_at = db.Column(db.DateTime, default=datetime.utcnow, nullable=False)
    updated_at = db.Column(db.DateTime, default=datetime.utcnow, onupdate=datetime.utcnow, nullable=False)

    __table_args__ = (
        db.UniqueConstraint("user_id", "start_date", name="ux_user_cost_rate_user_start"),
        db.Index("ix_user_cost_rate_user_start", "user_id", "start_date"),
        db.Index(
            "ux_user_cost_rate_user_undated",
            "user_id",
            unique=True,
            sqlite_where=sa.text("start_date IS NULL"),
            postgresql_where=sa.text("start_date IS NULL"),
        ),
    )

    user = db.relationship("User", backref=db.backref("cost_rates", lazy="dynamic", cascade="all, delete-orphan"))

    def __repr__(self):
        return f"<UserCostRate user={self.user_id} rate={self.cost_rate} from={self.start_date}>"
