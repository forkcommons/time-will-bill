//! Test for the fault of review rev2 in timerules: entries made by a repeating block must use the
//! zone of that person, the rules of `save_entry` (overlap, rounding) and its event.
use twb_core::rusqlite::params;
use twb_core::serde_json::json;
use twb_core::testing::TestApp;

const NOW: &str = "2026-03-04T10:00:00Z";

async fn app() -> TestApp {
    let app = TestApp::new(vec![
        twb_settings::area(),
        twb_time::area(),
        twb_approvals::area(),
        twb_timerules::area(),
    ])
    .await;
    app.set_now(NOW);
    app
}

async fn world(app: &TestApp, user_id: i64) {
    app.write(move |tx| {
        tx.execute(
            "INSERT INTO clients (id, name, status, billable, created_at, updated_at)
             VALUES (1, 'Acme', 'active', 1, ?1, ?1)",
            [NOW],
        )?;
        tx.execute(
            "INSERT INTO projects (id, name, client_id, billable, is_fixed_fee, hourly_rate, status,
                 budget_threshold_percent, created_by, created_at, updated_at)
             VALUES (1, 'Site', 1, 1, 0, 1000000, 'active', 80, ?1, ?2, ?2)",
            params![user_id, NOW],
        )?;
        // A person in Brussels (UTC+1 in March) with rounding up to 15 minutes.
        tx.execute(
            "UPDATE users SET timezone = 'Europe/Brussels', time_rounding_enabled = 1,
                 time_rounding_minutes = 15, time_rounding_method = 'up' WHERE id = ?1",
            [user_id],
        )?;
        // An entry that already covers 08:30-09:30 UTC (09:30-10:30 Brussels).
        tx.execute(
            "INSERT INTO time_entries (user_id, project_id, work_date, start_time, end_time, duration_seconds,
                 billable, created_at, updated_at)
             VALUES (?1, 1, '2026-03-04', '2026-03-04T08:30:00Z', '2026-03-04T09:30:00Z', 3600, 1, ?2, ?2)",
            params![user_id, NOW],
        )?;
        Ok(())
    })
    .await;
}

#[tokio::test]
async fn generated_block_entries_use_the_persons_zone_rules_and_events() {
    let app = app().await;
    let ann = app.member().await;
    world(&app, ann.user_id).await;
    for (name, weekdays, end) in [("Wednesday", "wed", "10:00"), ("Thursday", "thu", "09:10")] {
        let reply = ann
            .post(
                "/api/v1/recurring-blocks",
                json!({
                    "name": name,
                    "project_id": 1,
                    "weekdays": weekdays,
                    "start_time_local": "09:00",
                    "end_time_local": end,
                    "starts_on": "2026-03-04",
                    "ends_on": "2026-03-05",
                    "is_active": true,
                    "billable": true
                }),
            )
            .await;
        assert_eq!(reply.status, 200, "{}", reply.json);
    }
    let generated = ann
        .post("/api/v1/recurring-blocks/generate", json!({"days": 1}))
        .await;
    assert_eq!(generated.status, 200, "{}", generated.json);
    assert_eq!(generated.json["created"], 1);
    let rows: Vec<(String, String, String, i64)> = app
        .read(|r| {
            let mut q = r.prepare(
                "SELECT work_date, start_time, end_time, duration_seconds FROM time_entries
                 ORDER BY start_time, id",
            )?;
            let rows = q.query_map([], |x| Ok((x.get(0)?, x.get(1)?, x.get(2)?, x.get(3)?)))?;
            Ok(rows.collect::<twb_core::rusqlite::Result<Vec<_>>>()?)
        })
        .await;
    // The Wednesday block 09:00-10:00 Brussels (08:00-09:00 UTC) overlaps the existing entry and
    // is not made over it. The Thursday 10 minute block is 09:00-09:10 Brussels (08:00-08:10 UTC),
    // rounded up to 15 minutes by the person's rounding.
    assert_eq!(
        rows,
        vec![
            (
                "2026-03-04".to_owned(),
                "2026-03-04T08:30:00Z".to_owned(),
                "2026-03-04T09:30:00Z".to_owned(),
                3600,
            ),
            (
                "2026-03-05".to_owned(),
                "2026-03-05T08:00:00Z".to_owned(),
                "2026-03-05T08:10:00Z".to_owned(),
                900,
            ),
        ]
    );
    let events = app.events().await;
    let created: Vec<_> = events
        .iter()
        .filter(|(name, _)| name == "time_entry.created")
        .collect();
    assert_eq!(created.len(), 1);
    let audience = app
        .read(|r| {
            Ok(r.query_row(
                "SELECT audience FROM core_events WHERE name = 'time_entry.created' ORDER BY id LIMIT 1",
                [],
                |x| x.get::<_, Option<String>>(0),
            )?)
        })
        .await;
    let text = audience.expect("audience of the generated entry");
    assert!(
        text.contains(&format!("\"user_id\":{}", ann.user_id)),
        "{text}"
    );
    // A second run makes nothing again.
    let again = ann
        .post("/api/v1/recurring-blocks/generate", json!({"days": 1}))
        .await;
    assert_eq!(again.status, 200, "{}", again.json);
    assert_eq!(again.json["created"], 0);
}
