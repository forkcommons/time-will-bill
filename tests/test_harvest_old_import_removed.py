"""The legacy in-app Harvest import is retired in favor of harvest-fetch and harvest-load."""

import pytest

from app import db
from app.models import DataImport

pytestmark = [pytest.mark.integration]


def test_harvest_import_route_returns_gone_without_creating_a_row(authenticated_client, app, user, monkeypatch):
    def _fail_harvest_call(*args, **kwargs):
        raise AssertionError("The old Harvest import must not contact Harvest")

    monkeypatch.setattr("app.utils.data_import.requests.get", _fail_harvest_call)

    with app.app_context():
        assert DataImport.query.count() == 0

    response = authenticated_client.post(
        "/api/import/harvest",
        json={
            "account_id": "12345",
            "api_token": "secret-token",
            "start_date": "2024-01-01",
            "end_date": "2024-12-31",
        },
    )

    assert response.status_code == 410
    payload = response.get_json()
    assert "error" in payload
    assert "moved in" in payload["error"]
    assert "harvest-fetch" in payload["error"]
    assert "harvest-load" in payload["error"]

    with app.app_context():
        assert DataImport.query.count() == 0


def test_harvest_import_route_keeps_login_check(client, app):
    with app.app_context():
        assert DataImport.query.count() == 0

    response = client.post(
        "/api/import/harvest",
        json={"account_id": "12345", "api_token": "secret-token"},
    )

    assert response.status_code in (302, 401)
    assert response.status_code != 410

    with app.app_context():
        assert DataImport.query.count() == 0


def test_import_export_page_shows_command_sentence_without_harvest_token_field(authenticated_client):
    response = authenticated_client.get("/import-export")

    assert response.status_code == 200
    html = response.get_data(as_text=True)
    assert "Bring your clients, projects, hours and invoices over from Harvest, step by step." in html
    assert 'id="harvest-modal"' not in html
    assert 'id="harvest-form"' not in html
    assert 'name="account_id"' not in html
    assert "showHarvestImportForm" not in html
    assert "hideHarvestImportForm" not in html
    assert "submitHarvestImport" not in html
    # Toggl and CSV import controls remain available.
    assert 'id="toggl-modal"' in html
    assert 'id="csv-file"' in html
    assert 'id="csv-clients-file"' in html


def test_old_harvest_rows_still_show_in_import_history(authenticated_client, app, user):
    with app.app_context():
        legacy_import = DataImport(
            user_id=user.id,
            import_type="harvest",
            source_file="Harvest Account 12345",
        )
        db.session.add(legacy_import)
        legacy_import.start_processing()
        legacy_import.update_progress(3, 3, 0)
        legacy_import.complete()
        legacy_id = legacy_import.id

    response = authenticated_client.get("/api/import/history")

    assert response.status_code == 200
    imports = response.get_json()["imports"]
    assert len(imports) == 1
    assert imports[0]["id"] == legacy_id
    assert imports[0]["import_type"] == "harvest"
    assert imports[0]["source_file"] == "Harvest Account 12345"
    assert imports[0]["status"] == "completed"


def test_import_history_list_can_render_harvest_type(authenticated_client):
    response = authenticated_client.get("/import-export")

    assert response.status_code == 200
    html = response.get_data(as_text=True)
    assert "loadImportHistory" in html
    assert "imp.import_type.toUpperCase()" in html
