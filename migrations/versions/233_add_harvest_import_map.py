"""Add the Harvest move-in mapping table.

Revision ID: 233_harvest_import_map
Revises: 232_client_billable_expand_details
Create Date: 2026-12-22
"""

import sqlalchemy as sa
from alembic import op
from sqlalchemy import inspect

revision = "233_harvest_import_map"
down_revision = "232_client_billable_expand_details"
branch_labels = None
depends_on = None

TABLE_NAME = "harvest_import_map"


def _has_table(inspector, table_name: str) -> bool:
    try:
        return table_name in inspector.get_table_names()
    except Exception:
        return False


def upgrade():
    bind = op.get_bind()
    inspector = inspect(bind)
    if _has_table(inspector, TABLE_NAME):
        return
    op.create_table(
        TABLE_NAME,
        sa.Column("id", sa.Integer(), primary_key=True),
        sa.Column("account_id", sa.String(length=40), nullable=False),
        sa.Column("kind", sa.String(length=40), nullable=False),
        sa.Column("harvest_id", sa.String(length=80), nullable=False),
        sa.Column("local_id", sa.Integer(), nullable=True),
        sa.Column("data", sa.JSON(), nullable=True),
        sa.Column("created_at", sa.DateTime(), nullable=False, server_default=sa.func.now()),
        sa.UniqueConstraint(
            "account_id",
            "kind",
            "harvest_id",
            name="uq_harvest_import_map_account_kind_harvest",
        ),
    )
    op.create_index("ix_harvest_import_map_kind_local_id", TABLE_NAME, ["kind", "local_id"])


def downgrade():
    bind = op.get_bind()
    inspector = inspect(bind)
    if _has_table(inspector, TABLE_NAME):
        op.drop_table(TABLE_NAME)
