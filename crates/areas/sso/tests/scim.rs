//! SCIM 2.0 Users API: bearer token, discovery, users CRUD, filters, patch, last admin safety.

mod common;

use common::*;
use twb_core::serde_json::{Value, json};
use twb_core::testing::{Client, TestApp};

async fn scim_app() -> TestApp {
    let app = app().await;
    set(&app, "scim_enabled", "true").await;
    set_secret(&app, "scim_bearer_token", "scim-secret-token").await;
    app
}

fn scim_client(app: &TestApp, token: &str) -> Client {
    app.anonymous()
        .without_header("x-twb")
        .with_header("authorization", format!("Bearer {token}"))
}

fn is_scim_content_type(reply: &twb_core::testing::Reply) -> bool {
    header(reply, "content-type").starts_with("application/scim+json")
}

#[tokio::test]
async fn scim_discovery_needs_the_bearer_token_and_the_feature_switch() {
    let app = app().await;
    let _admin = app.admin().await;
    // Off by default: the doors are not there.
    let reply = app.anonymous().get("/scim/v2/Users").await;
    assert_eq!(reply.status, 404);

    set(&app, "scim_enabled", "true").await;
    set_secret(&app, "scim_bearer_token", "scim-secret-token").await;
    let anonymous = app.anonymous().without_header("x-twb");

    let reply = anonymous.get("/scim/v2/Users").await;
    assert_eq!(reply.status, 401);
    assert!(is_scim_content_type(&reply));
    assert_eq!(
        reply.json["schemas"][0],
        "urn:ietf:params:scim:api:messages:2.0:Error"
    );
    assert_eq!(reply.json["detail"], "Unauthorized");
    assert_eq!(reply.json["status"], "401");

    let reply = scim_client(&app, "wrong-token").get("/scim/v2/Users").await;
    assert_eq!(reply.status, 401);
    let reply = anonymous
        .with_header("authorization", "Basic abc")
        .get("/scim/v2/Users")
        .await;
    assert_eq!(reply.status, 401);

    let client = scim_client(&app, "scim-secret-token");
    let reply = client.get("/scim/v2/ServiceProviderConfig").await;
    assert!(is_scim_content_type(&reply));
    let config = ok_json(reply, 200).await;
    assert_eq!(config["patch"]["supported"], true);
    assert_eq!(config["filter"]["supported"], true);
    assert_eq!(
        config["authenticationSchemes"][0]["type"],
        "oauthbearertoken"
    );
    let types = ok_json(client.get("/scim/v2/ResourceTypes").await, 200).await;
    assert_eq!(types["totalResults"], 1);
    assert_eq!(types["Resources"][0]["endpoint"], "/scim/v2/Users");
    let schemas = ok_json(client.get("/scim/v2/Schemas").await, 200).await;
    assert_eq!(
        schemas["Resources"][0]["id"],
        "urn:ietf:params:scim:schemas:core:2.0:User"
    );
    let list = ok_json(client.get("/scim/v2/Users").await, 200).await;
    assert_eq!(list["totalResults"], 1); // the admin person made by the test helper
    assert_eq!(
        list["schemas"][0],
        "urn:ietf:params:scim:api:messages:2.0:ListResponse"
    );
}

#[tokio::test]
async fn scim_users_crud_filters_and_patch_work_without_a_csrf_header() {
    let app = scim_app().await;
    let _admin = app.admin().await;
    let client = scim_client(&app, "scim-secret-token");

    // Create: no X-TWB header, as an IdP would send it.
    let reply = client
        .post(
            "/scim/v2/Users",
            json!({
                "schemas": ["urn:ietf:params:scim:schemas:core:2.0:User"],
                "userName": "  SCIMUser1 ",
                "externalId": "ext-123",
                "name": {"formatted": "SCIM User", "givenName": "SCIM", "familyName": "User"},
                "emails": [{"value": "SCIMUser1@Example.test", "type": "work", "primary": true}],
                "active": true,
            }),
        )
        .await;
    assert_eq!(reply.status, 201, "{}", reply.text());
    assert!(is_scim_content_type(&reply));
    let created = reply.json.clone();
    assert_eq!(created["userName"], "scimuser1");
    assert_eq!(created["externalId"], "ext-123");
    assert_eq!(created["name"]["formatted"], "SCIM User");
    assert_eq!(created["name"]["givenName"], "SCIM");
    assert_eq!(created["emails"][0]["value"], "scimuser1@example.test");
    assert_eq!(created["active"], true);
    let uid = json_str(&created, "id");
    assert_eq!(created["meta"]["location"], format!("/scim/v2/Users/{uid}"));

    // Stored as an active SCIM user with the user role.
    let (provider, role, active): (String, String, bool) = app
        .read({
            let uid = uid.clone();
            move |r| {
                Ok(r.query_row(
                    "SELECT auth_provider, role, is_active FROM users WHERE id = ?1",
                    [uid.parse::<i64>().unwrap()],
                    |x| Ok((x.get(0)?, x.get(1)?, x.get(2)?)),
                )?)
            }
        })
        .await;
    assert_eq!(provider, "scim");
    assert_eq!(role, "user");
    assert!(active);

    // Wrong input and duplicate name.
    let reply = client.post("/scim/v2/Users", json!({"emails": []})).await;
    assert_eq!(reply.status, 400);
    assert_eq!(reply.json["detail"], "userName is required");
    let reply = client
        .post("/scim/v2/Users", json!({"userName": "scimuser1"}))
        .await;
    assert_eq!(reply.status, 409);
    assert_eq!(reply.json["detail"], "userName already exists");

    // Get and list with filters and paging.
    let one = ok_json(client.get(&format!("/scim/v2/Users/{uid}")).await, 200).await;
    assert_eq!(one["userName"], "scimuser1");
    let reply = client.get("/scim/v2/Users/99999").await;
    assert_eq!(reply.status, 404);
    assert_eq!(reply.json["detail"], "User not found");
    let reply = client.get("/scim/v2/Users/not-a-number").await;
    assert_eq!(reply.status, 404);
    let reply = client
        .get("/scim/v2/Users?filter=userName%20eq%20%22scimuser1%22")
        .await;
    let filtered = ok_json(reply, 200).await;
    assert_eq!(filtered["totalResults"], 1);
    assert_eq!(filtered["Resources"][0]["userName"], "scimuser1");
    let reply = client
        .get("/scim/v2/Users?filter=externalId%20eq%20%22ext-123%22")
        .await;
    let filtered = ok_json(reply, 200).await;
    assert_eq!(filtered["totalResults"], 1);
    let page = ok_json(client.get("/scim/v2/Users?startIndex=2&count=1").await, 200).await;
    assert_eq!(page["startIndex"], 2);
    assert_eq!(page["itemsPerPage"], 1);
    let none = ok_json(client.get("/scim/v2/Users?count=0").await, 200).await;
    assert_eq!(none["itemsPerPage"], 0);
    assert!(none["Resources"].as_array().unwrap().is_empty());

    // PUT replaces the sent fields.
    let reply = client
        .put(
            &format!("/scim/v2/Users/{uid}"),
            json!({
                "userName": "scimuser2",
                "externalId": "ext-456",
                "name": {"givenName": "New", "familyName": "Name"},
                "emails": [{"value": "new@example.test"}],
                "active": true
            }),
        )
        .await;
    let replaced = ok_json(reply, 200).await;
    assert_eq!(replaced["userName"], "scimuser2");
    assert_eq!(replaced["name"]["formatted"], "New Name");
    assert_eq!(replaced["externalId"], "ext-456");
    assert_eq!(replaced["emails"][0]["value"], "new@example.test");

    // PATCH: active, name parts, emails, and a whole object without a path.
    let reply = client
        .patch(
            &format!("/scim/v2/Users/{uid}"),
            json!({"Operations": [
                {"op": "replace", "path": "name.givenName", "value": "Patched"},
            ]}),
        )
        .await;
    let patched = ok_json(reply, 200).await;
    assert_eq!(patched["name"]["formatted"], "Patched Name");
    let reply = client
        .patch(
            &format!("/scim/v2/Users/{uid}"),
            json!({"operations": [
                {"op": "add", "path": "name.familyName", "value": "Family"},
                {"op": "replace", "path": "emails", "value": [{"value": "Patched@Example.test"}]},
            ]}),
        )
        .await;
    let patched = ok_json(reply, 200).await;
    assert_eq!(patched["name"]["formatted"], "Patched Family");
    assert_eq!(patched["emails"][0]["value"], "patched@example.test");
    let reply = client
        .patch(
            &format!("/scim/v2/Users/{uid}"),
            json!({"Operations": [
                {"op": "replace", "path": "name.formatted", "value": "Whole Name"},
            ]}),
        )
        .await;
    assert_eq!(ok_json(reply, 200).await["name"]["formatted"], "Whole Name");
    let reply = client
        .patch(
            &format!("/scim/v2/Users/{uid}"),
            json!({"Operations": [{"op": "replace", "value": {"active": false}}]}),
        )
        .await;
    let deactivated = ok_json(reply, 200).await;
    assert_eq!(deactivated["active"], false);
    let reply = client
        .patch(
            &format!("/scim/v2/Users/{uid}"),
            json!({"Operations": [{"op": "replace", "path": "active", "value": true}]}),
        )
        .await;
    assert_eq!(ok_json(reply, 200).await["active"], true);

    // DELETE soft-deactivates.
    let reply = client.delete(&format!("/scim/v2/Users/{uid}")).await;
    assert_eq!(reply.status, 204);
    assert!(reply.body.is_empty());
    let gone = ok_json(client.get(&format!("/scim/v2/Users/{uid}")).await, 200).await;
    assert_eq!(gone["active"], false);
    let reply = client.delete("/scim/v2/Users/99999").await;
    assert_eq!(reply.status, 404);

    // Every change is in the events and the audit log.
    let events = app.events().await;
    assert!(events.iter().any(|(name, _)| name == "user.created"));
    assert!(events.iter().any(|(name, _)| name == "user.updated"));
    let logs: i64 = app
        .read(|r| {
            Ok(r.query_row(
                "SELECT count(*) FROM audit_logs WHERE entity_type = 'user' AND change_description LIKE 'SCIM%'",
                [],
                |x| x.get(0),
            )?)
        })
        .await;
    assert!(logs >= 4, "SCIM changes must be logged, found {logs}");
}

#[tokio::test]
async fn scim_refuses_reserved_admin_names_and_deactivating_the_last_admin() {
    let app = scim_app().await;
    let _seed_admin = app.admin().await;
    set(&app, "admin_usernames", "admin").await;
    let client = scim_client(&app, "scim-secret-token");

    let reply = client
        .post("/scim/v2/Users", json!({"userName": "admin"}))
        .await;
    assert_eq!(reply.status, 400);
    assert_eq!(reply.json["detail"], "userName is reserved");

    // A new user cannot claim the reserved name later.
    let created = ok_json(
        client
            .post("/scim/v2/Users", json!({"userName": "ordinary"}))
            .await,
        201,
    )
    .await;
    let uid = json_str(&created, "id");
    let reply = client
        .put(
            &format!("/scim/v2/Users/{uid}"),
            json!({"userName": "admin"}),
        )
        .await;
    assert_eq!(reply.status, 400);
    assert_eq!(reply.json["detail"], "userName is reserved");
    let reply = client
        .patch(
            &format!("/scim/v2/Users/{uid}"),
            json!({"Operations": [{"op": "replace", "value": {"userName": "admin"}}]}),
        )
        .await;
    assert_eq!(reply.status, 400);
    assert_eq!(reply.json["detail"], "userName is reserved");

    // The last active admin cannot be deactivated by PUT, PATCH or DELETE.
    let admin = _seed_admin;
    for (method, body) in [
        ("PUT", Some(json!({"active": false}))),
        (
            "PATCH",
            Some(json!({"Operations": [{"op": "replace", "path": "active", "value": false}]})),
        ),
        ("DELETE", None),
    ] {
        let reply = match (method, body) {
            ("PUT", Some(body)) => {
                client
                    .put(&format!("/scim/v2/Users/{}", admin.user_id), body)
                    .await
            }
            ("PATCH", Some(body)) => {
                client
                    .patch(&format!("/scim/v2/Users/{}", admin.user_id), body)
                    .await
            }
            _ => {
                client
                    .delete(&format!("/scim/v2/Users/{}", admin.user_id))
                    .await
            }
        };
        assert_eq!(reply.status, 409, "{method}: {}", reply.text());
        assert!(
            reply.json["detail"]
                .as_str()
                .unwrap()
                .contains("last administrator")
        );
    }
    // With a second active admin the first may be deactivated.
    let second = add_user(&app, "secondadmin", "second@example.test", "admin").await;
    let reply = client
        .patch(
            &format!("/scim/v2/Users/{}", admin.user_id),
            json!({"Operations": [{"op": "replace", "path": "active", "value": false}]}),
        )
        .await;
    assert_eq!(reply.status, 200, "{}", reply.text());
    assert_eq!(reply.json["active"], false);
    let still_active: bool = app
        .read(move |r| {
            Ok(
                r.query_row("SELECT is_active FROM users WHERE id = ?1", [second], |x| {
                    x.get(0)
                })?,
            )
        })
        .await;
    assert!(still_active);
}

#[tokio::test]
async fn scim_another_person_cannot_use_the_scim_api_with_a_normal_api_key() {
    let app = scim_app().await;
    let member = app.member().await;
    let key = app.api_key(&member, &["read:users"]).await;
    let reply = key.get("/scim/v2/Users").await;
    assert_eq!(reply.status, 401);
    let _: Value = reply.json;
}
