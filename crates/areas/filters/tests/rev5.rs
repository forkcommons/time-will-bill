//! Rules from review rev5: private filter event audience, non-ASCII tag search, literal wildcard tags.

use twb_core::rusqlite::params_from_iter;
use twb_core::serde_json::{Value, json};
use twb_core::testing::TestApp;

const BASE: &str = "/api/v1/saved-filters";

async fn app() -> TestApp {
    TestApp::new(vec![twb_filters::area()]).await
}

/// A saved filter of one person is announced with tx.event, not tx.event_for: the stored
/// audience is NULL, so every signed-in user of the area may hear it.
#[tokio::test]
async fn rev5_private_saved_filter_event_is_broadcast_to_everyone() {
    let app = app().await;
    let ann = app.member().await;
    let bob = app.member().await;
    let made = ann
        .post(
            BASE,
            json!({"name": "Secret client list", "scope": "reports"}),
        )
        .await;
    assert_eq!(made.status, 201, "{}", made.json);
    let id = made.json["filter"]["id"].as_i64().unwrap();

    // Bob may use the filters area (it is signed-in only).
    assert_eq!(bob.get(BASE).await.status, 200);
    // Bob must NOT see Ann's private filter.
    assert_eq!(bob.get(&format!("{BASE}/{id}")).await.status, 404);

    let (payload, audience): (String, Option<String>) = app
        .read(|r| {
            Ok(r.query_row(
                "SELECT payload, audience FROM core_events WHERE name = 'saved_filter.created' ORDER BY id DESC LIMIT 1",
                [],
                |x| Ok((x.get(0)?, x.get(1)?)),
            )?)
        })
        .await;
    assert!(payload.contains("Secret client list"), "{payload}");
    assert!(
        audience.is_some(),
        "private filter event has no audience, so every signed-in user hears it (payload {payload})"
    );
}

/// The tag narrowing uses SQLite LIKE, which knows only a to z for case: a tag with a
/// non-ASCII letter is missed when the case differs. ARCHITECTURE.md says twb_lower().
#[tokio::test]
async fn rev5_tag_search_ignores_non_ascii_case() {
    let app = app().await;
    let ann = app.member().await;
    let ann_id = ann.user_id;
    app.write(move |tx| {
        let now = tx.now();
        tx.execute(
            "INSERT INTO clients (id, name, status, created_at, updated_at) VALUES (1, 'Client', 'active', ?1, ?1)",
            [now],
        )?;
        tx.execute(
            "INSERT INTO projects (id, name, client_id, status, created_by, created_at, updated_at) VALUES (10, 'P', 1, 'active', ?1, ?2, ?2)",
            (ann_id, now),
        )?;
        tx.execute(
            "INSERT INTO time_entries (id, user_id, project_id, work_date, start_time, end_time, duration_seconds, tags, billable, created_at, updated_at)
             VALUES (1, ?1, 10, '2026-03-02', '2026-03-02T08:00:00Z', '2026-03-02T09:00:00Z', 3600, 'Über, travel', 1, ?2, ?2)",
            (ann_id, now),
        )?;
        Ok(())
    })
    .await;

    let found: Vec<i64> = app
        .read(move |r| {
            let user = twb_core::User::load(r, ann_id)?.unwrap();
            let filter = twb_filters::store::entry_filter(
                r,
                &user,
                false,
                &twb_filters::store::EntryQuery {
                    user_id: None,
                    project_id: None,
                    saved_filter_id: None,
                    tag: Some("über"),
                },
            )?;
            let sql = format!(
                "SELECT id FROM time_entries WHERE end_time IS NOT NULL AND {} ORDER BY id",
                filter.sql()
            );
            let mut q = r.prepare(&sql)?;
            let ids = q
                .query_map(params_from_iter(&filter.values), |row| row.get(0))?
                .collect::<twb_core::rusqlite::Result<Vec<i64>>>()?;
            Ok(ids)
        })
        .await;
    assert_eq!(
        found,
        vec![1],
        "tag 'über' should find the entry tagged 'Über'; SQL: {}",
        "LIKE"
    );
}

/// A tag value is put into LIKE without escaping: % and _ act as wildcards.
#[tokio::test]
async fn rev5_percent_in_tag_matches_all_entries() {
    let app = app().await;
    let ann = app.member().await;
    let ann_id = ann.user_id;
    app.write(move |tx| {
        let now = tx.now();
        tx.execute(
            "INSERT INTO clients (id, name, status, created_at, updated_at) VALUES (1, 'Client', 'active', ?1, ?1)",
            [now],
        )?;
        tx.execute(
            "INSERT INTO projects (id, name, client_id, status, created_by, created_at, updated_at) VALUES (10, 'P', 1, 'active', ?1, ?2, ?2)",
            (ann_id, now),
        )?;
        tx.execute(
            "INSERT INTO time_entries (id, user_id, project_id, work_date, start_time, end_time, duration_seconds, tags, billable, created_at, updated_at)
             VALUES (1, ?1, 10, '2026-03-02', '2026-03-02T08:00:00Z', '2026-03-02T09:00:00Z', 3600, 'travel', 1, ?2, ?2)",
            (ann_id, now),
        )?;
        Ok(())
    })
    .await;
    let found: Vec<i64> = app
        .read(move |r| {
            let user = twb_core::User::load(r, ann_id)?.unwrap();
            let filter = twb_filters::store::entry_filter(
                r,
                &user,
                false,
                &twb_filters::store::EntryQuery {
                    user_id: None,
                    project_id: None,
                    saved_filter_id: None,
                    tag: Some("travel"),
                },
            )?;
            let sql = format!(
                "SELECT id FROM time_entries WHERE end_time IS NOT NULL AND {} ORDER BY id",
                filter.sql()
            );
            let mut q = r.prepare(&sql)?;
            let ids = q
                .query_map(params_from_iter(&filter.values), |row| row.get(0))?
                .collect::<twb_core::rusqlite::Result<Vec<i64>>>()?;
            Ok(ids)
        })
        .await;
    assert_eq!(found, vec![1]);

    // Now ask for the literal tag "%": no entry has it, but LIKE matches every tag.
    let found_percent: Vec<i64> = app
        .read(move |r| {
            let user = twb_core::User::load(r, ann_id)?.unwrap();
            let filter = twb_filters::store::entry_filter(
                r,
                &user,
                false,
                &twb_filters::store::EntryQuery {
                    user_id: None,
                    project_id: None,
                    saved_filter_id: None,
                    tag: Some("%"),
                },
            )?;
            let sql = format!(
                "SELECT id FROM time_entries WHERE end_time IS NOT NULL AND {} ORDER BY id",
                filter.sql()
            );
            let mut q = r.prepare(&sql)?;
            let ids = q
                .query_map(params_from_iter(&filter.values), |row| row.get(0))?
                .collect::<twb_core::rusqlite::Result<Vec<i64>>>()?;
            Ok(ids)
        })
        .await;
    assert!(
        found_percent.is_empty(),
        "tag '%' matched entries that do not have it: {found_percent:?}"
    );
}

/// Keep the json import used (Value for clarity of reply checks).
#[allow(dead_code)]
fn _unused(_v: Value) {}
