"""Idempotent mapping between Harvest objects and TimeTracker rows."""

from datetime import datetime

from app import db


class HarvestImportMap(db.Model):
    """One imported Harvest object, keyed by its account and Harvest id."""

    __tablename__ = "harvest_import_map"

    id = db.Column(db.Integer, primary_key=True)
    account_id = db.Column(db.String(40), nullable=False)
    kind = db.Column(db.String(40), nullable=False)
    harvest_id = db.Column(db.String(80), nullable=False)
    local_id = db.Column(db.Integer, nullable=True)
    data = db.Column(db.JSON, nullable=True)
    created_at = db.Column(db.DateTime, default=datetime.utcnow, nullable=False)

    __table_args__ = (
        db.UniqueConstraint(
            "account_id",
            "kind",
            "harvest_id",
            name="uq_harvest_import_map_account_kind_harvest",
        ),
        db.Index("ix_harvest_import_map_kind_local_id", "kind", "local_id"),
    )

    def __repr__(self):
        return f"<HarvestImportMap {self.account_id}:{self.kind}:{self.harvest_id} -> {self.local_id}>"
