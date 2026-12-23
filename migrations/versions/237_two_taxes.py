"""Add four-decimal tax rates and a second bill tax.

Revision ID: 237_two_taxes
Revises: 236_user_cost_rates
Create Date: 2026-12-23
"""

import sqlalchemy as sa
from alembic import op
from sqlalchemy import inspect

revision = "237_two_taxes"
down_revision = "236_user_cost_rates"
branch_labels = None
depends_on = None

RATE_COLUMNS = {
    "invoices": "tax_rate",
    "invoice_items": "tax_rate",
    "quotes": "tax_rate",
    "quote_templates": "default_tax_rate",
    "recurring_invoices": "tax_rate",
    "credit_notes": "tax_rate",
    "credit_note_items": "tax_rate",
    "expenses": "tax_rate",
    "expense_categories": "default_tax_rate",
    "billing_entities": "default_tax_rate",
}

NEW_COLUMNS = {
    "invoices": [
        sa.Column("tax2_rate", sa.Numeric(7, 4), nullable=True),
        sa.Column("tax2_compound", sa.Boolean(), nullable=False, server_default=sa.false()),
        sa.Column("tax2_amount", sa.Numeric(10, 2), nullable=False, server_default="0"),
    ],
    "invoice_items": [
        sa.Column("tax2_applies", sa.Boolean(), nullable=False, server_default=sa.true()),
    ],
    "recurring_invoices": [
        sa.Column("tax2_rate", sa.Numeric(7, 4), nullable=True),
        sa.Column("tax2_compound", sa.Boolean(), nullable=False, server_default=sa.false()),
    ],
    "credit_notes": [
        sa.Column("tax2_rate", sa.Numeric(7, 4), nullable=True),
        sa.Column("tax2_compound", sa.Boolean(), nullable=False, server_default=sa.false()),
        sa.Column("tax2_amount", sa.Numeric(10, 2), nullable=True, server_default="0"),
    ],
    "credit_note_items": [
        sa.Column("tax2_applies", sa.Boolean(), nullable=False, server_default=sa.true()),
    ],
}


def _has_table(inspector, table_name: str) -> bool:
    try:
        return table_name in inspector.get_table_names()
    except Exception:
        return False


def _columns(inspector, table_name: str) -> dict:
    try:
        return {column["name"]: column for column in inspector.get_columns(table_name)}
    except Exception:
        return {}


def _needs_widening(column: dict) -> bool:
    column_type = column.get("type")
    precision = getattr(column_type, "precision", None)
    scale = getattr(column_type, "scale", None)
    return precision is None or scale is None or precision < 7 or scale < 4


def upgrade():
    bind = op.get_bind()
    for table_name, rate_column in RATE_COLUMNS.items():
        inspector = inspect(bind)
        if not _has_table(inspector, table_name):
            continue
        columns = _columns(inspector, table_name)
        rate = columns.get(rate_column)
        additions = [column for column in NEW_COLUMNS.get(table_name, []) if column.name not in columns]
        if (rate is None or not _needs_widening(rate)) and not additions:
            continue
        with op.batch_alter_table(table_name, schema=None) as batch_op:
            if rate is not None and _needs_widening(rate):
                batch_op.alter_column(
                    rate_column,
                    existing_type=rate["type"],
                    type_=sa.Numeric(7, 4),
                    existing_nullable=rate.get("nullable", True),
                )
            for column in additions:
                batch_op.add_column(column.copy())


def downgrade():
    bind = op.get_bind()
    for table_name, rate_column in RATE_COLUMNS.items():
        inspector = inspect(bind)
        if not _has_table(inspector, table_name):
            continue
        columns = _columns(inspector, table_name)
        if rate_column in columns:
            op.execute(sa.text(f'UPDATE "{table_name}" SET "{rate_column}" = ROUND("{rate_column}", 2)'))
        drops = [column.name for column in NEW_COLUMNS.get(table_name, []) if column.name in columns]
        rate = columns.get(rate_column)
        if rate is not None and _needs_widening(rate):
            continue
        with op.batch_alter_table(table_name, schema=None) as batch_op:
            if rate is not None:
                batch_op.alter_column(
                    rate_column,
                    existing_type=rate["type"],
                    type_=sa.Numeric(5, 2),
                    existing_nullable=rate.get("nullable", True),
                )
            for column_name in drops:
                batch_op.drop_column(column_name)
