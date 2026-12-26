use twb_core::Dec4;
use twb_core::serde_json::{Value, json};
use twb_core::testing::{Client, TestApp};

const BASE: &str = "/api/v1/weekly-goals";

async fn app() -> TestApp {
    TestApp::new(vec![twb_goals::area()]).await
}

/// An hour entry as the time area will store it.
async fn work(app: &TestApp, who: &Client, date: &'static str, seconds: i64) {
    let user = who.user_id;
    app.write(move |tx| {
        tx.execute(
            "INSERT INTO time_entries (user_id, work_date, start_time, end_time, duration_seconds, created_at, updated_at)
             VALUES (?1, ?2, ?2 || 'T08:00:00Z', ?2 || 'T09:00:00Z', ?3, ?4, ?4)",
            twb_core::rusqlite::params![user, date, seconds, tx.now()],
        )?;
        Ok(())
    })
    .await;
}

async fn new_goal(who: &Client, body: Value) -> i64 {
    let reply = who.post(BASE, body).await;
    assert_eq!(reply.status, 201, "{}", reply.json);
    reply.json["weekly_goal"]["id"].as_i64().unwrap()
}

#[tokio::test]
async fn a_goal_counts_the_hours_of_its_week() {
    let app = app().await;
    let ann = app.member().await;
    let id = new_goal(&ann, json!({"target_hours": 40, "notes": "  spring  "})).await;
    work(&app, &ann, "2026-03-02", 5 * 3600).await;
    work(&app, &ann, "2026-03-03", 8 * 3600 + 1800).await;
    work(&app, &ann, "2026-03-09", 3600).await; // next week

    let reply = ann.get(&format!("{BASE}/{id}")).await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    let goal = &reply.json["weekly_goal"];
    assert_eq!(goal["week_start_date"], "2026-03-02");
    assert_eq!(goal["week_end_date"], "2026-03-08");
    assert_eq!(goal["week_label"], "Mar 02 - Mar 08, 2026");
    assert_eq!(goal["actual_hours"], json!(13.5));
    assert_eq!(goal["progress_percentage"], json!(33.8));
    assert_eq!(goal["remaining_hours"], json!(26.5));
    assert_eq!(goal["days_remaining"], 5);
    assert_eq!(goal["average_hours_per_day"], json!(5.3));
    assert_eq!(goal["status"], "active");
    assert_eq!(goal["notes"], "spring");
    assert_eq!(reply.json["daily"].as_array().unwrap().len(), 7);
    assert_eq!(
        reply.json["daily"][1],
        json!({"date": "2026-03-03", "hours": 8.5})
    );
    assert_eq!(reply.json["time_entries"].as_array().unwrap().len(), 2);

    let current = ann.get(&format!("{BASE}/current")).await;
    assert_eq!(current.json["weekly_goal"]["id"], id);
    let list = ann.get(BASE).await;
    assert_eq!(list.json["total"], 1);
    assert_eq!(list.json["weekly_goals"], list.json["items"]);
}

#[tokio::test]
async fn a_weekday_goal_ends_on_friday_and_ignores_the_weekend() {
    let app = app().await;
    let ann = app.member().await;
    let id = new_goal(
        &ann,
        json!({"target_hours": "10", "exclude_weekends": true}),
    )
    .await;
    work(&app, &ann, "2026-03-02", 3600).await;
    work(&app, &ann, "2026-03-07", 3600).await; // Saturday
    let goal = ann.get(&format!("{BASE}/{id}")).await.json;
    assert_eq!(goal["weekly_goal"]["week_end_date"], "2026-03-06");
    assert_eq!(goal["weekly_goal"]["actual_hours"], json!(1));
    assert_eq!(goal["daily"].as_array().unwrap().len(), 5);
    // Back to a whole week: the Saturday counts again.
    let reply = ann
        .put(&format!("{BASE}/{id}"), json!({"exclude_weekends": false}))
        .await;
    assert_eq!(reply.json["weekly_goal"]["week_end_date"], "2026-03-08");
    assert_eq!(reply.json["weekly_goal"]["actual_hours"], json!(2));
}

#[tokio::test]
async fn the_status_follows_the_week_and_is_saved_on_reading() {
    let app = app().await;
    let ann = app.member().await;
    let reached = new_goal(
        &ann,
        json!({"target_hours": 1, "week_start_date": "2026-02-16"}),
    )
    .await;
    let missed = new_goal(
        &ann,
        json!({"target_hours": 9, "week_start_date": "2026-02-23"}),
    )
    .await;
    let now = new_goal(&ann, json!({"target_hours": 2})).await;
    work(&app, &ann, "2026-02-17", 3600).await;

    let stats = ann.get(&format!("{BASE}/stats")).await;
    assert_eq!(stats.status, 200, "{}", stats.json);
    assert_eq!(
        stats.json,
        json!({"total_goals": 3, "completed": 1, "failed": 1, "active": 1, "cancelled": 0, "completion_rate": 50,
               "average_target_hours": 4, "average_actual_hours": 0.33, "current_streak": 0})
    );
    let stored: String = app
        .read(move |r| {
            Ok(r.query_row(
                "SELECT status FROM weekly_time_goals WHERE id = ?1",
                [missed],
                |x| x.get(0),
            )?)
        })
        .await;
    assert_eq!(stored, "failed");
    let failed = ann.get(&format!("{BASE}?status=failed")).await;
    assert_eq!(failed.json["total"], 1);
    assert_eq!(failed.json["items"][0]["id"], missed);
    let two = ann.get(&format!("{BASE}?limit=2")).await;
    assert_eq!(two.json["items"].as_array().unwrap().len(), 2);
    assert_eq!(two.json["items"][0]["id"], now);
    let newest = ann.get(&format!("{BASE}/stats?weeks=1")).await;
    assert_eq!(newest.json["total_goals"], 1);
    assert_ne!(reached, missed);
}

#[tokio::test]
async fn a_wrong_input_is_refused() {
    let app = app().await;
    let ann = app.member().await;
    for body in [
        json!({"target_hours": 0}),
        json!({"target_hours": -1}),
        json!({}),
        json!({"target_hours": "lots"}),
        json!({"target_hours": 5, "week_start_date": "next week"}),
    ] {
        let reply = ann.post(BASE, body.clone()).await;
        assert_eq!(reply.status, 400, "{body}: {}", reply.json);
        assert_eq!(reply.json["code"], "validation_error");
    }
    let id = new_goal(&ann, json!({"target_hours": 40})).await;
    assert_eq!(
        ann.put(&format!("{BASE}/{id}"), json!({"target_hours": 0}))
            .await
            .status,
        400
    );
    assert_eq!(
        ann.put(&format!("{BASE}/{id}"), json!({"status": "done"}))
            .await
            .status,
        400
    );
    assert_eq!(ann.get(&format!("{BASE}?status=done")).await.status, 400);
    assert_eq!(ann.get(&format!("{BASE}/x")).await.status, 404);
}

#[tokio::test]
async fn one_week_has_one_goal_unless_it_is_cancelled() {
    let app = app().await;
    let ann = app.member().await;
    let id = new_goal(&ann, json!({"target_hours": 40})).await;
    assert_eq!(
        ann.post(BASE, json!({"target_hours": 30})).await.status,
        409
    );
    let reply = ann
        .put(&format!("{BASE}/{id}"), json!({"status": "cancelled"}))
        .await;
    assert_eq!(reply.json["weekly_goal"]["status"], "cancelled");
    assert_eq!(
        ann.get(&format!("{BASE}/current")).await.json,
        json!({"weekly_goal": null})
    );
    new_goal(&ann, json!({"target_hours": 30})).await;
}

#[tokio::test]
async fn nobody_sees_or_changes_the_goal_of_another_person() {
    let app = app().await;
    let (ann, bob) = (app.member().await, app.manager().await);
    let id = new_goal(&ann, json!({"target_hours": 40})).await;
    let path = format!("{BASE}/{id}");
    assert_eq!(bob.get(&path).await.status, 404);
    assert_eq!(bob.put(&path, json!({"target_hours": 1})).await.status, 404);
    assert_eq!(bob.delete(&path).await.status, 404);
    assert_eq!(bob.get(BASE).await.json["total"], 0);
    // An admin may look, not change.
    let boss = app.admin().await;
    assert_eq!(boss.get(&path).await.status, 200);
    assert_eq!(boss.delete(&path).await.status, 404);
    assert_eq!(ann.get(&path).await.status, 200);
}

#[tokio::test]
async fn the_doors_are_closed_without_sign_in_key_scope_or_module() {
    let app = app().await;
    let ann = app.member().await;
    assert_eq!(app.anonymous().get(BASE).await.status, 401);
    let reader = app.api_key(&ann, &["read:users"]).await;
    assert_eq!(reader.get(BASE).await.status, 200);
    assert_eq!(
        reader.post(BASE, json!({"target_hours": 1})).await.status,
        403
    );
    let other = app.api_key(&ann, &["read:projects"]).await;
    assert_eq!(other.get(BASE).await.status, 403);
    assert_eq!(
        ann.clone()
            .without_header("x-twb")
            .post(BASE, json!({"target_hours": 1}))
            .await
            .status,
        403
    );
    app.write(|tx| tx.set_setting("disabled_module_ids", r#"["weekly_goals"]"#))
        .await;
    let off = ann.get(BASE).await;
    assert_eq!(
        (off.status, off.json["code"].as_str()),
        (403, Some("module_disabled"))
    );
}

#[tokio::test]
async fn every_change_is_logged_and_announced() {
    let app = app().await;
    let ann = app.member().await;
    let id = new_goal(&ann, json!({"target_hours": 40})).await;
    ann.put(&format!("{BASE}/{id}"), json!({"target_hours": 35.5}))
        .await;
    assert_eq!(ann.delete(&format!("{BASE}/{id}")).await.status, 204);
    let names: Vec<String> = app
        .events()
        .await
        .into_iter()
        .map(|(name, _)| name)
        .collect();
    assert_eq!(
        names,
        [
            "weekly_goal.created",
            "weekly_goal.updated",
            "weekly_goal.deleted"
        ]
    );
    let user = ann.user_id;
    let (actions, before): (Vec<String>, String) = app
        .read(move |r| {
            let mut q = r.prepare("SELECT action FROM audit_logs WHERE entity_type = 'weekly_goal' AND user_id = ?1 ORDER BY id")?;
            let actions = q.query_map([user], |x| x.get(0))?.collect::<twb_core::rusqlite::Result<_>>()?;
            let before = r.query_row("SELECT full_old_state FROM audit_logs WHERE action = 'updated' AND entity_type = 'weekly_goal'", [], |x| x.get(0))?;
            Ok((actions, before))
        })
        .await;
    assert_eq!(actions, ["created", "updated", "deleted"]);
    assert!(before.contains("\"target_hours\":40"), "{before}");
}

#[tokio::test]
async fn the_week_starts_on_the_day_the_person_chose() {
    let app = app().await;
    let ann = app.member().await;
    let user = ann.user_id;
    app.write(move |tx| {
        tx.execute("UPDATE users SET week_start_day = 0 WHERE id = ?1", [user])?;
        Ok(())
    })
    .await;
    let reply = ann.post(BASE, json!({"target_hours": 40})).await;
    assert_eq!(reply.json["weekly_goal"]["week_start_date"], "2026-03-01");
}

#[tokio::test]
async fn the_goal_of_this_week_is_made_when_it_is_asked_for() {
    let app = app().await;
    let ann = app.member().await;
    let user = ann.user_id;
    let (first, second, exported) = app
        .write(move |tx| {
            let user = twb_core::User::load(tx, user)?.unwrap();
            let target = Dec4::from_int(40)?;
            let first = twb_goals::store::get_or_create_current_week(tx, &user, target)?;
            let second = twb_goals::store::get_or_create_current_week(tx, &user, target)?;
            Ok((
                first,
                second,
                twb_goals::store::export_of_user(tx, user.id)?,
            ))
        })
        .await;
    assert_eq!(
        (first.id, first.target_hours),
        (second.id, Dec4::from_int(40).unwrap())
    );
    assert_eq!(exported.len(), 1);
    assert_eq!(exported[0].week_start.to_string(), "2026-03-02");
}

#[tokio::test]
async fn each_person_sets_the_own_menu_entry() {
    let app = app().await;
    let (ann, bob) = (app.member().await, app.manager().await);
    let page = "/api/v1/settings/goals";
    assert_eq!(
        ann.get(page).await.json,
        json!({"ui_show_weekly_goals": true})
    );
    assert_eq!(
        ann.put(page, json!({"ui_show_weekly_goals": false}))
            .await
            .json,
        json!({"ui_show_weekly_goals": false})
    );
    assert_eq!(
        bob.get(page).await.json,
        json!({"ui_show_weekly_goals": true})
    );
}

#[tokio::test]
async fn goal_events_go_only_to_the_owner() {
    let app = app().await;
    let ann = app.member().await;
    let id = new_goal(&ann, json!({"target_hours": 40})).await;
    ann.put(&format!("{BASE}/{id}"), json!({"target_hours": 35}))
        .await;
    assert_eq!(ann.delete(&format!("{BASE}/{id}")).await.status, 204);
    let rows: Vec<String> = app
        .read(|r| {
            let mut q = r.prepare(
                "SELECT audience FROM core_events WHERE name LIKE 'weekly_goal.%' ORDER BY id",
            )?;
            Ok(q.query_map([], |x| x.get(0))?
                .collect::<twb_core::rusqlite::Result<_>>()?)
        })
        .await;
    assert_eq!(rows.len(), 3);
    for text in rows {
        let audience: Value = serde_json::from_str(&text).expect("an audience");
        assert_eq!(audience["user_id"], json!(ann.user_id), "{audience}");
    }
}
