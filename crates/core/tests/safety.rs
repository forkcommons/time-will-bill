//! Faults that were found in the base, one test for each.

use twb_core::serde_json::json;
use twb_core::testing::TestApp;
use twb_core::*;

fn owner() -> Area {
    Area::new("owner")
        .price_keys(&["fee_of_owner"])
        .cost_keys(&["cost_of_owner"])
}

#[tokio::test]
async fn a_price_key_of_one_area_is_hidden_in_the_replies_of_all() {
    let other = Area::new("other").routes(|r| {
        r.get("/api/v1/other", Need::signed_in(), || async {
            Json(json!({"fee_of_owner": 5, "cost_of_owner": 6}))
        })
    });
    let app = TestApp::new(vec![owner(), other]).await;
    let member = app.member().await;
    assert_eq!(
        member.get("/api/v1/other").await.json,
        json!({"fee_of_owner": null, "cost_of_owner": null})
    );
}

/// A person with a password, for the sign-in door.
async fn with_password(app: &TestApp, name: &'static str) {
    let hash = auth::hash_password("a-test-password").unwrap();
    app.write(move |tx| {
        tx.execute(
            "INSERT INTO users (username, password_hash, created_at) VALUES (?1, ?2, ?3)",
            (name, hash, tx.now()),
        )?;
        Ok(())
    })
    .await;
}

fn login(name: &str, password: &str) -> twb_core::serde_json::Value {
    json!({"username": name, "password": password})
}

#[tokio::test]
async fn every_forwarded_for_line_is_read() {
    let app = TestApp::new(vec![]).await;
    app.admin().await;
    app.write(|tx| tx.set_setting("trusted_proxies", "127.0.0.1"))
        .await;
    // The first line comes from the visitor, the second is added by the proxy.
    app.anonymous()
        .with_header("x-forwarded-for", "203.0.113.5")
        .with_header("x-forwarded-for", "192.0.2.9")
        .post("/api/v1/auth/login", login("nobody", "wrong-password"))
        .await;
    let seen: String = app
        .read(|r| {
            Ok(
                r.query_row("SELECT ip_address FROM core_login_attempts", [], |x| {
                    x.get(0)
                })?,
            )
        })
        .await;
    assert_eq!(seen, "192.0.2.9");
}

#[tokio::test]
async fn the_cookie_is_secure_when_the_web_address_is_https() {
    let app = TestApp::new(vec![]).await;
    with_password(&app, "pat").await;
    app.write(|tx| tx.set_setting("app_base_url", "https://office.example.com"))
        .await;
    // The same host as app_base_url: the cookie keeps Secure.
    let reply = app
        .anonymous()
        .with_header("host", "office.example.com")
        .post("/api/v1/auth/login", login("pat", "a-test-password"))
        .await;
    assert!(
        reply.headers["set-cookie"]
            .to_str()
            .unwrap()
            .contains("; Secure")
    );
    // Through a trusted proxy that says https: also Secure, on any host.
    app.write(|tx| tx.set_setting("trusted_proxies", "127.0.0.1"))
        .await;
    let reply = app
        .anonymous()
        .with_header("host", "192.168.1.10:8088")
        .with_header("x-forwarded-for", "192.0.2.9")
        .with_header("x-forwarded-proto", "https")
        .post("/api/v1/auth/login", login("pat", "a-test-password"))
        .await;
    assert!(
        reply.headers["set-cookie"]
            .to_str()
            .unwrap()
            .contains("; Secure")
    );
}

#[tokio::test]
async fn a_plain_office_network_address_gets_a_cookie_without_secure() {
    let app = TestApp::new(vec![]).await;
    with_password(&app, "pat").await;
    app.write(|tx| tx.set_setting("app_base_url", "https://office.example.com"))
        .await;
    let reply = app
        .anonymous()
        .with_header("host", "192.168.1.10:8088")
        .post("/api/v1/auth/login", login("pat", "a-test-password"))
        .await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    let cookie = reply.headers["set-cookie"].to_str().unwrap();
    assert!(cookie.contains("HttpOnly") && !cookie.contains("; Secure"));
}

fn open_doors() -> Area {
    async fn who(c: Ctx) -> Result<Json<twb_core::serde_json::Value>> {
        Ok(Json(json!({"person": c.user().ok().map(|u| u.id)})))
    }
    Area::new("doors").routes(|r| {
        r.get("/api/v1/open", Need::public("test"), who)
            .get(
                "/api/v1/open-for-keys",
                Need::public("test").token("read:x"),
                who,
            )
            .post("/api/v1/open", Need::public("test"), who)
    })
}

#[tokio::test]
async fn a_key_is_a_person_on_an_open_door_only_with_the_scope_of_the_door() {
    let app = TestApp::new(vec![open_doors()]).await;
    let member = app.member().await;
    let key = app.api_key(&member, &["read:x"]).await;
    let other = app.api_key(&member, &["read:y"]).await;
    assert_eq!(key.get("/api/v1/open").await.json["person"], json!(null));
    assert_eq!(
        other.get("/api/v1/open-for-keys").await.json["person"],
        json!(null)
    );
    assert_eq!(
        key.get("/api/v1/open-for-keys").await.json["person"],
        member.user_id
    );
}

#[tokio::test]
async fn a_change_on_an_open_door_needs_the_header_when_there_is_a_session() {
    let app = TestApp::new(vec![open_doors()]).await;
    let member = app.member().await;
    let forged = member.clone().without_header("x-twb");
    assert_eq!(forged.post("/api/v1/open", json!({})).await.status, 403);
    assert_eq!(forged.get("/api/v1/open").await.status, 200);
    assert_eq!(member.post("/api/v1/open", json!({})).await.status, 200);
    let nobody = app.anonymous().without_header("x-twb");
    assert_eq!(nobody.post("/api/v1/open", json!({})).await.status, 200);
}

#[tokio::test]
async fn others_cannot_lock_a_person_out() {
    let app = TestApp::new(vec![]).await;
    with_password(&app, "pat").await;
    app.write(|tx| tx.set_setting("trusted_proxies", "127.0.0.1"))
        .await;
    let from = |ip: &str| {
        app.anonymous()
            .with_header("x-forwarded-for", ip.to_owned())
    };
    let door = "/api/v1/auth/login";
    // One address is stopped after 5 wrong tries for a name.
    let guesser = from("192.0.2.1");
    for _ in 0..5 {
        assert_eq!(
            guesser
                .post(door, login("pat", "wrong-password"))
                .await
                .status,
            401
        );
    }
    assert_eq!(
        guesser
            .post(door, login("pat", "a-test-password"))
            .await
            .status,
        429
    );
    // More tries from other addresses only slow down: the right password still works.
    for n in 2..5 {
        let other = from(&format!("192.0.2.{n}"));
        assert_eq!(
            other
                .post(door, login("pat", "wrong-password"))
                .await
                .status,
            401
        );
    }
    let started = std::time::Instant::now();
    assert_eq!(
        from("192.0.2.50")
            .post(door, login("pat", "a-test-password"))
            .await
            .status,
        200
    );
    assert!(started.elapsed() >= std::time::Duration::from_millis(500));
    // One address that tries many names has a higher limit of its own.
    let sprayer = from("198.51.100.1");
    for n in 0..30 {
        assert_eq!(
            sprayer
                .post(door, login(&format!("name{n}"), "wrong-password"))
                .await
                .status,
            401
        );
    }
    assert_eq!(
        sprayer
            .post(door, login("name99", "wrong-password"))
            .await
            .status,
        429
    );
}

#[tokio::test]
async fn forwarded_headers_from_an_unknown_proxy_give_a_warning() {
    let app = TestApp::new(vec![]).await;
    let admin = app.admin().await;
    let status = "/api/v1/system/status";
    assert_eq!(admin.get(status).await.json["warnings"], json!([]));
    app.anonymous()
        .with_header("x-forwarded-for", "192.0.2.1")
        .get("/api/v1/health")
        .await;
    let warnings = admin.get(status).await.json["warnings"].clone();
    assert_eq!(warnings.as_array().map(Vec::len), Some(1), "{warnings}");
    assert!(warnings[0].as_str().unwrap().contains("127.0.0.1"));
    assert_eq!(app.member().await.get(status).await.status, 403);
}

fn setup(code: Option<&str>) -> twb_core::serde_json::Value {
    json!({"office_name": "A Test Office", "username": "owner", "password": "a-test-password", "code": code})
}

#[tokio::test]
async fn the_first_setup_always_needs_the_code_of_the_link() {
    let app = TestApp::new(vec![]).await;
    let here = app.anonymous();
    let state = here.get("/api/v1/setup/state").await.json;
    assert_eq!(state["code_required"], true);
    // Even a browser that looks as if it were on this computer.
    let refused = here.post("/api/v1/setup", setup(None)).await;
    assert_eq!(refused.status, 400, "{}", refused.json);
    assert!(refused.json["fields"]["code"].is_string());

    let link = app
        .app
        .setup_link("http://127.0.0.1:8088")
        .unwrap()
        .unwrap();
    let (start, code) = link.split_once("#code=").unwrap();
    assert_eq!(start, "http://127.0.0.1:8088/setup");
    let file = app.app.data_dir().join(twb_core::SETUP_LINK_FILE);
    assert_eq!(std::fs::read_to_string(&file).unwrap().trim(), link);
    assert_eq!(
        here.post("/api/v1/setup", setup(Some(code))).await.status,
        201
    );
    // The code ends with the first admin.
    assert!(!file.exists());
    assert_eq!(app.app.setup_link("http://127.0.0.1:8088").unwrap(), None);
}

#[tokio::test]
async fn the_setup_link_stays_the_same_after_a_restart() {
    let dir = std::env::temp_dir().join(format!("twb-link-{}", std::process::id()));
    let options = Options {
        data_dir: dir.clone(),
        trusted_proxies: vec![],
    };
    let first = App::open(options.clone(), vec![]).await.unwrap();
    let link = first.setup_link("http://127.0.0.1:1").unwrap();
    drop(first);
    let again = App::open(options, vec![]).await.unwrap();
    assert_eq!(again.setup_link("http://127.0.0.1:1").unwrap(), link);
    drop(again);
    let _ = std::fs::remove_dir_all(dir);
}

#[cfg(unix)]
#[tokio::test]
async fn only_the_user_of_the_program_can_read_the_data_folder() {
    use std::os::unix::fs::PermissionsExt;
    let dir = std::env::temp_dir().join(format!("twb-modes-{}", std::process::id()));
    let options = Options {
        data_dir: dir.clone(),
        trusted_proxies: vec![],
    };
    let app = App::open(options.clone(), vec![]).await.unwrap();
    let mode =
        |path: &std::path::Path| std::fs::metadata(path).unwrap().permissions().mode() & 0o777;
    let kept = app
        .files()
        .save("test", "a.txt", b"text", files::Rules::DOCUMENTS)
        .await
        .unwrap();
    let file = app.files().path(&kept.path).unwrap();
    for folder in [&dir, &dir.join("files"), &dir.join("files/test")] {
        assert_eq!(mode(folder), 0o700, "{}", folder.display());
    }
    for name in [
        "twb.db",
        "twb.db-wal",
        "twb.db-shm",
        "secret.key",
        "setup.code",
    ] {
        assert_eq!(mode(&dir.join(name)), 0o600, "{name}");
    }
    assert_eq!(mode(&file), 0o600);
    drop(app);
    // A data folder from before is closed at the next start.
    for (path, open) in [
        (dir.clone(), 0o755),
        (dir.join("twb.db"), 0o644),
        (file.clone(), 0o644),
    ] {
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(open)).unwrap();
    }
    let again = App::open(options, vec![]).await.unwrap();
    assert_eq!(
        (mode(&dir), mode(&dir.join("twb.db")), mode(&file)),
        (0o700, 0o600, 0o600)
    );
    drop(again);
    let _ = std::fs::remove_dir_all(&dir);
}

fn news() -> Area {
    Area::new("news").events(&["news.made"]).routes(|r| {
        r.get("/api/v1/news", Need::perm("view_projects"), || async {
            Json(json!({}))
        })
    })
}

type Screen = twb_core::axum::body::BodyDataStream;

/// The next live message as text; `None` when the stream ended, "" when nothing came.
async fn heard(screen: &mut Screen) -> Option<String> {
    use tokio_stream::StreamExt;
    match tokio::time::timeout(std::time::Duration::from_millis(700), screen.next()).await {
        Ok(frame) => Some(String::from_utf8_lossy(&frame?.unwrap()).into_owned()),
        Err(_) => Some(String::new()),
    }
}

/// Writes the event and has it handed on.
async fn tell(app: &TestApp, id: i64, audience: Audience) {
    app.write(move |tx| tx.event_for("news.made", json!({"id": id}), &audience))
        .await;
    app.anonymous().get("/api/v1/health").await;
}

#[tokio::test]
async fn live_updates_go_only_to_people_who_may_see_them() {
    let app = TestApp::new(vec![news()]).await;
    let ann = app.with_permissions(&["view_projects"]).await;
    let bob = app
        .with_permissions(&["view_projects", "view_all_reports"])
        .await;
    let outsider = app.with_permissions(&[]).await;
    let live = "/api/v1/live";
    let (mut a, mut b, mut o) = (
        ann.stream(live).await,
        bob.stream(live).await,
        outsider.stream(live).await,
    );
    tell(&app, 1, Audience::new()).await;
    assert!(heard(&mut a).await.unwrap().contains("news.made"));
    assert!(heard(&mut b).await.unwrap().contains("news.made"));
    assert_eq!(heard(&mut o).await.unwrap(), "", "not a user of the area");
    tell(&app, 2, Audience::new().user(ann.user_id)).await;
    assert!(heard(&mut a).await.unwrap().contains("\"id\":2"));
    assert_eq!(heard(&mut b).await.unwrap(), "");
    tell(
        &app,
        3,
        Audience::new().user(ann.user_id).or_can("view_all_reports"),
    )
    .await;
    assert!(heard(&mut a).await.unwrap().contains("\"id\":3"));
    assert!(heard(&mut b).await.unwrap().contains("\"id\":3"));
    tell(&app, 4, Audience::new().permission("view_all_reports")).await;
    assert_eq!(heard(&mut a).await.unwrap(), "");
    assert!(heard(&mut b).await.unwrap().contains("\"id\":4"));
    // A client that the person may not see.
    tell(&app, 5, Audience::new().client(1)).await;
    assert_eq!(heard(&mut a).await.unwrap(), "");
}

#[tokio::test]
async fn an_open_live_stream_ends_with_the_session() {
    let app = TestApp::new(vec![news()]).await;
    let ann = app.with_permissions(&["view_projects"]).await;
    let bob = app.with_permissions(&["view_projects"]).await;
    let mut a = ann.stream("/api/v1/live").await;
    let mut b = bob.stream("/api/v1/live").await;
    ann.post("/api/v1/auth/logout", json!(null)).await;
    assert_eq!(heard(&mut a).await, None, "signed out");
    let id = bob.user_id;
    app.write(move |tx| {
        tx.execute("UPDATE users SET is_active = 0 WHERE id = ?1", [id])?;
        Ok(())
    })
    .await;
    tell(&app, 1, Audience::new()).await;
    assert_eq!(heard(&mut b).await, None, "archived");
}

#[tokio::test]
async fn a_price_setting_is_hidden_in_the_log_like_other_prices() {
    let area = Area::new("shop")
        .price_keys(&["shop_price"])
        .settings(&[Setting::dec("shop_price", "0", "Price")]);
    let app = TestApp::new(vec![area]).await;
    let member = app.member().await;
    app.write(|tx| tx.set_setting("shop_price", "12.5")).await;
    let id = member.user_id;
    let (before, after) = app
        .read(move |r| {
            let user = User::load(r, id)?.unwrap();
            let (old, new): (String, String) = r.query_row(
                "SELECT full_old_state, full_new_state FROM audit_logs WHERE entity_name = 'shop_price'",
                [],
                |x| Ok((x.get(0)?, x.get(1)?)),
            )?;
            let mut old: twb_core::serde_json::Value = twb_core::serde_json::from_str(&old)?;
            let mut new: twb_core::serde_json::Value = twb_core::serde_json::from_str(&new)?;
            r.hide_money(&mut old, &user);
            r.hide_money(&mut new, &user);
            Ok((old, new))
        })
        .await;
    assert_eq!(
        (before, after),
        (json!({"shop_price": null}), json!({"shop_price": null}))
    );
}

#[tokio::test]
async fn a_person_who_must_change_the_password_can_do_nothing_else() {
    let users = Area::new("users").routes(|r| {
        r.post(
            "/api/v1/auth/change-password",
            Need::signed_in(),
            || async { Json(json!({})) },
        )
    });
    let app = TestApp::new(vec![open_doors(), users]).await;
    let admin = app.admin().await;
    let key = app.api_key(&admin, &["read:x"]).await;
    let id = admin.user_id;
    app.write(move |tx| {
        tx.execute(
            "UPDATE users SET password_change_required = 1 WHERE id = ?1",
            [id],
        )?;
        Ok(())
    })
    .await;
    let refused = admin.get("/api/v1/openapi.json").await;
    assert_eq!(
        (refused.status, refused.json["code"].as_str()),
        (403, Some("password_change_required"))
    );
    assert_eq!(admin.get("/api/v1/live").await.status, 403);
    assert_eq!(
        admin
            .patch("/api/v1/me/settings", json!({"theme": "dark"}))
            .await
            .status,
        403
    );
    // On an open door the person counts as nobody.
    assert_eq!(admin.get("/api/v1/open").await.json["person"], json!(null));
    assert_eq!(
        key.get("/api/v1/open-for-keys").await.json["person"],
        json!(null)
    );
    let me = admin.get("/api/v1/me").await;
    assert_eq!(me.status, 200);
    assert_eq!(me.json["user"]["password_change_required"], true);
    assert_eq!(me.json["user"]["has_password"], false);
    assert_eq!(me.json["user"]["auth_provider"], "local");
    assert_eq!(
        admin
            .post("/api/v1/auth/change-password", json!({}))
            .await
            .status,
        200
    );
    assert_eq!(
        admin.post("/api/v1/auth/logout", json!(null)).await.status,
        204
    );
}

fn slow(ms: u64) {
    std::thread::sleep(std::time::Duration::from_millis(ms));
}

#[tokio::test]
async fn a_cancelled_request_keeps_its_connection_until_it_is_done() {
    let app = TestApp::new(vec![]).await;
    for _ in 0..4 {
        let (started, wait) = tokio::sync::oneshot::channel();
        let program = app.app.clone();
        let task = tokio::spawn(async move {
            program
                .read(move |_| {
                    let _ = started.send(());
                    slow(200);
                    Ok(())
                })
                .await
        });
        wait.await.unwrap();
        task.abort();
    }
    assert!(app.app.read(|_| Ok(())).await.is_ok());
}

#[tokio::test]
async fn a_cancelled_change_still_hands_on_its_events() {
    let heard = std::sync::Arc::new(tokio::sync::Notify::new());
    let ears = heard.clone();
    let area = Area::new("e")
        .events(&["e.made"])
        .listen("e.made", move |_, _| {
            let ears = ears.clone();
            async move {
                ears.notify_one();
                Ok(())
            }
        });
    let app = TestApp::new(vec![area]).await;
    app.app.start();
    tokio::time::sleep(std::time::Duration::from_millis(200)).await;
    let (started, wait) = tokio::sync::oneshot::channel();
    let program = app.app.clone();
    let task = tokio::spawn(async move {
        program
            .write(move |tx| {
                let _ = started.send(());
                slow(200);
                tx.event("e.made", json!({"id": 1}))
            })
            .await
    });
    wait.await.unwrap();
    task.abort();
    let told = tokio::time::timeout(std::time::Duration::from_secs(3), heard.notified()).await;
    app.app.stop();
    assert!(told.is_ok());
}

#[tokio::test]
async fn a_listener_that_panics_does_not_stop_the_others() {
    let heard = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let ears = heard.clone();
    let area = Area::new("e")
        .events(&["e.made"])
        .listen("e.made", |_, _| async { panic!("a fault in a listener") })
        .listen("e.made", move |_, event| {
            let ears = ears.clone();
            async move {
                ears.lock()
                    .unwrap()
                    .push(event.payload["id"].as_i64().unwrap());
                Ok(())
            }
        });
    let app = TestApp::new(vec![area]).await;
    for id in 1..3 {
        app.write(move |tx| tx.event("e.made", json!({"id": id})))
            .await;
        app.anonymous().get("/api/v1/health").await;
    }
    assert_eq!(*heard.lock().unwrap(), [1, 2]);
}

#[tokio::test]
async fn a_failed_listener_is_tried_again_for_days_and_alone() {
    use std::sync::atomic::{AtomicBool, Ordering};
    let broken = std::sync::Arc::new(AtomicBool::new(true));
    let good = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let tried = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let (ears, is_broken, log) = (good.clone(), broken.clone(), tried.clone());
    let area = Area::new("e")
        .events(&["e.made"])
        .listen("e.made", move |_, event| {
            let ears = ears.clone();
            async move {
                ears.lock()
                    .unwrap()
                    .push(event.payload["id"].as_i64().unwrap());
                Ok(())
            }
        })
        .listen("e.*", move |_, event| {
            let (is_broken, log) = (is_broken.clone(), log.clone());
            async move {
                log.lock()
                    .unwrap()
                    .push(event.payload["id"].as_i64().unwrap());
                if is_broken.load(Ordering::Relaxed) {
                    Err(Error::invalid("not now"))
                } else {
                    Ok(())
                }
            }
        });
    let app = TestApp::new(vec![area]).await;
    let admin = app.admin().await;
    for id in 1..3 {
        app.write(move |tx| tx.event("e.made", json!({"id": id})))
            .await;
    }
    // A request has the events handed on.
    let hand_on = || admin.get("/api/v1/health");
    for _ in 0..8 {
        hand_on().await;
    }
    // The listener that works got each once; the other one is not hammered, and keeps the order.
    assert_eq!(*good.lock().unwrap(), [1, 2]);
    assert_eq!(*tried.lock().unwrap(), [1]);
    app.set_now("2026-03-04T10:00:06Z");
    hand_on().await;
    assert_eq!(*tried.lock().unwrap(), [1, 1]);
    // Almost two days later it is still tried; after that the event is given up.
    let status = "/api/v1/system/status";
    let mut now = Instant::parse("2026-03-04T10:00:06Z").unwrap();
    let mut hours = 0;
    while admin.get(status).await.json["failed_events"]
        .as_array()
        .unwrap()
        .len()
        < 2
    {
        now = now.add_seconds(3600);
        hours += 1;
        assert!(hours < 120, "never given up");
        app.set_now(&now.to_string());
        hand_on().await;
    }
    assert!(hours >= 90, "both events had their two days, {hours} h");
    assert_eq!(
        tried.lock().unwrap().iter().filter(|id| **id == 1).count(),
        12
    );
    assert_eq!(*good.lock().unwrap(), [1, 2]);
    assert_eq!(hand_on().await.json["failed_events"], 2);
    let failed = admin.get(status).await.json["failed_events"].clone();
    assert_eq!(failed[0]["name"], "e.made");
    assert_eq!(failed[0]["error"], "not now");
    // "Try again" is for admins.
    let again = format!("/api/v1/system/events/{}/retry", failed[0]["id"]);
    assert_eq!(app.member().await.post(&again, json!({})).await.status, 403);
    broken.store(false, Ordering::Relaxed);
    assert_eq!(admin.post(&again, json!({})).await.status, 200);
    assert_eq!(hand_on().await.json["failed_events"], 1);
}

#[tokio::test]
async fn stop_waits_for_the_item_in_work_and_starts_no_other() {
    let (started, mut begun) = tokio::sync::mpsc::unbounded_channel();
    let done = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let log = done.clone();
    let area = Area::new("e")
        .events(&["e.made"])
        .listen("e.made", move |_, event| {
            let (started, log) = (started.clone(), log.clone());
            async move {
                let _ = started.send(());
                tokio::time::sleep(std::time::Duration::from_millis(400)).await;
                log.lock()
                    .unwrap()
                    .push(event.payload["id"].as_i64().unwrap());
                Ok(())
            }
        });
    let app = TestApp::new(vec![area]).await;
    app.write(|tx| {
        tx.event("e.made", json!({"id": 1}))?;
        tx.event("e.made", json!({"id": 2}))?;
        tx.mail(&Mail::to("someone@example.test", "Hello", "Text"))
    })
    .await;
    app.app.start();
    begun.recv().await.unwrap();
    app.app.shutdown().await;
    assert_eq!(*done.lock().unwrap(), [1]);
    assert_eq!(
        mail::send_queue(&app.app).await.unwrap(),
        0,
        "no mail after stop"
    );
}

#[tokio::test]
async fn a_very_long_text_does_not_stop_the_excel_export() {
    let app = TestApp::new(vec![]).await;
    let admin = app.admin().await;
    let id = admin.user_id;
    let user = app.read(move |r| Ok(User::load(r, id)?.unwrap())).await;
    let mut t = table::Table::new("Notes", vec![table::Column::new("note", "Note")]);
    t.row(vec!["é".repeat(40_000).into()]);
    assert!(
        t.download(&user, table::ExportFormat::Xlsx, "notes", ',')
            .is_ok()
    );
}

async fn names(c: Ctx, Query(q): Query<ListQuery>) -> Result<Json<Page<i64>>> {
    let user = c.user()?;
    c.read(move |r| {
        let spec = ListSpec {
            select: "p.id",
            from: "probe_names p",
            sort: &[("kind", "p.kind"), ("name", "p.name")],
            default_sort: "kind",
            search: &["p.name"],
            ..ListSpec::DEFAULT
        };
        Ok(Json(list(r, &user, &spec, &q, Filter::new(), |x| {
            x.get(0)
        })?))
    })
    .await
}

/// A table of names; its index gives equal kinds back with the highest id first.
async fn with_names() -> (TestApp, testing::Client) {
    let area = Area::new("n").routes(|r| r.get("/api/v1/names", Need::signed_in(), names));
    let app = TestApp::new(vec![area]).await;
    app.write(|tx| {
        tx.execute_batch(
            "CREATE TABLE probe_names (id INTEGER PRIMARY KEY, kind TEXT, name TEXT);
             CREATE INDEX ix_probe ON probe_names (kind, id DESC, name);
             INSERT INTO probe_names VALUES (1, 'a', 'École Verte'), (2, 'a', 'Straße'), (3, 'a', 'ÅRHUS');",
        )?;
        Ok(())
    })
    .await;
    let admin = app.admin().await;
    (app, admin)
}

#[tokio::test]
async fn search_ignores_case_in_every_language() {
    let (_app, admin) = with_names().await;
    for (q, id) in [
        ("%C3%A9cole", 1),
        ("%C3%85rhus", 3),
        ("%C3%A5rhus", 3),
        ("STRA%C3%9FE", 2),
    ] {
        let found = admin.get(&format!("/api/v1/names?q={q}")).await.json;
        assert_eq!(found["items"], json!([id]), "{q}: {found}");
    }
}

#[tokio::test]
async fn rows_that_sort_the_same_have_a_fixed_order() {
    let (_app, admin) = with_names().await;
    assert_eq!(
        admin.get("/api/v1/names").await.json["items"],
        json!([1, 2, 3])
    );
    let pages = [
        admin.get("/api/v1/names?per_page=2").await.json["items"].clone(),
        admin.get("/api/v1/names?per_page=2&page=2").await.json["items"].clone(),
    ];
    assert_eq!(pages, [json!([1, 2]), json!([3])]);
}

#[tokio::test]
async fn settings_refuse_unknown_zones_currencies_and_numbers_out_of_range() {
    let app = TestApp::new(vec![]).await;
    for (key, wrong, right) in [
        ("timezone", "Europe/Roma", "Europe/Rome"),
        ("currency", "EUX", "CHF"),
        ("mail_port", "70000", "465"),
        ("mail_port", "0", "25"),
    ] {
        let (refused, taken) = app
            .write(move |tx| {
                Ok((
                    tx.set_setting(key, wrong).is_err(),
                    tx.set_setting(key, right).is_ok(),
                ))
            })
            .await;
        assert!(refused && taken, "{key} = {wrong}: {refused} {taken}");
    }
    // The first setup refuses them too.
    let new = TestApp::new(vec![]).await;
    let mut body = setup(Some(&new.setup_code()));
    body["currency"] = json!("EUX");
    let reply = new.anonymous().post("/api/v1/setup", body).await;
    assert!(
        reply.json["fields"]["currency"].is_string(),
        "{}",
        reply.json
    );
}

#[tokio::test]
async fn the_price_filter_keeps_the_fields_of_an_error_reply() {
    async fn broken() -> Result<Json<twb_core::serde_json::Value>> {
        Err(Error::field("fee_of_owner", "Enter a number."))
    }
    let area = owner().routes(|r| r.get("/api/v1/shop-broken", Need::signed_in(), broken));
    let app = TestApp::new(vec![area]).await;
    let member = app.member().await;
    let reply = member.get("/api/v1/shop-broken").await;
    assert_eq!(reply.status, 400, "{}", reply.json);
    assert_eq!(reply.json["fields"]["fee_of_owner"], "Enter a number.");
}

#[tokio::test]
async fn an_event_with_a_text_id_does_not_stop_delivery() {
    let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let ears = seen.clone();
    let area = Area::new("textid")
        .events(&["text.made"])
        .listen("text.made", move |_, e| {
            let ears = ears.clone();
            async move {
                ears.lock().unwrap().push(e.id);
                Ok(())
            }
        });
    let app = TestApp::new(vec![area]).await;
    app.write(|tx| tx.event("text.made", json!({"id": "not-a-number"})))
        .await;
    app.write(|tx| tx.event("text.made", json!({"id": 7})))
        .await;
    // A request hands the events on; before, the text id made the read fail.
    app.anonymous().get("/api/v1/health").await;
    assert_eq!(seen.lock().unwrap().len(), 2);
}

#[tokio::test]
async fn the_setup_link_uses_the_web_address_when_it_is_set() {
    let app = TestApp::new(vec![]).await;
    app.write(|tx| tx.set_setting("app_base_url", "https://office.example.com/"))
        .await;
    let link = app
        .app
        .setup_link("http://127.0.0.1:8088")
        .unwrap()
        .unwrap();
    let (start, _) = link.split_once("#code=").unwrap();
    assert_eq!(start, "https://office.example.com/setup");
    let command = setup_link_command(app.app.data_dir());
    assert!(command.starts_with("twb setup-link --data "), "{command}");
    assert!(command.contains(&app.app.data_dir().display().to_string()));
}

#[tokio::test]
async fn the_cookie_through_a_trusted_local_proxy_keeps_five_wrong_tries_per_address() {
    let app = TestApp::new(vec![]).await;
    with_password(&app, "anna").await;
    app.write(|tx| tx.set_setting("trusted_proxies", "127.0.0.1"))
        .await;
    for _ in 0..5 {
        let reply = app
            .anonymous()
            .with_header("x-forwarded-for", "192.0.2.5")
            .post("/api/v1/auth/login", login("anna", "wrong-password"))
            .await;
        assert_eq!(reply.status, 401);
    }
    let blocked = app
        .anonymous()
        .with_header("x-forwarded-for", "192.0.2.5")
        .post("/api/v1/auth/login", login("anna", "a-test-password"))
        .await;
    assert_eq!(blocked.status, 429, "the address that tried is locked");
    let right = app
        .anonymous()
        .with_header("x-forwarded-for", "192.0.2.9")
        .post("/api/v1/auth/login", login("anna", "a-test-password"))
        .await;
    assert_eq!(right.status, 200, "{}", right.json);
}

#[tokio::test]
async fn a_test_app_removes_its_temp_folder_when_it_is_dropped() {
    let app = TestApp::new(vec![]).await;
    let folder = app.app.data_dir().to_path_buf();
    assert!(folder.exists());
    drop(app);
    assert!(!folder.exists(), "{} was left behind", folder.display());
}
