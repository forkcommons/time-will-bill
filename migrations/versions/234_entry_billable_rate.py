"""Add the saved billable rate to time entries.

Revision ID: 234_entry_billable_rate
Revises: 233_harvest_import_map
Create Date: 2026-12-22
"""

import sqlalchemy as sa
from alembic import op
from sqlalchemy import inspect

revision = "234_entry_billable_rate"
down_revision = "233_harvest_import_map"
branch_labels = None
depends_on = None

TABLE_NAME = "time_entries"
COLUMN_NAME = "billable_rate"


def _has_table(inspector, table_name: str) -> bool:
    try:
        return table_name in inspector.get_table_names()
    except Exception:
        return False


def _has_column(inspector, table_name: str, column_name: str) -> bool:
    try:
        return column_name in {column["name"] for column in inspector.get_columns(table_name)}
    except Exception:
        return False


def upgrade():
    bind = op.get_bind()
    inspector = inspect(bind)
    if not _has_table(inspector, TABLE_NAME) or _has_column(inspector, TABLE_NAME, COLUMN_NAME):
        return
    with op.batch_alter_table(TABLE_NAME, schema=None) as batch_op:
        batch_op.add_column(sa.Column(COLUMN_NAME, sa.Numeric(12, 4), nullable=True))


def downgrade():
    bind = op.get_bind()
    inspector = inspect(bind)
    if not _has_table(inspector, TABLE_NAME) or not _has_column(inspector, TABLE_NAME, COLUMN_NAME):
        return
    with op.batch_alter_table(TABLE_NAME, schema=None) as batch_op:
        batch_op.drop_column(COLUMN_NAME)
