//! Tests of the API key area through the real doors.

use std::sync::atomic::{AtomicI64, AtomicUsize, Ordering};

use sha2::{Digest, Sha256};
use twb_core::axum::http::{Method, header};
use twb_core::axum::response::{IntoResponse, Response};
use twb_core::serde_json::{Value, json};
use twb_core::testing::{Client, TestApp};
use twb_core::{Area, Ctx, Error, Json, Need, Result};

use twb_apikeys::cors;
use twb_apikeys::idempotency;
use twb_apikeys::rate_limit::{Limits, RateLimiter};

static IDEM_CALLS: AtomicI64 = AtomicI64::new(0);
static FAIL_CALLS: AtomicI64 = AtomicI64::new(0);
static SLOW_ENTERED: AtomicUsize = AtomicUsize::new(0);
static SLOW_GATE: twb_core::tokio::sync::Semaphore = twb_core::tokio::sync::Semaphore::const_new(0);

async fn read_key(c: Ctx) -> Result<Json<Value>> {
    let user = c.user()?;
    Ok(Json(json!({"ok": true, "user_id": user.id})))
}

async fn write_key(c: Ctx) -> Result<Json<Value>> {
    let user = c.user()?;
    Ok(Json(json!({"ok": true, "user_id": user.id})))
}

async fn idempotent_write(c: Ctx) -> Result<Json<Value>> {
    let user = c.user()?;
    let n = IDEM_CALLS.fetch_add(1, Ordering::SeqCst) + 1;
    Ok(Json(
        json!({"ok": true, "n": n, "user_id": user.id, "key_id": c.key_id}),
    ))
}

async fn slow_idempotent_write(c: Ctx) -> Result<Json<Value>> {
    let _user = c.user()?;
    let n = IDEM_CALLS.fetch_add(1, Ordering::SeqCst) + 1;
    SLOW_ENTERED.store(1, Ordering::SeqCst);
    let permit = SLOW_GATE.acquire().await.map_err(Error::internal)?;
    permit.forget();
    Ok(Json(json!({"ok": true, "n": n})))
}

async fn failing_idempotent_write(c: Ctx) -> Result<Json<Value>> {
    let _user = c.user()?;
    FAIL_CALLS.fetch_add(1, Ordering::SeqCst);
    Err(Error::internal("the test door fails"))
}

async fn money_idempotent_write(c: Ctx) -> Result<Json<Value>> {
    let user = c.user()?;
    let n = IDEM_CALLS.fetch_add(1, Ordering::SeqCst) + 1;
    Ok(Json(
        json!({"ok": true, "n": n, "tax_amount": 12.5, "user_id": user.id}),
    ))
}

async fn varied(c: Ctx) -> Result<Response> {
    let _user = c.user()?;
    Ok(([(header::VARY, "Accept-Encoding")], "ok").into_response())
}

fn test_area() -> Area {
    Area::new("testkeys")
        .routes(|r| {
            r.get(
                "/api/v1/test-key/read",
                Need::signed_in().token("read:projects"),
                read_key,
            )
            .get(
                "/api/v1/test-key/varied",
                Need::signed_in().token("read:projects"),
                varied,
            )
            .post(
                "/api/v1/test-key/write",
                Need::signed_in().token("write:projects"),
                write_key,
            )
            .post(
                "/api/v1/test-key/idempotent",
                Need::signed_in()
                    .token("write:projects")
                    .idempotent("post:time_entries"),
                idempotent_write,
            )
            .post(
                "/api/v1/test-key/idempotent-again",
                Need::signed_in()
                    .token("write:projects")
                    .idempotent("post:time_entries"),
                idempotent_write,
            )
            .post(
                "/api/v1/test-key/slow-idempotent",
                Need::signed_in()
                    .token("write:projects")
                    .idempotent("post:time_entries"),
                slow_idempotent_write,
            )
            .post(
                "/api/v1/test-key/failing-idempotent",
                Need::signed_in()
                    .token("write:projects")
                    .idempotent("post:time_entries"),
                failing_idempotent_write,
            )
            .post(
                "/api/v1/test-key/money-idempotent",
                Need::signed_in()
                    .token("write:projects")
                    .idempotent("post:time_entries"),
                money_idempotent_write,
            )
        })
        .price_keys(&["tax_amount"])
}

async fn app() -> TestApp {
    TestApp::new(vec![twb_apikeys::area(), test_area()]).await
}

async fn make_token(admin: &Client, body: Value) -> (String, i64, Value) {
    let reply = admin.post("/api/v1/api-tokens", body).await;
    assert_eq!(reply.status, 201, "{}", reply.json);
    let token = reply.json["token"]
        .as_str()
        .expect("plain token")
        .to_owned();
    let id = reply.json["token_id"].as_i64().expect("token id");
    (token, id, reply.json)
}

fn key_client(app: &TestApp, token: &str) -> Client {
    app.anonymous()
        .with_header("authorization", format!("Bearer {token}"))
        .without_header("x-twb")
}

#[tokio::test]
async fn an_admin_makes_lists_switches_and_deletes_a_key() {
    let app = app().await;
    let admin = app.admin().await;
    let body = json!({
        "name": "Mobile app",
        "description": "For the phone app",
        "user_id": admin.user_id,
        "scopes": ["read:projects"],
        "expires_days": 30,
    });
    let (token, id, created) = make_token(&admin, body).await;
    assert!(token.starts_with("tt_"), "{token}");
    assert_eq!(token.len(), 35);
    assert_eq!(created["api_token"]["name"], "Mobile app");
    assert_eq!(created["api_token"]["description"], "For the phone app");
    assert_eq!(created["api_token"]["username"], admin.username);
    assert_eq!(created["api_token"]["scopes"], json!(["read:projects"]));
    assert_eq!(created["api_token"]["status"], "active");
    assert_eq!(created["api_token"]["token_prefix"], &token[..8]);
    assert!(created["api_token"]["expires_at"].is_string());
    assert!(created.get("secret").is_none());
    // The plain text is not in the database.
    let stored = app
        .read({
            move |r| {
                let (hash, prefix): (String, String) = r.query_row(
                    "SELECT token_hash, token_prefix FROM api_tokens WHERE id = ?1",
                    [id],
                    |row| Ok((row.get(0)?, row.get(1)?)),
                )?;
                Ok((hash, prefix))
            }
        })
        .await;
    assert_ne!(stored.0, token);
    assert_eq!(stored.1, &token[..8]);

    let list = admin.get("/api/v1/api-tokens").await;
    assert_eq!(list.status, 200, "{}", list.json);
    assert_eq!(list.json["tokens"][0]["id"], id);
    assert_eq!(list.json["total"], 1);
    assert_eq!(list.json["items"][0]["name"], "Mobile app");

    // The key works on a door with its scope and not on one with another scope.
    let key = key_client(&app, &token);
    let allowed = key.get("/api/v1/test-key/read").await;
    assert_eq!(allowed.status, 200, "{}", allowed.json);
    assert_eq!(allowed.json["user_id"], admin.user_id);
    let denied = key.post("/api/v1/test-key/write", json!({})).await;
    assert_eq!(denied.status, 403, "{}", denied.json);

    // Switch off: the old key stops working.
    let off = admin
        .post(&format!("/api/v1/api-tokens/{id}/toggle"), json!({}))
        .await;
    assert_eq!(off.status, 200, "{}", off.json);
    assert_eq!(off.json["is_active"], false);
    assert_eq!(off.json["message"], "Token deactivated successfully");
    assert_eq!(key.get("/api/v1/test-key/read").await.status, 401);
    let off_list = admin.get("/api/v1/api-tokens").await;
    assert_eq!(off_list.json["items"][0]["status"], "inactive");
    let on = admin
        .post(&format!("/api/v1/api-tokens/{id}/toggle"), json!({}))
        .await;
    assert_eq!(on.json["is_active"], true);
    assert_eq!(key.get("/api/v1/test-key/read").await.status, 200);

    // Delete: gone, and the key stops working.
    let gone = admin.delete(&format!("/api/v1/api-tokens/{id}")).await;
    assert_eq!(gone.status, 200, "{}", gone.json);
    assert_eq!(gone.json["message"], "Token deleted successfully");
    assert_eq!(key.get("/api/v1/test-key/read").await.status, 401);
    assert_eq!(admin.get("/api/v1/api-tokens").await.json["total"], 0);

    // The create event was written for the owner, with the key id in it.
    let events = app.events().await;
    let created_event = events
        .iter()
        .find(|(name, _)| name == "api_token.created")
        .expect("api_token.created");
    assert_eq!(created_event.1["id"], id);
    assert_eq!(created_event.1["user_id"], admin.user_id);
}

#[tokio::test]
async fn a_wrong_input_is_refused() {
    let app = app().await;
    let admin = app.admin().await;
    let no_name = admin
        .post(
            "/api/v1/api-tokens",
            json!({"user_id": admin.user_id, "scopes": ["read:projects"]}),
        )
        .await;
    assert_eq!(no_name.status, 400, "{}", no_name.json);
    assert!(no_name.json["fields"]["name"].is_string());

    let no_user = admin
        .post(
            "/api/v1/api-tokens",
            json!({"name": "x", "scopes": ["read:projects"]}),
        )
        .await;
    assert_eq!(no_user.status, 400, "{}", no_user.json);
    assert!(no_user.json["fields"]["user_id"].is_string());

    let no_scope = admin
        .post(
            "/api/v1/api-tokens",
            json!({"name": "x", "user_id": admin.user_id}),
        )
        .await;
    assert_eq!(no_scope.status, 400, "{}", no_scope.json);
    assert_eq!(
        no_scope.json["fields"]["scopes"],
        "At least one scope is required"
    );

    let bad_scope = admin
        .post(
            "/api/v1/api-tokens",
            json!({"name": "x", "user_id": admin.user_id, "scopes": ["read:projects", "invalid:scope"]}),
        )
        .await;
    assert_eq!(bad_scope.status, 400, "{}", bad_scope.json);
    assert!(
        bad_scope.json["fields"]["scopes"]
            .as_str()
            .unwrap_or_default()
            .contains("invalid:scope")
    );

    let missing_user = admin
        .post(
            "/api/v1/api-tokens",
            json!({"name": "x", "user_id": 99999, "scopes": ["read:projects"]}),
        )
        .await;
    assert_eq!(missing_user.status, 404, "{}", missing_user.json);
    assert_eq!(missing_user.json["error"], "User not found");

    let missing_id = admin.delete("/api/v1/api-tokens/99999").await;
    assert_eq!(missing_id.status, 404, "{}", missing_id.json);
    assert_eq!(
        admin
            .post("/api/v1/api-tokens/99999/toggle", json!({}))
            .await
            .status,
        404
    );
}

#[tokio::test]
async fn only_admins_may_give_admin_scopes() {
    let app = app().await;
    let admin = app.admin().await;
    let member = app.member().await;
    let manager = app.with_permissions(&["manage_api_tokens"]).await;

    let own_admin_scope = manager
        .post(
            "/api/v1/api-tokens",
            json!({"name": "Too much", "user_id": member.user_id, "scopes": ["admin:all"]}),
        )
        .await;
    assert_eq!(own_admin_scope.status, 400, "{}", own_admin_scope.json);
    assert_eq!(
        own_admin_scope.json["fields"]["scopes"],
        "Only admins can create tokens with admin scopes"
    );

    let star = manager
        .post(
            "/api/v1/api-tokens",
            json!({"name": "All", "user_id": admin.user_id, "scopes": ["*"]}),
        )
        .await;
    assert_eq!(star.status, 400, "{}", star.json);

    let ordinary = manager
        .post(
            "/api/v1/api-tokens",
            json!({"name": "Reports", "user_id": member.user_id, "scopes": ["read:projects"]}),
        )
        .await;
    assert_eq!(ordinary.status, 201, "{}", ordinary.json);
    assert_eq!(
        ordinary.json["api_token"]["scopes"],
        json!(["read:projects"])
    );

    // An administrator may name an admin scope, but a non-admin target is capped to safe scopes.
    let capped = admin
        .post(
            "/api/v1/api-tokens",
            json!({"name": "Capped", "user_id": member.user_id, "scopes": ["admin:all", "write:projects"]}),
        )
        .await;
    assert_eq!(capped.status, 201, "{}", capped.json);
    assert_eq!(
        capped.json["api_token"]["scopes"],
        json!(["write:projects"])
    );
    let only_admin = admin
        .post(
            "/api/v1/api-tokens",
            json!({"name": "Only admin", "user_id": member.user_id, "scopes": ["admin:all"]}),
        )
        .await;
    assert_eq!(only_admin.status, 400, "{}", only_admin.json);
    assert_eq!(
        only_admin.json["fields"]["scopes"],
        "No permitted scopes remain for this user"
    );

    // A client portal person gets read scopes only.
    let portal_id = member.user_id;
    app.write(move |tx| {
        tx.execute(
            "UPDATE users SET portal_only = 1, client_portal_enabled = 1 WHERE id = ?1",
            [portal_id],
        )?;
        Ok(())
    })
    .await;
    let portal = admin
        .post(
            "/api/v1/api-tokens",
            json!({"name": "Portal", "user_id": member.user_id, "scopes": ["read:projects", "write:projects"]}),
        )
        .await;
    assert_eq!(portal.status, 201, "{}", portal.json);
    assert_eq!(portal.json["api_token"]["scopes"], json!(["read:projects"]));
}

#[tokio::test]
async fn a_key_is_valid_until_it_ends_or_is_revoked() {
    let app = app().await;
    let admin = app.admin().await;
    let member = app.member().await;
    let other = app.member().await;

    // Expiry.
    let (short, short_id, _) = make_token(
        &admin,
        json!({"name": "Short", "user_id": admin.user_id, "scopes": ["read:projects"], "expires_days": 1}),
    )
    .await;
    let short_key = key_client(&app, &short);
    assert_eq!(short_key.get("/api/v1/test-key/read").await.status, 200);
    app.set_now("2026-03-06T10:00:00Z");
    assert_eq!(short_key.get("/api/v1/test-key/read").await.status, 401);
    let expired = admin.get("/api/v1/api-tokens").await;
    let row = expired.json["items"]
        .as_array()
        .and_then(|rows| rows.iter().find(|row| row["id"] == short_id))
        .expect("expired row");
    assert_eq!(row["status"], "expired");
    // Days 0 means no expiry.
    let (never, _, created) = make_token(
        &admin,
        json!({"name": "Never", "user_id": admin.user_id, "scopes": ["read:projects"], "expires_days": 0}),
    )
    .await;
    assert!(created["api_token"]["expires_at"].is_null());
    assert_eq!(
        key_client(&app, &never)
            .get("/api/v1/test-key/read")
            .await
            .status,
        200
    );

    // Revoke: owner or admin; another person gets 404 and the key still works.
    let (own_token, own_id, _) = make_token(
        &admin,
        json!({"name": "Owner", "user_id": member.user_id, "scopes": ["read:projects"]}),
    )
    .await;
    assert_eq!(
        other
            .post(&format!("/api/v1/api-tokens/{own_id}/revoke"), json!({}))
            .await
            .status,
        404
    );
    let revoked = member
        .post(&format!("/api/v1/api-tokens/{own_id}/revoke"), json!({}))
        .await;
    assert_eq!(revoked.status, 200, "{}", revoked.json);
    assert_eq!(revoked.json["api_token"]["is_active"], false);
    assert_eq!(
        key_client(&app, &own_token)
            .get("/api/v1/test-key/read")
            .await
            .status,
        401
    );

    let (admin_token, admin_id, _) = make_token(
        &admin,
        json!({"name": "Admin own", "user_id": admin.user_id, "scopes": ["read:projects"]}),
    )
    .await;
    let admin_revoked = admin
        .post(&format!("/api/v1/api-tokens/{admin_id}/revoke"), json!({}))
        .await;
    assert_eq!(admin_revoked.status, 200);
    assert_eq!(
        key_client(&app, &admin_token)
            .get("/api/v1/test-key/read")
            .await
            .status,
        401
    );

    // Rotate: only the owner; the old key stops and the new key has the same scopes.
    let (rotated_old, rotate_id, _) = make_token(
        &admin,
        json!({"name": "To rotate", "description": "Old description", "user_id": member.user_id, "scopes": ["read:projects"]}),
    )
    .await;
    assert_eq!(
        other
            .post(&format!("/api/v1/api-tokens/{rotate_id}/rotate"), json!({}))
            .await
            .status,
        404
    );
    assert_eq!(
        admin
            .post(&format!("/api/v1/api-tokens/{rotate_id}/rotate"), json!({}))
            .await
            .status,
        404
    );
    let rotated = member
        .post(&format!("/api/v1/api-tokens/{rotate_id}/rotate"), json!({}))
        .await;
    assert_eq!(rotated.status, 200, "{}", rotated.json);
    assert_eq!(rotated.json["success"], true);
    assert_eq!(rotated.json["old_token_id"], rotate_id);
    assert!(
        rotated.json["new_token_id"]
            .as_i64()
            .is_some_and(|id| id != rotate_id)
    );
    assert_eq!(rotated.json["old_token"]["is_active"], false);
    assert_eq!(rotated.json["api_token"]["is_active"], true);
    assert_eq!(
        rotated.json["api_token"]["scopes"],
        json!(["read:projects"])
    );
    let old_description = rotated.json["old_token"]["description"]
        .as_str()
        .unwrap_or_default();
    assert!(
        old_description.contains("Rotated and replaced by"),
        "{old_description}"
    );
    let new_description = rotated.json["api_token"]["description"]
        .as_str()
        .unwrap_or_default();
    assert!(
        new_description.starts_with("Rotated from token "),
        "{new_description}"
    );
    assert_eq!(
        key_client(&app, &rotated_old)
            .get("/api/v1/test-key/read")
            .await
            .status,
        401
    );
    let new_plain = rotated.json["new_token"].as_str().expect("new token");
    assert_eq!(
        key_client(&app, new_plain)
            .get("/api/v1/test-key/read")
            .await
            .status,
        200
    );
}

#[tokio::test]
async fn expiring_lists_only_active_keys_that_end_soon() {
    let app = app().await;
    let admin = app.admin().await;
    let (_, soon_id, _) = make_token(
        &admin,
        json!({"name": "Soon", "user_id": admin.user_id, "scopes": ["read:projects"], "expires_days": 3}),
    )
    .await;
    let (_, late_id, _) = make_token(
        &admin,
        json!({"name": "Late", "user_id": admin.user_id, "scopes": ["read:projects"], "expires_days": 30}),
    )
    .await;
    let (_, off_id, _) = make_token(
        &admin,
        json!({"name": "Off", "user_id": admin.user_id, "scopes": ["read:projects"], "expires_days": 2}),
    )
    .await;
    admin
        .post(&format!("/api/v1/api-tokens/{off_id}/toggle"), json!({}))
        .await;

    let week = admin.get("/api/v1/api-tokens/expiring?days=7").await;
    assert_eq!(week.status, 200, "{}", week.json);
    let ids: Vec<i64> = week.json["tokens"]
        .as_array()
        .expect("tokens")
        .iter()
        .filter_map(|row| row["id"].as_i64())
        .collect();
    assert!(ids.contains(&soon_id), "{ids:?}");
    assert!(!ids.contains(&late_id), "{ids:?}");
    assert!(!ids.contains(&off_id), "{ids:?}");
    let day = admin.get("/api/v1/api-tokens/expiring?days=1").await;
    assert_eq!(day.json["tokens"], json!([]));
}

#[tokio::test]
async fn the_scope_list_and_check_match_the_old_service() {
    let app = app().await;
    let admin = app.admin().await;
    let all = admin.get("/api/v1/api-tokens/scopes").await;
    assert_eq!(all.status, 200, "{}", all.json);
    assert!(all.json["valid"].is_null());
    let values: Vec<&str> = all.json["scopes"]
        .as_array()
        .expect("scopes")
        .iter()
        .filter_map(|s| s["value"].as_str())
        .collect();
    for wanted in [
        "read:*",
        "write:*",
        "admin:*",
        "admin:all",
        "*",
        "read:projects",
        "write:time_entries",
        "read:webhooks",
        "write:webhooks",
        "read:inventory",
        "portal:read",
    ] {
        assert!(values.contains(&wanted), "{wanted}");
    }
    let bad = admin
        .get("/api/v1/api-tokens/scopes?scopes=read:projects,invalid:scope")
        .await;
    assert_eq!(bad.json["valid"], false);
    assert_eq!(bad.json["invalid"], json!(["invalid:scope"]));
    let good = admin
        .get("/api/v1/api-tokens/scopes?scopes=read:projects,write:time_entries")
        .await;
    assert_eq!(good.json["valid"], true);
    assert_eq!(good.json["invalid"], json!([]));
}

#[tokio::test]
async fn the_old_headers_and_legacy_hash_still_work() {
    let app = app().await;
    let admin = app.admin().await;
    let (token, id, _) = make_token(
        &admin,
        json!({"name": "Headers", "user_id": admin.user_id, "scopes": ["read:projects"]}),
    )
    .await;
    let with_key = app
        .anonymous()
        .with_header("x-api-key", token.clone())
        .without_header("x-twb");
    assert_eq!(with_key.get("/api/v1/test-key/read").await.status, 200);
    let with_token = app
        .anonymous()
        .with_header("authorization", format!("Token {token}"))
        .without_header("x-twb");
    assert_eq!(with_token.get("/api/v1/test-key/read").await.status, 200);

    // A token row written by the old program with the plain sha256 hash is still accepted.
    let plain = format!("tt_{}", "a".repeat(32));
    let legacy_hash: String = Sha256::digest(plain.as_bytes())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    let user_id = admin.user_id;
    app.write({
        let plain = plain.clone();
        let legacy_hash = legacy_hash.clone();
        move |tx| {
            tx.execute(
                "INSERT INTO api_tokens (name, token_hash, token_prefix, user_id, scopes, created_at)
                 VALUES ('Legacy', ?1, ?2, ?3, 'read:projects', ?4)",
                (legacy_hash, &plain[..8], user_id, tx.now()),
            )?;
            Ok(())
        }
    })
    .await;
    let legacy = key_client(&app, &plain);
    assert_eq!(legacy.get("/api/v1/test-key/read").await.status, 200);
    // The normal token still exists and has the old prefix.
    let list = admin.get("/api/v1/api-tokens").await;
    assert!(
        list.json["items"]
            .as_array()
            .is_some_and(|rows| rows.iter().any(|r| r["id"] == id))
    );
}

#[tokio::test]
async fn an_api_key_is_limited_to_100_calls_a_minute() {
    let app = app().await;
    let admin = app.admin().await;
    let (token, _, _) = make_token(
        &admin,
        json!({"name": "Rate", "user_id": admin.user_id, "scopes": ["read:projects"]}),
    )
    .await;
    let key = key_client(&app, &token);
    for call in 1..=100 {
        let reply = key.get("/api/v1/test-key/read").await;
        assert_eq!(reply.status, 200, "call {call}: {}", reply.json);
    }
    let over = key.get("/api/v1/test-key/read").await;
    assert_eq!(over.status, 429, "{}", over.json);
    assert_eq!(over.json["code"], "rate_limited");
    assert!(over.headers.get("retry-after").is_some());
    app.set_now("2026-03-04T10:01:02Z");
    assert_eq!(key.get("/api/v1/test-key/read").await.status, 200);

    // The old diagnostic helper has the same minute and hour tables.
    let limiter = RateLimiter::new(Limits {
        per_minute: 2,
        per_hour: 4,
    });
    let t0 = twb_core::Instant::parse("2026-03-04T10:00:00Z").expect("instant");
    assert!(limiter.consume(7, t0).0);
    assert!(limiter.consume(7, t0).0);
    let (allowed, info) = limiter.consume(7, t0);
    assert!(!allowed);
    assert_eq!(info.limit_minute, 2);
    assert_eq!(info.remaining_minute, 0);
    assert_eq!(info.retry_after_seconds, Some(60));
    let t1 = twb_core::Instant::parse("2026-03-04T10:01:00Z").expect("instant");
    assert!(limiter.consume(7, t1).0);
    let (allowed, info) = limiter.consume(7, t1);
    assert!(!allowed);
    assert_eq!(info.remaining_hour, 0);
    assert_eq!(info.retry_after_seconds, Some(3540));
    let check = limiter.check(8, t1);
    assert!(check.allowed);
    assert_eq!(check.remaining, 1);
    assert_eq!(check.reset_at.unix(), t1.unix() + 3600);
}

#[tokio::test]
async fn a_person_without_permission_cannot_manage_keys() {
    let app = app().await;
    let member = app.member().await;
    let manager = app.manager().await;
    for client in [&member, &manager] {
        assert_eq!(client.get("/api/v1/api-tokens").await.status, 403);
        assert_eq!(
            client
                .post(
                    "/api/v1/api-tokens",
                    json!({"name": "x", "user_id": client.user_id, "scopes": ["read:projects"]}),
                )
                .await
                .status,
            403
        );
        assert_eq!(client.delete("/api/v1/api-tokens/1").await.status, 403);
    }
    let trusted = app.with_permissions(&["manage_api_tokens"]).await;
    assert_eq!(trusted.get("/api/v1/api-tokens").await.status, 200);
}

#[tokio::test]
async fn idempotency_keys_are_tied_to_the_request_and_kept_for_a_day() {
    assert_eq!(
        idempotency::normalize_key(Some("  abc  ")),
        Some("abc".to_owned())
    );
    assert_eq!(idempotency::normalize_key(Some("   ")), None);
    assert_eq!(idempotency::normalize_key(None), None);
    assert_eq!(idempotency::normalize_key(Some(&"a".repeat(129))), None);
    assert_eq!(
        idempotency::normalize_key(Some(&"a".repeat(128))).map(|s| s.len()),
        Some(128)
    );
    let hash = idempotency::hash_key("abc");
    assert_eq!(hash.len(), 64);
    assert_eq!(hash, idempotency::hash_key("abc"));
    assert_ne!(hash, idempotency::hash_key("abcd"));

    let app = app().await;
    let admin = app.admin().await;
    let (_, token_id, _) = make_token(
        &admin,
        json!({"name": "Idem", "user_id": admin.user_id, "scopes": ["read:projects"]}),
    )
    .await;
    let scope = idempotency::SCOPE_POST_TIME_ENTRY;
    let first = json!({"message": "Time entry created successfully", "time_entry": {"id": 5}});
    let start = app
        .write(move |tx| {
            idempotency::begin(
                tx,
                token_id,
                scope,
                "key-1",
                "POST",
                "/api/v1/time-entries",
                "body-1",
            )
        })
        .await;
    assert!(matches!(
        start,
        twb_core::registry::IdempotencyStart::Proceed
    ));
    // A second equal call while the first runs is a conflict.
    let same_time = app
        .write(move |tx| {
            idempotency::begin(
                tx,
                token_id,
                scope,
                "key-1",
                "POST",
                "/api/v1/time-entries",
                "body-1",
            )
        })
        .await;
    assert!(matches!(
        same_time,
        twb_core::registry::IdempotencyStart::Conflict
    ));
    app.write({
        let first = first.clone();
        move |tx| idempotency::finish(tx, token_id, scope, "key-1", 201, &first)
    })
    .await;
    let saved = app
        .read(move |r| {
            idempotency::lookup(
                r,
                token_id,
                scope,
                "key-1",
                "POST",
                "/api/v1/time-entries",
                "body-1",
            )
        })
        .await
        .expect("saved reply");
    assert_eq!(saved.0, 201);
    assert_eq!(saved.1, first);
    let start = app
        .write(move |tx| {
            idempotency::begin(
                tx,
                token_id,
                scope,
                "key-1",
                "POST",
                "/api/v1/time-entries",
                "body-1",
            )
        })
        .await;
    match start {
        twb_core::registry::IdempotencyStart::Replay(status, body) => {
            assert_eq!(status, 201);
            assert_eq!(body, first);
        }
        other => panic!("expected a replay, got {other:?}"),
    }
    // The same key with another body or another path is refused.
    for (path, body) in [
        ("/api/v1/time-entries", "body-2"),
        ("/api/v1/other", "body-1"),
    ] {
        let start = app
            .write(move |tx| idempotency::begin(tx, token_id, scope, "key-1", "POST", path, body))
            .await;
        assert!(
            matches!(start, twb_core::registry::IdempotencyStart::Mismatch),
            "{start:?}"
        );
    }
    // A reply older than 24 hours is gone, and the key can be used again.
    app.set_now("2026-03-05T10:00:01Z");
    assert!(
        app.read(move |r| idempotency::lookup(
            r,
            token_id,
            scope,
            "key-1",
            "POST",
            "/api/v1/time-entries",
            "body-1",
        ))
        .await
        .is_none()
    );
    let start = app
        .write(move |tx| {
            idempotency::begin(
                tx,
                token_id,
                scope,
                "key-1",
                "POST",
                "/api/v1/time-entries",
                "body-2",
            )
        })
        .await;
    assert!(matches!(
        start,
        twb_core::registry::IdempotencyStart::Proceed
    ));
    // The cleanup job removes the old rows.
    app.set_now("2026-03-06T11:00:00Z");
    app.run_job("idempotency_cleanup").await;
    let left: i64 = app
        .read(|r| {
            Ok(
                r.query_row("SELECT count(*) FROM api_idempotency_keys", [], |x| {
                    x.get(0)
                })?,
            )
        })
        .await;
    assert_eq!(left, 0);
}
#[tokio::test]
async fn cors_allows_listed_origins_and_the_same_host_only() {
    let allowed = cors::allowed_origins(
        "https://time.example.test, https://app.example.test/ , *",
        "https://office.example.test/",
    );
    assert_eq!(
        allowed,
        vec![
            "https://time.example.test".to_owned(),
            "https://app.example.test".to_owned(),
            "https://office.example.test".to_owned(),
        ]
    );
    assert_eq!(
        cors::origin_from_base_url("https://office.example.test/some/path"),
        Some("https://office.example.test".to_owned())
    );
    assert_eq!(cors::origin_from_base_url("not a url"), None);
    assert!(cors::origin_allowed(
        Some("https://time.example.test"),
        &allowed,
        "http",
        "localhost:8088",
        None,
        None
    ));
    assert!(cors::origin_allowed(
        Some("http://localhost:8088"),
        &allowed,
        "http",
        "localhost:8088",
        None,
        None
    ));
    assert!(cors::origin_allowed(
        Some("https://public.example.test"),
        &allowed,
        "http",
        "127.0.0.1:8088",
        Some("https"),
        Some("public.example.test")
    ));
    assert!(!cors::origin_allowed(
        Some("https://evil.example.test"),
        &allowed,
        "http",
        "localhost:8088",
        None,
        None
    ));
    assert!(!cors::origin_allowed(
        Some("*"),
        &allowed,
        "http",
        "localhost:8088",
        None,
        None
    ));
    assert!(!cors::origin_allowed(
        None,
        &allowed,
        "http",
        "localhost:8088",
        None,
        None
    ));
    let headers = cors::preflight(
        Some("https://time.example.test"),
        &allowed,
        "http",
        "localhost:8088",
        None,
        None,
    )
    .expect("allowed preflight");
    let map: std::collections::BTreeMap<_, _> = headers.into_iter().collect();
    assert_eq!(
        map.get("Access-Control-Allow-Origin").map(String::as_str),
        Some("https://time.example.test")
    );
    assert_eq!(
        map.get("Access-Control-Allow-Methods").map(String::as_str),
        Some("GET, POST, PUT, PATCH, DELETE, OPTIONS")
    );
    assert_eq!(
        map.get("Access-Control-Allow-Headers").map(String::as_str),
        Some("Authorization, Content-Type, Accept, X-Request-ID, Idempotency-Key")
    );
    assert_eq!(
        map.get("Access-Control-Max-Age").map(String::as_str),
        Some("600")
    );
    assert!(cors::socketio_origin_allowed(
        Some("https://time.example.test"),
        &allowed,
        "http",
        "localhost:8088",
        None,
        None
    ));
}

#[tokio::test]
async fn push_subscriptions_are_kept_for_the_owner_and_devices_register() {
    let app = app().await;
    let member = app.member().await;
    let other = app.member().await;

    assert_eq!(
        app.anonymous().get("/api/push/subscriptions").await.status,
        401
    );
    let subscribe = member
        .post(
            "/api/push/subscribe",
            json!({"endpoint": "https://push.example.test/abc", "keys": {"p256dh": "key", "auth": "secret"}}),
        )
        .await;
    assert_eq!(subscribe.status, 200, "{}", subscribe.json);
    assert_eq!(
        subscribe.json["message"],
        "Subscribed to push notifications"
    );
    let list = member.get("/api/push/subscriptions").await;
    assert_eq!(list.status, 200, "{}", list.json);
    assert_eq!(list.json["subscriptions"].as_array().map(Vec::len), Some(1));
    let first = &list.json["subscriptions"][0];
    assert_eq!(first["endpoint"], "https://push.example.test/abc");
    assert_eq!(first["keys"]["p256dh"], "key");
    assert_eq!(first["platform"], "web");
    // Another person does not see it.
    assert_eq!(
        other.get("/api/push/subscriptions").await.json["subscriptions"],
        json!([])
    );

    // The same endpoint is updated, not added twice.
    let again = member
        .post(
            "/api/push/subscribe",
            json!({"endpoint": "https://push.example.test/abc", "keys": {"p256dh": "new"}}),
        )
        .await;
    assert_eq!(again.status, 200);
    let list = member.get("/api/push/subscriptions").await;
    assert_eq!(list.json["subscriptions"].as_array().map(Vec::len), Some(1));
    assert_eq!(list.json["subscriptions"][0]["keys"]["p256dh"], "new");
    assert!(list.json["subscriptions"][0]["last_used_at"].is_string());

    // Remove one, then all.
    let one = member
        .post(
            "/api/push/unsubscribe",
            json!({"endpoint": "https://push.example.test/abc"}),
        )
        .await;
    assert_eq!(one.status, 200, "{}", one.json);
    assert_eq!(one.json["message"], "Unsubscribed from push notifications");
    assert_eq!(
        member
            .post(
                "/api/push/unsubscribe",
                json!({"endpoint": "https://push.example.test/abc"}),
            )
            .await
            .status,
        404
    );
    member
        .post(
            "/api/push/subscribe",
            json!({"endpoint": "https://push.example.test/one"}),
        )
        .await;
    member
        .post(
            "/api/push/subscribe",
            json!({"endpoint": "https://push.example.test/two"}),
        )
        .await;
    let all = member.post("/api/push/unsubscribe", json!({})).await;
    assert_eq!(all.status, 200, "{}", all.json);
    assert_eq!(
        all.json["message"],
        "Unsubscribed from all push notifications"
    );
    assert_eq!(
        member.get("/api/push/subscriptions").await.json["subscriptions"],
        json!([])
    );

    // Device tokens: defaults, update, validation and the API key door.
    let device = member
        .post(
            "/api/push/register-device",
            json!({"device_token": "device-1"}),
        )
        .await;
    assert_eq!(device.status, 200, "{}", device.json);
    assert_eq!(device.json["message"], "Device registered for push");
    let list = member.get("/api/push/subscriptions").await;
    assert_eq!(list.json["subscriptions"][0]["endpoint"], "fcm://device-1");
    assert_eq!(list.json["subscriptions"][0]["platform"], "android");
    let update = member
        .post(
            "/api/push/register-device",
            json!({"token": "device-1", "platform": "ios"}),
        )
        .await;
    assert_eq!(update.status, 200, "{}", update.json);
    let list = member.get("/api/push/subscriptions").await;
    assert_eq!(list.json["subscriptions"].as_array().map(Vec::len), Some(1));
    assert_eq!(list.json["subscriptions"][0]["platform"], "ios");
    let bad_platform = member
        .post(
            "/api/push/register-device",
            json!({"device_token": "device-1", "platform": "windows"}),
        )
        .await;
    assert_eq!(bad_platform.status, 400, "{}", bad_platform.json);
    let missing = member.post("/api/push/register-device", json!({})).await;
    assert_eq!(missing.status, 400, "{}", missing.json);
    let too_long = member
        .post(
            "/api/push/register-device",
            json!({"device_token": "x".repeat(513)}),
        )
        .await;
    assert_eq!(too_long.status, 400, "{}", too_long.json);

    let writer = app.api_key(&member, &["write:time_entries"]).await;
    let api_device = writer
        .post(
            "/api/v1/push/register-device",
            json!({"device_token": "device-api", "platform": "android"}),
        )
        .await;
    assert_eq!(api_device.status, 200, "{}", api_device.json);
    let reader = app.api_key(&member, &["read:projects"]).await;
    assert_eq!(
        reader
            .post(
                "/api/v1/push/register-device",
                json!({"device_token": "device-no"}),
            )
            .await
            .status,
        403
    );
    let list = member.get("/api/push/subscriptions").await;
    assert_eq!(list.json["subscriptions"].as_array().map(Vec::len), Some(2));
}

#[tokio::test]
async fn the_docs_page_and_openapi_are_readable_without_internet() {
    let app = app().await;
    let _admin = app.admin().await;
    let unknown = app.anonymous();
    let page = unknown.get("/api/docs/").await;
    assert_eq!(page.status, 200, "{}", page.text());
    let content_type = page
        .headers
        .get("content-type")
        .and_then(|v| v.to_str().ok())
        .unwrap_or_default();
    assert!(content_type.starts_with("text/html"), "{content_type}");
    let html = page.text();
    assert!(html.contains("Time Will Bill REST API"));
    assert!(html.contains("/api/openapi.json"));
    assert!(html.contains("/api/v1/api-tokens"));
    assert!(
        !html.contains("http://"),
        "the docs page must need no internet"
    );
    assert!(
        !html.contains("https://"),
        "the docs page must need no internet"
    );
    assert!(!html.contains("cdn."));
    assert!(html.contains("<style>"), "styles must be inside the page");
    assert_eq!(unknown.get("/api/docs/index.html").await.status, 200);
    assert_eq!(unknown.get("/api/docs").await.status, 200);

    let spec = unknown.get("/api/openapi.json").await;
    assert_eq!(spec.status, 200, "{}", spec.json);
    assert_eq!(spec.json["openapi"], "3.0.3");
    assert_eq!(spec.json["info"]["title"], "Time Will Bill REST API");
    assert!(spec.json["paths"]["/api/v1/api-tokens"]["get"].is_object());
    assert!(spec.json["paths"]["/api/docs/"]["get"].is_object());
    assert!(spec.json["components"]["securitySchemes"]["BearerAuth"].is_object());
    assert_eq!(
        spec.json["components"]["securitySchemes"]["BearerAuth"]["scheme"],
        "bearer"
    );

    // The new doors are public only after the first setup; a person without an account still reads them.
    let sign_in = unknown.get("/api/v1/api-tokens").await;
    assert_eq!(sign_in.status, 401);
}

#[tokio::test]
async fn cors_answers_for_api_v1_and_refuses_other_sites_by_default() {
    let app = app().await;
    let admin = app.admin().await;
    // Preflight from another site is answered 204 without the CORS headers.
    let evil = app.anonymous().with_header("origin", "http://evil.test");
    let reply = evil
        .send(Method::OPTIONS, "/api/v1/test-key/read", "", Vec::new())
        .await;
    assert_eq!(reply.status, 204);
    assert!(!reply.headers.contains_key("access-control-allow-origin"));
    // The same host is allowed, also for the real reply.
    let same = app.anonymous().with_header("origin", "http://localhost");
    let reply = same
        .send(Method::OPTIONS, "/api/v1/test-key/read", "", Vec::new())
        .await;
    assert_eq!(reply.status, 204);
    assert_eq!(
        reply.headers.get("access-control-allow-origin").unwrap(),
        "http://localhost"
    );
    assert!(reply.headers.contains_key("access-control-allow-methods"));
    let reply = admin
        .clone()
        .with_header("origin", "http://localhost")
        .get("/api/v1/test-key/read")
        .await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    assert_eq!(
        reply.headers.get("access-control-allow-origin").unwrap(),
        "http://localhost"
    );
    let reply = admin
        .clone()
        .with_header("origin", "http://evil.test")
        .get("/api/v1/test-key/read")
        .await;
    assert!(!reply.headers.contains_key("access-control-allow-origin"));
    // A listed origin and the office web address are allowed.
    app.write(|tx| tx.set_setting("cors_allowed_origins", "https://other.example.test"))
        .await;
    let listed = app
        .anonymous()
        .with_header("origin", "https://other.example.test");
    let reply = listed
        .send(Method::OPTIONS, "/api/v1/test-key/read", "", Vec::new())
        .await;
    assert_eq!(
        reply.headers.get("access-control-allow-origin").unwrap(),
        "https://other.example.test"
    );
    app.write(|tx| tx.set_setting("app_base_url", "https://office.example.test"))
        .await;
    let office = app
        .anonymous()
        .with_header("origin", "https://office.example.test");
    let reply = office
        .send(Method::OPTIONS, "/api/v1/test-key/read", "", Vec::new())
        .await;
    assert!(reply.headers.contains_key("access-control-allow-origin"));
}

#[tokio::test]
async fn the_rate_limits_come_from_the_settings() {
    let app = app().await;
    let admin = app.admin().await;
    app.write(|tx| {
        tx.set_setting("api_token_rate_limit_per_minute", "2")?;
        tx.set_setting("api_token_rate_limit_per_hour", "1000")
    })
    .await;
    let (token, _, _) = make_token(
        &admin,
        json!({"name": "Minute", "user_id": admin.user_id, "scopes": ["read:projects"]}),
    )
    .await;
    let key = key_client(&app, &token);
    for _ in 0..2 {
        assert_eq!(key.get("/api/v1/test-key/read").await.status, 200);
    }
    let over = key.get("/api/v1/test-key/read").await;
    assert_eq!(over.status, 429, "{}", over.json);

    // The hour limit is a setting too.
    app.write(|tx| {
        tx.set_setting("api_token_rate_limit_per_minute", "100")?;
        tx.set_setting("api_token_rate_limit_per_hour", "2")
    })
    .await;
    let (token, _, _) = make_token(
        &admin,
        json!({"name": "Hour", "user_id": admin.user_id, "scopes": ["read:projects"]}),
    )
    .await;
    let key = key_client(&app, &token);
    for _ in 0..2 {
        assert_eq!(key.get("/api/v1/test-key/read").await.status, 200);
    }
    assert_eq!(key.get("/api/v1/test-key/read").await.status, 429);
}

#[tokio::test]
async fn a_key_made_without_days_takes_the_default_from_the_setting() {
    let app = app().await;
    let admin = app.admin().await;
    app.write(|tx| tx.set_setting("api_token_default_expiry_days", "5"))
        .await;
    let (_, _, made) = make_token(
        &admin,
        json!({"name": "Default days", "user_id": admin.user_id, "scopes": ["read:projects"]}),
    )
    .await;
    assert_eq!(made["api_token"]["expires_at"], "2026-03-09T10:00:00Z");
    app.write(|tx| tx.set_setting("api_token_default_expiry_days", "0"))
        .await;
    let (_, _, never) = make_token(
        &admin,
        json!({"name": "No default end", "user_id": admin.user_id, "scopes": ["read:projects"]}),
    )
    .await;
    assert!(never["api_token"]["expires_at"].is_null());
}
#[tokio::test]
async fn a_door_that_asks_replays_the_reply_for_the_same_idempotency_key() {
    let app = app().await;
    let admin = app.admin().await;
    let (token, key_id, _) = make_token(
        &admin,
        json!({"name": "Idem", "user_id": admin.user_id, "scopes": ["write:projects"]}),
    )
    .await;
    let first_key = key_client(&app, &token).with_header("idempotency-key", "abc-1");
    let first = first_key
        .post("/api/v1/test-key/idempotent", json!({"x": 1}))
        .await;
    assert_eq!(first.status, 200, "{}", first.json);
    assert_eq!(first.json["key_id"], json!(key_id));
    let n = first.json["n"].clone();
    // The same key, method, path and body get the same reply; the door does not run a second time.
    let again = first_key
        .post("/api/v1/test-key/idempotent", json!({"x": 1}))
        .await;
    assert_eq!(again.status, 200);
    assert_eq!(again.json, first.json);
    // Another header runs the door again.
    let second = key_client(&app, &token)
        .with_header("idempotency-key", "abc-2")
        .post("/api/v1/test-key/idempotent", json!({"x": 1}))
        .await;
    assert_eq!(second.status, 200);
    assert_ne!(second.json["n"], n);
    // The same key with another body is refused with 422.
    let other_body = first_key
        .post("/api/v1/test-key/idempotent", json!({"x": 2}))
        .await;
    assert_eq!(other_body.status, 422, "{}", other_body.json);
    assert_eq!(other_body.json["code"], "idempotency_mismatch");
    // The same key on another path is refused with 422 too.
    let other_path = first_key
        .post("/api/v1/test-key/idempotent-again", json!({"x": 1}))
        .await;
    assert_eq!(other_path.status, 422, "{}", other_path.json);
    assert_eq!(other_path.json["code"], "idempotency_mismatch");
    // A cookie call has no key id and no idempotency.
    let cookie_first = admin
        .clone()
        .with_header("idempotency-key", "abc-1")
        .post("/api/v1/test-key/idempotent", json!({"x": 1}))
        .await;
    assert_eq!(cookie_first.status, 200);
    assert!(cookie_first.json["key_id"].is_null());
    let cookie_again = admin
        .clone()
        .with_header("idempotency-key", "abc-1")
        .post("/api/v1/test-key/idempotent", json!({"x": 1}))
        .await;
    assert_ne!(cookie_again.json["n"], cookie_first.json["n"]);
}

#[tokio::test]
async fn a_second_equal_call_at_the_same_time_gets_409() {
    let app = app().await;
    let admin = app.admin().await;
    let (token, _, _) = make_token(
        &admin,
        json!({"name": "Slow", "user_id": admin.user_id, "scopes": ["write:projects"]}),
    )
    .await;
    SLOW_ENTERED.store(0, Ordering::SeqCst);
    let first_key = key_client(&app, &token).with_header("idempotency-key", "slow-1");
    let first_task = {
        let key = first_key.clone();
        twb_core::tokio::spawn(async move {
            key.post("/api/v1/test-key/slow-idempotent", json!({"x": 1}))
                .await
        })
    };
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while SLOW_ENTERED.load(Ordering::SeqCst) == 0 && std::time::Instant::now() < deadline {
        twb_core::tokio::time::sleep(std::time::Duration::from_millis(5)).await;
    }
    assert_eq!(SLOW_ENTERED.load(Ordering::SeqCst), 1);
    let second = first_key
        .post("/api/v1/test-key/slow-idempotent", json!({"x": 1}))
        .await;
    assert_eq!(second.status, 409, "{}", second.json);
    assert_eq!(second.json["code"], "idempotency_in_progress");
    SLOW_GATE.add_permits(1);
    let first = first_task.await.unwrap();
    assert_eq!(first.status, 200, "{}", first.json);
    // When the first finished, the same call replays its reply.
    let replay = first_key
        .post("/api/v1/test-key/slow-idempotent", json!({"x": 1}))
        .await;
    assert_eq!(replay.status, 200);
    assert_eq!(replay.json, first.json);
}

#[tokio::test]
async fn a_server_error_is_not_kept_and_the_key_runs_again() {
    let app = app().await;
    let admin = app.admin().await;
    let (token, _, _) = make_token(
        &admin,
        json!({"name": "Fail", "user_id": admin.user_id, "scopes": ["write:projects"]}),
    )
    .await;
    let before = FAIL_CALLS.load(Ordering::SeqCst);
    let key = key_client(&app, &token).with_header("idempotency-key", "fail-1");
    let first = key
        .post("/api/v1/test-key/failing-idempotent", json!({"x": 1}))
        .await;
    assert_eq!(first.status, 500);
    let second = key
        .post("/api/v1/test-key/failing-idempotent", json!({"x": 1}))
        .await;
    assert_eq!(second.status, 500);
    assert_eq!(FAIL_CALLS.load(Ordering::SeqCst), before + 2);
    let rows: i64 = app
        .read(|r| {
            Ok(
                r.query_row("SELECT count(*) FROM api_idempotency_keys", [], |x| {
                    x.get(0)
                })?,
            )
        })
        .await;
    assert_eq!(rows, 0);
}

#[tokio::test]
async fn a_replay_hides_money_again_when_the_right_to_see_it_is_gone() {
    let app = app().await;
    let admin = app.admin().await;
    let (token, _, _) = make_token(
        &admin,
        json!({"name": "Money", "user_id": admin.user_id, "scopes": ["write:projects"]}),
    )
    .await;
    let key = key_client(&app, &token).with_header("idempotency-key", "money-1");
    let first = key
        .post("/api/v1/test-key/money-idempotent", json!({"x": 1}))
        .await;
    assert_eq!(first.status, 200, "{}", first.json);
    assert_eq!(first.json["tax_amount"], json!(12.5));
    let n = first.json["n"].clone();
    // Take `see_prices` away from the admin role.
    app.write(|tx| {
        tx.execute(
            "DELETE FROM role_permissions
             WHERE role_id = (SELECT id FROM roles WHERE name = 'admin')
               AND permission_id = (SELECT id FROM permissions WHERE name = 'see_prices')",
            [],
        )?;
        Ok(())
    })
    .await;
    let replay = key
        .post("/api/v1/test-key/money-idempotent", json!({"x": 1}))
        .await;
    assert_eq!(replay.status, 200, "{}", replay.json);
    assert_eq!(replay.json["n"], n);
    assert!(replay.json["tax_amount"].is_null(), "{}", replay.json);
}

#[tokio::test]
async fn a_rotated_key_keeps_its_end_date_and_the_default_is_shown_in_me() {
    let app = app().await;
    let admin = app.admin().await;
    let me = admin.get("/api/v1/me").await;
    assert_eq!(me.status, 200, "{}", me.json);
    assert_eq!(me.json["settings"]["api_token_default_expiry_days"], "90");
    let (token, id, created) = make_token(
        &admin,
        json!({"name": "Ends", "user_id": admin.user_id, "scopes": ["read:projects"], "expires_days": 30}),
    )
    .await;
    let end = created["api_token"]["expires_at"].clone();
    assert!(end.is_string(), "{end}");
    let rotated = admin
        .post(&format!("/api/v1/api-tokens/{id}/rotate"), json!({}))
        .await;
    assert_eq!(rotated.status, 200, "{}", rotated.json);
    assert_eq!(rotated.json["api_token"]["expires_at"], end);
    assert!(!token.is_empty());
}

#[tokio::test]
async fn cors_lists_the_idempotency_header_and_keeps_other_vary_values() {
    let app = app().await;
    let admin = app.admin().await;
    let reply = admin
        .clone()
        .with_header("origin", "http://localhost")
        .get("/api/v1/test-key/varied")
        .await;
    assert_eq!(reply.status, 200);
    let headers = &reply.headers;
    let allow = headers
        .get("access-control-allow-headers")
        .and_then(|v| v.to_str().ok())
        .unwrap_or_default();
    assert!(allow.contains("Idempotency-Key"), "{allow}");
    let varies: Vec<String> = headers
        .get_all("vary")
        .iter()
        .filter_map(|v| v.to_str().ok())
        .map(str::to_owned)
        .collect();
    let joined = varies.join(", ");
    assert!(joined.contains("Accept-Encoding"), "{joined}");
    assert!(joined.contains("Origin"), "{joined}");
    // An origin that is not allowed still says that the answer depends on Origin.
    let refused = admin
        .clone()
        .with_header("origin", "http://evil.test")
        .get("/api/v1/test-key/varied")
        .await;
    let joined = refused
        .headers
        .get_all("vary")
        .iter()
        .filter_map(|v| v.to_str().ok())
        .collect::<Vec<_>>()
        .join(", ");
    assert!(joined.contains("Origin"), "{joined}");
    // The preflight answer also names the idempotency header.
    let preflight = app
        .anonymous()
        .with_header("origin", "http://localhost")
        .send(Method::OPTIONS, "/api/v1/test-key/read", "", Vec::new())
        .await;
    let allow = preflight
        .headers
        .get("access-control-allow-headers")
        .and_then(|v| v.to_str().ok())
        .unwrap_or_default();
    assert!(allow.contains("Idempotency-Key"), "{allow}");
}
