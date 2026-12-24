"""The money of the office, for forms and pages that have no money of their own yet."""

COMMON_CURRENCIES = ("USD", "EUR", "GBP", "CHF", "CAD", "AUD")


def office_currency() -> str:
    from app.models import Settings

    return (getattr(Settings.get_settings(), "currency", None) or "EUR").upper()


def currency_choices(current=None) -> list:
    """The office's own money first, then common ones, and always the one that is saved."""
    return list(dict.fromkeys([office_currency(), *COMMON_CURRENCIES, *([current.upper()] if current else [])]))
