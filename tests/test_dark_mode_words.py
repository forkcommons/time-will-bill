"""Words in the brand or accent color must be readable in dark mode (WCAG AA, contrast 4.5)."""

import re
from pathlib import Path
from types import SimpleNamespace

import pytest

from app.services.theme_service import ACCENT_PRESETS, BUILT_IN_THEMES, ThemeService, _luminance

ROOT = Path(__file__).resolve().parents[1]
DARK_GROUNDS = ("#0b1220", "#0f172a", "#1f2937", "#374151")


def _contrast(a, b):
    high, low = sorted((_luminance(a), _luminance(b)), reverse=True)
    return (high + 0.05) / (low + 0.05)


def _token(block, name):
    css = (ROOT / "app/static/src/input.css").read_text(encoding="utf-8")
    body = re.search(r"\n  %s \{(.*?)\n  \}" % re.escape(block), css, re.S).group(1)
    return "#%02x%02x%02x" % tuple(int(n) for n in re.search(name + r": (\d+) (\d+) (\d+);", body).groups())


@pytest.mark.parametrize("name", ["--brand-text-rgb", "--brand-text-hover-rgb"])
def test_brand_words_are_readable(name):
    for ground in DARK_GROUNDS:
        assert _contrast(_token(".dark", name), ground) >= 4.5
    assert _contrast(_token(":root", name), "#ffffff") >= 4.5


@pytest.mark.parametrize(
    "theme,accent",
    [(name, None) for name in BUILT_IN_THEMES if name != "default"]
    + [("default", color) for color in (*ACCENT_PRESETS, "#000000")],
)
def test_accent_words_are_readable_in_dark_mode(theme, accent):
    user = SimpleNamespace(is_authenticated=True, theme_name=theme, theme_accent_color=accent)
    css = ThemeService().get_theme_css_vars(user)
    assert ".dark .text-primary { color: var(--color-accent-on-dark) !important; }" in css
    color = re.search(r"--color-accent-on-dark: (#[0-9a-f]{6});", css, re.I).group(1)
    for ground in DARK_GROUNDS:
        assert _contrast(color, ground) >= 4.5
