use twb_core::rusqlite::params;
use twb_core::serde_json::{Value, json};
use twb_core::testing::TestApp;

async fn app() -> TestApp {
    TestApp::new(vec![twb_search::area()]).await
}

struct World {
    alpha: i64,
    beta: i64,
    alpha_work: i64,
    beta_work: i64,
    design: i64,
    entry: i64,
}

async fn seed(app: &TestApp, owner: i64) -> World {
    app.write(move |tx| {
        let now = tx.now();
        tx.execute(
            "INSERT INTO clients (name, description, email, status, billable, created_at, updated_at)
             VALUES ('Alpha', 'First client', 'hello@alpha.test', 'active', 1, ?1, ?1)",
            [now],
        )?;
        let alpha = tx.last_insert_rowid();
        tx.execute(
            "INSERT INTO clients (name, description, email, status, billable, created_at, updated_at)
             VALUES ('Beta', 'Second client', NULL, 'active', 1, ?1, ?1)",
            [now],
        )?;
        let beta = tx.last_insert_rowid();
        tx.execute(
            "INSERT INTO projects (name, client_id, description, billable, status, created_by, created_at, updated_at)
             VALUES ('Alpha work', ?1, 'The first job', 1, 'active', ?2, ?3, ?3)",
            params![alpha, owner, now],
        )?;
        let alpha_work = tx.last_insert_rowid();
        tx.execute(
            "INSERT INTO projects (name, client_id, description, billable, status, created_by, created_at, updated_at)
             VALUES ('Beta work', ?1, 'The second job', 1, 'active', ?2, ?3, ?3)",
            params![beta, owner, now],
        )?;
        let beta_work = tx.last_insert_rowid();
        tx.execute(
            "INSERT INTO projects (name, client_id, description, billable, status, created_by, created_at, updated_at)
             VALUES ('Alpha done', ?1, NULL, 1, 'done', ?2, ?3, ?3)",
            params![alpha, owner, now],
        )?;
        tx.execute(
            "INSERT INTO tasks (project_id, name, description, status, priority, created_by, created_at, updated_at)
             VALUES (?1, 'Design', 'Make it look right', 'in_progress', 'high', ?2, ?3, ?3)",
            params![alpha_work, owner, now],
        )?;
        let design = tx.last_insert_rowid();
        tx.execute(
            "INSERT INTO tasks (project_id, name, status, priority, created_by, created_at, updated_at)
             VALUES (?1, 'Build', 'todo', 'medium', ?2, ?3, ?3)",
            params![alpha_work, owner, now],
        )?;
        tx.execute(
            "INSERT INTO time_entries (user_id, project_id, task_id, work_date, start_time, end_time,
                 duration_seconds, notes, tags, source, billable, created_at, updated_at)
             VALUES (?1, ?2, ?3, '2026-03-04', '2026-03-04T09:00:00Z', '2026-03-04T10:30:00Z',
                 5400, 'planning meeting', 'meet', 'manual', 1, ?4, ?4)",
            params![owner, alpha_work, design, now],
        )?;
        let entry = tx.last_insert_rowid();
        Ok(World {
            alpha,
            beta,
            alpha_work,
            beta_work,
            design,
            entry,
        })
    })
    .await
}

async fn add_entry(
    app: &TestApp,
    user_id: i64,
    project_id: Option<i64>,
    start: &'static str,
    end: Option<&'static str>,
    notes: &'static str,
    tags: Option<&'static str>,
) -> i64 {
    app.write(move |tx| {
        let now = tx.now();
        let seconds = end.map(|e| {
            twb_core::Instant::parse(e)
                .unwrap()
                .seconds_since(twb_core::Instant::parse(start).unwrap())
        });
        tx.execute(
            "INSERT INTO time_entries (user_id, project_id, work_date, start_time, end_time,
                 duration_seconds, notes, tags, source, billable, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, 'manual', 1, ?9, ?9)",
            params![
                user_id,
                project_id,
                &start[..10],
                start,
                end,
                seconds,
                notes,
                tags,
                now
            ],
        )?;
        Ok(tx.last_insert_rowid())
    })
    .await
}

fn find<'a>(results: &'a [Value], kind: &str, title: &str) -> &'a Value {
    results
        .iter()
        .find(|r| r["type"] == kind && r["title"] == title)
        .unwrap_or_else(|| panic!("no {kind} {title} in {results:?}"))
}

#[tokio::test]
async fn global_search_finds_projects_tasks_clients_and_entries() {
    let app = app().await;
    let ann = app
        .with_permissions(&["view_projects", "view_clients", "create_time_entries"])
        .await;
    let w = seed(&app, ann.user_id).await;
    let _ = (w.beta, w.beta_work);

    let reply = ann.get("/api/v1/search?q=alp").await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    let results = reply.json["results"].as_array().unwrap();
    let project = find(results, "project", "Alpha work");
    assert_eq!(project["category"], "project");
    assert_eq!(project["id"], w.alpha_work);
    assert_eq!(project["description"], "The first job");
    assert_eq!(project["url"], format!("/projects/{}", w.alpha_work));
    assert_eq!(project["badge"], "Project");
    let client = find(results, "client", "Alpha");
    assert_eq!(client["description"], "First client");
    assert_eq!(client["url"], format!("/clients/{}", w.alpha));
    assert_eq!(client["badge"], "Client");
    // The project with status done is not found, as before.
    assert!(!results.iter().any(|r| r["title"] == "Alpha done"));
    assert_eq!(reply.json["count"], results.len());
    assert_eq!(reply.json["partial"], false);
    assert_eq!(reply.json["errors"], json!({}));
    assert_eq!(reply.json["query"], "alp");

    let reply = ann.get("/api/v1/search?q=Design").await;
    let task = find(reply.json["results"].as_array().unwrap(), "task", "Design");
    assert_eq!(task["id"], w.design);
    assert_eq!(task["description"], "Alpha work");
    assert_eq!(task["url"], format!("/tasks/{}", w.design));
    assert_eq!(task["badge"], "In Progress");

    let reply = ann.get("/api/v1/search?q=planning").await;
    let entry = find(
        reply.json["results"].as_array().unwrap(),
        "entry",
        "Alpha work • Design",
    );
    assert_eq!(entry["id"], w.entry);
    assert_eq!(entry["description"], "planning meeting [meet]");
    assert_eq!(entry["url"], format!("/time-entries/{}/edit", w.entry));
    assert_eq!(entry["badge"], "01:30:00");

    // One kind only, and a name that is not a kind.
    let reply = ann.get("/api/v1/search?q=alp&types=project").await;
    assert_eq!(reply.json["results"].as_array().unwrap().len(), 1);
    assert_eq!(reply.json["results"][0]["type"], "project");
    let reply = ann.get("/api/v1/search?q=alp&types=nope").await;
    assert_eq!(reply.json["results"], json!([]));

    // The limit is for each kind, at most 50.
    let reply = ann.get("/api/v1/search?q=work&limit=1").await;
    let results = reply.json["results"].as_array().unwrap();
    assert_eq!(results.iter().filter(|r| r["type"] == "project").count(), 1);

    // A short query: v1 refuses it, the old session door gives an empty list.
    let short = ann.get("/api/v1/search?q=a").await;
    assert_eq!(short.status, 400, "{}", short.json);
    assert_eq!(short.json["error"], "Query must be at least 2 characters");
    assert_eq!(short.json["results"], json!([]));
    assert_eq!(short.json["partial"], false);
    assert_eq!(short.json["errors"], json!({}));
    let old = ann.get("/api/search?q=a").await;
    assert_eq!(old.status, 200, "{}", old.json);
    assert_eq!(
        old.json,
        json!({"results": [], "query": "a", "count": 0, "partial": false, "errors": {}})
    );
    let ok = ann.get("/api/search?q=alp").await;
    assert_eq!(ok.status, 200, "{}", ok.json);
    assert_eq!(ok.json["count"], 2);

    // Who may come in.
    assert_eq!(
        app.anonymous().get("/api/v1/search?q=alp").await.status,
        401
    );
    assert_eq!(app.anonymous().get("/api/search?q=alp").await.status, 401);
    let reader = app.api_key(&ann, &["read:projects"]).await;
    assert_eq!(reader.get("/api/v1/search?q=alp").await.status, 200);
    let other = app.api_key(&ann, &["read:users"]).await;
    assert_eq!(other.get("/api/v1/search?q=alp").await.status, 403);
}

#[tokio::test]
async fn search_scope_hides_other_clients_projects_and_entries() {
    let app = app().await;
    let ann = app
        .with_permissions(&["view_projects", "view_clients", "create_time_entries"])
        .await;
    let bob = app.role("subcontractor").await;
    let w = seed(&app, ann.user_id).await;
    let bob_id = bob.user_id;
    app.write(move |tx| {
        tx.execute(
            "INSERT INTO user_clients (user_id, client_id, created_at) VALUES (?1, ?2, ?3)",
            params![bob_id, w.alpha, tx.now()],
        )?;
        Ok(())
    })
    .await;
    add_entry(
        &app,
        bob.user_id,
        Some(w.alpha_work),
        "2026-03-04T11:00:00Z",
        Some("2026-03-04T12:00:00Z"),
        "planning bob",
        None,
    )
    .await;

    let reply = bob.get("/api/v1/search?q=work").await;
    let results = reply.json["results"].as_array().unwrap();
    assert!(results.iter().any(|r| r["title"] == "Alpha work"));
    assert!(!results.iter().any(|r| r["title"] == "Beta work"));
    let reply = bob.get("/api/v1/search?q=beta").await;
    assert_eq!(reply.json["results"], json!([]));
    let reply = bob.get("/api/v1/search?q=alp").await;
    let results = reply.json["results"].as_array().unwrap();
    assert!(results.iter().any(|r| r["title"] == "Alpha"));
    assert!(!results.iter().any(|r| r["title"] == "Beta"));

    // Time entries of other people are found by their owner, and by an admin.
    let mine = ann.get("/api/v1/search?q=planning&types=entry").await;
    assert_eq!(mine.json["results"].as_array().unwrap().len(), 1);
    assert_eq!(
        mine.json["results"][0]["description"],
        "planning meeting [meet]"
    );
    let bobs = bob.get("/api/v1/search?q=planning&types=entry").await;
    assert_eq!(bobs.json["results"].as_array().unwrap().len(), 1);
    assert_eq!(bobs.json["results"][0]["description"], "planning bob");
    let boss = app.admin().await;
    let all = boss.get("/api/v1/search?q=planning&types=entry").await;
    assert_eq!(all.json["results"].as_array().unwrap().len(), 2);

    // A task is only found when it was assigned to the person or made by them.
    let owner = ann.user_id;
    let (_assigned, _other) = app
        .write(move |tx| {
            let now = tx.now();
            tx.execute(
                "INSERT INTO tasks (project_id, name, status, priority, created_by, created_at, updated_at)
                 VALUES (?1, 'Assigned task', 'todo', 'medium', ?2, ?3, ?3)",
                params![w.alpha_work, bob_id, now],
            )?;
            let assigned = tx.last_insert_rowid();
            tx.execute(
                "INSERT INTO task_assignees (task_id, user_id, created_at) VALUES (?1, ?2, ?3)",
                params![assigned, owner, now],
            )?;
            tx.execute(
                "INSERT INTO tasks (project_id, name, status, priority, created_by, created_at, updated_at)
                 VALUES (?1, 'Other task', 'todo', 'medium', ?2, ?3, ?3)",
                params![w.alpha_work, bob_id, now],
            )?;
            Ok((assigned, tx.last_insert_rowid()))
        })
        .await;
    let reply = ann.get("/api/v1/search?q=Assigned&types=task").await;
    assert_eq!(reply.json["results"].as_array().unwrap().len(), 1);
    let reply = ann.get("/api/v1/search?q=Other&types=task").await;
    assert_eq!(reply.json["results"], json!([]));
}

#[tokio::test]
async fn the_mention_list_has_active_people_only() {
    let app = app().await;
    let ann = app.member().await;
    let plain = app.member().await;
    let gone = app.member().await;
    let ann_id = ann.user_id;
    let gone_id = gone.user_id;
    app.write(move |tx| {
        tx.execute(
            "UPDATE users SET username = 'ann', full_name = 'Ann Example' WHERE id = ?1",
            [ann_id],
        )?;
        tx.execute(
            "UPDATE users SET username = 'gone', full_name = 'Gone Person', is_active = 0 WHERE id = ?1",
            [gone_id],
        )?;
        Ok(())
    })
    .await;
    let reply = ann.get("/api/users/search?q=example").await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    assert_eq!(
        reply.json["users"],
        json!([{"id": ann_id, "username": "ann", "display_name": "Ann Example"}])
    );
    let reply = ann.get("/api/users/search?q=gone").await;
    assert_eq!(reply.json["users"], json!([]));
    let reply = ann.get("/api/users/search").await;
    let users = reply.json["users"].as_array().unwrap();
    assert!(users.iter().any(|u| u["username"] == "ann"));
    assert!(!users.iter().any(|u| u["username"] == "gone"));
    // A person without a full name is shown by the user name.
    assert!(
        users
            .iter()
            .any(|u| u["id"] == plain.user_id && u["display_name"] == u["username"])
    );
    assert_eq!(app.anonymous().get("/api/users/search").await.status, 401);
}

#[tokio::test]
async fn the_old_search_page_lists_my_finished_entries() {
    let app = app().await;
    let ann = app.member().await;
    let bob = app.member().await;
    let w = seed(&app, ann.user_id).await;
    let second = add_entry(
        &app,
        ann.user_id,
        Some(w.alpha_work),
        "2026-03-05T09:00:00Z",
        Some("2026-03-05T09:30:00Z"),
        "budget check",
        Some("q1, budget"),
    )
    .await;
    add_entry(
        &app,
        ann.user_id,
        Some(w.alpha_work),
        "2026-03-05T10:00:00Z",
        None,
        "budget running",
        None,
    )
    .await;
    add_entry(
        &app,
        ann.user_id,
        Some(w.alpha_work),
        "2026-03-05T11:00:00Z",
        Some("2026-03-05T12:00:00Z"),
        "something else",
        None,
    )
    .await;
    add_entry(
        &app,
        bob.user_id,
        Some(w.alpha_work),
        "2026-03-05T11:00:00Z",
        Some("2026-03-05T12:00:00Z"),
        "budget bob",
        None,
    )
    .await;
    let _ = (w.beta, w.beta_work, w.design);

    let reply = ann.get("/api/v1/search/entries?q=budget").await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    assert_eq!(reply.json["total"], 1);
    assert_eq!(reply.json["page"], 1);
    assert_eq!(reply.json["per_page"], 20);
    let items = reply.json["items"].as_array().unwrap();
    assert_eq!(items.len(), 1);
    assert_eq!(items[0]["id"], second);
    assert_eq!(items[0]["notes"], "budget check");
    assert_eq!(items[0]["tags"], "q1, budget");
    assert_eq!(items[0]["durationFormatted"], "00:30:00");
    assert_eq!(items[0]["projectName"], "Alpha work");
    assert_eq!(items[0]["clientName"], "Alpha");
    assert_eq!(items[0]["taskName"], Value::Null);
    assert_eq!(items[0]["workDate"], "2026-03-05");
    assert_eq!(items[0]["endTime"], "2026-03-05T09:30:00Z");
    assert!(!items.iter().any(|e| e["notes"] == "budget running"));
    assert!(!items.iter().any(|e| e["notes"] == "budget bob"));

    let older = add_entry(
        &app,
        ann.user_id,
        Some(w.alpha_work),
        "2026-03-05T13:00:00Z",
        Some("2026-03-05T14:00:00Z"),
        "budget review",
        None,
    )
    .await;
    let page = ann
        .get("/api/v1/search/entries?q=budget&per_page=1&page=2")
        .await;
    assert_eq!(page.json["total"], 2);
    assert_eq!(page.json["per_page"], 1);
    assert_eq!(page.json["items"].as_array().unwrap().len(), 1);
    assert_eq!(page.json["items"][0]["id"], second);
    let first_page = ann
        .get("/api/v1/search/entries?q=budget&per_page=1&page=1")
        .await;
    assert_eq!(first_page.json["items"][0]["id"], older);

    let empty = ann.get("/api/v1/search/entries").await;
    assert_eq!(empty.json["total"], 0);
    assert_eq!(empty.json["items"], json!([]));

    // Case and letters of every language are ignored.
    add_entry(
        &app,
        ann.user_id,
        Some(w.alpha_work),
        "2026-03-06T09:00:00Z",
        Some("2026-03-06T10:00:00Z"),
        "CAFÉ budget",
        None,
    )
    .await;
    let found = ann.get("/api/v1/search/entries?q=café").await;
    assert_eq!(found.json["total"], 1);
    assert_eq!(found.json["items"][0]["notes"], "CAFÉ budget");
}

#[tokio::test]
async fn team_chat_search_returns_only_messages_of_my_channels() {
    let app = app().await;
    let ann = app.member().await;
    let bob = app.member().await;
    let (ann_id, bob_id) = (ann.user_id, bob.user_id);
    let (ch1, ch2, m1, m2, m3, file_msg) = app
        .write(move |tx| {
            let now = tx.now();
            tx.execute(
                "INSERT INTO chat_channels (name, channel_type, created_by, created_at, updated_at)
                 VALUES ('general', 'public', ?1, ?2, ?2)",
                params![ann_id, now],
            )?;
            let ch1 = tx.last_insert_rowid();
            tx.execute(
                "INSERT INTO chat_channels (name, channel_type, created_by, created_at, updated_at)
                 VALUES ('secret', 'private', ?1, ?2, ?2)",
                params![bob_id, now],
            )?;
            let ch2 = tx.last_insert_rowid();
            for (channel, user) in [(ch1, ann_id), (ch1, bob_id), (ch2, bob_id)] {
                tx.execute(
                    "INSERT INTO chat_channel_members (channel_id, user_id, joined_at) VALUES (?1, ?2, ?3)",
                    params![channel, user, now],
                )?;
            }
            let message = |channel: i64, user: i64, text: &str, deleted: bool, kind: &str| -> twb_core::Result<i64> {
                tx.execute(
                    "INSERT INTO chat_messages (channel_id, user_id, message, message_type, is_deleted, created_at, updated_at)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?6)",
                    params![channel, user, text, kind, deleted, now],
                )?;
                Ok(tx.last_insert_rowid())
            };
            let m1 = message(ch1, ann_id, "project plan @bob", false, "text")?;
            let m2 = message(ch1, bob_id, "planning update", false, "text")?;
            let m3 = message(ch1, ann_id, "plan deleted", true, "text")?;
            let _m4 = message(ch2, bob_id, "plan secret", false, "text")?;
            let file_msg = message(ch1, ann_id, "plan file", false, "file")?;
            tx.execute(
                "UPDATE chat_messages SET attachment_url = '/uploads/chat/plan.pdf' WHERE id = ?1",
                [file_msg],
            )?;
            tx.execute(
                "INSERT INTO chat_message_reactions (message_id, user_id, emoji, created_at) VALUES (?1, ?2, '👍', ?3)",
                params![m1, ann_id, now],
            )?;
            Ok((ch1, ch2, m1, m2, m3, file_msg))
        })
        .await;
    let _ = (m2, m3);

    let reply = ann.get("/api/chat/search?q=plan").await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    let results = reply.json["results"].as_array().unwrap();
    let ids: Vec<i64> = results.iter().map(|m| m["id"].as_i64().unwrap()).collect();
    assert_eq!(ids, vec![file_msg, m2, m1]);
    let first = results.iter().find(|m| m["id"] == m1).unwrap();
    assert_eq!(first["channel_id"], ch1);
    assert_eq!(first["user_id"], ann_id);
    assert_eq!(first["username"], ann.username);
    assert_eq!(first["message"], "project plan @bob");
    assert_eq!(first["message_type"], "text");
    assert_eq!(first["is_deleted"], false);
    assert_eq!(first["is_pinned"], false);
    assert_eq!(first["reply_count"], 0);
    assert_eq!(first["created_at"], "2026-03-04T10:00:00Z");
    assert_eq!(first["mentions"], json!([]));
    assert_eq!(
        first["reactions"],
        json!({"👍": {"count": 1, "user_ids": [ann_id], "me": true}})
    );
    assert!(
        first["message_html"]
            .as_str()
            .unwrap()
            .contains("<span class=\"chat-mention\" data-username=\"bob\">@bob</span>"),
        "{}",
        first["message_html"]
    );
    let file = results.iter().find(|m| m["id"] == file_msg).unwrap();
    assert_eq!(file["message_type"], "file");
    assert_eq!(file["attachments"][0]["filename"], Value::Null);
    assert!(
        file["attachments"][0]["url"]
            .as_str()
            .unwrap()
            .ends_with(&format!(
                "/chat/channels/{ch1}/messages/{file_msg}/attachments/download"
            )),
        "{}",
        file["attachments"]
    );

    // The filters of the old door.
    let files = ann.get("/api/chat/search?q=plan&has_file=1").await;
    let ids: Vec<i64> = files.json["results"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["id"].as_i64().unwrap())
        .collect();
    assert_eq!(ids, vec![file_msg]);
    let files = ann.get("/api/chat/search?q=plan&has_file=true").await;
    assert_eq!(files.json["results"].as_array().unwrap().len(), 1);
    let from_bob = ann
        .get(&format!("/api/chat/search?q=plan&from_user={bob_id}"))
        .await;
    assert_eq!(from_bob.json["results"].as_array().unwrap().len(), 1);
    assert_eq!(from_bob.json["results"][0]["id"], m2);

    // A channel that is not mine gives nothing; an admin may search a private channel.
    let secret = ann
        .get(&format!("/api/chat/search?q=plan&channel_id={ch2}"))
        .await;
    assert_eq!(secret.json["results"], json!([]));
    let boss = app.admin().await;
    let secret = boss
        .get(&format!("/api/chat/search?q=plan&channel_id={ch2}"))
        .await;
    assert_eq!(secret.json["results"].as_array().unwrap().len(), 1);
    assert_eq!(secret.json["results"][0]["message"], "plan secret");

    // One letter gives nothing; the limit holds.
    assert_eq!(
        ann.get("/api/chat/search?q=p").await.json["results"],
        json!([])
    );
    let one = ann.get("/api/chat/search?q=plan&limit=1").await;
    assert_eq!(one.json["results"].as_array().unwrap().len(), 1);

    // The v1 door with a key, and the module switch.
    let v1 = ann.get("/api/v1/team-chat/search?q=plan").await;
    assert_eq!(v1.status, 200, "{}", v1.json);
    assert_eq!(v1.json["results"].as_array().unwrap().len(), 3);
    let reader = app.api_key(&ann, &["read:projects"]).await;
    assert_eq!(
        reader.get("/api/v1/team-chat/search?q=plan").await.status,
        200
    );
    let other = app.api_key(&ann, &["read:users"]).await;
    assert_eq!(
        other.get("/api/v1/team-chat/search?q=plan").await.status,
        403
    );
    assert_eq!(
        app.anonymous().get("/api/chat/search?q=plan").await.status,
        401
    );

    app.write(|tx| tx.set_setting("disabled_module_ids", r#"["team_chat"]"#))
        .await;
    for path in ["/api/chat/search?q=plan", "/api/v1/team-chat/search?q=plan"] {
        let off = ann.get(path).await;
        assert_eq!(
            (off.status, off.json["code"].as_str()),
            (403, Some("module_disabled")),
            "{path}"
        );
    }
}

#[tokio::test]
async fn the_old_search_utility_still_answers() {
    let app = app().await;
    let ann = app.member().await;
    let w = seed(&app, ann.user_id).await;
    let owner = ann.user_id;
    let found: Value = app
        .read(move |r| twb_search::store::global_search(r, Some(owner), "alp", 10))
        .await;
    assert!(
        found["projects"]
            .as_array()
            .unwrap()
            .iter()
            .any(|p| p["name"] == "Alpha work")
    );
    assert!(
        !found["projects"]
            .as_array()
            .unwrap()
            .iter()
            .any(|p| p["status"] == "active" && p["name"] == "Alpha done")
    );
    assert_eq!(found["clients"][0]["name"], "Alpha");
    assert_eq!(found["tasks"], json!([]));
    assert_eq!(found["invoices"], json!([]));
    assert_eq!(found["time_entries"], json!([]));
    let planning: Value = app
        .read(move |r| twb_search::store::global_search(r, Some(owner), "planning", 10))
        .await;
    assert_eq!(planning["time_entries"][0]["id"], w.entry);
    assert_eq!(planning["time_entries"][0]["notes"], "planning meeting");
}
