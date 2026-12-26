use twb_core::rusqlite::params_from_iter;
use twb_core::serde_json::{Value, json};
use twb_core::testing::{Client, TestApp};

const BASE: &str = "/api/v1/saved-filters";

async fn app() -> TestApp {
    TestApp::new(vec![twb_filters::area()]).await
}

async fn create(who: &Client, body: Value) -> Value {
    let reply = who.post(BASE, body).await;
    assert_eq!(reply.status, 201, "{}", reply.json);
    reply.json["filter"].clone()
}

#[tokio::test]
async fn a_saved_filter_is_kept_for_its_owner_and_scope() {
    let app = app().await;
    let ann = app.member().await;
    let made = create(
        &ann,
        json!({"name": "  Billable travel ", "scope": "reports", "payload": {"billable": "true", "tag": "travel"}, "is_shared": true}),
    )
    .await;
    let id = made["id"].as_i64().unwrap();
    assert_eq!(made["name"], "Billable travel");
    assert_eq!(made["scope"], "reports");
    assert_eq!(made["user_id"], ann.user_id);
    assert_eq!(made["is_shared"], true);
    assert_eq!(
        made["payload"],
        json!({"billable": "true", "tag": "travel"})
    );

    let plain = create(&ann, json!({"name": "Plain", "scope": "global"})).await;
    assert_eq!(plain["payload"], json!({}));
    assert_eq!(plain["is_shared"], false);

    let listed = ann.get(BASE).await;
    assert_eq!(listed.status, 200, "{}", listed.json);
    assert_eq!(listed.json["total"], 2);
    assert_eq!(listed.json["filters"], listed.json["items"]);
    assert_eq!(listed.json["pagination"]["total"], 2);
    assert_eq!(listed.json["pagination"]["page"], 1);
    assert_eq!(listed.json["pagination"]["has_next"], false);
    assert_eq!(listed.json["pagination"]["next_page"], Value::Null);
    let mut names: Vec<&str> = listed.json["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f["name"].as_str().unwrap())
        .collect();
    names.sort_unstable();
    assert_eq!(names, ["Billable travel", "Plain"]);
    let by_scope = ann.get(&format!("{BASE}?scope=reports")).await;
    assert_eq!(by_scope.json["total"], 1);
    assert_eq!(by_scope.json["items"][0]["id"], id);
    let sorted = ann.get(&format!("{BASE}?sort=name")).await;
    assert_eq!(sorted.json["items"][0]["name"], "Billable travel");
    let searched = ann.get(&format!("{BASE}?q=billable")).await;
    assert_eq!(searched.json["total"], 1);
    let paged = ann
        .get(&format!("{BASE}?per_page=1&page=2&sort=name"))
        .await;
    assert_eq!(paged.json["items"].as_array().unwrap().len(), 1);
    assert_eq!(paged.json["items"][0]["name"], "Plain");

    let one = ann.get(&format!("{BASE}/{id}")).await;
    assert_eq!(one.status, 200);
    assert_eq!(one.json["filter"]["id"], id);

    let changed = ann
        .put(
            &format!("{BASE}/{id}"),
            json!({"name": "Travel", "scope": "time_entries", "payload": {"tag": "travel"}, "is_shared": false}),
        )
        .await;
    assert_eq!(changed.status, 200, "{}", changed.json);
    assert_eq!(changed.json["filter"]["name"], "Travel");
    assert_eq!(changed.json["filter"]["scope"], "time_entries");
    assert_eq!(changed.json["filter"]["is_shared"], false);
    assert_eq!(changed.json["filter"]["payload"], json!({"tag": "travel"}));
    let patched = ann
        .patch(&format!("{BASE}/{id}"), json!({"is_shared": true}))
        .await;
    assert_eq!(patched.json["filter"]["is_shared"], true);
    assert_eq!(patched.json["filter"]["name"], "Travel");

    // Unique per owner, name and scope.
    let duplicate = ann
        .post(BASE, json!({"name": "Travel", "scope": "time_entries"}))
        .await;
    assert_eq!(duplicate.status, 409, "{}", duplicate.json);
    assert!(
        duplicate.json["error"]
            .as_str()
            .unwrap()
            .contains("already exists")
    );
    assert_eq!(
        ann.post(BASE, json!({"name": "Travel", "scope": "tasks"}))
            .await
            .status,
        201
    );
    let bob = app.manager().await;
    assert_eq!(
        bob.post(BASE, json!({"name": "Travel", "scope": "time_entries"}))
            .await
            .status,
        201
    );
    assert_eq!(ann.get(BASE).await.json["total"], 3);

    let owner = ann.user_id;
    let exported = app
        .read(move |r| twb_filters::store::export_of_user(r, owner))
        .await;
    assert_eq!(exported.len(), 3);
    assert_eq!(exported[0].name, "Travel");
    assert_eq!(exported[0].payload, json!({"tag": "travel"}));

    let deleted = ann.delete(&format!("{BASE}/{id}")).await;
    assert_eq!(deleted.status, 200, "{}", deleted.json);
    assert_eq!(ann.get(&format!("{BASE}/{id}")).await.status, 404);
    assert_eq!(ann.delete(&format!("{BASE}/{id}")).await.status, 404);
}

#[tokio::test]
async fn a_filter_can_be_read_when_shared() {
    let app = app().await;
    let ann = app.member().await;
    let bob = app.member().await;
    let admin = app.admin().await;
    let private = create(
        &ann,
        json!({"name": "Mine", "scope": "tasks", "payload": {"status": "todo"}}),
    )
    .await;
    let shared = create(
        &ann,
        json!({"name": "Ours", "scope": "tasks", "payload": {"status": "done"}, "is_shared": true}),
    )
    .await;
    let (private_id, shared_id) = (
        private["id"].as_i64().unwrap(),
        shared["id"].as_i64().unwrap(),
    );

    assert_eq!(bob.get(&format!("{BASE}/{private_id}")).await.status, 404);
    let seen = bob.get(&format!("{BASE}/{shared_id}")).await;
    assert_eq!(seen.status, 200, "{}", seen.json);
    assert_eq!(seen.json["filter"]["name"], "Ours");
    assert_eq!(bob.get(BASE).await.json["total"], 0);

    assert_eq!(
        bob.put(&format!("{BASE}/{shared_id}"), json!({"name": "Taken"}))
            .await
            .status,
        403
    );
    assert_eq!(bob.delete(&format!("{BASE}/{shared_id}")).await.status, 403);
    assert_eq!(
        bob.put(&format!("{BASE}/{private_id}"), json!({"name": "Taken"}))
            .await
            .status,
        404
    );
    assert_eq!(
        bob.delete(&format!("{BASE}/{private_id}")).await.status,
        404
    );

    let changed = admin
        .put(&format!("{BASE}/{private_id}"), json!({"is_shared": true}))
        .await;
    assert_eq!(changed.status, 200, "{}", changed.json);
    assert_eq!(changed.json["filter"]["user_id"], ann.user_id);
    assert_eq!(
        admin.delete(&format!("{BASE}/{shared_id}")).await.status,
        200
    );
}

#[tokio::test]
async fn a_wrong_input_is_refused() {
    let app = app().await;
    let ann = app.member().await;
    for (body, field) in [
        (json!({"name": "", "scope": "tasks"}), "name"),
        (json!({"scope": "tasks"}), "name"),
        (json!({"name": "No scope"}), "scope"),
        (json!({"name": "No scope", "scope": "  "}), "scope"),
        (
            json!({"name": "List values", "scope": "tasks", "payload": [1, 2]}),
            "payload",
        ),
        (
            json!({"name": "Text values", "scope": "tasks", "payload": "x"}),
            "payload",
        ),
    ] {
        let reply = ann.post(BASE, body.clone()).await;
        assert_eq!(reply.status, 400, "{body}: {}", reply.json);
        assert_eq!(reply.json["code"], "validation_error");
        assert!(
            reply.json["fields"][field].is_string(),
            "{body}: {}",
            reply.json
        );
    }
    let made = create(&ann, json!({"name": "One", "scope": "tasks"})).await;
    let id = made["id"].as_i64().unwrap();
    assert_eq!(
        ann.put(&format!("{BASE}/{id}"), json!({"name": " "}))
            .await
            .status,
        400
    );
    assert_eq!(
        ann.put(&format!("{BASE}/{id}"), json!({"scope": ""}))
            .await
            .status,
        400
    );
    assert_eq!(
        ann.put(&format!("{BASE}/{id}"), json!({"payload": 5}))
            .await
            .status,
        400
    );
    assert_eq!(ann.get(&format!("{BASE}/9999")).await.status, 404);
    assert_eq!(
        ann.put(&format!("{BASE}/9999"), json!({"name": "x"}))
            .await
            .status,
        404
    );
    assert_eq!(ann.get(&format!("{BASE}?sort=hacked")).await.status, 400);
}

#[tokio::test]
async fn saved_filters_need_sign_in_and_api_key_scope() {
    let app = app().await;
    let ann = app.member().await;
    assert_eq!(app.anonymous().get(BASE).await.status, 401);
    let reader = app.api_key(&ann, &["read:filters"]).await;
    assert_eq!(reader.get(BASE).await.status, 200);
    assert_eq!(
        reader
            .post(BASE, json!({"name": "Key", "scope": "tasks"}))
            .await
            .status,
        403
    );
    let writer = app.api_key(&ann, &["write:filters"]).await;
    let made = writer
        .post(BASE, json!({"name": "Key", "scope": "tasks"}))
        .await;
    assert_eq!(made.status, 201, "{}", made.json);
    assert_eq!(writer.get(BASE).await.status, 403);
    let other = app.api_key(&ann, &["read:comments"]).await;
    assert_eq!(other.get(BASE).await.status, 403);
    assert_eq!(
        ann.clone()
            .without_header("x-twb")
            .post(BASE, json!({"name": "No header", "scope": "tasks"}))
            .await
            .status,
        403
    );
    app.write(|tx| tx.set_setting("disabled_module_ids", r#"["saved_filters"]"#))
        .await;
    let off = ann.get(BASE).await;
    assert_eq!(
        (off.status, off.json["code"].as_str()),
        (403, Some("module_disabled"))
    );
}

#[tokio::test]
async fn the_person_setting_switches_the_saved_filters_menu() {
    let app = app().await;
    let (ann, bob) = (app.member().await, app.manager().await);
    let page = "/api/v1/settings/filters";
    assert_eq!(
        ann.get(page).await.json,
        json!({"ui_show_saved_filters": true})
    );
    assert_eq!(
        ann.get("/api/v1/me").await.json["settings"]["ui_show_saved_filters"],
        true
    );
    assert_eq!(
        ann.put(page, json!({"ui_show_saved_filters": false}))
            .await
            .json,
        json!({"ui_show_saved_filters": false})
    );
    assert_eq!(
        ann.get("/api/v1/me").await.json["settings"]["ui_show_saved_filters"],
        false
    );
    assert_eq!(
        bob.get(page).await.json,
        json!({"ui_show_saved_filters": true})
    );
}

#[tokio::test]
async fn saved_filter_payload_and_tag_filter_narrow_time_entries() {
    let app = app().await;
    let ann = app.member().await;
    let bob = app.manager().await;
    let ann_id = ann.user_id;
    let bob_id = bob.user_id;
    app.write(move |tx| {
        let now = tx.now();
        tx.execute(
            "INSERT INTO clients (id, name, status, created_at, updated_at) VALUES (1, 'Client', 'active', ?1, ?1)",
            [now],
        )?;
        for (id, name) in [(10, "Ten"), (11, "Eleven")] {
            tx.execute(
                "INSERT INTO projects (id, name, client_id, status, created_by, created_at, updated_at) VALUES (?1, ?2, 1, 'active', ?3, ?4, ?4)",
                (id, name, ann_id, now),
            )?;
        }
        let add = |user: i64, project: i64, tags: &str, billable: i64, ended: bool| -> twb_core::Result<()> {
            tx.execute(
                "INSERT INTO time_entries (user_id, project_id, work_date, start_time, end_time, duration_seconds, tags, billable, created_at, updated_at)
                 VALUES (?1, ?2, '2026-03-02', '2026-03-02T08:00:00Z', ?3, 3600, ?4, ?5, ?6, ?6)",
                (
                    user,
                    project,
                    if ended { Some("2026-03-02T09:00:00Z") } else { None },
                    tags,
                    billable,
                    now,
                ),
            )?;
            Ok(())
        };
        add(ann_id, 10, "travel, meeting", 1, true)?;
        add(ann_id, 11, "admin", 0, true)?;
        add(ann_id, 10, "travel", 1, false)?;
        add(bob_id, 10, "Travel", 1, true)?;
        Ok(())
    })
    .await;

    let query = |user_id: i64,
                 can_view_all: bool,
                 input: (Option<i64>, Option<i64>, Option<&'static str>)| {
        let app = &app;
        async move {
            app.read(move |r| {
                let user = twb_core::User::load(r, user_id)?.unwrap();
                let filter = twb_filters::store::entry_filter(
                    r,
                    &user,
                    can_view_all,
                    &twb_filters::store::EntryQuery {
                        user_id: input.0,
                        project_id: input.1,
                        saved_filter_id: None,
                        tag: input.2,
                    },
                )?;
                let mut sql = "SELECT id FROM time_entries WHERE end_time IS NOT NULL".to_owned();
                let text = filter.sql();
                if !text.is_empty() {
                    sql.push_str(&format!(" AND {text}"));
                }
                sql.push_str(" ORDER BY id");
                let mut q = r.prepare(&sql)?;
                let ids: Vec<i64> = q
                    .query_map(params_from_iter(&filter.values), |row| row.get(0))?
                    .collect::<twb_core::rusqlite::Result<_>>()?;
                Ok(ids)
            })
            .await
        }
    };
    let with_filter =
        |user_id: i64, can_view_all: bool, filter_id: i64, tag: Option<&'static str>| {
            let app = &app;
            async move {
                app.read(move |r| {
                    let user = twb_core::User::load(r, user_id)?.unwrap();
                    let filter = twb_filters::store::entry_filter(
                        r,
                        &user,
                        can_view_all,
                        &twb_filters::store::EntryQuery {
                            user_id: None,
                            project_id: None,
                            saved_filter_id: Some(filter_id),
                            tag,
                        },
                    )?;
                    let mut sql =
                        "SELECT id FROM time_entries WHERE end_time IS NOT NULL".to_owned();
                    let text = filter.sql();
                    if !text.is_empty() {
                        sql.push_str(&format!(" AND {text}"));
                    }
                    sql.push_str(" ORDER BY id");
                    let mut q = r.prepare(&sql)?;
                    let ids: Vec<i64> = q
                        .query_map(params_from_iter(&filter.values), |row| row.get(0))?
                        .collect::<twb_core::rusqlite::Result<_>>()?;
                    Ok(ids)
                })
                .await
            }
        };

    // Each person sees only their own entries unless they may see all.
    assert_eq!(query(ann_id, false, (None, None, None)).await, [1, 2]);
    assert_eq!(query(bob_id, false, (None, None, None)).await, [4]);
    assert_eq!(query(ann_id, true, (Some(bob_id), None, None)).await, [4]);
    // The explicit user id is ignored without the right to see all.
    assert_eq!(
        query(ann_id, false, (Some(bob_id), None, None)).await,
        [1, 2]
    );
    // Project and tag narrow the list; tags are case-insensitive and match part of a list.
    assert_eq!(query(ann_id, true, (None, Some(10), None)).await, [1, 4]);
    assert_eq!(
        query(ann_id, true, (None, None, Some("MEETING"))).await,
        [1]
    );
    assert_eq!(
        query(ann_id, true, (None, None, Some("travel"))).await,
        [1, 4]
    );
    assert_eq!(twb_filters::store::tag_like(" travel "), "%travel%");

    // A saved filter of the owner applies project, billable and tag from its payload.
    let own = create(
        &ann,
        json!({"name": "Travel project", "scope": "time_entries", "payload": {"project_id": "10", "billable": "true", "tag": "meeting"}}),
    )
    .await;
    let own_id = own["id"].as_i64().unwrap();
    assert_eq!(with_filter(ann_id, false, own_id, None).await, [1]);

    // A filter with user_id applies it only to someone who may see all.
    let of_user = create(
        &ann,
        json!({"name": "Bob only", "scope": "time_entries", "payload": {"user_id": bob_id.to_string()}, "is_shared": true}),
    )
    .await;
    let of_user_id = of_user["id"].as_i64().unwrap();
    assert_eq!(with_filter(ann_id, true, of_user_id, None).await, [4]);
    // Private filter of ann is ignored for bob, who then sees all entries.
    assert_eq!(with_filter(bob_id, true, own_id, None).await, [1, 2, 4]);

    // Shared filter applies to another person only when they may see all time entries.
    let shared = create(
        &ann,
        json!({"name": "Shared travel", "scope": "time_entries", "payload": {"tag": "travel"}, "is_shared": true}),
    )
    .await;
    let shared_id = shared["id"].as_i64().unwrap();
    assert_eq!(with_filter(bob_id, false, shared_id, None).await, [4]);
    assert_eq!(with_filter(bob_id, true, shared_id, None).await, [1, 4]);
    assert_eq!(
        with_filter(ann_id, true, shared_id, Some("meeting")).await,
        [1]
    );
    assert_eq!(
        with_filter(ann_id, false, 9999, None).await,
        [1, 2],
        "an unknown filter is ignored"
    );
}
