"""Add person cost rates and saved entry cost rates.

Revision ID: 236_user_cost_rates
Revises: 235_task_hourly_rate
Create Date: 2026-12-23
"""

import sqlalchemy as sa
from alembic import op
from sqlalchemy import inspect

revision = "236_user_cost_rates"
down_revision = "235_task_hourly_rate"
branch_labels = None
depends_on = None

ENTRY_TABLE = "time_entries"
ENTRY_COLUMN = "cost_rate"
RATE_TABLE = "user_cost_rates"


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
    if _has_table(inspector, ENTRY_TABLE) and not _has_column(inspector, ENTRY_TABLE, ENTRY_COLUMN):
        with op.batch_alter_table(ENTRY_TABLE, schema=None) as batch_op:
            batch_op.add_column(sa.Column(ENTRY_COLUMN, sa.Numeric(12, 4), nullable=True))
    inspector = inspect(bind)
    if not _has_table(inspector, RATE_TABLE):
        op.create_table(
            RATE_TABLE,
            sa.Column("id", sa.Integer(), primary_key=True),
            sa.Column("user_id", sa.Integer(), sa.ForeignKey("users.id", ondelete="CASCADE"), nullable=False),
            sa.Column("cost_rate", sa.Numeric(12, 4), nullable=False),
            sa.Column("start_date", sa.Date(), nullable=True),
            sa.Column("created_at", sa.DateTime(), nullable=False),
            sa.Column("updated_at", sa.DateTime(), nullable=False),
            sa.UniqueConstraint("user_id", "start_date", name="ux_user_cost_rate_user_start"),
        )
        op.create_index("ix_user_cost_rates_user_id", RATE_TABLE, ["user_id"])
        op.create_index("ix_user_cost_rate_user_start", RATE_TABLE, ["user_id", "start_date"])
        op.create_index(
            "ux_user_cost_rate_user_undated",
            RATE_TABLE,
            ["user_id"],
            unique=True,
            sqlite_where=sa.text("start_date IS NULL"),
            postgresql_where=sa.text("start_date IS NULL"),
        )


def downgrade():
    bind = op.get_bind()
    inspector = inspect(bind)
    if _has_table(inspector, RATE_TABLE):
        op.drop_table(RATE_TABLE)
    inspector = inspect(bind)
    if _has_table(inspector, ENTRY_TABLE) and _has_column(inspector, ENTRY_TABLE, ENTRY_COLUMN):
        with op.batch_alter_table(ENTRY_TABLE, schema=None) as batch_op:
            batch_op.drop_column(ENTRY_COLUMN)
