//! The base through a small made-up area: hidden prices and costs, lists, settings, events, jobs, mail,
//! outside calls, live updates and API keys.

use std::sync::{Arc, Mutex};

use tokio_stream::StreamExt;
use twb_core::axum::http::StatusCode;
use twb_core::axum::response::Response;
use twb_core::serde_json::{Value, json};
use twb_core::testing::TestApp;
use twb_core::*;

const SPEC: ListSpec = ListSpec {
    select: "id, name, hourly_rate",
    from: "clients",
    sort: &[("name", "name")],
    price_sort: &[("hourly_rate", "default_hourly_rate")],
    default_sort: "name",
    search: &["name"],
    ..ListSpec::DEFAULT
};

async fn clients(c: Ctx, Query(q): Query<ListQuery>) -> Result<Json<Value>> {
    let user = c.user()?;
    c.read(move |r| {
        let spec = ListSpec { select: "id, name, default_hourly_rate", ..SPEC };
        let mut filter = Filter::new();
        filter.and(user.scope(r)?.clients("id"));
        let page = list(r, &user, &spec, &q, filter, |x| {
            let rate: Option<Dec4> = x.get(2)?;
            Ok(json!({"id": x.get::<_, i64>(0)?, "name": x.get::<_, String>(1)?, "hourly_rate": rate,
                      "nested": [{"margin": 5, "secret_amount": rate}]}))
        })?;
        Ok(Json(page.also_as("clients")?))
    })
    .await
}

async fn export(c: Ctx) -> Result<Response> {
    let user = c.user()?;
    let mut t = table::Table::new(
        "Clients",
        vec![
            table::Column::new("name", "Name"),
            table::Column::new("rate", "Rate").price(),
        ],
    );
    t.row(vec!["Acme".into(), Dec4::from_int(90)?.into()]);
    t.download(&user, table::ExportFormat::Csv, "clients", ',')
}

async fn announce(c: Ctx) -> Result<StatusCode> {
    c.write(|tx| tx.event("thing.made", json!({"id": 7})))
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn hook(c: Ctx) -> Result<Json<Value>> {
    c.write(|tx| tx.mail(&Mail::to("someone@example.test", "Hello", "Text")))
        .await?;
    Ok(Json(json!({"ok": true})))
}

fn area(heard: Arc<Mutex<Vec<i64>>>) -> Area {
    let ticks = Arc::new(Mutex::new(0));
    Area::new("probe")
        .price_keys(&["secret_amount"])
        .cost_keys(&["margin"])
        .permission(Permission {
            name: "see_probe",
            description: "Probe",
            category: "test",
            roles: &["admin", "user"],
        })
        .settings(&[
            Setting::secret("probe_key", "Key"),
            Setting::choice("probe_choice", &["a", "b"], "a", "Choice"),
            Setting::dec("daily_hour_limit", "10", "A column of the settings table"),
        ])
        .events(&["thing.made"])
        .settings_page("probe", &["probe_key", "probe_choice", "daily_hour_limit"])
        .second_step(|_, _, code| Ok(code == "123456"))
        .routes(|r| {
            r.get(
                "/api/v1/probe/clients",
                Need::perm("see_probe").token("read:clients"),
                clients,
            )
            .get("/api/v1/probe/export", Need::signed_in(), export)
            .post("/api/v1/probe/announce", Need::signed_in(), announce)
            .post("/api/v1/probe/hook", Need::public("test"), hook)
            .get("/api/v1/probe/admin", Need::admin(), || async {
                StatusCode::OK
            })
        })
        .listen("thing.*", move |_, event| {
            let heard = heard.clone();
            async move {
                heard
                    .lock()
                    .unwrap()
                    .push(event.payload["id"].as_i64().unwrap_or(0));
                Ok(())
            }
        })
        .job(Job::every("probe.tick", 60, move |_| {
            let ticks = ticks.clone();
            async move {
                let mut n = ticks.lock().unwrap();
                *n += 1;
                if *n > 1 {
                    Err(Error::invalid("second time"))
                } else {
                    Ok(())
                }
            }
        }))
}

async fn app() -> (TestApp, Arc<Mutex<Vec<i64>>>) {
    let heard = Arc::new(Mutex::new(Vec::new()));
    let app = TestApp::new(vec![area(heard.clone())]).await;
    app.write(|tx| {
        for (name, rate) in [("Beta", 100), ("Acme_1", 200)] {
            tx.execute(
                "INSERT INTO clients (name, default_hourly_rate, status, prepaid_reset_day, created_at, updated_at)
                 VALUES (?1, ?2, 'active', 1, ?3, ?3)",
                rusqlite::params![name, Dec4::from_int(rate)?, tx.now()],
            )?;
        }
        Ok(())
    })
    .await;
    (app, heard)
}

#[tokio::test]
async fn prices_and_costs_are_hidden_in_replies_sort_and_exports() {
    let (app, _) = app().await;
    let admin = app.admin().await;
    let seen = admin.get("/api/v1/probe/clients?sort=-hourly_rate").await;
    assert_eq!(seen.status, 200, "{}", seen.json);
    assert_eq!(seen.json["items"][0]["name"], "Acme_1");
    assert_eq!(seen.json["items"][0]["hourly_rate"], 200);
    assert_eq!(
        seen.json["items"][0]["nested"][0],
        json!({"margin": 5, "secret_amount": 200})
    );

    let viewer = app
        .with_permissions(&["see_probe", "view_all_clients"])
        .await;
    let hidden = viewer.get("/api/v1/probe/clients").await;
    assert_eq!(hidden.json["total"], 2, "{}", hidden.json);
    for list in ["items", "clients"] {
        assert_eq!(hidden.json[list][0]["hourly_rate"], Value::Null);
        assert_eq!(
            hidden.json[list][0]["nested"][0],
            json!({"margin": null, "secret_amount": null})
        );
    }
    assert_eq!(
        viewer
            .get("/api/v1/probe/clients?sort=hourly_rate")
            .await
            .status,
        400
    );
    assert_eq!(
        viewer
            .get("/api/v1/probe/clients?sort=id;drop")
            .await
            .status,
        400
    );
    assert_eq!(
        viewer.get("/api/v1/probe/export").await.text(),
        "\u{feff}Name\r\nAcme\r\n"
    );
    assert!(
        admin
            .get("/api/v1/probe/export")
            .await
            .text()
            .contains("Acme,90")
    );

    // The same through an API key of that person.
    let key = app.api_key(&viewer, &["read:*"]).await;
    assert_eq!(
        key.get("/api/v1/probe/clients").await.json["items"][0]["hourly_rate"],
        Value::Null
    );
}

#[tokio::test]
async fn lists_page_search_and_keep_to_the_scope() {
    let (app, _) = app().await;
    let admin = app.admin().await;
    let second = admin.get("/api/v1/probe/clients?per_page=1&page=2").await;
    assert_eq!(
        (
            second.json["total"].as_i64(),
            second.json["items"][0]["name"].as_str()
        ),
        (Some(2), Some("Beta"))
    );
    // `_` and `%` are searched as themselves.
    assert_eq!(
        admin.get("/api/v1/probe/clients?q=e_1").await.json["total"],
        1
    );
    assert_eq!(
        admin.get("/api/v1/probe/clients?q=%25").await.json["total"],
        0
    );
    assert_eq!(
        admin.get("/api/v1/probe/clients?per_page=5000").await.json["per_page"],
        100
    );
    assert_eq!(admin.get("/api/v1/probe/clients?page=x").await.status, 400);
    // A member sees only the clients they made.
    let member = app.member().await;
    assert_eq!(member.get("/api/v1/probe/clients").await.json["total"], 0);
    let id = member.user_id;
    app.write(move |tx| {
        tx.execute(
            "UPDATE clients SET created_by = ?1 WHERE name = 'Beta'",
            [id],
        )?;
        Ok(())
    })
    .await;
    assert_eq!(member.get("/api/v1/probe/clients").await.json["total"], 1);
}

#[tokio::test]
async fn permissions_and_keys_guard_the_doors() {
    let (app, _) = app().await;
    let nobody_special = app.with_permissions(&[]).await;
    assert_eq!(
        nobody_special.get("/api/v1/probe/clients").await.status,
        403
    );
    assert_eq!(nobody_special.get("/api/v1/probe/admin").await.status, 403);
    assert_eq!(
        app.admin().await.get("/api/v1/probe/admin").await.status,
        200
    );
    let member = app.member().await;
    assert_eq!(member.get("/api/v1/probe/clients").await.status, 200);
    let key = app.api_key(&member, &["read:clients"]).await;
    assert_eq!(key.get("/api/v1/probe/clients").await.status, 200);
    assert_eq!(key.get("/api/v1/probe/admin").await.status, 403);
    assert_eq!(
        key.clone()
            .with_header("x-forwarded-for", "192.0.2.1")
            .get("/api/v1/probe/clients")
            .await
            .status,
        200
    );
    let wrong = app.anonymous().with_header("x-api-key", "tt_nothing");
    assert_eq!(
        wrong.get("/api/v1/probe/clients").await.json["code"],
        "invalid_token"
    );
    for _ in 0..98 {
        key.get("/api/v1/probe/clients").await;
    }
    assert_eq!(key.get("/api/v1/probe/clients").await.status, 429);
    app.set_now("2026-03-04T10:02:00Z");
    assert_eq!(key.get("/api/v1/probe/clients").await.status, 200);
    let id = member.user_id;
    app.write(move |tx| {
        tx.execute("UPDATE users SET is_active = 0 WHERE id = ?1", [id])?;
        Ok(())
    })
    .await;
    assert_eq!(member.get("/api/v1/probe/clients").await.status, 401);
    assert_eq!(key.get("/api/v1/probe/clients").await.status, 401);
}

#[tokio::test]
async fn roles_get_their_permissions() {
    let (app, _) = app().await;
    let manager = app.manager().await;
    assert_eq!(
        manager.get("/api/v1/me").await.json["permissions"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|p| *p == "see_prices")
            .count(),
        1
    );
    let member = app.member().await;
    let permissions = member.get("/api/v1/me").await.json["permissions"].clone();
    assert!(
        permissions
            .as_array()
            .unwrap()
            .iter()
            .any(|p| p == "see_probe")
    );
    assert!(
        !permissions
            .as_array()
            .unwrap()
            .iter()
            .any(|p| p == "see_prices")
    );
}

#[tokio::test]
async fn settings_are_typed_and_secrets_are_sealed() {
    let (app, _) = app().await;
    let (key, limit, choice) = app
        .write(|tx| {
            tx.set_setting("probe_key", "very-secret-value")?;
            tx.set_setting("daily_hour_limit", "7.5")?;
            assert!(tx.set_setting("probe_choice", "c").is_err());
            assert!(tx.set_setting("never_declared", "1").is_err());
            Ok((
                tx.secret_setting("probe_key")?,
                tx.setting::<Dec4>("daily_hour_limit")?,
                tx.setting::<String>("probe_choice")?,
            ))
        })
        .await;
    assert_eq!(
        (key.as_str(), limit.to_string().as_str(), choice.as_str()),
        ("very-secret-value", "7.5", "a")
    );
    let (stored, column, log): (String, i64, String) = app
        .read(|r| {
            Ok((
                r.query_row(
                    "SELECT value FROM core_settings WHERE key = 'probe_key'",
                    [],
                    |x| x.get(0),
                )?,
                r.query_row("SELECT daily_hour_limit FROM settings", [], |x| x.get(0))?,
                r.query_row(
                    "SELECT group_concat(coalesce(full_new_state, '')) FROM audit_logs",
                    [],
                    |x| x.get(0),
                )?,
            ))
        })
        .await;
    assert!(stored.starts_with("sealed:v1:") && !stored.contains("very-secret"));
    assert_eq!(column, 75_000);
    assert!(!log.contains("very-secret"));
}

#[tokio::test]
async fn events_reach_listeners_and_live_screens() {
    let (app, heard) = app().await;
    let member = app.member().await;
    let mut screen = member.stream("/api/v1/live").await;
    assert_eq!(app.anonymous().get("/api/v1/live").await.status, 401);
    assert_eq!(
        member
            .post("/api/v1/probe/announce", Value::Null)
            .await
            .status,
        204
    );
    member.get("/api/v1/me").await;
    let frame = tokio::time::timeout(std::time::Duration::from_secs(5), screen.next())
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    // Unnamed, with the name and the id only, never the whole payload.
    let text = std::str::from_utf8(&frame)
        .unwrap()
        .strip_prefix("data: ")
        .unwrap();
    assert_eq!(
        serde_json::from_str::<Value>(text).unwrap(),
        json!({"event": "thing.made", "data": {"id": 7}})
    );
    assert_eq!(*heard.lock().unwrap(), [7]);
    assert_eq!(
        app.events().await,
        [("thing.made".to_owned(), json!({"id": 7}))]
    );
    let unknown = app.app.write(|tx| tx.event("thing.other", json!({}))).await;
    assert!(unknown.is_err());
}

#[tokio::test]
async fn jobs_record_their_last_run() {
    let (app, _) = app().await;
    app.run_job("probe.tick").await;
    let row = |name: &'static str| {
        app.read(move |r| {
            Ok(r.query_row(
                "SELECT last_started_at, ok, error FROM core_job_runs WHERE name = ?1",
                [name],
                |x| {
                    Ok((
                        x.get::<_, Instant>(0)?,
                        x.get::<_, bool>(1)?,
                        x.get::<_, Option<String>>(2)?,
                    ))
                },
            )?)
        })
    };
    assert_eq!(
        row("probe.tick").await,
        (Instant::parse("2026-03-04T10:00:00Z").unwrap(), true, None)
    );
    assert!(jobs::run_job(&app.app, "probe.tick").await.is_err());
    assert_eq!(
        (
            row("probe.tick").await.1,
            row("probe.tick").await.2.as_deref()
        ),
        (false, Some("second time"))
    );
    app.run_job("core.cleanup").await;
    app.run_job("core.mail").await;
}

#[tokio::test]
async fn mails_wait_in_the_queue_and_wrong_addresses_are_refused() {
    let (app, _) = app().await;
    assert_eq!(
        app.anonymous()
            .post("/api/v1/probe/hook", Value::Null)
            .await
            .status,
        401,
        "no user yet"
    );
    app.admin().await;
    assert_eq!(
        app.anonymous()
            .post("/api/v1/probe/hook", Value::Null)
            .await
            .status,
        200
    );
    let mails = app.mails().await;
    assert_eq!((mails.len(), mails[0].subject.as_str()), (1, "Hello"));
    assert_eq!(app.mails().await.len(), 1, "a mail goes out once");
    assert!(
        app.app
            .write(|tx| tx.mail(&Mail::to("not an address", "a", "b")))
            .await
            .is_err()
    );
}

#[tokio::test]
async fn outside_calls_are_guarded_and_can_go_to_a_stand_in() {
    let (app, _) = app().await;
    let refused = app
        .app
        .send(http::Request::get("http://127.0.0.1:1/x"))
        .await
        .unwrap_err();
    assert_eq!(refused.code, "private_address");
    let server = axum::Router::new().route(
        "/v1/hello",
        axum::routing::post(|body: String| async move { format!("got {body}") }),
    );
    app.stand_in(server).await;
    let reply = app
        .app
        .send(http::Request::post("https://api.example.com/v1/hello").body("text/plain", "hi"))
        .await
        .unwrap();
    assert_eq!((reply.status, reply.text().as_str()), (200, "got hi"));
}

/// A mail server that takes one mail and gives back what it got.
async fn stand_in_smtp() -> (u16, tokio::task::JoinHandle<String>) {
    use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let task = tokio::spawn(async move {
        let (socket, _) = listener.accept().await.unwrap();
        let (read, mut write) = socket.into_split();
        let mut lines = BufReader::new(read).lines();
        let mut got = String::new();
        let mut data = false;
        write.write_all(b"220 test\r\n").await.unwrap();
        while let Ok(Some(line)) = lines.next_line().await {
            got.push_str(&line);
            got.push('\n');
            let reply: &[u8] = if data {
                if line != "." {
                    continue;
                }
                data = false;
                b"250 taken\r\n"
            } else if line.starts_with("DATA") {
                data = true;
                b"354 go on\r\n"
            } else if line.starts_with("QUIT") {
                write.write_all(b"221 bye\r\n").await.unwrap();
                break;
            } else {
                b"250 ok\r\n"
            };
            write.write_all(reply).await.unwrap();
            if got.contains("\n.\n") {
                break;
            }
        }
        got
    });
    (port, task)
}

#[tokio::test]
async fn the_queue_is_sent_by_smtp() {
    let dir = std::env::temp_dir().join(format!("twb-smtp-{}", std::process::id()));
    let app = App::open(
        Options {
            data_dir: dir.clone(),
            trusted_proxies: vec![],
        },
        vec![],
    )
    .await
    .unwrap();
    let (port, server) = stand_in_smtp().await;
    app.write(move |tx| {
        tx.set_setting("mail_enabled", "true")?;
        tx.set_setting("mail_server", "127.0.0.1")?;
        tx.set_setting("allow_private_addresses", "true")?;
        tx.set_setting("mail_port", &port.to_string())?;
        tx.set_setting("mail_use_tls", "false")?;
        tx.set_setting("mail_default_sender", "office@example.test")?;
        let mut mail = Mail::to("someone@example.test", "Your bill", "See the file.");
        mail.attachments.push(mail::Attachment {
            filename: "bill.pdf".into(),
            mime: "application/pdf".into(),
            bytes: b"%PDF-".to_vec(),
        });
        tx.mail(&mail)
    })
    .await
    .unwrap();
    assert_eq!(mail::send_queue(&app).await.unwrap(), 1);
    let got = server.await.unwrap();
    assert!(
        got.contains("RCPT TO:<someone@example.test>")
            && got.contains("Subject: Your bill")
            && got.contains("bill.pdf"),
        "{got}"
    );
    assert_eq!(mail::send_queue(&app).await.unwrap(), 0);
    drop(app);
    let _ = std::fs::remove_dir_all(dir);
}

#[tokio::test]
async fn a_mail_server_with_a_private_address_needs_the_private_setting() {
    let dir = std::env::temp_dir().join(format!("twb-smtp-guard-{}", std::process::id()));
    let app = App::open(
        Options {
            data_dir: dir.clone(),
            trusted_proxies: vec![],
        },
        vec![],
    )
    .await
    .unwrap();
    app.write(|tx| {
        tx.set_setting("mail_enabled", "true")?;
        tx.set_setting("mail_server", "127.0.0.1")?;
        tx.set_setting("mail_use_tls", "false")?;
        tx.set_setting("mail_default_sender", "office@example.test")?;
        Ok(())
    })
    .await
    .unwrap();
    let mail = Mail::to("someone@example.test", "Your bill", "See the file.");
    let refused = mail::send_now(&app, &mail).await;
    let err = refused.expect_err("a private mail server is refused without the setting");
    assert_eq!(err.code, "private_address", "{}", err.message);
    app.write(|tx| {
        tx.set_setting("mail_server", "localhost")?;
        Ok(())
    })
    .await
    .unwrap();
    let refused = mail::send_now(&app, &mail).await;
    let err = refused.expect_err("localhost is a private address too");
    assert_eq!(err.code, "private_address", "{}", err.message);
    drop(app);
    let _ = std::fs::remove_dir_all(dir);
}

#[tokio::test]
async fn a_permission_taken_from_a_role_stays_away_after_a_restart() {
    let dir = std::env::temp_dir().join(format!("twb-seed-{}", std::process::id()));
    let options = Options {
        data_dir: dir.clone(),
        trusted_proxies: vec![],
    };
    let count = |app: App| async move {
        app.read(|r| {
            Ok(r.query_row(
                "SELECT count(*) FROM role_permissions rp JOIN roles r ON r.id = rp.role_id
                 JOIN permissions p ON p.id = rp.permission_id WHERE r.name = 'manager' AND p.name = 'see_prices'",
                [],
                |x| x.get::<_, i64>(0),
            )?)
        })
        .await
        .unwrap()
    };
    let app = App::open(options.clone(), vec![]).await.unwrap();
    assert_eq!(count(app.clone()).await, 1);
    app.write(|tx| {
        tx.execute("DELETE FROM role_permissions WHERE permission_id = (SELECT id FROM permissions WHERE name = 'see_prices')", [])?;
        Ok(())
    })
    .await
    .unwrap();
    drop(app);
    let again = App::open(options, vec![]).await.unwrap();
    assert_eq!(count(again.clone()).await, 0);
    drop(again);
    let _ = std::fs::remove_dir_all(dir);
}

#[tokio::test]
async fn the_doors_of_the_frame_answer_as_the_screens_expect() {
    let (app, _) = app().await;
    let member = app.member().await;
    let me = member.get("/api/v1/me").await.json;
    assert_eq!(me["user"]["name"], me["user"]["username"]);
    for (key, value) in [
        ("office_name", json!("Test Office")),
        ("week_start_day", json!(1)),
        ("theme", json!("system")),
        ("language", json!("en")),
        ("hours_format", json!("decimal")),
        ("time_format", json!("24h")),
    ] {
        assert_eq!(me["settings"][key], value, "{key}");
    }
    assert_eq!(
        member
            .patch("/api/v1/me/settings", json!({"theme": "dark"}))
            .await
            .status,
        200
    );
    assert_eq!(
        member
            .patch("/api/v1/me/settings", json!({"language": "de"}))
            .await
            .status,
        200
    );
    let me = member.get("/api/v1/me").await.json;
    assert_eq!(
        (
            me["settings"]["theme"].as_str(),
            me["settings"]["language"].as_str()
        ),
        (Some("dark"), Some("de"))
    );
    assert!(
        member
            .patch("/api/v1/me/settings", json!({"theme": "pink"}))
            .await
            .json["fields"]["theme"]
            .is_string()
    );

    let forgot = app
        .anonymous()
        .post("/api/v1/auth/forgot", json!({"identifier": "someone"}))
        .await;
    assert_eq!(
        (forgot.status, forgot.json["code"].as_str()),
        (501, Some("not_available"))
    );
    assert_eq!(forgot.json["fields"], json!({}));
}

#[tokio::test]
async fn a_settings_page_is_read_and_saved_at_one_address() {
    let (app, _) = app().await;
    let admin = app.admin().await;
    let page = "/api/v1/settings/probe";
    let saved = admin.put(page, json!({"probe_key": "hidden-value", "probe_choice": "b", "daily_hour_limit": "7.5", "other": 1})).await;
    assert_eq!(saved.status, 200, "{}", saved.json);
    assert_eq!(
        saved.json,
        json!({"probe_key": "", "probe_choice": "b", "daily_hour_limit": 7.5})
    );
    // The secret comes back empty from the screen and stays.
    admin.put(page, saved.json.clone()).await;
    assert_eq!(
        app.read(|r| r.secret_setting("probe_key")).await,
        "hidden-value"
    );
    // A null clears the secret (the Clear button); the change is in the activity log.
    let cleared = admin.put(page, json!({"probe_key": null})).await;
    assert_eq!(cleared.status, 200, "{}", cleared.json);
    assert_eq!(cleared.json["probe_key"], "");
    assert_eq!(app.read(|r| r.secret_setting("probe_key")).await, "");
    assert!(
        admin.put(page, json!({"probe_choice": "z"})).await.json["fields"]["probe_choice"]
            .is_string()
    );
    assert_eq!(app.member().await.get(page).await.status, 403);
    assert_eq!(admin.get("/api/v1/settings/none").await.status, 404);
}

#[tokio::test]
async fn network_and_diagnostics_pages_are_for_administrators_and_changes_are_logged() {
    let (app, _) = app().await;
    let admin = app.admin().await;
    let member = app.member().await;
    let chief = app.with_permissions(&["manage_settings"]).await;
    for page in ["/api/v1/settings/network", "/api/v1/settings/diagnostics"] {
        assert_eq!(member.get(page).await.status, 403, "{page}");
        assert_eq!(chief.get(page).await.status, 403, "{page}");
        assert_eq!(
            chief
                .put(page, json!({"allow_private_addresses": true}))
                .await
                .status,
            403,
            "{page}"
        );
    }
    let got = admin.get("/api/v1/settings/network").await;
    assert_eq!(got.status, 200, "{}", got.json);
    assert_eq!(got.json["allow_private_addresses"], false);
    let saved = admin
        .put(
            "/api/v1/settings/network",
            json!({"allow_private_addresses": true}),
        )
        .await;
    assert_eq!(saved.status, 200, "{}", saved.json);
    assert_eq!(saved.json["allow_private_addresses"], true);

    let diagnostics = admin
        .put(
            "/api/v1/settings/diagnostics",
            json!({"slow_query_log_ms": "25", "slow_request_log_ms": "50", "perf_query_profile": true}),
        )
        .await;
    assert_eq!(diagnostics.status, 200, "{}", diagnostics.json);
    assert_eq!(diagnostics.json["slow_query_log_ms"], 25);
    assert_eq!(diagnostics.json["slow_request_log_ms"], 50);
    assert_eq!(diagnostics.json["perf_query_profile"], true);
    let bad = admin
        .put(
            "/api/v1/settings/diagnostics",
            json!({"slow_query_log_ms": "-1"}),
        )
        .await;
    assert_eq!(bad.status, 400);
    assert!(bad.json["fields"]["slow_query_log_ms"].is_string());

    let logged: Vec<String> = app
        .read(|r| {
            let mut q = r.prepare(
                "SELECT entity_name FROM audit_logs WHERE entity_type = 'setting' AND entity_name IN
                 ('allow_private_addresses', 'slow_query_log_ms', 'slow_request_log_ms', 'perf_query_profile')
                 ORDER BY id",
            )?;
            let rows = q.query_map([], |x| x.get::<_, String>(0))?;
            Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
        })
        .await;
    assert_eq!(
        logged,
        vec![
            "allow_private_addresses",
            "slow_query_log_ms",
            "slow_request_log_ms",
            "perf_query_profile"
        ]
    );
}

#[tokio::test]
async fn the_second_step_is_asked_for_and_checked() {
    let (app, _) = app().await;
    let hash = auth::hash_password("a-test-password").unwrap();
    app.write(move |tx| {
        tx.execute(
            "INSERT INTO users (username, password_hash, two_factor_enabled, created_at) VALUES ('two', ?1, 1, ?2)",
            (hash, tx.now()),
        )?;
        Ok(())
    })
    .await;
    let nobody = app.anonymous();
    let login =
        |code: &str| json!({"username": "two", "password": "a-test-password", "code": code});
    for _ in 0..8 {
        let asked = nobody.post("/api/v1/auth/login", login("")).await;
        assert_eq!(
            (asked.status, &asked.json),
            (200, &json!({"second_step": true}))
        );
        assert!(!asked.headers.contains_key("set-cookie"));
    }
    let wrong = nobody.post("/api/v1/auth/login", login("000000")).await;
    assert_eq!(
        (wrong.status, wrong.json["code"].as_str()),
        (401, Some("wrong_code"))
    );
    let right = nobody.post("/api/v1/auth/login", login("123456")).await;
    assert!(
        right.status == 200 && right.headers.contains_key("set-cookie"),
        "{}",
        right.json
    );
}

#[tokio::test]
async fn an_area_takes_over_the_door_for_a_forgotten_password() {
    let area = Area::new("users").routes(|r| {
        r.post(
            "/api/v1/auth/forgot",
            Need::public("forgotten password"),
            || async { StatusCode::ACCEPTED },
        )
    });
    let app = TestApp::new(vec![area]).await;
    app.admin().await;
    assert_eq!(
        app.anonymous()
            .post("/api/v1/auth/forgot", json!({}))
            .await
            .status,
        202
    );
}

#[tokio::test]
async fn only_a_trusted_proxy_may_say_that_the_connection_is_safe() {
    let (app, _) = app().await;
    let hash = auth::hash_password("a-test-password").unwrap();
    app.write(move |tx| {
        tx.execute(
            "INSERT INTO users (username, password_hash, created_at) VALUES ('pat', ?1, ?2)",
            (hash, tx.now()),
        )?;
        Ok(())
    })
    .await;
    let through_proxy = app.anonymous().with_header("x-forwarded-proto", "https");
    let body = json!({"username": "pat", "password": "a-test-password"});
    let cookie = |reply: testing::Reply| {
        reply.headers["set-cookie"]
            .to_str()
            .unwrap()
            .contains("Secure")
    };
    assert!(!cookie(
        through_proxy.post("/api/v1/auth/login", body.clone()).await
    ));
    app.write(|tx| tx.set_setting("trusted_proxies", "127.0.0.1"))
        .await;
    assert!(cookie(through_proxy.post("/api/v1/auth/login", body).await));
}
