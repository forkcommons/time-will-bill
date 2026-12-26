use twb_core::serde_json::{Value, json};
use twb_core::testing::{Client, TestApp};

async fn app() -> TestApp {
    TestApp::new(vec![
        twb_leaderboard::area(),
        twb_time::area(),
        twb_tasks::area(),
    ])
    .await
}

async fn seed_defaults(who: &Client) {
    let reply = who.get("/api/v1/gamification/badges").await;
    assert_eq!(reply.status, 200, "{}", reply.json);
}

async fn entry(app: &TestApp, user: i64, date: &str, seconds: i64, billable: bool, ended: bool) {
    let (date, start, end) = (
        date.to_owned(),
        format!("{date}T08:00:00Z"),
        ended.then(|| format!("{date}T09:00:00Z")),
    );
    app.write(move |tx| {
        tx.execute(
            "INSERT INTO time_entries (user_id, work_date, start_time, end_time, duration_seconds,
                 billable, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?7)",
            twb_core::rusqlite::params![user, date, start, end, seconds, billable, tx.now()],
        )?;
        Ok(())
    })
    .await;
}

async fn emit(app: &TestApp, flush: &Client, name: &str, payload: Value) {
    let name = name.to_owned();
    app.write(move |tx| tx.event(&name, payload)).await;
    // Any request sends the events to the listeners after its reply.
    let _ = flush.get("/api/v1/leaderboard/boards").await;
}

fn badge<'a>(catalog: &'a Value, name: &str) -> &'a Value {
    catalog
        .as_array()
        .unwrap()
        .iter()
        .find(|b| b["name"] == name)
        .unwrap_or_else(|| panic!("no badge {name} in {catalog}"))
}

#[tokio::test]
async fn defaults_are_seeded_once_with_the_weekly_board() {
    let app = app().await;
    let ann = app.member().await;
    let first = ann.get("/api/v1/gamification/badges").await;
    assert_eq!(first.status, 200, "{}", first.json);
    let badges = first.json["badges"].as_array().unwrap();
    assert_eq!(badges.len(), 8);
    let names: Vec<&str> = badges.iter().map(|b| b["name"].as_str().unwrap()).collect();
    assert_eq!(
        names,
        vec![
            "First Entry",
            "First Task",
            "First Invoice",
            "10 Hours Tracked",
            "Project Closer",
            "7-Day Streak",
            "Task Master",
            "100 Hours Tracked"
        ]
    );
    assert_eq!(badges[0]["points"], 10);
    assert_eq!(badges[0]["icon"], "fa-play");
    assert_eq!(badges[0]["badge_type"], "milestone");
    assert_eq!(badges[0]["rarity"], "common");
    assert_eq!(badges[0]["is_active"], true);
    assert_eq!(
        badges[0]["criteria"],
        json!({"type": "milestone", "milestone_type": "first_time_entry"})
    );
    assert_eq!(
        badges[3]["criteria"],
        json!({"type": "time_tracked", "target_hours": 10})
    );
    // A second look does not seed again.
    let again = ann.get("/api/v1/gamification/badges").await;
    assert_eq!(again.json["badges"].as_array().unwrap().len(), 8);

    let boards = ann.get("/api/v1/leaderboard/boards").await;
    assert_eq!(boards.status, 200, "{}", boards.json);
    let list = boards.json["boards"].as_array().unwrap();
    assert_eq!(list.len(), 1);
    assert_eq!(list[0]["name"], "Weekly Hours");
    assert_eq!(list[0]["description"], "Hours tracked this week");
    assert_eq!(list[0]["leaderboard_type"], "time_tracked");
    assert_eq!(list[0]["period"], "weekly");
    assert_eq!(list[0]["scope"], "global");
    assert_eq!(list[0]["is_active"], true);

    let board = ann.get("/api/v1/gamification/leaderboard").await;
    assert_eq!(board.status, 200, "{}", board.json);
    assert_eq!(board.json["leaderboard"]["name"], "Weekly Hours");
    assert_eq!(board.json["entries"], json!([]));
    assert_eq!(board.json["my_rank"], Value::Null);
}

#[tokio::test]
async fn me_shows_the_streak_and_live_progress_of_the_catalog() {
    let app = app().await;
    let ann = app.member().await;
    seed_defaults(&ann).await;
    // Three days in a row with billable time, two hours today; one day is without an entry.
    entry(&app, ann.user_id, "2026-03-04", 7200, true, true).await;
    entry(&app, ann.user_id, "2026-03-03", 3600, true, true).await;
    entry(&app, ann.user_id, "2026-03-02", 3600, true, true).await;
    entry(&app, ann.user_id, "2026-02-28", 3600, true, true).await;
    // A long entry that is not billable does not count towards the hours.
    entry(&app, ann.user_id, "2026-03-04", 360_000, false, true).await;

    let me = ann.get("/api/v1/gamification/me").await;
    assert_eq!(me.status, 200, "{}", me.json);
    assert_eq!(me.json["points"], 0);
    assert_eq!(me.json["streak"], 3);
    assert_eq!(me.json["badges"], json!([]));
    let catalog = &me.json["catalog"];
    assert_eq!(catalog.as_array().unwrap().len(), 8);
    let hours = badge(catalog, "10 Hours Tracked");
    assert_eq!(hours["earned"], false);
    assert_eq!(hours["earned_at"], Value::Null);
    // 2 + 1 + 1 + 1 billable hours; the 100-hour entry is not billable.
    assert_eq!(hours["current"], 5);
    assert_eq!(hours["target"], 10);
    assert_eq!(hours["unit"], "hours");
    assert_eq!(hours["progress"], 50);
    let streak = badge(catalog, "7-Day Streak");
    assert_eq!(streak["current"], 3);
    assert_eq!(streak["target"], 7);
    assert_eq!(streak["unit"], "days");
    assert_eq!(streak["progress"], 43);
    let milestone = badge(catalog, "First Entry");
    assert_eq!(milestone["current"], 0);
    assert_eq!(milestone["target"], 1);
    assert_eq!(milestone["unit"], Value::Null);
    assert_eq!(milestone["progress"], 0);
    let tasks = badge(catalog, "Task Master");
    assert_eq!(tasks["current"], 0);
    assert_eq!(tasks["target"], 25);
    assert_eq!(tasks["unit"], "tasks");
    assert_eq!(tasks["progress"], 0);
}

#[tokio::test]
async fn a_stopped_timer_or_saved_entry_awards_and_counts_the_badges() {
    let app = app().await;
    let ann = app.member().await;
    let bob = app.member().await;
    let carl = app.member().await;
    seed_defaults(&ann).await;

    // Ten billable hours today; a stopped timer announces them.
    entry(&app, ann.user_id, "2026-03-04", 36_000, true, true).await;
    emit(
        &app,
        &ann,
        "time_entry.stopped",
        json!({"id": 1, "entry_id": 1, "user_id": ann.user_id}),
    )
    .await;
    let me = ann.get("/api/v1/gamification/me").await;
    assert_eq!(me.status, 200, "{}", me.json);
    let names: Vec<&str> = me.json["badges"]
        .as_array()
        .unwrap()
        .iter()
        .map(|b| b["badge"]["name"].as_str().unwrap())
        .collect();
    assert!(names.contains(&"First Entry"), "{names:?}");
    assert!(names.contains(&"10 Hours Tracked"), "{names:?}");
    // First Entry 10 + 10 Hours Tracked 25.
    assert_eq!(me.json["points"], 35);
    let first = me.json["badges"]
        .as_array()
        .unwrap()
        .iter()
        .find(|b| b["badge"]["name"] == "First Entry")
        .unwrap();
    assert_eq!(first["progress"], 100);
    assert_eq!(first["metadata"], Value::Null);
    assert_eq!(first["earned_at"], "2026-03-04T10:00:00Z");
    let catalog = &me.json["catalog"];
    let earned = badge(catalog, "First Entry");
    assert_eq!(earned["earned"], true);
    assert_eq!(earned["progress"], 100);
    assert_eq!(earned["current"], Value::Null);
    assert_eq!(earned["target"], Value::Null);
    assert_eq!(earned["unit"], Value::Null);

    // The same event twice does not award twice.
    emit(
        &app,
        &ann,
        "time_entry.stopped",
        json!({"id": 1, "entry_id": 1, "user_id": ann.user_id}),
    )
    .await;
    let again = ann.get("/api/v1/gamification/me").await;
    assert_eq!(again.json["badges"].as_array().unwrap().len(), 2);
    assert_eq!(again.json["points"], 35);

    // A saved entry with an end time announces itself; an active timer does not.
    entry(&app, bob.user_id, "2026-03-04", 3600, true, true).await;
    emit(
        &app,
        &ann,
        "time_entry.created",
        json!({"id": 2, "entry_id": 2, "user_id": bob.user_id}),
    )
    .await;
    let bob_me = bob.get("/api/v1/gamification/me").await;
    assert_eq!(bob_me.json["points"], 10);
    assert_eq!(bob_me.json["badges"].as_array().unwrap().len(), 1);

    entry(&app, carl.user_id, "2026-03-04", 3600, true, false).await;
    emit(
        &app,
        &ann,
        "time_entry.created",
        json!({"id": 3, "entry_id": 3, "user_id": carl.user_id}),
    )
    .await;
    let carl_me = carl.get("/api/v1/gamification/me").await;
    assert_eq!(carl_me.json["points"], 0);
    assert_eq!(carl_me.json["badges"], json!([]));
}

#[tokio::test]
async fn a_done_task_awards_first_task() {
    let app = app().await;
    let boss = app.manager().await;
    seed_defaults(&boss).await;
    let boss_id = boss.user_id;
    let project = app
        .write(move |tx| {
            let now = tx.now();
            tx.execute(
                "INSERT INTO clients (name, status, created_at, updated_at) VALUES ('Alpha', 'active', ?1, ?1)",
                [now],
            )?;
            let client = tx.last_insert_rowid();
            tx.execute(
                "INSERT INTO projects (name, client_id, status, created_by, created_at, updated_at)
                 VALUES ('Harbour lease', ?1, 'active', ?2, ?3, ?3)",
                (client, boss_id, now),
            )?;
            Ok::<i64, twb_core::Error>(tx.last_insert_rowid())
        })
        .await;
    let task = boss
        .post(
            "/api/v1/tasks",
            json!({"name": "Review annexes", "project_id": project, "assignee_ids": [boss.user_id]}),
        )
        .await;
    assert_eq!(task.status, 201, "{}", task.json);
    let task_id = task.json["task"]["id"].as_i64().unwrap();
    let done = boss
        .post(
            &format!("/api/v1/tasks/{task_id}/status"),
            json!({"status": "done"}),
        )
        .await;
    assert_eq!(done.status, 200, "{}", done.json);
    let me = boss.get("/api/v1/gamification/me").await;
    assert_eq!(me.status, 200, "{}", me.json);
    assert_eq!(me.json["points"], 15);
    assert_eq!(me.json["badges"][0]["badge"]["name"], "First Task");
    // A second done task does not award First Task again.
    let other = boss
        .post(
            "/api/v1/tasks",
            json!({"name": "Second task", "project_id": project}),
        )
        .await;
    let other_id = other.json["task"]["id"].as_i64().unwrap();
    let _ = boss
        .post(
            &format!("/api/v1/tasks/{other_id}/status"),
            json!({"status": "done"}),
        )
        .await;
    let again = boss.get("/api/v1/gamification/me").await;
    assert_eq!(again.json["points"], 15);
}

#[tokio::test]
async fn custom_badges_count_tasks_streaks_projects_and_progress() {
    let app = app().await;
    let admin = app.admin().await;
    let ann = app.member().await;
    seed_defaults(&admin).await;
    let create = |body: Value| {
        let admin = admin.clone();
        async move {
            let mut body = body;
            body["action"] = json!("badge");
            admin.post("/api/v1/admin/gamification", body).await
        }
    };
    let tasks_badge = create(json!({
        "name": "  Three Tasks  ",
        "description": " Finish three tasks ",
        "icon": "",
        "badge_type": "achievement",
        "criteria_type": "tasks_completed",
        "target": 3,
        "points": 42,
        "rarity": "epic",
    }))
    .await;
    assert_eq!(tasks_badge.status, 200, "{}", tasks_badge.json);
    assert_eq!(tasks_badge.json["message"], "Badge created");
    let milestone = create(json!({
        "name": "First Project",
        "criteria_type": "milestone",
        "milestone_type": "first_project",
        "target": 99,
        "points": 0,
    }))
    .await;
    assert_eq!(milestone.json["message"], "Badge created");
    let project_badge = create(json!({
        "name": "Project Closer Two",
        "criteria_type": "projects_completed",
        "target": 1,
        "points": 11,
    }))
    .await;
    assert_eq!(project_badge.json["message"], "Badge created");
    let streak_badge = create(json!({
        "name": "Two Day Streak",
        "criteria_type": "streak",
        "target": 2,
        "points": 5,
    }))
    .await;
    assert_eq!(streak_badge.json["message"], "Badge created");
    // Empty name makes nothing.
    let empty = create(json!({"name": "  "})).await;
    assert_eq!(empty.status, 200, "{}", empty.json);
    assert_eq!(empty.json["message"], Value::Null);

    let view = admin.get("/api/v1/admin/gamification").await;
    assert_eq!(view.status, 200, "{}", view.json);
    let badges = view.json["badges"].as_array().unwrap();
    let custom = badges.iter().find(|b| b["name"] == "Three Tasks").unwrap();
    assert_eq!(custom["description"], "Finish three tasks");
    assert_eq!(custom["icon"], "fa-medal");
    assert_eq!(custom["points"], 42);
    assert_eq!(custom["rarity"], "epic");
    assert_eq!(
        custom["criteria"],
        json!({"type": "tasks_completed", "target_count": 3})
    );
    let milestone_badge = badges
        .iter()
        .find(|b| b["name"] == "First Project")
        .unwrap();
    assert_eq!(milestone_badge["points"], 10);
    assert_eq!(
        milestone_badge["criteria"],
        json!({"type": "milestone", "milestone_type": "first_project"})
    );
    let streak_def = badges
        .iter()
        .find(|b| b["name"] == "Two Day Streak")
        .unwrap();
    assert_eq!(
        streak_def["criteria"],
        json!({"type": "streak", "target_days": 2})
    );

    // Two days in a row with time; three done tasks of ann; one archived project with her time.
    entry(&app, ann.user_id, "2026-03-04", 3600, true, true).await;
    entry(&app, ann.user_id, "2026-03-03", 3600, true, true).await;
    let ann_id = ann.user_id;
    let project = app
        .write(move |tx| {
            let now = tx.now();
            tx.execute(
                "INSERT INTO clients (name, status, created_at, updated_at) VALUES ('Beta', 'active', ?1, ?1)",
                [now],
            )?;
            let client = tx.last_insert_rowid();
            tx.execute(
                "INSERT INTO projects (name, client_id, status, created_by, created_at, updated_at)
                 VALUES ('Pier works', ?1, 'active', ?2, ?3, ?3)",
                (client, ann_id, now),
            )?;
            Ok::<i64, twb_core::Error>(tx.last_insert_rowid())
        })
        .await;
    for name in ["One", "Two", "Three"] {
        let task = admin
            .post(
                "/api/v1/tasks",
                json!({"name": name, "project_id": project, "assignee_ids": [ann.user_id]}),
            )
            .await;
        assert_eq!(task.status, 201, "{}", task.json);
        let task_id = task.json["task"]["id"].as_i64().unwrap();
        let done = admin
            .post(
                &format!("/api/v1/tasks/{task_id}/status"),
                json!({"status": "done"}),
            )
            .await;
        assert_eq!(done.status, 200, "{}", done.json);
    }
    // Two done tasks show 2 of 3 on the catalog before the next event.
    let before = ann.get("/api/v1/gamification/me").await;
    let catalog = &before.json["catalog"];
    assert_eq!(badge(catalog, "Three Tasks")["earned"], false);
    // A time entry for ann on the archived project, then her event: the badges of the counts and
    // the streak are awarded together.
    app.write(move |tx| {
        let now = tx.now();
        tx.execute(
            "INSERT INTO time_entries (user_id, project_id, work_date, start_time, end_time,
                 duration_seconds, billable, created_at, updated_at)
             VALUES (?1, ?2, '2026-03-04', '2026-03-04T07:00:00Z', '2026-03-04T08:00:00Z', 3600, 1, ?3, ?3)",
            (ann_id, project, now),
        )?;
        tx.execute("UPDATE projects SET status = 'archived' WHERE id = ?1", [project])?;
        Ok(())
    })
    .await;
    emit(
        &app,
        &ann,
        "time_entry.stopped",
        json!({"id": 99, "entry_id": 99, "user_id": ann.user_id}),
    )
    .await;
    let earned = ann.get("/api/v1/gamification/me").await;
    let names: Vec<&str> = earned.json["badges"]
        .as_array()
        .unwrap()
        .iter()
        .map(|b| b["badge"]["name"].as_str().unwrap())
        .collect();
    for name in [
        "First Entry",
        "Three Tasks",
        "Two Day Streak",
        "Project Closer",
        "Project Closer Two",
    ] {
        assert!(names.contains(&name), "missing {name} in {names:?}");
    }
    let catalog = &earned.json["catalog"];
    let three = badge(catalog, "Three Tasks");
    assert_eq!(three["earned"], true);
    assert_eq!(three["progress"], 100);
    assert_eq!(three["current"], Value::Null);
    let two_day = badge(catalog, "Two Day Streak");
    assert_eq!(two_day["earned"], true);
    // 10 + 42 + 5 + 40 + 11.
    assert_eq!(earned.json["points"], 108);
    // The admin earned First Task from completing a task.
    let admin_me = admin.get("/api/v1/gamification/me").await;
    assert!(
        admin_me.json["badges"]
            .as_array()
            .unwrap()
            .iter()
            .any(|b| b["badge"]["name"] == "First Task")
    );
}

#[tokio::test]
async fn leaderboards_rank_hours_tasks_points_and_streaks() {
    let app = app().await;
    let ann = app.member().await;
    let bob = app.member().await;
    let admin = app.admin().await;
    seed_defaults(&admin).await;
    // This week: bob 4 hours today, ann 2 hours today and 1 hour yesterday; ann has a 2-day streak.
    entry(&app, bob.user_id, "2026-03-04", 14_400, true, true).await;
    entry(&app, ann.user_id, "2026-03-04", 7200, true, true).await;
    entry(&app, ann.user_id, "2026-03-03", 3600, true, true).await;
    entry(&app, admin.user_id, "2026-02-20", 3600, true, true).await;

    let hours = admin.get("/api/v1/gamification/leaderboard").await;
    assert_eq!(hours.status, 200, "{}", hours.json);
    assert_eq!(hours.json["leaderboard"]["name"], "Weekly Hours");
    let entries = hours.json["entries"].as_array().unwrap();
    assert_eq!(entries.len(), 2, "{}", hours.json);
    assert_eq!(entries[0]["rank"], 1);
    assert_eq!(entries[0]["user_id"], bob.user_id);
    assert_eq!(entries[0]["score"], 4);
    assert_eq!(entries[0]["user"]["username"], bob.username);
    assert_eq!(entries[0]["user"]["display_name"], bob.username);
    assert_eq!(entries[0]["user"]["avatar_url"], Value::Null);
    assert_eq!(entries[0]["period_start"], "2026-03-02T00:00:00Z");
    assert_eq!(entries[0]["period_end"], "2026-03-08T23:59:59Z");
    assert_eq!(entries[1]["rank"], 2);
    assert_eq!(entries[1]["user_id"], ann.user_id);
    assert_eq!(entries[1]["score"], 3);
    let my = admin.get("/api/v1/gamification/leaderboard").await;
    assert_eq!(my.json["my_rank"], Value::Null);
    let ann_board = ann.get("/api/v1/gamification/leaderboard").await;
    assert_eq!(ann_board.json["my_rank"]["rank"], 2);
    assert_eq!(ann_board.json["my_rank"]["score"], 3);
    let limited = admin.get("/api/v1/gamification/leaderboard?limit=1").await;
    assert_eq!(limited.json["entries"].as_array().unwrap().len(), 1);
    let capped = admin
        .get("/api/v1/gamification/leaderboard?limit=500")
        .await;
    assert_eq!(capped.status, 200);

    // A second board: streak, daily.
    let made = admin
        .post(
            "/api/v1/admin/gamification",
            json!({
                "action": "leaderboard",
                "name": "Daily Streak",
                "description": "Days in a row",
                "leaderboard_type": "streak",
                "period": "daily",
            }),
        )
        .await;
    assert_eq!(made.status, 200, "{}", made.json);
    assert_eq!(made.json["message"], "Leaderboard created");
    let boards = admin.get("/api/v1/leaderboard/boards").await;
    let names: Vec<&str> = boards.json["boards"]
        .as_array()
        .unwrap()
        .iter()
        .map(|b| b["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, vec!["Daily Streak", "Weekly Hours"]);
    let streak_board = boards.json["boards"]
        .as_array()
        .unwrap()
        .iter()
        .find(|b| b["name"] == "Daily Streak")
        .unwrap();
    let streak_id = streak_board["id"].as_i64().unwrap();
    let streak = admin
        .get(&format!(
            "/api/v1/gamification/leaderboard?board_id={streak_id}"
        ))
        .await;
    assert_eq!(streak.status, 200, "{}", streak.json);
    assert_eq!(streak.json["leaderboard"]["leaderboard_type"], "streak");
    let entries = streak.json["entries"].as_array().unwrap();
    // All active people are ranked: ann has 2 days, everyone else 1 (an entry today) or 0.
    assert_eq!(entries[0]["user_id"], ann.user_id);
    assert_eq!(entries[0]["rank"], 1);
    assert_eq!(entries[0]["score"], 2);
    let bob_rank = entries
        .iter()
        .find(|e| e["user_id"] == bob.user_id)
        .unwrap();
    assert_eq!(bob_rank["score"], 1);
    let admin_rank = entries
        .iter()
        .find(|e| e["user_id"] == admin.user_id)
        .unwrap();
    assert_eq!(admin_rank["score"], 0);

    // Points board: a stopped timer awards First Entry to bob (10 points) today; the monthly points
    // board ranks him with it.
    entry(&app, bob.user_id, "2026-03-04", 3600, true, true).await;
    emit(
        &app,
        &bob,
        "time_entry.stopped",
        json!({"id": 50, "entry_id": 50, "user_id": bob.user_id}),
    )
    .await;
    let bob_me = bob.get("/api/v1/gamification/me").await;
    assert_eq!(bob_me.json["points"], 10, "{}", bob_me.json);
    let made_points = admin
        .post(
            "/api/v1/admin/gamification",
            json!({"action": "leaderboard", "name": "Monthly Points", "leaderboard_type": "points", "period": "monthly"}),
        )
        .await;
    assert_eq!(made_points.json["message"], "Leaderboard created");
    let boards = admin.get("/api/v1/leaderboard/boards").await;
    let points_board = boards.json["boards"]
        .as_array()
        .unwrap()
        .iter()
        .find(|b| b["name"] == "Monthly Points")
        .unwrap();
    let points_id = points_board["id"].as_i64().unwrap();
    let points = admin
        .get(&format!(
            "/api/v1/gamification/leaderboard?board_id={points_id}"
        ))
        .await;
    let entries = points.json["entries"].as_array().unwrap();
    assert_eq!(entries.len(), 1, "{}", points.json);
    assert_eq!(entries[0]["user_id"], bob.user_id);
    assert_eq!(entries[0]["score"], 10);

    // The daily job recalculates every board and keeps one row for each person.
    app.run_job("recalculate_leaderboards").await;
    let after = admin.get("/api/v1/gamification/leaderboard").await;
    let weekly = after.json["entries"].as_array().unwrap();
    assert_eq!(weekly.len(), 2, "{}", after.json);
    assert_eq!(weekly[0]["user_id"], bob.user_id);
    assert_eq!(weekly[0]["score"], 5);
    assert_eq!(weekly[1]["user_id"], ann.user_id);
    assert_eq!(weekly[1]["score"], 3);
    let stored: i64 = app
        .read(move |r| {
            Ok(r.query_row(
                "SELECT count(*) FROM leaderboard_entries WHERE leaderboard_id = (SELECT id FROM leaderboards WHERE name = 'Weekly Hours')",
                [],
                |x| x.get(0),
            )?)
        })
        .await;
    assert_eq!(stored, 2);

    // Tasks board: a task done today by a person is counted.
    let boss = app.manager().await;
    let boss_id = boss.user_id;
    let project = app
        .write(move |tx| {
            let now = tx.now();
            tx.execute(
                "INSERT INTO clients (name, status, created_at, updated_at) VALUES ('Gamma', 'active', ?1, ?1)",
                [now],
            )?;
            let client = tx.last_insert_rowid();
            tx.execute(
                "INSERT INTO projects (name, client_id, status, created_by, created_at, updated_at)
                 VALUES ('Depot', ?1, 'active', ?2, ?3, ?3)",
                (client, boss_id, now),
            )?;
            Ok::<i64, twb_core::Error>(tx.last_insert_rowid())
        })
        .await;
    let task = boss
        .post(
            "/api/v1/tasks",
            json!({"name": "Done one", "project_id": project, "assignee_ids": [boss.user_id]}),
        )
        .await;
    let task_id = task.json["task"]["id"].as_i64().unwrap();
    let _ = boss
        .post(
            &format!("/api/v1/tasks/{task_id}/status"),
            json!({"status": "done"}),
        )
        .await;
    let made_tasks = admin
        .post(
            "/api/v1/admin/gamification",
            json!({"action": "leaderboard", "name": "Weekly Tasks", "leaderboard_type": "tasks_completed", "period": "weekly"}),
        )
        .await;
    assert_eq!(made_tasks.json["message"], "Leaderboard created");
    let boards = admin.get("/api/v1/leaderboard/boards").await;
    let tasks_board = boards.json["boards"]
        .as_array()
        .unwrap()
        .iter()
        .find(|b| b["name"] == "Weekly Tasks")
        .unwrap();
    let tasks_id = tasks_board["id"].as_i64().unwrap();
    let tasks = admin
        .get(&format!(
            "/api/v1/gamification/leaderboard?board_id={tasks_id}"
        ))
        .await;
    let entries = tasks.json["entries"].as_array().unwrap();
    assert_eq!(entries.len(), 1, "{}", tasks.json);
    assert_eq!(entries[0]["user_id"], boss.user_id);
    assert_eq!(entries[0]["score"], 1);

    // A project board counts archived projects the person tracked time on.
    let boss_entry_project = project;
    entry(&app, boss.user_id, "2026-03-04", 3600, true, true).await;
    app.write(move |tx| {
        tx.execute(
            "UPDATE projects SET status = 'archived' WHERE id = ?1",
            [boss_entry_project],
        )?;
        tx.execute(
            "UPDATE time_entries SET project_id = ?1 WHERE user_id = ?2",
            (boss_entry_project, boss_id),
        )?;
        Ok(())
    })
    .await;
    let made_projects = admin
        .post(
            "/api/v1/admin/gamification",
            json!({"action": "leaderboard", "name": "Projects", "leaderboard_type": "projects_completed", "period": "all_time"}),
        )
        .await;
    assert_eq!(made_projects.json["message"], "Leaderboard created");
    let boards = admin.get("/api/v1/leaderboard/boards").await;
    let project_board = boards.json["boards"]
        .as_array()
        .unwrap()
        .iter()
        .find(|b| b["name"] == "Projects")
        .unwrap();
    let project_id = project_board["id"].as_i64().unwrap();
    let projects = admin
        .get(&format!(
            "/api/v1/gamification/leaderboard?board_id={project_id}"
        ))
        .await;
    let entries = projects.json["entries"].as_array().unwrap();
    assert_eq!(entries.len(), 1, "{}", projects.json);
    assert_eq!(entries[0]["user_id"], boss.user_id);
    assert_eq!(entries[0]["score"], 1);
}

#[tokio::test]
async fn only_admins_manage_badges_boards_and_the_api_needs_its_scope() {
    let app = app().await;
    let member = app.member().await;
    let manager = app.manager().await;
    let admin = app.admin().await;

    assert_eq!(
        member
            .post(
                "/api/v1/admin/gamification",
                json!({"action": "badge", "name": "X"})
            )
            .await
            .status,
        403
    );
    assert_eq!(member.get("/api/v1/admin/gamification").await.status, 403);
    assert_eq!(manager.get("/api/v1/admin/gamification").await.status, 403);

    let view = admin.get("/api/v1/admin/gamification").await;
    assert_eq!(view.status, 200, "{}", view.json);
    assert_eq!(view.json["badges"].as_array().unwrap().len(), 8);
    assert_eq!(view.json["boards"].as_array().unwrap().len(), 1);
    let badge_id = view.json["badges"]
        .as_array()
        .unwrap()
        .iter()
        .find(|b| b["name"] == "First Entry")
        .unwrap()["id"]
        .as_i64()
        .unwrap();
    let board_id = view.json["boards"][0]["id"].as_i64().unwrap();

    let off = admin
        .post(
            "/api/v1/admin/gamification",
            json!({"action": "toggle_badge", "badge_id": badge_id}),
        )
        .await;
    assert_eq!(off.status, 200, "{}", off.json);
    assert_eq!(off.json["message"], "Badge deactivated");
    let active = member.get("/api/v1/gamification/badges").await;
    assert_eq!(active.json["badges"].as_array().unwrap().len(), 7);
    assert!(
        !active.json["badges"]
            .as_array()
            .unwrap()
            .iter()
            .any(|b| b["name"] == "First Entry")
    );
    let on = admin
        .post(
            "/api/v1/admin/gamification",
            json!({"action": "toggle_badge", "badge_id": badge_id}),
        )
        .await;
    assert_eq!(on.json["message"], "Badge activated");
    assert_eq!(
        member.get("/api/v1/gamification/badges").await.json["badges"]
            .as_array()
            .unwrap()
            .len(),
        8
    );

    let board_off = admin
        .post(
            "/api/v1/admin/gamification",
            json!({"action": "toggle_leaderboard", "board_id": board_id}),
        )
        .await;
    assert_eq!(board_off.json["message"], "Leaderboard deactivated");
    assert_eq!(
        member.get("/api/v1/leaderboard/boards").await.json["boards"],
        json!([])
    );
    let none = member.get("/api/v1/gamification/leaderboard").await;
    assert_eq!(none.status, 200, "{}", none.json);
    assert_eq!(none.json["leaderboard"], Value::Null);
    assert_eq!(none.json["entries"], json!([]));
    let board_on = admin
        .post(
            "/api/v1/admin/gamification",
            json!({"action": "toggle_leaderboard", "board_id": board_id}),
        )
        .await;
    assert_eq!(board_on.json["message"], "Leaderboard activated");

    // Unknown actions and missing rows do nothing.
    let unknown = admin
        .post("/api/v1/admin/gamification", json!({"action": "nonsense"}))
        .await;
    assert_eq!(unknown.status, 200, "{}", unknown.json);
    assert_eq!(unknown.json["message"], Value::Null);
    let missing = admin
        .post(
            "/api/v1/admin/gamification",
            json!({"action": "toggle_badge", "badge_id": 9999}),
        )
        .await;
    assert_eq!(missing.json["message"], Value::Null);

    // The old API v1 doors need read:users for an API key.
    let reader = app.api_key(&member, &["read:users"]).await;
    assert_eq!(reader.get("/api/v1/gamification/me").await.status, 200);
    assert_eq!(reader.get("/api/v1/gamification/badges").await.status, 200);
    assert_eq!(
        reader.get("/api/v1/gamification/leaderboard").await.status,
        200
    );
    let wrong = app.api_key(&member, &[]).await;
    assert_eq!(wrong.get("/api/v1/gamification/me").await.status, 403);
    assert_eq!(wrong.get("/api/v1/gamification/badges").await.status, 403);
    assert_eq!(
        wrong.get("/api/v1/gamification/leaderboard").await.status,
        403
    );
    let anon = app.anonymous();
    assert_eq!(anon.get("/api/v1/gamification/me").await.status, 401);
}

#[tokio::test]
async fn export_of_user_focus_sessions_gives_the_old_shape() {
    let app = app().await;
    let ann = app.member().await;
    let bob = app.member().await;
    let ann_id = ann.user_id;
    let bob_id = bob.user_id;
    app.write(move |tx| {
        let now = tx.now();
        tx.execute(
            "INSERT INTO focus_sessions (user_id, started_at, ended_at, pomodoro_length, cycles_completed,
                 interruptions, notes, created_at, updated_at)
             VALUES (?1, '2026-03-04T09:00:00Z', '2026-03-04T09:25:00Z', 25, 1, 2, 'Deep work', ?2, ?2)",
            (ann_id, now),
        )?;
        tx.execute(
            "INSERT INTO focus_sessions (user_id, started_at, pomodoro_length, created_at, updated_at)
             VALUES (?1, '2026-03-04T10:00:00Z', 25, ?2, ?2)",
            (bob_id, now),
        )?;
        tx.execute(
            "INSERT INTO focus_sessions (user_id, started_at, ended_at, pomodoro_length, created_at, updated_at)
             VALUES (?1, '2026-03-04T10:00:00Z', '2026-03-04T10:50:00Z', 50, ?2, ?2)",
            (ann_id, now),
        )?;
        Ok(())
    })
    .await;
    let export = app
        .read(move |r| twb_leaderboard::store::export_of_user_focus_sessions(r, ann_id))
        .await;
    assert_eq!(export.len(), 2);
    assert_eq!(export[0].user_id, ann_id);
    assert_eq!(export[0].started_at.to_string(), "2026-03-04T09:00:00Z");
    assert_eq!(
        export[0].ended_at.map(|e| e.to_string()).as_deref(),
        Some("2026-03-04T09:25:00Z")
    );
    assert_eq!(export[0].duration_minutes, Some(25));
    assert_eq!(export[0].pomodoro_length, 25);
    assert_eq!(export[0].cycles_completed, 1);
    assert_eq!(export[0].interruptions, 2);
    assert_eq!(export[0].notes.as_deref(), Some("Deep work"));
    assert_eq!(export[1].duration_minutes, Some(50));
    assert_eq!(export[1].pomodoro_length, 50);
    let value = twb_core::serde_json::to_value(&export[0]).unwrap();
    for key in [
        "id",
        "user_id",
        "project_id",
        "task_id",
        "time_entry_id",
        "started_at",
        "ended_at",
        "duration_minutes",
        "pomodoro_length",
        "cycles_completed",
        "interruptions",
        "notes",
        "created_at",
    ] {
        assert!(value.get(key).is_some(), "missing {key}");
    }
}
