//! Reminders through the real doors and jobs. The clock is 2026-03-04 10:00 UTC, the money EUR.

use std::sync::{Arc, Mutex};

use aes_gcm::aead::Aead;
use aes_gcm::{Aes128Gcm, KeyInit};
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use hkdf::Hkdf;
use p256::SecretKey;
use p256::elliptic_curve::Generate;
use p256::elliptic_curve::sec1::{FromSec1Point, ToSec1Point};
use sha2::Sha256;
use twb_core::axum::Router;
use twb_core::axum::body::to_bytes;
use twb_core::axum::extract::Request;
use twb_core::axum::http::StatusCode;
use twb_core::rusqlite::params;
use twb_core::serde_json::{Value, json};
use twb_core::testing::{Client, TestApp};

const BASE: &str = "/api/v1/reminder-policies";

async fn app() -> TestApp {
    let app = TestApp::new(vec![
        twb_settings::area(),
        twb_users::area(),
        twb_taxes::area(),
        twb_entities::area(),
        twb_approvals::area(),
        twb_clients::area(),
        twb_prices::area(),
        twb_expenses::area(),
        twb_stock::area(),
        twb_bills::area(),
        twb_frame::area(),
        twb_quotes::area(),
        twb_portal::area(),
        twb_reminders::area(),
    ])
    .await;
    app.write(|tx| {
        tx.execute(
            "INSERT INTO clients (id, name, email, created_at, updated_at)
             VALUES (1, 'Acme', 'billing@acme.test', '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z'),
                    (2, 'Bolt', NULL, '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z')",
            [],
        )?;
        tx.execute(
            "INSERT INTO projects (id, name, client_id, hourly_rate, created_at, updated_at)
             VALUES (1, 'Web', 1, 1000000, '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z')",
            [],
        )?;
        Ok(())
    })
    .await;
    app
}

/// A bill as the bills area makes it.
#[allow(clippy::too_many_arguments)]
async fn bill(
    app: &TestApp,
    who: &Client,
    number: &str,
    client: i64,
    client_name: &str,
    client_email: Option<&str>,
    due: &str,
    status: &str,
    total: i64,
) -> i64 {
    let creator = who.user_id;
    let number = number.to_owned();
    let client_name = client_name.to_owned();
    let client_email = client_email.map(str::to_owned);
    let due = due.to_owned();
    let status = status.to_owned();
    app.write(move |tx| {
        let now = tx.now();
        tx.execute(
            "INSERT INTO invoices (invoice_number, client_id, client_name, client_email, project_id,
                 issue_date, due_date, status, subtotal, tax_rate, tax_amount, total_amount, currency_code,
                 payment_status, amount_paid, created_by, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, 1, '2026-02-01', ?5, ?6, ?7, 0, 0, ?7, 'EUR', 'unpaid', 0, ?8, ?9, ?9)",
            params![number, client, client_name, client_email, due, status, total, creator, now],
        )?;
        Ok(tx.last_insert_rowid())
    })
    .await
}

async fn policy(who: &Client, body: Value) -> Value {
    let reply = who.post(BASE, body).await;
    assert_eq!(reply.status, 201, "{}", reply.json);
    reply.json["policy"].clone()
}

#[derive(Debug, Clone)]
struct Seen {
    method: String,
    path: String,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
}

/// The push service stand-in: it refuses what RFC 8030 and RFC 8292 do not allow and answers
/// with the documented status.
fn capture_router(status: StatusCode, seen: Arc<Mutex<Vec<Seen>>>) -> Router {
    Router::new().fallback(move |request: Request| {
        let seen = seen.clone();
        async move {
            let method = request.method().to_string();
            let path = request.uri().path().to_owned();
            let headers: Vec<(String, String)> = request
                .headers()
                .iter()
                .map(|(k, v)| {
                    (
                        k.to_string(),
                        String::from_utf8_lossy(v.as_bytes()).into_owned(),
                    )
                })
                .collect();
            let body = to_bytes(request.into_body(), 1024 * 1024)
                .await
                .map(|b| b.to_vec())
                .unwrap_or_default();
            let record = Seen {
                method,
                path,
                headers,
                body,
            };
            let header = |name: &str| {
                record
                    .headers
                    .iter()
                    .find(|(k, _)| k.eq_ignore_ascii_case(name))
                    .map(|(_, v)| v.as_str())
            };
            let refusal = if record.method != "POST" {
                Some(StatusCode::METHOD_NOT_ALLOWED)
            } else if !header("authorization")
                .is_some_and(|v| v.starts_with("vapid t=") && v.contains(", k="))
            {
                Some(StatusCode::UNAUTHORIZED)
            } else if !header("ttl")
                .is_some_and(|v| !v.is_empty() && v.bytes().all(|b| b.is_ascii_digit()))
                || header("urgency")
                    .is_some_and(|v| !["very-low", "low", "normal", "high"].contains(&v))
            {
                Some(StatusCode::BAD_REQUEST)
            } else if header("content-encoding") != Some("aes128gcm") {
                Some(StatusCode::UNSUPPORTED_MEDIA_TYPE)
            } else if record.body.len() < 21 + 65 + 16
                || record.body[20] as usize != 65
                || record.body[16..20].iter().all(|b| *b == 0)
            {
                Some(StatusCode::BAD_REQUEST)
            } else {
                None
            };
            let answer = refusal.unwrap_or(status);
            seen.lock().unwrap().push(record);
            answer
        }
    })
}

fn header<'a>(seen: &'a Seen, name: &str) -> Option<&'a str> {
    seen.headers
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case(name))
        .map(|(_, v)| v.as_str())
}

fn b64(bytes: &[u8]) -> String {
    URL_SAFE_NO_PAD.encode(bytes)
}

/// The browser side of RFC 8291: the plaintext of a push message, with the receiver's secret key.
fn decrypt_push(receiver: &SecretKey, body: &[u8]) -> Vec<u8> {
    let salt = &body[..16];
    let key_len = body[20] as usize;
    let as_public_bytes = &body[21..21 + key_len];
    let ciphertext = &body[21 + key_len..];
    let ua_public = receiver.public_key().to_sec1_point(false);
    let as_public = p256::Sec1Point::from_bytes(as_public_bytes).unwrap();
    let as_public_key = p256::PublicKey::from_sec1_point(&as_public).unwrap();
    let shared =
        p256::ecdh::diffie_hellman(receiver.to_nonzero_scalar(), as_public_key.as_affine());
    let mut info = Vec::new();
    info.extend_from_slice(b"WebPush: info\0");
    info.extend_from_slice(ua_public.as_bytes());
    info.extend_from_slice(as_public_bytes);
    let auth = [7u8; 16];
    let extract = Hkdf::<Sha256>::new(Some(&auth), shared.raw_secret_bytes().as_slice());
    let mut ikm = [0u8; 32];
    extract.expand(&info, &mut ikm).unwrap();
    let prk = Hkdf::<Sha256>::new(Some(salt), &ikm);
    let mut cek = [0u8; 16];
    prk.expand(b"Content-Encoding: aes128gcm\0", &mut cek)
        .unwrap();
    let mut nonce = [0u8; 12];
    prk.expand(b"Content-Encoding: nonce\0", &mut nonce)
        .unwrap();
    let cipher = Aes128Gcm::new_from_slice(&cek).unwrap();
    let nonce_arr =
        aes_gcm::Nonce::<aes_gcm::aes::cipher::consts::U12>::try_from(&nonce[..]).unwrap();
    let mut plain = cipher.decrypt(&nonce_arr, ciphertext).unwrap();
    assert_eq!(plain.pop(), Some(0x02));
    plain
}

#[tokio::test]
async fn a_policy_keeps_its_levels_and_there_is_one_default() {
    let app = app().await;
    let admin = app.admin().await;
    let empty = admin.get(BASE).await;
    assert_eq!(empty.status, 200, "{}", empty.json);
    assert_eq!(empty.json["policies"], json!([]));

    let made = admin
        .post(
            BASE,
            json!({
                "name": "Standard",
                "is_default": true,
                "levels": [
                    { "days_offset": 3, "template_name": "friendly", "late_fee_type": "fixed", "late_fee_value": "5", "sort_order": 2, "active": true },
                    { "days_offset": -5, "template_name": "upcoming", "sort_order": 1, "active": true },
                    { "days_offset": 15, "late_fee_type": "percent_annual", "late_fee_value": "10", "sort_order": 3, "active": false }
                ],
            }),
        )
        .await;
    assert_eq!(made.status, 201, "{}", made.json);
    let first = &made.json["policy"];
    assert_eq!(first["name"], "Standard");
    assert_eq!(first["is_default"], true);
    assert_eq!(first["active"], true);
    assert_eq!(made.json["message"], "Reminder policy 'Standard' created.");
    let levels = first["levels"].as_array().unwrap();
    assert_eq!(levels.len(), 3);
    assert_eq!(levels[0]["days_offset"], -5);
    assert_eq!(levels[1]["late_fee_type"], "fixed");
    assert_eq!(levels[1]["late_fee_value"], 5);
    assert_eq!(levels[2]["late_fee_type"], "percent_annual");
    assert_eq!(levels[2]["active"], false);
    let first_id = first["id"].as_i64().unwrap();

    // A new default takes the place of the old one.
    let second = policy(
        &admin,
        json!({"name": "Later", "is_default": true, "levels": []}),
    )
    .await;
    let second_id = second["id"].as_i64().unwrap();
    let list = admin.get(BASE).await;
    let rows = list.json["policies"].as_array().unwrap();
    assert_eq!(rows[0]["id"], second_id);
    assert_eq!(rows[0]["is_default"], true);
    assert_eq!(
        rows.iter().find(|p| p["id"] == first_id).unwrap()["is_default"],
        false
    );

    // The old form field names are read too.
    let legacy = admin
        .post(
            BASE,
            json!({
                "name": "Legacy",
                "level_days_offset[]": [1, ""],
                "level_template_name[]": ["reminder"],
                "level_late_fee_type[]": ["fixed"],
                "level_late_fee_value[]": ["2.5"],
                "level_sort_order[]": [7],
                "level_active[]": ["1"],
            }),
        )
        .await;
    assert_eq!(legacy.status, 201, "{}", legacy.json);
    let legacy_levels = legacy.json["policy"]["levels"].as_array().unwrap();
    assert_eq!(legacy_levels.len(), 1);
    assert_eq!(legacy_levels[0]["days_offset"], 1);
    assert_eq!(legacy_levels[0]["sort_order"], 7);
    assert_eq!(legacy_levels[0]["active"], true);

    // Update replaces the levels and can switch the policy off.
    let changed = admin
        .put(
            &format!("{BASE}/{first_id}"),
            json!({
                "name": "Standard v2",
                "active": false,
                "is_default": true,
                "levels": [{ "days_offset": 7, "late_fee_type": "fixed", "late_fee_value": "1" }],
            }),
        )
        .await;
    assert_eq!(changed.status, 200, "{}", changed.json);
    let after = &changed.json["policy"];
    assert_eq!(after["name"], "Standard v2");
    assert_eq!(after["active"], false);
    assert_eq!(after["is_default"], true);
    assert_eq!(after["levels"].as_array().unwrap().len(), 1);
    assert_eq!(after["levels"][0]["days_offset"], 7);
    let second_now = admin.get(&format!("{BASE}/{second_id}")).await;
    assert_eq!(second_now.json["policy"]["is_default"], false);

    // A policy in use cannot be removed.
    let third = policy(&admin, json!({"name": "Used", "levels": []})).await;
    let third_id = third["id"].as_i64().unwrap();
    app.write(move |tx| {
        tx.execute(
            "UPDATE clients SET reminder_policy_id = ?1 WHERE id = 1",
            [third_id],
        )?;
        Ok(())
    })
    .await;
    let refused = admin.delete(&format!("{BASE}/{third_id}")).await;
    assert_eq!(refused.status, 409, "{}", refused.json);
    app.write(|tx| {
        tx.execute(
            "UPDATE clients SET reminder_policy_id = NULL WHERE id = 1",
            [],
        )?;
        Ok(())
    })
    .await;
    let removed = admin.delete(&format!("{BASE}/{third_id}")).await;
    assert_eq!(removed.status, 200, "{}", removed.json);
    assert_eq!(removed.json["message"], "Reminder policy 'Used' deleted.");
    assert_eq!(admin.get(&format!("{BASE}/{third_id}")).await.status, 404);
}

#[tokio::test]
async fn a_wrong_policy_is_refused_and_only_an_admin_may_use_the_doors() {
    let app = app().await;
    let admin = app.admin().await;
    let manager = app.manager().await;
    assert_eq!(app.anonymous().get(BASE).await.status, 401);
    assert_eq!(manager.get(BASE).await.status, 403);
    assert_eq!(
        manager.post(BASE, json!({"name": "Mine"})).await.status,
        403
    );
    let no_name = admin.post(BASE, json!({})).await;
    assert_eq!(no_name.status, 400, "{}", no_name.json);
    assert_eq!(no_name.json["code"], "validation_error");
    assert_eq!(no_name.json["fields"]["name"], "Policy name is required.");
    let blank = admin.post(BASE, json!({"name": "   "})).await;
    assert_eq!(blank.status, 400);
    let bad_fee = admin
        .post(
            BASE,
            json!({"name": "Bad", "levels": [{"days_offset": 1, "late_fee_type": "weekly"}]}),
        )
        .await;
    assert_eq!(bad_fee.status, 400, "{}", bad_fee.json);
    assert_eq!(
        bad_fee.json["fields"]["late_fee_type"],
        "Choose fixed or annual percent, or none."
    );
    let id = policy(&admin, json!({"name": "Fine"})).await["id"]
        .as_i64()
        .unwrap();
    assert_eq!(
        admin
            .put(&format!("{BASE}/{id}"), json!({"name": ""}))
            .await
            .status,
        400
    );
    assert_eq!(admin.delete(&format!("{BASE}/999")).await.status, 404);
    let names: Vec<String> = app
        .events()
        .await
        .into_iter()
        .map(|(name, _)| name)
        .collect();
    assert_eq!(names, ["reminder_policy.created"]);
    let actions: Vec<String> = app
        .read(|r| {
            let mut q = r.prepare(
                "SELECT action FROM audit_logs WHERE entity_type = 'reminder_policy' ORDER BY id",
            )?;
            let rows = q.query_map([], |x| x.get(0))?;
            Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
        })
        .await;
    assert_eq!(actions, ["created"]);
}

#[tokio::test]
async fn the_overdue_job_marks_bills_tells_the_office_and_the_portal_once() {
    let app = app().await;
    let _admin = app.admin().await;
    let creator = app.member().await;
    let number = "INV-2026-001";
    let overdue = bill(
        &app,
        &creator,
        number,
        1,
        "Acme",
        Some("billing@acme.test"),
        "2026-03-01",
        "sent",
        100_0000,
    )
    .await;
    // A second bill with no client and no mail address, already marked overdue earlier.
    let second = bill(
        &app,
        &creator,
        "INV-2026-002",
        2,
        "Bolt",
        None,
        "2026-03-02",
        "overdue",
        50_0000,
    )
    .await;
    // A bill that is not due yet stays as it is.
    let later = bill(
        &app,
        &creator,
        "INV-2026-003",
        1,
        "Acme",
        Some("billing@acme.test"),
        "2026-03-10",
        "sent",
        10_0000,
    )
    .await;
    app.run_job("check_overdue_invoices").await;

    async fn status(app: &TestApp, id: i64) -> String {
        app.read(move |r| {
            Ok(
                r.query_row("SELECT status FROM invoices WHERE id = ?1", [id], |x| {
                    x.get::<_, String>(0)
                })?,
            )
        })
        .await
    }
    assert_eq!(status(&app, overdue).await, "overdue");
    assert_eq!(status(&app, second).await, "overdue");
    assert_eq!(status(&app, later).await, "sent");

    let events: Vec<String> = app
        .events()
        .await
        .into_iter()
        .map(|(name, _)| name)
        .collect();
    assert_eq!(events[0], "invoice.overdue");
    // The portal notice goes through the portal function: one for each bill, never twice.
    assert_eq!(
        events
            .iter()
            .filter(|name| name.as_str() == "client_notification.created")
            .count(),
        2,
        "one portal notice for each bill: {events:?}"
    );
    assert!(
        events.iter().all(|name| matches!(
            name.as_str(),
            "invoice.overdue" | "client_notification.created" | "portal.refresh"
        )),
        "{events:?}"
    );
    let payload: Value = app
        .events()
        .await
        .into_iter()
        .find(|(name, _)| name == "invoice.overdue")
        .map(|(_, payload)| payload)
        .unwrap();
    assert_eq!(payload["invoice_id"], overdue);

    // The creator and the admin get one mail each; the second bill has no client to tell.
    let mails = app.mails().await;
    let subjects: Vec<String> = mails.iter().map(|m| m.subject.clone()).collect();
    assert!(
        subjects.contains(&"Invoice INV-2026-001 is 3 days overdue".to_owned()),
        "{subjects:?}"
    );
    assert!(
        subjects.contains(&"Invoice INV-2026-002 is 2 days overdue".to_owned()),
        "{subjects:?}"
    );
    assert_eq!(
        mails
            .iter()
            .filter(|m| m.subject == "Invoice INV-2026-001 is 3 days overdue")
            .count(),
        2,
        "creator and admin"
    );
    let first_mail = mails
        .iter()
        .find(|m| m.subject == "Invoice INV-2026-001 is 3 days overdue")
        .unwrap();
    assert!(first_mail.text.contains("Invoice Details:"));
    assert!(first_mail.text.contains("Client: Acme"));
    assert!(first_mail.text.contains("Amount: EUR 100.00"));
    assert!(
        first_mail
            .html
            .as_deref()
            .unwrap_or_default()
            .contains("Invoice Overdue")
    );
    assert!(mails.iter().all(|m| !m.subject.contains("INV-2026-003")));
    let _ = number;

    // One in-app notice in the client portal for each bill with a client.
    let notifications: Vec<(i64, String, String)> = app
        .read(|r| {
            let mut q =
                r.prepare("SELECT client_id, type, title FROM client_notifications ORDER BY id")?;
            let rows = q.query_map([], |x| Ok((x.get(0)?, x.get(1)?, x.get(2)?)))?;
            Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
        })
        .await;
    assert_eq!(notifications.len(), 2);
    assert_eq!(notifications[0].0, 1);
    assert_eq!(notifications[0].1, "invoice_overdue");
    assert_eq!(notifications[0].2, "Overdue Invoice: INV-2026-001");
    let message: String = app
        .read(|r| {
            Ok(r.query_row(
                "SELECT message FROM client_notifications WHERE client_id = 1",
                [],
                |x| x.get(0),
            )?)
        })
        .await;
    assert_eq!(
        message,
        "Invoice INV-2026-001 is 3 days overdue. Amount: 100.00 EUR."
    );

    // Safe to run twice: no second mail, no second notice.
    let mail_count = mails.len();
    let all_before: i64 = app
        .read(|r| {
            Ok(
                r.query_row("SELECT count(*) FROM client_notifications", [], |x| {
                    x.get::<_, i64>(0)
                })?,
            )
        })
        .await;
    app.run_job("check_overdue_invoices").await;
    assert_eq!(app.mails().await.len(), mail_count);
    let all_after: i64 = app
        .read(|r| {
            Ok(
                r.query_row("SELECT count(*) FROM client_notifications", [], |x| {
                    x.get::<_, i64>(0)
                })?,
            )
        })
        .await;
    assert_eq!(all_after, all_before);
}

#[tokio::test]
async fn a_person_who_turned_off_overdue_mail_gets_none() {
    let app = app().await;
    let admin_id = app.admin().await.user_id;
    let creator = app.member().await;
    let creator_id = creator.user_id;
    app.write(move |tx| {
        tx.execute(
            "UPDATE users SET notification_overdue_invoices = 0 WHERE id = ?1",
            [admin_id],
        )?;
        Ok(())
    })
    .await;
    bill(
        &app,
        &creator,
        "INV-1",
        1,
        "Acme",
        None,
        "2026-03-01",
        "sent",
        100_0000,
    )
    .await;
    app.run_job("check_overdue_invoices").await;
    let mails = app.mails().await;
    assert_eq!(mails.len(), 1, "{mails:?}");
    assert!(mails[0].to[0].starts_with("member"));
    // The creator's own switch counts too.
    let second = bill(
        &app,
        &creator,
        "INV-2",
        1,
        "Acme",
        None,
        "2026-03-01",
        "sent",
        100_0000,
    )
    .await;
    assert_ne!(second, 0);
    app.write(move |tx| {
        tx.execute(
            "UPDATE users SET notification_overdue_invoices = 0 WHERE id = ?1",
            [creator_id],
        )?;
        Ok(())
    })
    .await;
    app.run_job("check_overdue_invoices").await;
    assert_eq!(
        app.mails().await.len(),
        1,
        "nobody asked for the mail any more"
    );
}

#[tokio::test]
async fn due_reminder_levels_send_once_and_add_their_late_fees() {
    let app = app().await;
    let admin = app.admin().await;
    // Only the reminder mails of the levels, not the overdue notice of the office.
    app.write(|tx| {
        tx.execute("UPDATE users SET notification_overdue_invoices = 0", [])?;
        Ok(())
    })
    .await;
    policy(
        &admin,
        json!({
            "name": "Standard",
            "is_default": true,
            "levels": [
                { "days_offset": -5, "template_name": "upcoming", "active": true },
                { "days_offset": 0, "template_name": "due", "late_fee_type": "fixed", "late_fee_value": "5", "active": true },
                { "days_offset": 5, "late_fee_type": "percent_annual", "late_fee_value": "10", "active": true },
                { "days_offset": 30, "late_fee_type": "fixed", "late_fee_value": "99", "active": true }
            ],
        }),
    )
    .await;
    let id = bill(
        &app,
        &admin,
        "INV-2026-010",
        1,
        "Acme",
        Some("billing@acme.test"),
        "2026-03-04",
        "sent",
        1000_0000,
    )
    .await;
    app.run_job("check_overdue_invoices").await;

    let mails = app.mails().await;
    assert_eq!(
        mails.len(),
        2,
        "{:?}",
        mails.iter().map(|m| &m.subject).collect::<Vec<_>>()
    );
    let subjects: Vec<&str> = mails.iter().map(|m| m.subject.as_str()).collect();
    assert!(subjects.contains(&"Upcoming invoice due – INV-2026-010 (due in 5 days)"));
    assert!(subjects.contains(&"Payment reminder – invoice INV-2026-010 (0 days overdue)"));
    let reminder = mails
        .iter()
        .find(|m| m.subject.contains("0 days overdue"))
        .unwrap();
    assert_eq!(reminder.to, ["billing@acme.test"]);
    assert!(reminder.text.contains("Amount due: EUR 1000.00"));
    assert!(reminder.text.contains("Due date: 2026-03-04"));
    assert!(
        reminder
            .html
            .as_deref()
            .unwrap()
            .contains("Payment Reminder")
    );
    assert_eq!(reminder.attachments.len(), 1);
    assert_eq!(reminder.attachments[0].mime, "application/pdf");
    let upcoming = mails
        .iter()
        .find(|m| m.subject.contains("due in 5 days"))
        .unwrap();
    assert!(
        upcoming
            .html
            .as_deref()
            .unwrap()
            .contains("Upcoming Invoice Due")
    );

    let fee: i64 = app
        .read(move |r| {
            Ok(r.query_row(
                "SELECT late_fee_amount FROM invoices WHERE id = ?1",
                [id],
                |x| x.get(0),
            )?)
        })
        .await;
    assert_eq!(fee, 5_0000, "the fixed level added 5.00");
    let schedules: Vec<(i64, String)> = app
        .read(move |r| {
            let mut q = r.prepare(
                "SELECT days_offset, coalesce(template_name, '') FROM invoice_reminder_schedules
                 WHERE invoice_id = ?1 ORDER BY days_offset",
            )?;
            let rows = q.query_map([id], |x| Ok((x.get(0)?, x.get(1)?)))?;
            Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
        })
        .await;
    assert_eq!(
        schedules,
        [(-5, "upcoming".to_owned()), (0, "due".to_owned())]
    );
    let emailed: i64 = app
        .read(move |r| {
            Ok(r.query_row(
                "SELECT count(*) FROM invoice_emails WHERE invoice_id = ?1",
                [id],
                |x| x.get(0),
            )?)
        })
        .await;
    assert_eq!(emailed, 2);

    // Five days later the annual 10 % level fires: 1000 * 10 % / 365 * 5 = 1.37.
    app.set_now("2026-03-09T10:00:00Z");
    app.run_job("check_overdue_invoices").await;
    let mails = app.mails().await;
    assert_eq!(
        mails.len(),
        3,
        "{:?}",
        mails.iter().map(|m| &m.subject).collect::<Vec<_>>()
    );
    assert_eq!(
        mails[2].subject,
        "Payment reminder – invoice INV-2026-010 (5 days overdue)"
    );
    let fee: i64 = app
        .read(move |r| {
            Ok(r.query_row(
                "SELECT late_fee_amount FROM invoices WHERE id = ?1",
                [id],
                |x| x.get(0),
            )?)
        })
        .await;
    assert_eq!(fee, 6_3700, "5.00 + 1.37");

    // Safe to run twice on the same day: no third mail and no second fee.
    app.run_job("check_overdue_invoices").await;
    assert_eq!(app.mails().await.len(), 3);
    let fee_again: i64 = app
        .read(move |r| {
            Ok(r.query_row(
                "SELECT late_fee_amount FROM invoices WHERE id = ?1",
                [id],
                |x| x.get(0),
            )?)
        })
        .await;
    assert_eq!(fee_again, 6_3700);
}

#[tokio::test]
async fn the_policy_of_a_bill_is_its_own_then_its_clients_then_the_default() {
    let app = app().await;
    let admin = app.admin().await;
    let default = policy(
        &admin,
        json!({"name": "Default", "is_default": true, "levels": [{"days_offset": 0, "late_fee_type": "fixed", "late_fee_value": "1"}]}),
    )
    .await;
    let client_policy = policy(
        &admin,
        json!({"name": "Client", "levels": [{"days_offset": 0, "late_fee_type": "fixed", "late_fee_value": "2"}]}),
    )
    .await;
    let invoice_policy = policy(
        &admin,
        json!({"name": "Invoice", "levels": [{"days_offset": 0, "late_fee_type": "fixed", "late_fee_value": "4"}]}),
    )
    .await;
    let default_id = default["id"].as_i64().unwrap();
    let client_policy_id = client_policy["id"].as_i64().unwrap();
    let invoice_policy_id = invoice_policy["id"].as_i64().unwrap();
    app.write(move |tx| {
        tx.execute(
            "UPDATE clients SET reminder_policy_id = ?1 WHERE id = 1",
            [client_policy_id],
        )?;
        Ok(())
    })
    .await;
    // Client 1 has the client policy; its bill overrides it.
    let with_client = bill(
        &app,
        &admin,
        "INV-A",
        1,
        "Acme",
        None,
        "2026-03-04",
        "sent",
        100_0000,
    )
    .await;
    let with_own = bill(
        &app,
        &admin,
        "INV-B",
        1,
        "Acme",
        None,
        "2026-03-04",
        "sent",
        100_0000,
    )
    .await;
    let with_default = bill(
        &app,
        &admin,
        "INV-C",
        2,
        "Bolt",
        None,
        "2026-03-04",
        "sent",
        100_0000,
    )
    .await;
    app.write(move |tx| {
        tx.execute(
            "UPDATE invoices SET reminder_policy_id = ?1 WHERE id = ?2",
            [invoice_policy_id, with_own],
        )?;
        Ok(())
    })
    .await;
    app.run_job("check_overdue_invoices").await;
    let fees: Vec<(i64, i64)> = app
        .read(move |r| {
            let mut out = Vec::new();
            for id in [with_client, with_own, with_default] {
                let fee: i64 = r.query_row(
                    "SELECT late_fee_amount FROM invoices WHERE id = ?1",
                    [id],
                    |x| x.get(0),
                )?;
                out.push((id, fee));
            }
            Ok(out)
        })
        .await;
    assert_eq!(
        fees.iter().map(|(_, fee)| *fee).collect::<Vec<_>>(),
        [2_0000, 4_0000, 1_0000]
    );
    let _ = default_id;

    // A switched-off policy or level does nothing; a closed default falls back to nothing.
    app.write(|tx| {
        tx.execute("UPDATE reminder_policies SET active = 0", [])?;
        Ok(())
    })
    .await;
    let quiet = bill(
        &app,
        &admin,
        "INV-D",
        2,
        "Bolt",
        None,
        "2026-03-04",
        "sent",
        100_0000,
    )
    .await;
    app.run_job("check_overdue_invoices").await;
    let fee: i64 = app
        .read(move |r| {
            Ok(r.query_row(
                "SELECT late_fee_amount FROM invoices WHERE id = ?1",
                [quiet],
                |x| x.get(0),
            )?)
        })
        .await;
    assert_eq!(fee, 0);
}

#[tokio::test]
async fn a_bill_without_an_address_is_marked_and_fined_without_a_mail() {
    let app = app().await;
    let admin = app.admin().await;
    policy(
        &admin,
        json!({"name": "Default", "is_default": true, "levels": [{"days_offset": 0, "late_fee_type": "fixed", "late_fee_value": "3"}]}),
    )
    .await;
    let id = bill(
        &app,
        &admin,
        "INV-N",
        2,
        "Bolt",
        None,
        "2026-03-04",
        "sent",
        100_0000,
    )
    .await;
    app.run_job("check_overdue_invoices").await;
    assert!(app.mails().await.is_empty());
    let (fee, schedule): (i64, i64) = app
        .read(move |r| {
            let fee: i64 = r.query_row("SELECT late_fee_amount FROM invoices WHERE id = ?1", [id], |x| x.get(0))?;
            let schedule: i64 = r.query_row(
                "SELECT count(*) FROM invoice_reminder_schedules WHERE invoice_id = ?1 AND last_sent_at IS NOT NULL",
                [id],
                |x| x.get(0),
            )?;
            Ok((fee, schedule))
        })
        .await;
    assert_eq!((fee, schedule), (3_0000, 1));
    let emails: i64 = app
        .read(|r| Ok(r.query_row("SELECT count(*) FROM invoice_emails", [], |x| x.get(0))?))
        .await;
    assert_eq!(emails, 0);
}

#[tokio::test]
async fn smart_reminder_push_sends_the_notice_encrypted_with_vapid() {
    let app = app().await;
    let ann = app.member().await;
    let user_id = ann.user_id;
    // The receiver (browser) key pair and its auth secret.
    let receiver = SecretKey::generate();
    let ua_public = receiver.public_key().to_sec1_point(false);
    let auth = [7u8; 16];
    app.write(move |tx| {
        tx.execute(
            "UPDATE users SET smart_notifications_enabled = 1, smart_notify_end_of_day = 1,
                 smart_notify_end_of_day_time = '10:00', timezone = 'UTC' WHERE id = ?1",
            [user_id],
        )?;
        tx.execute(
            "INSERT INTO push_subscriptions (user_id, endpoint, keys, platform, created_at, updated_at)
             VALUES (?1, 'https://push.example.test/send/abc', ?2, 'web', ?3, ?3)",
            params![
                user_id,
                json!({"p256dh": b64(ua_public.as_bytes()), "auth": b64(&auth)}).to_string(),
                tx.now()
            ],
        )?;
        Ok(())
    })
    .await;

    // Without VAPID keys the job does nothing, as the old program did.
    let seen = Arc::new(Mutex::new(Vec::new()));
    app.stand_in(capture_router(StatusCode::CREATED, seen.clone()))
        .await;
    app.run_job("smart_reminder_push").await;
    assert!(seen.lock().unwrap().is_empty());

    // Configure the office's VAPID keys.
    let server_key = SecretKey::generate();
    let server_public = server_key.public_key().to_sec1_point(false);
    let private_b64 = b64(&server_key.to_bytes());
    let public_b64 = b64(server_public.as_bytes());
    let keys = (private_b64, public_b64.clone());
    app.write(move |tx| {
        tx.set_setting("vapid_private_key", &keys.0)?;
        tx.set_setting("vapid_public_key", &keys.1)?;
        tx.set_setting("vapid_contact_email", "ops@example.test")?;
        Ok(())
    })
    .await;
    app.run_job("smart_reminder_push").await;
    let requests = seen.lock().unwrap().clone();
    assert_eq!(requests.len(), 1, "{requests:?}");
    let request = &requests[0];
    assert_eq!(request.method, "POST");
    assert_eq!(request.path, "/send/abc");
    assert_eq!(header(request, "content-encoding"), Some("aes128gcm"));
    assert_eq!(header(request, "ttl"), Some("2419200"));
    let authorization = header(request, "authorization").unwrap();
    assert!(authorization.starts_with("vapid t="), "{authorization}");
    assert!(
        authorization.contains(&format!(", k={public_b64}")),
        "{authorization}"
    );
    let plain = decrypt_push(&receiver, &request.body);
    let payload: Value = serde_json::from_slice(&plain).unwrap();
    assert_eq!(payload["kind"], "end_of_day_reminder");
    assert_eq!(payload["title"], "End of day");
    assert_eq!(payload["type"], "info");
    assert_eq!(
        payload["action"],
        json!({"label": "View today's entries", "url": "/time-entries"})
    );
    assert!(payload["message"].as_str().unwrap().contains("logged"));
    let used = app
        .read(move |r| {
            Ok(r.query_row(
                "SELECT last_used_at IS NOT NULL FROM push_subscriptions WHERE user_id = ?1",
                [user_id],
                |x| x.get::<_, bool>(0),
            )?)
        })
        .await;
    assert!(used);

    // Too many requests (429): the subscription stays for the next run.
    let seen_busy = Arc::new(Mutex::new(Vec::new()));
    app.stand_in(capture_router(
        StatusCode::TOO_MANY_REQUESTS,
        seen_busy.clone(),
    ))
    .await;
    app.run_job("smart_reminder_push").await;
    assert_eq!(seen_busy.lock().unwrap().len(), 1);
    let still: i64 = app
        .read(move |r| {
            Ok(r.query_row(
                "SELECT count(*) FROM push_subscriptions WHERE user_id = ?1",
                [user_id],
                |x| x.get(0),
            )?)
        })
        .await;
    assert_eq!(still, 1);

    // A subscription the push service forgot (410) is removed.
    let seen_gone = Arc::new(Mutex::new(Vec::new()));
    app.stand_in(capture_router(StatusCode::GONE, seen_gone.clone()))
        .await;
    app.run_job("smart_reminder_push").await;
    assert_eq!(seen_gone.lock().unwrap().len(), 1);
    let left: i64 = app
        .read(move |r| {
            Ok(r.query_row(
                "SELECT count(*) FROM push_subscriptions WHERE user_id = ?1",
                [user_id],
                |x| x.get(0),
            )?)
        })
        .await;
    assert_eq!(left, 0);
}
