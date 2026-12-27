//! Fix7 review rev3 proofs as normal tests: reminders at any job minute, once a day, over a clock change.

use serde_json::json;
use twb_core::testing::TestApp;

async fn app() -> TestApp {
    TestApp::new(vec![twb_settings::area()]).await
}

async fn remind_at(app: &TestApp, time: &'static str) {
    let ann = app.member().await;
    ann.put(
        "/api/v1/settings/profile",
        json!({"email": "ann@example.test"}),
    )
    .await;
    ann.put(
        "/api/v1/settings/notifications",
        json!({"email_notifications": true, "notification_remind_to_log": true}),
    )
    .await;
    let id = ann.user_id;
    app.write(move |tx| {
        tx.execute(
            "UPDATE users SET reminder_to_log_time = ?1 WHERE id = ?2",
            (time, id),
        )?;
        Ok(())
    })
    .await;
}

#[tokio::test]
async fn the_reminder_goes_out_in_its_hour_even_when_the_job_runs_at_another_minute() {
    let app = app().await;
    remind_at(&app, "17:00").await;
    // The job runs at :45 (for example because the program started at 16:45).
    app.set_now("2026-03-04T17:45:00Z");
    app.run_job("process_remind_to_log").await;
    let mails = app.mails().await;
    assert_eq!(
        mails.len(),
        1,
        "the 17:00 reminder must go out in the hour 17:00-17:59"
    );

    // Control: the same person the next day at 17:05 gets one more mail.
    app.set_now("2026-03-05T17:05:00Z");
    app.run_job("process_remind_to_log").await;
    assert_eq!(app.mails().await.len(), 2);
}

#[tokio::test]
async fn the_reminder_never_goes_out_twice_on_a_day() {
    let app = app().await;
    remind_at(&app, "17:00").await;
    app.set_now("2026-03-04T17:05:00Z");
    app.run_job("process_remind_to_log").await;
    assert_eq!(app.mails().await.len(), 1);

    // A second run in the same hour sends nothing.
    app.set_now("2026-03-04T17:45:00Z");
    app.run_job("process_remind_to_log").await;
    assert_eq!(app.mails().await.len(), 1);

    // Even if the wanted hour is changed later that day, the person has had the one mail of the day.
    app.write(|tx| {
        tx.execute("UPDATE users SET reminder_to_log_time = '18:00'", [])?;
        Ok(())
    })
    .await;
    app.set_now("2026-03-04T18:05:00Z");
    app.run_job("process_remind_to_log").await;
    assert_eq!(app.mails().await.len(), 1, "never twice on a day");
}

#[tokio::test]
async fn the_reminder_keeps_the_wanted_time_over_a_clock_change() {
    let app = app().await;
    // Europe/Berlin changes the clock on 2026-03-29 (02:00 -> 03:00) and 2026-10-25 (03:00 -> 02:00).
    app.write(|tx| tx.set_setting("timezone", "Europe/Berlin"))
        .await;
    let ann = app.member().await;
    ann.put(
        "/api/v1/settings/profile",
        json!({"email": "ann@example.test"}),
    )
    .await;
    ann.put(
        "/api/v1/settings/notifications",
        json!({"email_notifications": true, "notification_remind_to_log": true}),
    )
    .await;
    let id = ann.user_id;
    app.write(move |tx| {
        tx.execute(
            "UPDATE users SET reminder_to_log_time = '17:00' WHERE id = ?1",
            [id],
        )?;
        Ok(())
    })
    .await;

    // Spring forward day: 17:00 local is 15:00 UTC.
    app.set_now("2026-03-29T15:05:00Z");
    app.run_job("process_remind_to_log").await;
    assert_eq!(
        app.mails().await.len(),
        1,
        "17:00 local on the spring-forward day"
    );

    // Fall back day: 17:00 local is 16:00 UTC. The repeated 02:00 hour earlier in the day must not
    // make the day count twice.
    app.set_now("2026-10-25T16:05:00Z");
    app.run_job("process_remind_to_log").await;
    assert_eq!(
        app.mails().await.len(),
        2,
        "17:00 local on the fall-back day"
    );
    app.set_now("2026-10-25T15:05:00Z"); // 16:05 local, before the wanted hour
    app.run_job("process_remind_to_log").await;
    app.set_now("2026-10-25T16:45:00Z"); // still the 17:00 hour after the fall-back
    app.run_job("process_remind_to_log").await;
    assert_eq!(app.mails().await.len(), 2, "one mail on the fall-back day");

    // A reminder at 02:30 on the spring-forward day: that hour does not exist. The next day works.
    app.write(|tx| {
        tx.execute("UPDATE users SET reminder_to_log_time = '02:30'", [])?;
        Ok(())
    })
    .await;
    app.set_now("2026-03-30T00:35:00Z"); // 02:35 local on the next day (CEST = UTC+2)
    app.run_job("process_remind_to_log").await;
    assert_eq!(app.mails().await.len(), 3);
}
