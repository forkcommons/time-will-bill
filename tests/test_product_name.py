"""The product name, the credit to the original author, and the hidden money prompts."""

import pathlib
import re

import pytest

ROOT = pathlib.Path(__file__).resolve().parent.parent


def test_about_page_has_the_name_and_the_credit(admin_authenticated_client):
    page = admin_authenticated_client.get("/about").get_data(as_text=True)
    assert "Time Will Bill" in page
    assert "Dries Peeters" in page
    assert "GPL-3.0" in page
    assert "https://github.com/drytrix/TimeTracker" in page


@pytest.mark.parametrize("path", ["/about", "/help", "/reports", "/settings", "/dashboard", "/admin/settings"])
def test_pages_do_not_ask_for_money(admin_authenticated_client, path):
    response = admin_authenticated_client.get(path, follow_redirects=True)
    page = response.get_data(as_text=True)
    assert response.status_code == 200
    for text in ("Become a Supporter", "buymeacoffee", 'class="js-open-support-modal', "Support TimeTracker", "Enjoying TimeTracker"):
        assert text not in page, text


@pytest.mark.parametrize("path", ["/donate", "/settings/license"])
def test_money_pages_go_to_about(admin_authenticated_client, path):
    response = admin_authenticated_client.get(path)
    assert response.status_code == 302
    assert response.location.endswith("/about")


def test_login_page_has_the_new_name_only(client):
    page = client.get("/login").get_data(as_text=True)
    assert "Time Will Bill" in page
    assert not re.search(r"(?<![\w./])TimeTracker(?![\w.])", page)


def test_translations_follow_the_new_name():
    """A text in the code and its translation key must have the same name in it."""
    from babel.messages.pofile import read_po

    for po in (ROOT / "translations").glob("*/LC_MESSAGES/messages.po"):
        with po.open("rb") as handle:
            catalog = read_po(handle)
        assert "Help improve Time Will Bill" in catalog, po
        assert "Help improve TimeTracker" not in catalog, po


def test_dashboard_has_no_empty_support_box(admin_authenticated_client):
    page = admin_authenticated_client.get("/dashboard").get_data(as_text=True)
    assert 'gs-id="workday"' in page
    assert 'gs-id="support"' not in page
