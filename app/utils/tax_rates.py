from decimal import Decimal, InvalidOperation, ROUND_HALF_UP

FOUR_PLACES = Decimal("0.0001")
CENT = Decimal("0.01")


def parse_tax_rate(value) -> Decimal:
    """Parse a tax percentage to four decimal places, rounding half up."""
    if value is None or (isinstance(value, str) and not value.strip()):
        raise ValueError("Tax rate must be a number")
    text = value.strip() if isinstance(value, str) else str(value)
    try:
        rate = Decimal(text)
    except (InvalidOperation, ValueError, TypeError):
        raise ValueError("Tax rate must be a number") from None
    if not rate.is_finite():
        raise ValueError("Tax rate must be a number")
    if rate < 0 or rate > 100:
        raise ValueError("Tax rate must be between 0 and 100")
    return rate.quantize(FOUR_PLACES, rounding=ROUND_HALF_UP)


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
