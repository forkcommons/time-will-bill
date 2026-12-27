//! A write that another area should do inside the transaction never goes in silence.

use twb_core::serde_json::json;
use twb_core::testing::TestApp;

#[tokio::test]
async fn an_in_tx_call_without_a_listener_fails_and_rolls_back_the_write() {
    let app = TestApp::new(vec![]).await;
    let error = app
        .app
        .write(|tx| {
            tx.execute(
                "INSERT INTO core_settings (key, value) VALUES ('in_tx_probe', 'kept')",
                [],
            )?;
            tx.in_tx("no.listener", json!({}))?;
            Ok(())
        })
        .await
        .expect_err("a call with no listener fails");
    assert_eq!(error.code, "internal", "{}", error.message);
    let rows: i64 = app
        .read(|r| {
            Ok(r.query_row(
                "SELECT count(*) FROM core_settings WHERE key = 'in_tx_probe'",
                [],
                |x| x.get(0),
            )?)
        })
        .await;
    assert_eq!(rows, 0, "the outer write was rolled back");
}

#[tokio::test]
async fn a_project_delete_step_without_a_listener_fails_and_rolls_back_the_write() {
    let app = TestApp::new(vec![]).await;
    let error = app
        .app
        .write(|tx| {
            tx.execute(
                "INSERT INTO core_settings (key, value) VALUES ('delete_probe', 'kept')",
                [],
            )?;
            tx.project_delete("project.delete.no_area", 1)?;
            Ok(())
        })
        .await
        .expect_err("a delete step with no listener fails");
    assert_eq!(error.code, "internal", "{}", error.message);
    let rows: i64 = app
        .read(|r| {
            Ok(r.query_row(
                "SELECT count(*) FROM core_settings WHERE key = 'delete_probe'",
                [],
                |x| x.get(0),
            )?)
        })
        .await;
    assert_eq!(rows, 0, "the outer write was rolled back");
}
