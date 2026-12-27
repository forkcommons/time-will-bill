//! Test for the fault of review rev2 in kiosk: the project list of the kiosk must follow the
//! person's project scope.
use twb_core::rusqlite::params;
use twb_core::testing::TestApp;

async fn app() -> TestApp {
    let app = TestApp::new(vec![
        twb_settings::area(),
        twb_time::area(),
        twb_workday::area(),
        twb_stock::area(),
        twb_kiosk::area(),
    ])
    .await;
    app.set_now("2026-03-04T10:00:00Z");
    app
}

#[tokio::test]
async fn kiosk_projects_follow_the_persons_scope() {
    let app = app().await;
    app.write(|tx| {
        let now = tx.now();
        tx.execute(
            "INSERT INTO clients (id, name, status, billable, created_at, updated_at)
             VALUES (1, 'Secret Client', 'active', 1, ?1, ?1)",
            [now],
        )?;
        tx.execute(
            "INSERT INTO projects (id, name, client_id, billable, status, created_at, updated_at)
             VALUES (1, 'Secret project', 1, 1, 'active', ?1, ?1)",
            params![now],
        )?;
        Ok(())
    })
    .await;
    // A viewer owns no project and cannot create time entries: time_project_ids = [].
    let viewer = app.role("viewer").await;
    let timer = viewer.get("/api/v1/timer/projects").await;
    assert_eq!(timer.json["projects"].as_array().unwrap().len(), 0);
    let kiosk = viewer.get("/api/kiosk/projects").await;
    assert_eq!(kiosk.status, 200, "{}", kiosk.json);
    assert!(
        kiosk.json["projects"].as_array().unwrap().is_empty(),
        "{}",
        kiosk.json
    );
    // An admin sees the project.
    let admin = app.admin().await;
    let all = admin.get("/api/kiosk/projects").await;
    assert_eq!(all.json["projects"].as_array().unwrap().len(), 1);
}
