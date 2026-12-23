"""Fixed fee projects and their fees.

- ``projects.is_fixed_fee``: the project is paid by fees, not by the hour (default false).
- ``project_fees``: a fee on a fixed fee project, billed by one invoice line (``invoice_item_id``) or
  not yet billed (empty). ``invoice_id`` and ``invoice_item_id`` are cleared when the line or bill
  goes; a billed fee cannot be changed or deleted until it is freed.

Revision ID: 238_project_fees
Revises: 237_two_taxes
Create Date: 2026-12-23
"""

import sqlalchemy as sa
from alembic import op
from sqlalchemy import inspect

revision = "238_project_fees"
down_revision = "237_two_taxes"
branch_labels = None
depends_on = None

PROJECT_TABLE = "projects"
PROJECT_COLUMN = "is_fixed_fee"
FEE_TABLE = "project_fees"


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
    if _has_table(inspector, PROJECT_TABLE) and not _has_column(inspector, PROJECT_TABLE, PROJECT_COLUMN):
        # Plain ADD COLUMN: SQLite keeps the projects table, so foreign keys pointing at it stay valid
        op.add_column(
            PROJECT_TABLE,
            sa.Column(PROJECT_COLUMN, sa.Boolean(), nullable=False, server_default=sa.false()),
        )
    inspector = inspect(bind)
    if _has_table(inspector, PROJECT_TABLE) and not _has_table(inspector, FEE_TABLE):
        op.create_table(
            FEE_TABLE,
            sa.Column("id", sa.Integer(), primary_key=True),
            sa.Column("project_id", sa.Integer(), sa.ForeignKey("projects.id", ondelete="CASCADE"), nullable=False),
            sa.Column("name", sa.String(length=200), nullable=False),
            sa.Column("fee_date", sa.Date(), nullable=False),
            sa.Column("amount", sa.Numeric(12, 2), nullable=False),
            sa.Column("invoice_id", sa.Integer(), sa.ForeignKey("invoices.id", ondelete="SET NULL"), nullable=True),
            sa.Column(
                "invoice_item_id",
                sa.Integer(),
                sa.ForeignKey("invoice_items.id", ondelete="SET NULL"),
                nullable=True,
            ),
            sa.Column("created_by", sa.Integer(), sa.ForeignKey("users.id", ondelete="SET NULL"), nullable=True),
            sa.Column("created_at", sa.DateTime(), nullable=False),
            sa.CheckConstraint("amount >= 0", name="ck_project_fees_amount_non_negative"),
        )
        op.create_index("ix_project_fees_project_id", FEE_TABLE, ["project_id"])
        op.create_index("ix_project_fees_fee_date", FEE_TABLE, ["fee_date"])
        op.create_index("ix_project_fees_invoice_id", FEE_TABLE, ["invoice_id"])
        op.create_index("ix_project_fees_invoice_item_id", FEE_TABLE, ["invoice_item_id"])
    # A database built from the old model, not from migrations, still refuses a bill without a project
    if _has_column(inspector, "invoices", "project_id"):
        column = next(c for c in inspector.get_columns("invoices") if c["name"] == "project_id")
        if not column["nullable"]:
            with op.batch_alter_table("invoices", schema=None) as batch_op:
                batch_op.alter_column("project_id", existing_type=sa.Integer(), nullable=True)


def downgrade():
    bind = op.get_bind()
    inspector = inspect(bind)
    if _has_table(inspector, FEE_TABLE):
        op.drop_table(FEE_TABLE)
    inspector = inspect(bind)
    if _has_table(inspector, PROJECT_TABLE) and _has_column(inspector, PROJECT_TABLE, PROJECT_COLUMN):
        with op.batch_alter_table(PROJECT_TABLE, schema=None) as batch_op:
            batch_op.drop_column(PROJECT_COLUMN)
