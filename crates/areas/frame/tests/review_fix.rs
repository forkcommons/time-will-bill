use twb_core::serde_json::json;
use twb_core::testing::TestApp;
use twb_core::{Area, Setting};

async fn app_with(settings: &[Setting]) -> TestApp {
    TestApp::new(vec![
        twb_frame::area(),
        Area::new("notice_settings").settings(settings),
    ])
    .await
}

#[tokio::test]
async fn a_declared_notice_setting_with_a_wrong_stored_value_reports_an_error() {
    let app = app_with(&[
        Setting::int("smart_notify_max_per_day", "2", "Most notices a day"),
        Setting::dec("smart_notify_long_timer_hours", "4.0", "Long timer hours"),
    ])
    .await;
    let ann = app.member().await;
    let reply = ann.get("/api/v1/notifications").await;
    assert_eq!(reply.status, 200, "{}", reply.json);

    for key in ["smart_notify_max_per_day", "smart_notify_long_timer_hours"] {
        app.write(move |tx| {
            tx.execute(
                "INSERT INTO core_settings (key, value) VALUES (?1, 'not-a-number')
                 ON CONFLICT(key) DO UPDATE SET value = 'not-a-number'",
                [key],
            )?;
            Ok(())
        })
        .await;
        let reply = ann.get("/api/v1/notifications").await;
        assert_eq!(reply.status, 500, "{key}: {}", reply.json);
        assert_eq!(reply.json["code"], "internal", "{key}: {}", reply.json);
        app.write(move |tx| {
            tx.execute("DELETE FROM core_settings WHERE key = ?1", [key])?;
            Ok(())
        })
        .await;
    }
    assert_eq!(ann.get("/api/v1/notifications").await.status, 200);
}

#[tokio::test]
async fn shortcut_changes_and_reset_are_in_the_activity_log() {
    let app = twb_core::testing::TestApp::new(vec![twb_frame::area()]).await;
    let ann = app.member().await;
    let id = ann.user_id;
    let saved = ann
        .post(
            "/api/v1/settings/keyboard-shortcuts",
            json!({"overrides": {"global_search": "Ctrl+Shift+F"}}),
        )
        .await;
    assert_eq!(saved.status, 200, "{}", saved.json);
    let reset = ann
        .post("/api/v1/settings/keyboard-shortcuts/reset", json!({}))
        .await;
    assert_eq!(reset.status, 200, "{}", reset.json);
    let rows: Vec<(String, Option<String>, Option<String>)> = app
        .read(move |r| {
            let mut q = r.prepare(
                "SELECT action, full_old_state, full_new_state FROM audit_logs
                 WHERE entity_type = 'user' AND entity_id = ?1 ORDER BY id",
            )?;
            let rows = q.query_map([id], |x| Ok((x.get(0)?, x.get(1)?, x.get(2)?)))?;
            Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
        })
        .await;
    assert_eq!(rows.len(), 2, "{rows:?}");
    assert_eq!(rows[0].0, "updated");
    let after = rows[0].2.as_deref().unwrap_or("");
    assert!(after.contains("ctrl+shift+f"), "{after}");
    let before = rows[1].1.as_deref().unwrap_or("");
    assert!(before.contains("ctrl+shift+f"), "{before}");
    let after_reset = rows[1].2.as_deref().unwrap_or("");
    assert!(after_reset.contains("null"), "{after_reset}");
}
