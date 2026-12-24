"""Remove example texts from the company settings, and give untouched PDF designs the new layout.

A new database had texts such as "Your Company Address" in the settings. They were printed on bills.
The first standard design printed a company address of two lines on top of "Bill To". A design that
somebody changed is left as it is. The standard design of a quote said "INVOICE" and had no lines.

Revision ID: 240_office_defaults
Revises: 239_pdf_credit_line
Create Date: 2026-12-23
"""

import json

import sqlalchemy as sa
from alembic import op
from sqlalchemy import inspect

revision = "240_office_defaults"
down_revision = "239_pdf_credit_line"
branch_labels = None
depends_on = None

EXAMPLES = {
    "company_address": "Your Company Address",
    "company_email": "info@yourcompany.com",
    "company_phone": "+1 (555) 123-4567",
    "company_website": "www.yourcompany.com",
}


def _columns(table):
    inspector = inspect(op.get_bind())
    if table not in inspector.get_table_names():
        return set()
    return {column["name"] for column in inspector.get_columns(table)}


def upgrade():
    bind = op.get_bind()
    columns = _columns("settings")
    for column, example in EXAMPLES.items():
        if column in columns:
            bind.execute(sa.text(f"UPDATE settings SET {column} = '' WHERE {column} = :example"), {"example": example})

    from app.utils.pdf_template_schema import get_default_quote_template, get_default_template

    for table, new_layout in (
        ("invoice_pdf_templates", get_default_template),
        ("quote_pdf_templates", get_default_quote_template),
    ):
        if not {"id", "page_size", "template_json"} <= _columns(table):
            continue
        for row in bind.execute(sa.text(f"SELECT id, page_size, template_json FROM {table}")).fetchall():
            try:
                unchanged = json.loads(row.template_json) == get_default_template(row.page_size, first_layout=True)
            except (TypeError, ValueError, KeyError):
                continue
            if unchanged:
                bind.execute(
                    sa.text(f"UPDATE {table} SET template_json = :design WHERE id = :id"),
                    {"design": json.dumps(new_layout(row.page_size)), "id": row.id},
                )


def downgrade():
    """The example texts and the first layout were faults. Nothing to put back."""
