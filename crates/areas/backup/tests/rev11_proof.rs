//! Review rev11 proof: after a restore without the old secret key no sealed value made with that
//! key stays behind, only the secret parts of a service are cleared, and an unsealed token stays.
use std::io::Write;
use std::sync::Arc;

use twb_core::axum::http::Method;
use twb_core::rusqlite::{OptionalExtension, params};
use twb_core::serde_json::{Value, json};
use twb_core::testing::TestApp;

fn multipart_flag(backup_bytes: &[u8], without_key: bool) -> (String, Vec<u8>) {
    let boundary = "----twbtestrev11boundary";
    let mut body = Vec::new();
    write!(
        &mut body,
        "--{boundary}\r\nContent-Disposition: form-data; name=\"backup_file\"; filename=\"backup.zip\"\r\nContent-Type: application/zip\r\n\r\n"
    )
    .unwrap();
    body.extend_from_slice(backup_bytes);
    if without_key {
        write!(
            &mut body,
            "\r\n--{boundary}\r\nContent-Disposition: form-data; name=\"without_key\"\r\n\r\n1"
        )
        .unwrap();
    }
    write!(&mut body, "\r\n--{boundary}--\r\n").unwrap();
    (format!("multipart/form-data; boundary={boundary}"), body)
}

#[tokio::test]
async fn rev11_restore_without_key_what_stays_and_what_is_cleared() {
    let app = TestApp::new(vec![
        twb_backup::area(),
        twb_users::area(),
        twb_links::area(),
        twb_calsync::area(),
    ])
    .await;
    let admin = app.admin().await;
    let admin_id = admin.user_id;
    let now = "2026-03-04T10:00:00Z";
    let (gateway_id, calendar_id) = app
        .write(move |tx| {
            // A sealed one-time recovery link, made by `tx setup-link`.
            let recovery = tx.seal("recovery:1:9999999999:code")?;
            tx.execute(
                "INSERT INTO core_settings (key, value) VALUES ('core_recovery_link', ?1)",
                [recovery],
            )?;
            // An integration with one sealed secret and one plain setting.
            let secret = tx.seal("slack-secret")?;
            let config = json!({"sync_invoices": true, "webhook_secret": secret}).to_string();
            tx.execute(
                "INSERT INTO integrations (name, provider, is_global, is_active, config,
                     last_sync_status, created_at, updated_at)
                 VALUES ('Slack', 'slack', 1, 1, ?1, 'success', ?2, ?2)",
                params![config, now],
            )?;
            let integration_id = tx.last_insert_rowid();
            // One sealed token, one token that was never sealed, and plain extra data.
            let access = tx.seal("access-token")?;
            tx.execute(
                "INSERT INTO integration_credentials (integration_id, access_token, refresh_token,
                     token_type, extra_data, created_at, updated_at)
                 VALUES (?1, ?2, 'refresh-plain-token', 'Bearer', ?3, ?4, ?4)",
                params![
                    integration_id,
                    access,
                    json!({"authed_user": {"access_token": "xoxp-plain-token"}}).to_string(),
                    now
                ],
            )?;
            // Payment gateway: only the secret field is sealed; the public ids stay in the clear.
            let api_key = tx.seal("sk_secret")?;
            let gateway_config = json!({
                "api_key": api_key,
                "publishable_key": "pk_public",
                "webhook_id": "wh_1",
            })
            .to_string();
            tx.execute(
                "INSERT INTO payment_gateways (name, provider, config, is_active, is_test_mode,
                     created_at, updated_at)
                 VALUES ('Stripe', 'stripe', ?1, 1, 1, ?2, ?2)",
                params![gateway_config, now],
            )?;
            let gateway_id = tx.last_insert_rowid();
            // Calendar: a sealed access token, a plain refresh token and a plain sync cursor.
            let token = tx.seal("calendar-token")?;
            tx.execute(
                "INSERT INTO calendar_integrations (user_id, provider, access_token, refresh_token,
                     sync_settings, is_active, last_sync_status, sync_token, created_at, updated_at)
                 VALUES (?1, 'google', ?2, 'refresh-plain-token', '{}', 1, 'success', 'sync-cursor', ?3, ?3)",
                params![admin_id, token, now],
            )?;
            let calendar_id = tx.last_insert_rowid();
            Ok((gateway_id, calendar_id))
        })
        .await;

    let created = admin.post("/api/v1/backups", json!({})).await;
    assert_eq!(created.status, 201, "{}", created.json);
    let archive = Arc::new(std::fs::read(created.json["backup_path"].as_str().unwrap()).unwrap());
    app.app.replace_secret_key(&[5u8; 32]).unwrap();
    let (content_type, body) = multipart_flag(&archive, true);
    let restored = admin
        .send(Method::POST, "/api/v1/backups/restore", &content_type, body)
        .await;
    assert_eq!(restored.status, 200, "{}", restored.json);
    let enter: Vec<String> = restored.json["enter_again"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap().to_owned())
        .collect();
    assert!(
        enter.iter().any(|s| s == "Service connections"),
        "{enter:?}"
    );
    assert!(enter.iter().any(|s| s == "Payment gateways"), "{enter:?}");

    // No sealed value made with the old key is left anywhere in the core settings.
    let (recovery, sealed_left): (Option<String>, i64) = app
        .read(|r| {
            let value: Option<String> = r
                .query_row(
                    "SELECT value FROM core_settings WHERE key = 'core_recovery_link'",
                    [],
                    |x| x.get(0),
                )
                .optional()?;
            let left: i64 = r.query_row(
                "SELECT count(*) FROM core_settings WHERE value LIKE 'sealed:v1:%'",
                [],
                |x| x.get(0),
            )?;
            Ok((value, left))
        })
        .await;
    println!("RECOVERY left={recovery:?} sealed_left={sealed_left}");
    assert_eq!(
        recovery, None,
        "the recovery link sealed with the old key was removed"
    );
    assert_eq!(
        sealed_left, 0,
        "no sealed value of the old key stays behind"
    );

    let (gateway_config, gateway_active): (String, i64) = app
        .read(move |r| {
            Ok(r.query_row(
                "SELECT config, is_active FROM payment_gateways WHERE id = ?1",
                [gateway_id],
                |x| Ok((x.get(0)?, x.get(1)?)),
            )?)
        })
        .await;
    println!("GATEWAY config={gateway_config} active={gateway_active}");
    let gateway: Value = serde_json::from_str(&gateway_config).unwrap();
    assert_eq!(gateway["api_key"], "", "the sealed secret is cleared");
    assert_eq!(
        gateway["publishable_key"], "pk_public",
        "the non-secret publishable key stays"
    );
    assert_eq!(gateway["webhook_id"], "wh_1", "the non-secret id stays");
    assert_eq!(gateway_active, 0);

    let (extra, integration_active, integration_status): (Option<String>, i64, Option<String>) =
        app.read(|r| {
            Ok(r.query_row(
                "SELECT c.extra_data, i.is_active, i.last_sync_status FROM integration_credentials c
                 JOIN integrations i ON i.id = c.integration_id ORDER BY c.id LIMIT 1",
                [],
                |x| Ok((x.get(0)?, x.get(1)?, x.get(2)?)),
            )?)
        })
        .await;
    let extra: Value = serde_json::from_str(extra.as_deref().unwrap_or("{}")).unwrap();
    println!("CREDENTIALS extra_data={extra} integration_active={integration_active}");
    let (access, refresh): (Option<String>, Option<String>) = app
        .read(|r| {
            Ok(r.query_row(
                "SELECT access_token, refresh_token FROM integration_credentials ORDER BY id LIMIT 1",
                [],
                |x| Ok((x.get(0)?, x.get(1)?)),
            )?)
        })
        .await;
    assert_eq!(access, None, "the sealed token is cleared");
    assert_eq!(
        refresh.as_deref(),
        Some("refresh-plain-token"),
        "a token that was not sealed with the old key stays"
    );
    assert_eq!(integration_active, 0);
    assert_eq!(
        integration_status.as_deref(),
        Some("enter_again"),
        "the screen says enter again"
    );
    assert_eq!(
        extra["authed_user"]["access_token"], "xoxp-plain-token",
        "plain extra data was not sealed with the key and stays"
    );

    let (cal_access, cal_refresh, cal_cursor): (String, String, Option<String>) = app
        .read(move |r| {
            Ok(r.query_row(
                "SELECT access_token, coalesce(refresh_token, ''), sync_token
                 FROM calendar_integrations WHERE id = ?1",
                [calendar_id],
                |x| Ok((x.get(0)?, x.get(1)?, x.get(2)?)),
            )?)
        })
        .await;
    println!("CALENDAR access={cal_access:?} refresh={cal_refresh:?} cursor={cal_cursor:?}");
    assert_eq!(cal_access, "", "the sealed access token is cleared");
    assert_eq!(
        cal_refresh, "refresh-plain-token",
        "a refresh token that was not sealed with the old key stays"
    );
    assert_eq!(cal_cursor.as_deref(), Some("sync-cursor"));
}
