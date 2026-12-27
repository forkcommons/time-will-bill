//! fix18, second review of fix17: client sessions, the old message stream and quote attachments.

use twb_core::axum::http::Method;
use twb_core::rusqlite::params;
use twb_core::serde_json::json;
use twb_core::testing::{Client, Reply, TestApp};

const BASE: &str = "/api/v1/client-portal";

fn areas() -> Vec<twb_core::Area> {
    vec![
        twb_settings::area(),
        twb_taxes::area(),
        twb_entities::area(),
        twb_approvals::area(),
        twb_clients::area(),
        twb_prices::area(),
        twb_expenses::area(),
        twb_bills::area(),
        twb_stock::area(),
        twb_payments::area(),
        twb_projects::area(),
        twb_budgets::area(),
        twb_issues::area(),
        twb_quotes::area(),
        twb_users::area(),
        twb_onlinepay::area(),
        twb_portal::area(),
    ]
}

async fn app() -> TestApp {
    TestApp::new(areas()).await
}

async fn make_client(app: &TestApp, name: &str) -> i64 {
    let name = name.to_owned();
    app.write(move |tx| {
        tx.execute(
            "INSERT INTO clients (name, email, status, created_at, updated_at)
             VALUES (?1, 'client@example.test', 'active', ?2, ?2)",
            params![name, tx.now()],
        )?;
        Ok(tx.last_insert_rowid())
    })
    .await
}

fn cookie_of(reply: &Reply) -> String {
    reply
        .headers
        .get_all("set-cookie")
        .iter()
        .filter_map(|v| v.to_str().ok())
        .find_map(|text| {
            text.split(';')
                .next()?
                .strip_prefix("twb_session=")
                .map(str::to_owned)
        })
        .expect("a twb_session cookie")
}

fn with_cookie(app: &TestApp, cookie: &str) -> Client {
    app.anonymous()
        .with_header("cookie", format!("twb_session={cookie}"))
}

async fn native_client(app: &TestApp, client_id: i64, username: &str) -> Client {
    let hash = twb_core::auth::hash_password("clientpass1").unwrap();
    let uname = username.to_owned();
    app.write(move |tx| {
        tx.execute(
            "UPDATE clients SET portal_enabled = 1, portal_username = ?1, portal_password_hash = ?2
             WHERE id = ?3",
            params![uname, hash, client_id],
        )?;
        Ok(())
    })
    .await;
    let login = app
        .anonymous()
        .post(
            &format!("{BASE}/login"),
            json!({"username": username, "password": "clientpass1"}),
        )
        .await;
    assert_eq!(login.status, 200, "{}", login.json);
    with_cookie(app, &cookie_of(&login))
}

async fn portal_only_session(app: &TestApp, client_id: i64, name: &str) -> (i64, Client) {
    let hash = twb_core::auth::hash_password("outsider123").unwrap();
    let username = name.to_owned();
    let id = app
        .write(move |tx| {
            tx.execute(
                "INSERT INTO users (username, password_hash, role, client_id, client_portal_enabled,
                     portal_only, created_at, is_active) VALUES (?1, ?2, 'user', ?3, 1, 1, ?4, 1)",
                params![username, hash, client_id, tx.now()],
            )?;
            Ok(tx.last_insert_rowid())
        })
        .await;
    let login = app
        .anonymous()
        .post(
            &format!("{BASE}/login"),
            json!({"username": name, "password": "outsider123"}),
        )
        .await;
    assert_eq!(login.status, 200, "{}", login.json);
    (id, with_cookie(app, &cookie_of(&login)))
}

type Screen = twb_core::axum::body::BodyDataStream;

async fn heard(screen: &mut Screen) -> Option<String> {
    use tokio_stream::StreamExt;
    match twb_core::tokio::time::timeout(std::time::Duration::from_millis(700), screen.next()).await
    {
        Ok(frame) => Some(String::from_utf8_lossy(&frame?.unwrap()).into_owned()),
        Err(_) => Some(String::new()),
    }
}

async fn status_of(who: &Client) -> u16 {
    who.get(&format!("{BASE}/profile")).await.status
}

/// A client with its own login and a person who is in only through portal access.
async fn both(app: &TestApp) -> (i64, Client, Client) {
    let acme = make_client(app, "Acme").await;
    let own = native_client(app, acme, "acme-portal").await;
    let (_, person) = portal_only_session(app, acme, "outsider").await;
    assert_eq!(status_of(&own).await, 200);
    assert_eq!(status_of(&person).await, 200);
    (acme, own, person)
}

#[tokio::test]
async fn an_office_password_change_ends_only_the_clients_own_session() {
    let app = app().await;
    let admin = app.admin().await;
    let (acme, own, person) = both(&app).await;
    let changed = admin
        .put(
            &format!("/api/v1/clients/{acme}"),
            json!({"portal_password": "another-pass-1"}),
        )
        .await;
    assert_eq!(changed.status, 200, "{}", changed.json);
    assert_eq!(status_of(&own).await, 401);
    assert_eq!(status_of(&person).await, 200);
}

#[tokio::test]
async fn switching_the_portal_off_alone_ends_only_the_clients_own_session() {
    let app = app().await;
    let admin = app.admin().await;
    let (acme, own, person) = both(&app).await;
    let changed = admin
        .put(
            &format!("/api/v1/clients/{acme}"),
            json!({"portal_enabled": false}),
        )
        .await;
    assert_eq!(changed.status, 200, "{}", changed.json);
    assert_eq!(status_of(&own).await, 401);
    assert_eq!(status_of(&person).await, 200);
}

#[tokio::test]
async fn archiving_a_client_ends_every_client_session() {
    let app = app().await;
    let admin = app.admin().await;
    let (acme, own, person) = both(&app).await;
    let archived = admin
        .post(&format!("/api/v1/clients/{acme}/archive"), json!({}))
        .await;
    assert_eq!(archived.status, 200, "{}", archived.json);
    assert_eq!(status_of(&own).await, 401);
    assert_eq!(status_of(&person).await, 401);
}

async fn message(app: &TestApp, client_id: i64, body: &str) {
    let body = body.to_owned();
    app.write(move |tx| {
        tx.execute(
            "INSERT INTO client_messages (client_id, sender_type, sender_id, sender_name, body, created_at, updated_at)
             VALUES (?1, 'user', 1, 'Office', ?2, ?3, ?3)",
            params![client_id, body, tx.now()],
        )?;
        Ok(())
    })
    .await;
}

/// The next data of the old stream (it looks every two seconds).
async fn told(screen: &mut Screen) -> String {
    let mut text = String::new();
    for _ in 0..5 {
        match heard(screen).await {
            None => break,
            Some(part) => text.push_str(&part),
        }
    }
    text
}

#[tokio::test]
async fn the_old_message_stream_stops_when_the_right_is_taken_away() {
    let app = app().await;
    let _admin = app.admin().await;
    let acme = make_client(&app, "Acme").await;
    let (id, person) = portal_only_session(&app, acme, "outsider").await;
    message(&app, acme, "first-word").await;
    let mut screen = person
        .stream(&format!("{BASE}/messages/stream?after_id=0"))
        .await;
    assert!(told(&mut screen).await.contains("first-word"));
    app.write(move |tx| {
        tx.execute(
            "UPDATE users SET client_portal_enabled = 0 WHERE id = ?1",
            [id],
        )?;
        Ok(())
    })
    .await;
    message(&app, acme, "second-word").await;
    let after = told(&mut screen).await;
    assert!(!after.contains("second-word"), "{after}");
    assert_eq!(heard(&mut screen).await, None, "the stream ends");
}

#[tokio::test]
async fn quote_attachments_of_an_archived_client_are_closed_to_portal_persons() {
    let app = app().await;
    let admin = app.admin().await;
    let acme = make_client(&app, "Acme").await;
    let quote = admin
        .post(
            "/api/v1/quotes",
            json!({"client_id": acme, "title": "With files", "visible_to_client": true,
                   "items": [{"description": "Design", "quantity": 1, "unit_price": 100}]}),
        )
        .await;
    assert_eq!(quote.status, 201, "{}", quote.json);
    let id = quote.json["quote"]["id"].as_i64().unwrap();
    let boundary = "----twbfix18";
    let body = format!(
        "--{boundary}\r\nContent-Disposition: form-data; name=\"is_visible_to_client\"\r\n\r\ntrue\r\n--{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"plan.pdf\"\r\nContent-Type: application/pdf\r\n\r\n%PDF-1.4 body\r\n--{boundary}--\r\n"
    );
    let added = admin
        .send(
            Method::POST,
            &format!("/api/v1/quotes/{id}/attachments"),
            &format!("multipart/form-data; boundary={boundary}"),
            body.into_bytes(),
        )
        .await;
    assert_eq!(added.status, 201, "{}", added.json);
    let file = added.json["attachment"]["id"].as_i64().unwrap();
    let path = format!("/api/v1/quotes/attachments/{file}/download");
    let person = app.member().await;
    let person_id = person.user_id;
    app.write(move |tx| {
        tx.execute(
            "UPDATE users SET client_id = ?1, client_portal_enabled = 1 WHERE id = ?2",
            params![acme, person_id],
        )?;
        Ok(())
    })
    .await;
    assert_eq!(person.get(&path).await.status, 200);
    let archived = admin
        .post(&format!("/api/v1/clients/{acme}/archive"), json!({}))
        .await;
    assert_eq!(archived.status, 200, "{}", archived.json);
    assert_eq!(person.get(&path).await.status, 404);
    assert_eq!(
        admin.get(&path).await.status,
        200,
        "the office keeps the file"
    );
}
