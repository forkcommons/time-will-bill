"""Setting for the small "Generated with Time Will Bill" line at the bottom of PDFs (default off).

Revision ID: 239_pdf_credit_line
Revises: 238_project_fees
Create Date: 2026-12-23
"""

import sqlalchemy as sa
from alembic import op
from sqlalchemy import inspect

revision = "239_pdf_credit_line"
down_revision = "238_project_fees"
branch_labels = None
depends_on = None

TABLE = "settings"
COLUMN = "pdf_credit_line"


def _columns():
    inspector = inspect(op.get_bind())
    if TABLE not in inspector.get_table_names():
        return None
    return {column["name"] for column in inspector.get_columns(TABLE)}


def upgrade():
    columns = _columns()
    if columns is not None and COLUMN not in columns:
        op.add_column(TABLE, sa.Column(COLUMN, sa.Boolean(), nullable=False, server_default=sa.false()))


def downgrade():
    columns = _columns()
    if columns is not None and COLUMN in columns:
        with op.batch_alter_table(TABLE, schema=None) as batch_op:
            batch_op.drop_column(COLUMN)
