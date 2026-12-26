//! `TWB_TEST_NOW` moves the clock of a debug build; a release build ignores it.

use std::path::PathBuf;

use twb_core::{App, Instant, Options};

fn folder() -> PathBuf {
    let path = std::env::temp_dir().join(format!(
        "twb-clock-test-{}-{}",
        std::process::id(),
        Instant::now().unix()
    ));
    std::fs::create_dir_all(&path).expect("temporary folder");
    path
}

#[tokio::test]
async fn the_test_clock_variable_moves_the_clock_of_a_debug_build_only() {
    // SAFETY: this file has one test; it sets the variable before the program opens.
    unsafe { std::env::set_var("TWB_TEST_NOW", "2020-01-02T03:04:05Z") };
    let dir = folder();
    let app = App::open(
        Options {
            data_dir: dir.clone(),
            trusted_proxies: Vec::new(),
        },
        Vec::new(),
    )
    .await
    .expect("open the program");
    let now = app.now().to_string();
    #[cfg(debug_assertions)]
    assert_eq!(now, "2020-01-02T03:04:05Z");
    #[cfg(not(debug_assertions))]
    {
        assert_ne!(now, "2020-01-02T03:04:05Z");
        assert!(app.now().unix() > 1_700_000_000);
    }
    drop(app);
    let _ = std::fs::remove_dir_all(&dir);
}
