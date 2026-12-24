from decimal import Decimal, InvalidOperation, ROUND_HALF_UP

from sqlalchemy import Numeric, TypeDecorator

FOUR_PLACES = Decimal("0.0001")
CENT = Decimal("0.01")


class TaxRateType(TypeDecorator):
    """Store tax rates at four places, but return readable decimals."""

    impl = Numeric(7, 4)
    cache_ok = True

    def process_result_value(self, value, dialect):
        if value is None:
            return None
        number = value if isinstance(value, Decimal) else Decimal(str(value))
        two_places = number.quantize(CENT, rounding=ROUND_HALF_UP)
        if number == two_places:
            return two_places
        return number.normalize()


def parse_tax_rate(value) -> Decimal:
    """Parse a tax percentage to four decimal places, rounding half up."""
    if value is None or (isinstance(value, str) and not value.strip()):
        raise ValueError("Tax rate must be a number")
    text = value.strip() if isinstance(value, str) else str(value)
    if "," in text:
        if "." in text or text.count(",") != 1:
            raise ValueError("Tax rate must be a number")
        text = text.replace(",", ".")
    try:
        rate = Decimal(text)
    except (InvalidOperation, ValueError, TypeError):
        raise ValueError("Tax rate must be a number") from None
    if not rate.is_finite():
        raise ValueError("Tax rate must be a number")
    if rate < 0 or rate > 100:
        raise ValueError("Tax rate must be between 0 and 100")
    return rate.quantize(FOUR_PLACES, rounding=ROUND_HALF_UP)


def parse_tax_bool(value, field_name: str = "value") -> bool:
    """Read a JSON boolean or the strings/numbers true, false, 1 and 0."""
    if isinstance(value, bool):
        return value
    if isinstance(value, str):
        text = value.strip().lower()
        if text in ("true", "1"):
            return True
        if text in ("false", "0"):
            return False
    elif type(value) is int and value in (0, 1):
        return bool(value)
    raise ValueError(f"{field_name} must be true, false, 1, or 0")


def format_tax_rate(rate) -> str:
    """Format a tax percentage without unnecessary trailing zeros."""
    if rate is None:
        return ""
    try:
        value = Decimal(str(rate))
    except (InvalidOperation, ValueError, TypeError):
        return str(rate)
    if not value.is_finite():
        return str(rate)
    text = format(value.quantize(FOUR_PLACES, rounding=ROUND_HALF_UP), "f")
    return text.rstrip("0").rstrip(".") or "0"


def merge_tax_lines(tax_lines):
    """One row per kind and rate: two VAT categories with the same rate print as one row."""
    rows = {}
    for line in tax_lines:
        row = rows.setdefault(
            (line["kind"], line["rate"]),
            {
                "kind": line["kind"],
                "rate": line["rate"],
                "compound": bool(line.get("compound")),
                "amount": Decimal("0.00"),
            },
        )
        row["amount"] += Decimal(str(line["amount"] or 0))
    return list(rows.values())


def invoice_tax_rows(invoice):
    """Printed tax rows of an invoice, or of a preview object that has only a rate and an amount."""
    source = getattr(invoice, "tax_lines", None)
    lines = source() if callable(source) else source
    if not lines:
        rate = Decimal(str(getattr(invoice, "tax_rate", None) or 0))
        amount = Decimal(str(getattr(invoice, "tax_amount", None) or 0))
        lines = [{"kind": "first", "rate": rate, "amount": amount}]
    return merge_tax_lines(lines)


#: Money of countries where people say "tax", not "VAT", on a bill.
TAX_WORD_CURRENCIES = ("USD", "CAD", "AUD", "NZD")


def tax_word(currency_code):
    """The word for the tax on a bill in this currency."""
    from flask_babel import gettext as _

    return _("Tax") if (currency_code or "").upper() in TAX_WORD_CURRENCIES else _("VAT")


def uses_vat(currency_code):
    """Whether bills in this currency can need a VAT category (S, Z, AE ...)."""
    return (currency_code or "").upper() not in TAX_WORD_CURRENCIES


def paper_for(currency_code):
    """Paper that offices with this money use."""
    return "Letter" if (currency_code or "").upper() in ("USD", "CAD") else "A4"
