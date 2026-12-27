//! Rules from review rev5: mentions within scope, sort direction, attachment URL shape, search case.

use twb_core::serde_json::{Value, json};
use twb_core::testing::{Client, TestApp};

const COMMENTS: &str = "/api/v1/comments";
const DEFINITIONS: &str = "/api/v1/custom-field-definitions";

async fn app() -> TestApp {
    TestApp::new(vec![twb_notes::area(), twb_clients::area()]).await
}

struct Seeded {
    client: i64,
    project: i64,
}

async fn seed(app: &TestApp, owner: i64) -> Seeded {
    app.write(move |tx| {
        let now = tx.now();
        tx.execute(
            "INSERT INTO clients (name, status, created_by, created_at, updated_at) VALUES ('Example Client', 'active', ?1, ?2, ?2)",
            (owner, now),
        )?;
        let client = tx.last_insert_rowid();
        tx.execute(
            "INSERT INTO projects (name, client_id, status, created_by, created_at, updated_at) VALUES ('Secret project', ?1, 'active', ?2, ?3, ?3)",
            (client, owner, now),
        )?;
        let project = tx.last_insert_rowid();
        Ok(Seeded { client, project })
    })
    .await
}

async fn post_comment(who: &Client, body: Value) -> i64 {
    let reply = who.post(COMMENTS, body).await;
    assert_eq!(reply.status, 201, "{}", reply.json);
    reply.json["comment"]["id"].as_i64().unwrap()
}

/// A mention must not mail the comment to someone who may not see the project.
#[tokio::test]
async fn rev5_mention_mails_a_person_who_cannot_see_the_project() {
    let app = app().await;
    let ann = app.manager().await;
    let bob = app.member().await;
    let ids = seed(&app, ann.user_id).await;
    let mention = format!("@{} the price is 999", bob.username);
    let id = post_comment(&ann, json!({"content": mention, "project_id": ids.project})).await;
    // Bob cannot read the comment.
    assert_eq!(bob.get(&format!("{COMMENTS}/{id}")).await.status, 404);
    let mails = app.mails().await;
    let leaked: Vec<String> = mails
        .iter()
        .filter(|m| m.to.iter().any(|to| to.contains("member")))
        .flat_map(|m| m.to.clone())
        .collect();
    assert!(
        mails.is_empty(),
        "comment text was mailed to a user who cannot see the project: {leaked:?} / {}",
        mails.first().map(|m| m.text.clone()).unwrap_or_default()
    );
    let _ = ids.client;
}

/// `sort=-order` must sort by order descending; now it keeps order ascending.
#[tokio::test]
async fn rev5_sort_minus_order_is_ascending() {
    let app = app().await;
    let admin = app.admin().await;
    admin
        .post(
            DEFINITIONS,
            json!({"field_key": "second", "label": "Second", "order": 2}),
        )
        .await;
    admin
        .post(
            DEFINITIONS,
            json!({"field_key": "first", "label": "First", "order": 1}),
        )
        .await;
    let listed = admin.get(&format!("{DEFINITIONS}?sort=-order")).await;
    assert_eq!(listed.status, 200, "{}", listed.json);
    assert_eq!(
        listed.json["items"][0]["order"], 2,
        "sort=-order returned order {} first: {}",
        listed.json["items"][0]["order"], listed.json
    );
}

/// A link like `https:evil.example` (no `//`) is not a normal web address.
#[tokio::test]
async fn rev5_scheme_without_slashes_is_accepted() {
    let got = twb_notes::rules::sanitize_attachment_url(Some("https:evil.example"));
    assert!(
        got.is_none(),
        "sanitize_attachment_url accepted a malformed address: {got:?}"
    );
}

/// Definition and template search must ignore case in every language.
#[tokio::test]
async fn rev5_search_ignores_non_ascii_case() {
    let app = app().await;
    let admin = app.admin().await;
    let made = admin
        .post(
            DEFINITIONS,
            json!({"field_key": "cafe", "label": "Café", "description": "Büro"}),
        )
        .await;
    assert_eq!(made.status, 201, "{}", made.json);
    let found = admin.get(&format!("{DEFINITIONS}?q=CAFÉ")).await;
    assert_eq!(found.status, 200, "{}", found.json);
    assert_eq!(found.json["total"], 1, "{found:?}");
    let template = admin
        .post("/api/v1/link-templates", json!({"name": "Über link", "url_template": "https://x.test/{value}", "field_key": "cafe"}))
        .await;
    assert_eq!(template.status, 201, "{}", template.json);
    let found = admin.get("/api/v1/link-templates?q=über").await;
    assert_eq!(found.json["total"], 1, "{found:?}");
}
