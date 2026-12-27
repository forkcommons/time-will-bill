//! With `TWB_NO_OUTSIDE` set (the walk of the real program), every call to another program
//! fails before any name is looked up or any connection is made: HTTP (also AS4, which goes
//! through `App::send`) and mail.
use std::time::Duration;

use twb_core::http;
use twb_core::testing::TestApp;
use twb_core::{Mail, mail};

#[tokio::test]
async fn no_outside_setting_refuses_http_and_mail_before_a_connection() {
    let app = TestApp::new(vec![]).await;
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("local stand-in");
    let port = listener.local_addr().expect("address").port();
    app.app
        .write(move |tx| {
            tx.set_setting("allow_private_addresses", "true")?;
            tx.set_setting("mail_enabled", "true")?;
            tx.set_setting("mail_server", "127.0.0.1")?;
            tx.set_setting("mail_port", &port.to_string())?;
            tx.set_setting("mail_use_tls", "false")?;
            tx.set_setting("mail_default_sender", "office@example.test")
        })
        .await
        .expect("settings");

    // SAFETY: this file has one test, so no other test in this process reads the environment
    // at the same time.
    unsafe { std::env::set_var("TWB_NO_OUTSIDE", "1") };

    let http_refused = app
        .app
        .send(http::Request::post(format!("http://127.0.0.1:{port}/hook")).body("text/plain", "hi"))
        .await
        .expect_err("an HTTP call is refused");
    assert_eq!(
        http_refused.code, "outside_blocked",
        "{}",
        http_refused.message
    );
    let outside_refused = app
        .app
        .send(http::Request::get("https://example.test/api"))
        .await
        .expect_err("an outside HTTP call is refused");
    assert_eq!(
        outside_refused.code, "outside_blocked",
        "{}",
        outside_refused.message
    );

    let mail = Mail::to("someone@example.test", "Hello", "Text");
    let mail_refused = mail::send_now(&app.app, &mail)
        .await
        .expect_err("a mail is refused");
    assert_eq!(
        mail_refused.code, "outside_blocked",
        "{}",
        mail_refused.message
    );

    // The queue also refuses without reaching the server, and says why in its row.
    app.app
        .write(move |tx| tx.mail(&mail))
        .await
        .expect("queued");
    assert_eq!(mail::send_queue(&app.app).await.expect("queue runs"), 0);
    let last_error: Option<String> = app
        .app
        .read(|r| {
            Ok(r.query_row(
                "SELECT last_error FROM core_mail_queue ORDER BY id LIMIT 1",
                [],
                |x| x.get(0),
            )?)
        })
        .await
        .expect("row");
    assert!(
        last_error
            .as_deref()
            .is_some_and(|text| text.contains("switched off")),
        "{last_error:?}"
    );

    // Nothing ever connected to the local listener: not HTTP, not SMTP.
    let accepted = tokio::time::timeout(Duration::from_millis(300), listener.accept()).await;
    assert!(
        accepted.is_err(),
        "a connection was made while no-outside was set"
    );

    // SAFETY: see above.
    unsafe { std::env::remove_var("TWB_NO_OUTSIDE") };
    // The switch is read once and stays for the life of the process.
    let still_refused = app
        .app
        .send(http::Request::get(format!("http://127.0.0.1:{port}/after")))
        .await
        .expect_err("the answer stays after the variable is removed");
    assert_eq!(
        still_refused.code, "outside_blocked",
        "{}",
        still_refused.message
    );
    drop(listener);
    drop(app);
}
