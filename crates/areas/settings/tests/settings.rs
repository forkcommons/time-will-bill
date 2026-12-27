use twb_core::axum::Router;
use twb_core::axum::http::Method;
use twb_core::serde_json::{Value, json};
use twb_core::testing::TestApp;

async fn app() -> TestApp {
    TestApp::new(vec![twb_settings::area()]).await
}

const PNG: &[u8] = b"\x89PNG\r\n\x1a\nthis-is-a-logo";

fn multipart(field: &str, filename: &str, content_type: &str, bytes: &[u8]) -> (String, Vec<u8>) {
    let boundary = "----twbtest";
    let mut body = Vec::new();
    body.extend_from_slice(
        format!(
            "--{boundary}\r\nContent-Disposition: form-data; name=\"{field}\"; filename=\"{filename}\"\r\nContent-Type: {content_type}\r\n\r\n"
        )
        .as_bytes(),
    );
    body.extend_from_slice(bytes);
    body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
    (format!("multipart/form-data; boundary={boundary}"), body)
}

#[tokio::test]
async fn first_start_creates_the_admin_and_sets_the_office() {
    let app = app().await;
    let nobody = app.anonymous();
    let state = nobody.get("/api/v1/setup/state").await;
    assert_eq!(state.status, 200, "{}", state.json);
    assert_eq!(state.json["needed"], true);
    let before = nobody.get("/api/v1/info").await;
    assert_eq!(before.status, 401, "{}", before.json);
    assert_eq!(before.json["code"], "setup_required");
    let reply = nobody
        .post(
            "/api/v1/setup",
            json!({"office_name": "Office One", "username": "chief", "password": "a good long password", "currency": "USD", "timezone": "Europe/Rome", "code": app.setup_code()}),
        )
        .await;
    assert_eq!(reply.status, 201, "{}", reply.json);
    assert_eq!(reply.json["user"]["username"], "chief");
    assert_eq!(reply.json["settings"]["office_name"], "Office One");
    let state = nobody.get("/api/v1/setup/state").await;
    assert_eq!(state.json["needed"], false);
    let chief_id = reply.json["user"]["id"].as_i64().unwrap();
    let is_super: i64 = app
        .read(move |r| {
            Ok(r.query_row(
                "SELECT count(*) FROM user_roles ur JOIN roles r ON r.id = ur.role_id WHERE ur.user_id = ?1 AND r.name = 'super_admin'",
                [chief_id],
                |x| x.get(0),
            )?)
        })
        .await;
    assert_eq!(is_super, 1);
    let again = nobody
        .post(
            "/api/v1/setup",
            json!({"office_name": "Two", "username": "other", "password": "a good long password"}),
        )
        .await;
    assert_eq!(again.status, 409);
    // The settings are kept in the settings table.
    let (name, currency, zone): (String, String, String) = app
        .read(|r| {
            Ok((
                r.setting("company_name")?,
                r.setting("currency")?,
                r.setting("timezone")?,
            ))
        })
        .await;
    assert_eq!(
        (name.as_str(), currency.as_str(), zone.as_str()),
        ("Office One", "USD", "Europe/Rome")
    );
}

#[tokio::test]
async fn the_office_settings_are_saved_and_logged() {
    let app = app().await;
    let (admin, ann) = (app.admin().await, app.member().await);
    let page = "/api/v1/settings/office";
    let got = admin.get(page).await;
    assert_eq!(got.status, 200, "{}", got.json);
    assert_eq!(got.json["timezone"], "UTC");
    assert_eq!(got.json["currency"], "EUR");
    assert_eq!(ann.get(page).await.status, 403);
    assert_eq!(ann.put(page, json!({"currency": "USD"})).await.status, 403);
    let saved = admin
        .put(
            page,
            json!({"currency": "USD", "date_format": "DD/MM/YYYY", "time_format": "12h", "app_base_url": "https://office.example.test"}),
        )
        .await;
    assert_eq!(saved.status, 200, "{}", saved.json);
    assert_eq!(saved.json["currency"], "USD");
    // The company page holds the office name and its address.
    let company = admin.get("/api/v1/settings/company").await;
    assert_eq!(company.json["company_name"], "Test Office");
    let saved = admin
        .put(
            "/api/v1/settings/company",
            json!({"company_name": "Test Office", "company_city": "Gent", "company_country": "be", "company_regime_fiscale": "RF02"}),
        )
        .await;
    assert_eq!(saved.status, 200, "{}", saved.json);
    assert_eq!(saved.json["company_city"], "Gent");
    // A choice outside the list and a wrong number are refused.
    let bad = admin
        .put(
            "/api/v1/settings/timers",
            json!({"rounding_method": "sideways"}),
        )
        .await;
    assert_eq!(bad.status, 400, "{}", bad.json);
    assert!(
        bad.json["fields"]["rounding_method"].is_string(),
        "{}",
        bad.json
    );
    let bad = admin
        .put(
            "/api/v1/settings/timers",
            json!({"rounding_minutes": "lots"}),
        )
        .await;
    assert_eq!(bad.status, 400, "{}", bad.json);
    assert!(
        bad.json["fields"]["rounding_minutes"].is_string(),
        "{}",
        bad.json
    );
    let good = admin
        .put(
            "/api/v1/settings/timers",
            json!({"rounding_minutes": 15, "rounding_method": "boundary", "idle_unanswered_action": "auto_stop", "rounding_enforce_global": true}),
        )
        .await;
    assert_eq!(good.status, 200, "{}", good.json);
    assert_eq!(good.json["rounding_minutes"], 15);
    assert_eq!(good.json["rounding_method"], "boundary");
    let admin_id = admin.user_id;
    let changes: i64 = app
        .read(move |r| {
            Ok(r.query_row(
                "SELECT count(*) FROM audit_logs WHERE entity_type = 'setting' AND user_id = ?1",
                [admin_id],
                |x| x.get(0),
            )?)
        })
        .await;
    assert!(changes >= 6, "{changes}");
    assert_eq!(admin.get("/api/v1/settings/no_such_page").await.status, 404);
}

#[tokio::test]
async fn secrets_are_sealed_in_the_database() {
    let app = app().await;
    let admin = app.admin().await;
    let saved = admin
        .put(
            "/api/v1/settings/einvoice",
            json!({"peppol_access_point_token": "peppol-token-1", "sdi_transport_token": "sdi-token-1", "peppol_provider": "generic"}),
        )
        .await;
    assert_eq!(saved.status, 200, "{}", saved.json);
    // Never sent back to a screen.
    assert_eq!(saved.json["peppol_access_point_token"], "");
    let got = admin.get("/api/v1/settings/einvoice").await;
    assert_eq!(got.json["peppol_access_point_token"], "");
    let raw: String = app
        .read(|r| {
            Ok(r.query_row(
                "SELECT sdi_transport_token FROM settings ORDER BY id LIMIT 1",
                [],
                |x| x.get(0),
            )?)
        })
        .await;
    assert!(raw.starts_with("sealed:v1:"), "{raw}");
    assert!(!raw.contains("sdi-token-1"), "{raw}");
    let opened: (String, String) = app
        .read(|r| {
            Ok((
                r.secret_setting("peppol_access_point_token")?,
                r.secret_setting("sdi_transport_token")?,
            ))
        })
        .await;
    assert_eq!(
        opened,
        ("peppol-token-1".to_owned(), "sdi-token-1".to_owned())
    );
    // An empty secret on a page save keeps the stored one.
    let again = admin
        .put(
            "/api/v1/settings/einvoice",
            json!({"peppol_access_point_token": ""}),
        )
        .await;
    assert_eq!(again.status, 200);
    let kept: String = app.read(|r| r.secret_setting("sdi_transport_token")).await;
    assert_eq!(kept, "sdi-token-1");
}

#[tokio::test]
async fn the_logo_is_uploaded_served_and_removed() {
    let app = app().await;
    let admin = app.admin().await;
    let (kind, body) = multipart("logo", "logo.png", "image/png", PNG);
    let reply = admin
        .send(Method::POST, "/api/v1/settings/logo", &kind, body)
        .await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    let url = reply.json["logo_url"].as_str().unwrap().to_owned();
    assert!(url.starts_with("/uploads/logos/"), "{url}");
    let file = app.anonymous().get(&url).await;
    assert_eq!(file.status, 200);
    assert_eq!(file.body, PNG);
    assert_eq!(
        admin.get("/api/v1/settings/logo").await.json["has_logo"],
        true
    );
    // A file that is not a picture is refused.
    let (kind, body) = multipart("logo", "notes.txt", "text/plain", b"hello");
    assert_eq!(
        admin
            .send(Method::POST, "/api/v1/settings/logo", &kind, body)
            .await
            .status,
        400
    );
    let (kind, body) = multipart("logo", "fake.png", "image/png", b"<html>not a png</html>");
    assert_eq!(
        admin
            .send(Method::POST, "/api/v1/settings/logo", &kind, body)
            .await
            .status,
        400
    );
    // Someone without permission cannot change the logo.
    let ann = app.member().await;
    assert_eq!(ann.get("/api/v1/settings/logo").await.status, 403);
    let gone = admin.delete("/api/v1/settings/logo").await;
    assert_eq!(gone.status, 200, "{}", gone.json);
    assert_eq!(gone.json["has_logo"], false);
    assert_eq!(app.anonymous().get(&url).await.status, 404);
    assert_eq!(
        app.anonymous()
            .get("/uploads/logos/../secret.key")
            .await
            .status,
        404
    );
}

#[tokio::test]
async fn modules_are_switched_off_with_the_dependency_check() {
    let app = app().await;
    let (admin, ann) = (app.admin().await, app.member().await);
    assert_eq!(ann.get("/api/v1/admin/modules").await.status, 403);
    let view = admin.get("/api/v1/admin/modules").await;
    assert_eq!(view.status, 200, "{}", view.json);
    assert_eq!(view.json["disabled_module_ids"], json!([]));
    assert_eq!(view.json["presets"].as_array().unwrap().len(), 5);
    assert_eq!(view.json["presets"][0]["value"], "office");
    assert!(
        view.json["modules"]
            .as_array()
            .unwrap()
            .iter()
            .any(|m| m["id"] == "leads")
    );
    // Quotes and other modules need Clients: turning Clients off alone is refused.
    let bad = admin
        .put(
            "/api/v1/admin/modules",
            json!({"disabled_module_ids": ["clients"]}),
        )
        .await;
    assert_eq!(bad.status, 400, "{}", bad.json);
    assert!(
        bad.json["fields"]["disabled_module_ids"]
            .as_str()
            .unwrap()
            .contains("Quotes"),
        "{}",
        bad.json
    );
    let bad = admin
        .put(
            "/api/v1/admin/modules",
            json!({"disabled_module_ids": ["projects"]}),
        )
        .await;
    assert_eq!(bad.status, 400);
    let saved = admin
        .put(
            "/api/v1/admin/modules",
            json!({"disabled_module_ids": ["leads", "deals"]}),
        )
        .await;
    assert_eq!(saved.status, 200, "{}", saved.json);
    assert_eq!(saved.json["disabled_module_ids"], json!(["leads", "deals"]));
    // A person without the admin flag does not see the switched-off module.
    let me = ann.get("/api/v1/me").await;
    let modules = me.json["modules"].as_array().unwrap();
    assert!(!modules.iter().any(|m| m == "leads"));
    // Clients is kept for admins when the office switched it off, and needs all its dependents off.
    let all_clients_off = admin
        .put(
            "/api/v1/admin/modules",
            json!({"disabled_module_ids": ["clients", "quotes", "contacts", "deals", "leads", "client_entities", "client_portal"]}),
        )
        .await;
    assert_eq!(all_clients_off.status, 200, "{}", all_clients_off.json);
    let boss_modules = admin.get("/api/v1/me").await.json["modules"].clone();
    assert!(
        boss_modules
            .as_array()
            .unwrap()
            .iter()
            .any(|m| m == "clients")
    );
    let ann_modules = ann.get("/api/v1/me").await.json["modules"].clone();
    assert!(
        !ann_modules
            .as_array()
            .unwrap()
            .iter()
            .any(|m| m == "clients")
    );
    // A preset switches whole areas off without breaking dependencies.
    let preset = admin
        .post("/api/v1/admin/modules/preset", json!({"preset": "solo"}))
        .await;
    assert_eq!(preset.status, 200, "{}", preset.json);
    let off = preset.json["disabled_module_ids"].as_array().unwrap();
    assert!(off.iter().any(|x| x == "leads"));
    assert!(!off.iter().any(|x| x == "projects"));
    assert!(!off.iter().any(|x| x == "invoices"));
    assert_eq!(
        admin
            .post(
                "/api/v1/admin/modules/preset",
                json!({"preset": "nonsense"})
            )
            .await
            .status,
        400
    );
    // Locked client: only an active client.
    let client_id = app
        .write(|tx| {
            tx.execute(
                "INSERT INTO clients (name, status, created_at, updated_at) VALUES ('One Client', 'active', ?1, ?1)",
                [tx.now()],
            )?;
            Ok(tx.last_insert_rowid())
        })
        .await;
    let bad = admin
        .put(
            "/api/v1/admin/modules",
            json!({"disabled_module_ids": [], "locked_client_id": 9999}),
        )
        .await;
    assert_eq!(bad.status, 400);
    let locked = admin
        .put(
            "/api/v1/admin/modules",
            json!({"disabled_module_ids": [], "locked_client_id": client_id}),
        )
        .await;
    assert_eq!(locked.status, 200, "{}", locked.json);
    assert_eq!(locked.json["locked_client_id"], client_id);
    assert_eq!(locked.json["clients"].as_array().unwrap().len(), 1);
}

#[tokio::test]
async fn the_mail_setup_is_checked_and_a_test_mail_goes_out() {
    let app = app().await;
    let admin = app.admin().await;
    let page = "/api/v1/admin/email/config";
    let initial = admin.get(page).await;
    assert_eq!(initial.status, 200, "{}", initial.json);
    assert_eq!(initial.json["enabled"], false);
    assert_eq!(initial.json["password_set"], false);
    let status = admin.get("/api/v1/admin/email/status").await;
    assert_eq!(status.json["configured"], false);
    assert!(
        status.json["errors"][0]
            .as_str()
            .unwrap()
            .contains("Mail server")
    );
    // TLS and SSL together are refused; a bad test recipient too; a server is needed when on.
    for (body, field) in [
        (
            json!({"enabled": true, "server": "smtp.example.test", "use_tls": true, "use_ssl": true}),
            "use_ssl",
        ),
        (json!({"enabled": true, "server": ""}), "server"),
        (
            json!({"enabled": true, "server": "smtp.example.test", "test_recipient": "not-a-mail"}),
            "test_recipient",
        ),
    ] {
        let bad = admin.put(page, body).await;
        assert_eq!(bad.status, 400, "{}", bad.json);
        assert!(bad.json["fields"][field].is_string(), "{}", bad.json);
    }
    let saved = admin
        .put(
            page,
            json!({"enabled": true, "server": "smtp.example.test", "port": 587, "use_tls": true, "use_ssl": false, "username": "office", "password": "mail-pass-1", "default_sender": "office@example.test", "test_recipient": "ann@example.test"}),
        )
        .await;
    assert_eq!(saved.status, 200, "{}", saved.json);
    assert_eq!(saved.json["success"], true);
    let got = admin.get(page).await;
    assert_eq!(got.json["server"], "smtp.example.test");
    assert_eq!(got.json["password_set"], true);
    assert_eq!(got.json["test_recipient"], "ann@example.test");
    assert!(got.json.get("password").is_none());
    let status = admin.get("/api/v1/admin/email/status").await;
    assert_eq!(status.json["configured"], true, "{}", status.json);
    assert_eq!(status.json["errors"], json!([]));
    assert_eq!(status.json["source"], "database");
    assert_eq!(status.json["settings"]["server"], "smtp.example.test");
    // No password sent: the stored one stays.
    let again = admin
        .put(
            page,
            json!({"enabled": true, "server": "smtp.example.test", "port": "2525", "use_tls": true, "use_ssl": false, "username": "office", "password": "", "default_sender": "office@example.test", "test_recipient": "ann@example.test"}),
        )
        .await;
    assert_eq!(again.status, 200, "{}", again.json);
    let got = admin.get(page).await;
    assert_eq!(got.json["port"], 2525);
    assert_eq!(got.json["password_set"], true);
    let password: String = app.read(|r| r.secret_setting("mail_password")).await;
    assert_eq!(password, "mail-pass-1");
    // A test mail to the given address.
    let sent = admin
        .post(
            "/api/v1/admin/email/test",
            json!({"recipient": "bob@example.test"}),
        )
        .await;
    assert_eq!(sent.status, 200, "{}", sent.json);
    assert_eq!(sent.json["success"], true);
    let mails = app.mails().await;
    assert_eq!(mails.len(), 1);
    assert_eq!(mails[0].to, vec!["bob@example.test".to_owned()]);
    assert_eq!(mails[0].subject, "Time Will Bill Email Test");
    assert!(mails[0].text.contains("smtp.example.test"));
    assert_eq!(
        admin
            .post("/api/v1/admin/email/test", json!({"recipient": ""}))
            .await
            .status,
        400
    );
    assert_eq!(
        admin
            .post("/api/v1/admin/email/test", json!({"recipient": "nope"}))
            .await
            .status,
        400
    );
    // Someone without permission cannot see or change the mail setup.
    let ann = app.member().await;
    assert_eq!(ann.get(page).await.status, 403);
    assert_eq!(
        ann.post(
            "/api/v1/admin/email/test",
            json!({"recipient": "x@example.test"})
        )
        .await
        .status,
        403
    );
}

#[tokio::test]
async fn mail_texts_are_kept_and_sent_as_a_test() {
    let app = app().await;
    let (admin, ann) = (app.admin().await, app.member().await);
    let base = "/api/v1/email-templates";
    assert_eq!(ann.get(base).await.status, 403);
    let bad = admin
        .post(base, json!({"name": "", "html": "<p>x</p>"}))
        .await;
    assert_eq!(bad.status, 400);
    assert!(bad.json["fields"]["name"].is_string());
    let bad = admin.post(base, json!({"name": "First", "html": ""})).await;
    assert_eq!(bad.status, 400);
    assert!(bad.json["fields"]["html"].is_string());
    let first = admin
        .post(
            base,
            json!({"name": "First", "description": "  welcome  ", "html": "<p>Hello {{ invoice.client_name }} {{ custom_message }} from {{ company_name }}</p>", "css": "p { color: red; }", "is_default": true}),
        )
        .await;
    assert_eq!(first.status, 201, "{}", first.json);
    let first_id = first.json["email_template"]["id"].as_i64().unwrap();
    assert_eq!(first.json["email_template"]["description"], "welcome");
    assert_eq!(
        admin
            .post(base, json!({"name": "First", "html": "<p>x</p>"}))
            .await
            .status,
        400
    );
    let second = admin
        .post(
            base,
            json!({"name": "Second", "html": "<p>two</p>", "is_default": true}),
        )
        .await;
    assert_eq!(second.status, 201, "{}", second.json);
    let second_id = second.json["email_template"]["id"].as_i64().unwrap();
    let list = admin.get(base).await;
    assert_eq!(list.status, 200, "{}", list.json);
    assert_eq!(list.json["total"], 2);
    assert_eq!(list.json["items"][0]["name"], "First");
    assert_eq!(list.json["items"][0]["is_default"], false);
    assert_eq!(list.json["templates"], list.json["items"]);
    // Only one default.
    let first_now = admin.get(&format!("{base}/{first_id}")).await;
    assert_eq!(first_now.json["email_template"]["is_default"], false);
    let updated = admin
        .put(
            &format!("{base}/{first_id}"),
            json!({"name": "First", "html": "<p>new</p>", "is_default": true}),
        )
        .await;
    assert_eq!(updated.status, 200, "{}", updated.json);
    assert_eq!(updated.json["email_template"]["is_default"], true);
    assert_eq!(updated.json["email_template"]["html"], "<p>new</p>");
    // A test mail needs the mail setup and an invoice.
    let mail_page = "/api/v1/admin/email/config";
    admin
        .put(
            mail_page,
            json!({"enabled": true, "server": "smtp.example.test", "port": 587, "use_tls": true, "use_ssl": false, "username": "", "password": "", "default_sender": "office@example.test", "test_recipient": "default@example.test"}),
        )
        .await;
    admin
        .put(
            &format!("{base}/{first_id}"),
            json!({"name": "First", "html": "<p>Hello {{ invoice.client_name }} {{ custom_message }} from {{ company_name }}</p>", "css": "p { color: red; }", "is_default": true}),
        )
        .await;
    let no_invoice = admin
        .post(
            &format!("{base}/{first_id}/send-test"),
            json!({"recipient": "ann@example.test"}),
        )
        .await;
    assert_eq!(no_invoice.status, 400, "{}", no_invoice.json);
    assert_eq!(no_invoice.json["code"], "no_invoice");
    // An invoice that names the template: a test mail now goes out with its values.
    let admin_id = admin.user_id;
    let invoice_id = app
        .write(move |tx| {
            let now = tx.now();
            tx.execute(
                "INSERT INTO clients (name, status, created_at, updated_at) VALUES ('Ann Example', 'active', ?1, ?1)",
                [now],
            )?;
            let client_id = tx.last_insert_rowid();
            tx.execute(
                "INSERT INTO invoices (invoice_number, client_name, client_id, issue_date, due_date, total_amount, currency_code, template_id, created_by, created_at, updated_at)
                 VALUES ('INV-1', 'Ann Example', ?1, '2026-03-01', '2026-03-31', 12345600, 'EUR', ?2, ?3, ?4, ?4)",
                twb_core::rusqlite::params![client_id, first_id, admin_id, now],
            )?;
            Ok(tx.last_insert_rowid())
        })
        .await;
    let sent = admin
        .post(
            &format!("{base}/{first_id}/send-test"),
            json!({"recipient": "ann@example.test", "invoice_id": invoice_id, "custom_message": "Hi there"}),
        )
        .await;
    assert_eq!(sent.status, 200, "{}", sent.json);
    let mails = app.mails().await;
    let mail = mails.last().expect("a test mail");
    assert_eq!(mail.to, vec!["ann@example.test".to_owned()]);
    assert_eq!(mail.subject, "Invoice template test: First");
    let html = mail.html.clone().unwrap_or_default();
    assert!(
        html.contains("Hello Ann Example Hi there from Test Office"),
        "{html}"
    );
    assert!(html.contains("<style>"), "{html}");
    // The default recipient is used when none is given.
    let sent = admin
        .post(&format!("{base}/{first_id}/send-test"), json!({}))
        .await;
    assert_eq!(sent.status, 200, "{}", sent.json);
    assert_eq!(
        app.mails().await.last().unwrap().to,
        vec!["default@example.test".to_owned()]
    );
    // A template that a bill uses cannot be deleted.
    let in_use = admin.delete(&format!("{base}/{first_id}")).await;
    assert_eq!(in_use.status, 409, "{}", in_use.json);
    assert!(in_use.json["error"].as_str().unwrap().contains("in use"));
    assert_eq!(
        admin.delete(&format!("{base}/{second_id}")).await.status,
        204
    );
    assert_eq!(admin.get(&format!("{base}/{second_id}")).await.status, 404);
}

#[tokio::test]
async fn the_system_page_shows_counts_health_jobs_and_logs() {
    let app = app().await;
    let admin = app.admin().await;
    let seen = admin.get("/api/v1/system").await;
    assert_eq!(seen.status, 200, "{}", seen.json);
    assert_eq!(seen.json["version"], env!("CARGO_PKG_VERSION"));
    assert_eq!(
        seen.json["data_folder"],
        app.app.data_dir().display().to_string()
    );
    assert_eq!(seen.json["total_users"], 1);
    assert_eq!(seen.json["health"]["status"], "healthy");
    assert_eq!(seen.json["health"]["database"], "healthy");
    let jobs = seen.json["jobs"].as_array().unwrap();
    assert!(jobs.iter().any(|j| j["name"] == "core.mail"), "{:?}", jobs);
    assert!(jobs.iter().any(|j| j["name"] == "process_remind_to_log"));
    assert!(jobs[0]["last_started_at"].is_null());
    // Run a job now.
    let ran = admin
        .post("/api/v1/system/jobs/core.mail/run", json!({}))
        .await;
    assert_eq!(ran.status, 200, "{}", ran.json);
    let after = admin.get("/api/v1/system").await;
    let mail_job = after.json["jobs"]
        .as_array()
        .unwrap()
        .iter()
        .find(|j| j["name"] == "core.mail")
        .unwrap();
    assert!(mail_job["last_started_at"].is_string());
    assert_eq!(mail_job["ok"], true);
    assert_eq!(
        admin
            .post("/api/v1/system/jobs/no.such.job/run", json!({}))
            .await
            .status,
        404
    );
    // The log of the data folder: the newest file, last lines only.
    let logs_dir = app.app.data_dir().join("logs");
    std::fs::create_dir_all(&logs_dir).unwrap();
    std::fs::write(
        logs_dir.join("twb.2026-03-04.log"),
        "first\nsecond\nthird\n",
    )
    .unwrap();
    let logs = admin.get("/api/v1/system/logs?lines=2").await;
    assert_eq!(logs.status, 200, "{}", logs.json);
    assert_eq!(logs.json["file"], "twb.2026-03-04.log");
    assert_eq!(logs.json["items"], json!(["second", "third"]));
    // A person may look at the system page without the settings permission, but cannot run jobs.
    let watcher = app.with_permissions(&["view_system_info"]).await;
    assert_eq!(watcher.get("/api/v1/system").await.status, 200);
    assert_eq!(
        watcher
            .post("/api/v1/system/jobs/core.mail/run", json!({}))
            .await
            .status,
        403
    );
    let ann = app.member().await;
    assert_eq!(ann.get("/api/v1/system").await.status, 403);
    assert_eq!(ann.get("/api/v1/system/logs").await.status, 403);
}

#[tokio::test]
async fn the_update_check_reads_the_release_and_remembers_a_dismissal() {
    let app = app().await;
    let admin = app.admin().await;
    let stand_in = app
        .stand_in(Router::new().fallback(|| async {
            twb_core::axum::Json(json!({
                "tag_name": "v9.9.9",
                "body": "A new thing.",
                "published_at": "2026-03-01T00:00:00Z",
                "html_url": "https://example.test/releases/v9.9.9"
            }))
        }))
        .await;
    let _ = stand_in;
    // Without a repository nothing is asked.
    let none = admin.get("/api/version/check").await;
    assert_eq!(none.status, 200, "{}", none.json);
    assert_eq!(none.json["update_available"], false);
    assert_eq!(none.json["latest_version"], Value::Null);
    app.write(|tx| tx.set_setting("version_check_github_repo", "owner/repo"))
        .await;
    let check = admin.get("/api/version/check").await;
    assert_eq!(check.status, 200, "{}", check.json);
    assert_eq!(check.json["current_version"], env!("CARGO_PKG_VERSION"));
    assert_eq!(check.json["latest_version"], "9.9.9");
    assert_eq!(check.json["update_available"], true);
    assert_eq!(check.json["release_notes"], "A new thing.");
    assert_eq!(
        check.json["release_url"],
        "https://example.test/releases/v9.9.9"
    );
    // The answer is kept in the settings.
    let cached: String = app.read(|r| r.setting("version_check_cache")).await;
    assert!(cached.contains("9.9.9"), "{cached}");
    let bad = admin.post("/api/version/dismiss", json!({})).await;
    assert_eq!(bad.status, 400);
    let bad = admin
        .post("/api/version/dismiss", json!({"latest_version": "banana"}))
        .await;
    assert_eq!(bad.status, 400);
    let done = admin
        .post("/api/version/dismiss", json!({"latest_version": "v9.9.9"}))
        .await;
    assert_eq!(done.status, 200, "{}", done.json);
    let after = admin.get("/api/version/check").await;
    assert_eq!(after.json["update_available"], false);
    assert_eq!(after.json["latest_version"], "9.9.9");
    // The update check is for administrators only.
    let ann = app.member().await;
    assert_eq!(ann.get("/api/version/check").await.status, 403);
    assert_eq!(
        ann.post("/api/version/dismiss", json!({"latest_version": "9.9.9"}))
            .await
            .status,
        403
    );
}

#[tokio::test]
async fn the_api_info_lists_the_version_modules_and_doors() {
    let app = app().await;
    let _admin = app.admin().await;
    let info = app.anonymous().get("/api/v1/info").await;
    assert_eq!(info.status, 200, "{}", info.json);
    assert_eq!(info.json["api_version"], "v1");
    assert_eq!(info.json["app_version"], env!("CARGO_PKG_VERSION"));
    assert_eq!(info.json["setup_required"], false);
    assert_eq!(info.json["timezone"], "UTC");
    assert_eq!(info.json["default_locale"], "en");
    let modules = info.json["enabled_modules"].as_array().unwrap();
    assert!(modules.iter().any(|m| m == "projects"));
    assert!(modules.iter().any(|m| m == "invoices"));
    assert_eq!(info.json["documentation_url"], "/api/v1/openapi.json");
    assert_eq!(
        info.json["endpoints"]["settings"],
        "/api/v1/settings/{page}"
    );
    assert_eq!(
        info.json["endpoints"]["email_templates"],
        "/api/v1/email-templates"
    );
    // Health doors.
    assert_eq!(
        app.anonymous().get("/_health").await.json,
        json!({"status": "healthy"})
    );
    let ok = app.anonymous().get("/api/health").await;
    assert_eq!(ok.status, 200);
    assert_eq!(ok.json["status"], "ok");
    assert_eq!(app.anonymous().get("/_ready").await.json["status"], "ready");
    let v1 = app.anonymous().get("/api/v1/health").await;
    assert_eq!(v1.json["status"], "healthy");
}

#[tokio::test]
async fn a_person_sets_the_own_look_and_profile() {
    let app = app().await;
    let (ann, bob) = (app.member().await, app.manager().await);
    let look = "/api/v1/settings/look";
    let initial = ann.get(look).await;
    assert_eq!(initial.status, 200, "{}", initial.json);
    assert_eq!(initial.json["theme_name"], "default");
    assert_eq!(initial.json["theme_preference"], "system");
    let saved = ann
        .put(
            look,
            json!({"theme_preference": "dark", "theme_name": "ocean", "theme_accent_color": "#3b82f6", "theme_sidebar_style": "compact", "theme_font_size": "lg", "theme_border_radius": "full"}),
        )
        .await;
    assert_eq!(saved.status, 200, "{}", saved.json);
    assert_eq!(saved.json["theme_name"], "ocean");
    assert_eq!(saved.json["theme_accent_color"], "#3b82f6");
    assert_eq!(bob.get(look).await.json["theme_name"], "default");
    let bad = ann.put(look, json!({"theme_name": "neon"})).await;
    assert_eq!(bad.status, 400, "{}", bad.json);
    assert!(bad.json["fields"]["theme_name"].is_string());
    let bad = ann.put(look, json!({"theme_accent_color": "blue"})).await;
    assert_eq!(bad.status, 400, "{}", bad.json);
    assert!(bad.json["fields"]["theme_accent_color"].is_string());
    let vars = ann.get(look).await.json["theme_vars"].clone();
    assert!(
        vars.as_array()
            .unwrap()
            .iter()
            .any(|v| v["name"] == "--radius" && v["value"] == "999px"),
        "{vars}"
    );
    // The light and the dark accents are both there, each for good contrast on its pages.
    for name in ["--twb-accent-light", "--twb-accent-dark"] {
        assert!(
            vars.as_array()
                .unwrap()
                .iter()
                .any(|v| v["name"] == name
                    && v["value"].as_str().is_some_and(|c| c.starts_with('#'))),
            "{name}: {vars}"
        );
    }
    // The quick theme door of the old program.
    let quick = ann.post("/api/theme", json!({"theme": "light"})).await;
    assert_eq!(quick.status, 200, "{}", quick.json);
    assert_eq!(quick.json, json!({"success": true, "theme": "light"}));
    assert_eq!(
        ann.get("/api/v1/me").await.json["settings"]["theme"],
        "light"
    );
    let again = ann.post("/api/theme", json!({"theme": "system"})).await;
    assert_eq!(again.json["theme"], "system");
    assert_eq!(
        ann.post("/api/theme", json!({"theme": "blue"}))
            .await
            .status,
        400
    );
    // Profile and notifications.
    let saved = ann
        .put(
            "/api/v1/settings/profile",
            json!({"email": "ann@example.test"}),
        )
        .await;
    assert_eq!(saved.json["email"], "ann@example.test");
    let saved = ann
        .put(
            "/api/v1/settings/notifications",
            json!({"email_notifications": true, "notification_remind_to_log": true}),
        )
        .await;
    assert_eq!(saved.json["notification_remind_to_log"], true);
    assert_eq!(
        bob.get("/api/v1/settings/notifications").await.json["notification_remind_to_log"],
        false
    );
}

#[tokio::test]
async fn the_reminder_job_writes_one_mail_and_is_safe_to_run_twice() {
    let app = app().await;
    let (ann, bob) = (app.member().await, app.manager().await);
    for who in [&ann, &bob] {
        who.put(
            "/api/v1/settings/profile",
            json!({"email": format!("{}@example.test", who.username)}),
        )
        .await;
        who.put(
            "/api/v1/settings/notifications",
            json!({"email_notifications": true, "notification_remind_to_log": true}),
        )
        .await;
        let id = who.user_id;
        app.write(move |tx| {
            tx.execute(
                "UPDATE users SET reminder_to_log_time = '10:00' WHERE id = ?1",
                [id],
            )?;
            Ok(())
        })
        .await;
    }
    // Bob logged an hour today: no reminder for him.
    let bob_id = bob.user_id;
    app.write(move |tx| {
        let now = tx.now();
        tx.execute(
            "INSERT INTO time_entries (user_id, work_date, start_time, end_time, duration_seconds, created_at, updated_at)
             VALUES (?1, '2026-03-04', '2026-03-04T08:00:00Z', '2026-03-04T09:00:00Z', 3600, ?2, ?2)",
            (bob_id, now),
        )?;
        Ok(())
    })
    .await;
    app.run_job("process_remind_to_log").await;
    let mails = app.mails().await;
    assert_eq!(mails.len(), 1, "{:?}", mails);
    assert_eq!(mails[0].to, vec![format!("{}@example.test", ann.username)]);
    assert_eq!(mails[0].subject, "Reminder: log your time today");
    assert!(mails[0].text.contains("haven't logged any time today"));
    // A second run in the same hour sends nothing more.
    app.run_job("process_remind_to_log").await;
    assert_eq!(app.mails().await.len(), 1);
}

#[tokio::test]
async fn errors_have_the_shape_of_the_program() {
    let app = app().await;
    let (admin, ann) = (app.admin().await, app.member().await);
    let forbidden = ann.get("/api/v1/settings/office").await;
    assert_eq!(forbidden.status, 403);
    assert_eq!(forbidden.json["code"], "forbidden");
    assert!(forbidden.json["error"].is_string());
    assert!(forbidden.json["fields"].is_object());
    let bad = admin
        .put(
            "/api/v1/settings/timers",
            json!({"rounding_method": "sideways"}),
        )
        .await;
    assert_eq!(bad.status, 400);
    assert_eq!(bad.json["code"], "validation_error");
    assert!(bad.json["fields"]["rounding_method"].is_string());
    let missing = admin.get("/api/v1/email-templates/999").await;
    assert_eq!(missing.status, 404);
    assert_eq!(missing.json["code"], "not_found");
    const BAD_BODY: &[u8] = b"not json";
    let invalid = admin
        .send(
            Method::PUT,
            "/api/v1/settings/office",
            "application/json",
            BAD_BODY.to_vec(),
        )
        .await;
    assert_eq!(invalid.status, 400);
    assert_eq!(invalid.json["code"], "validation_error");
    // A change without the X-TWB header is refused.
    let forged = admin
        .clone()
        .without_header("x-twb")
        .put("/api/v1/settings/office", json!({"currency": "EUR"}))
        .await;
    assert_eq!(forged.status, 403);
    assert_eq!(forged.json["code"], "missing_header");
    // Nobody signed in.
    let anon = app.anonymous().get("/api/v1/settings/profile").await;
    assert_eq!(anon.status, 401);
    assert_eq!(anon.json["code"], "unauthorized");
}

#[tokio::test]
async fn the_database_keeps_foreign_keys_and_wal() {
    let app = app().await;
    let (foreign, journal): (i64, String) = app
        .read(|r| {
            Ok((
                r.query_row("PRAGMA foreign_keys", [], |x| x.get(0))?,
                r.query_row("PRAGMA journal_mode", [], |x| x.get(0))?,
            ))
        })
        .await;
    assert_eq!(foreign, 1);
    assert_eq!(journal.to_ascii_lowercase(), "wal");
    let settings: i64 = app
        .read(|r| Ok(r.query_row("SELECT count(*) FROM settings", [], |x| x.get(0))?))
        .await;
    assert_eq!(settings, 1);
}

#[tokio::test]
async fn the_remaining_settings_pages_keep_their_values() {
    let app = app().await;
    let admin = app.admin().await;
    let saved = admin
        .put(
            "/api/v1/settings/time_entry",
            json!({
                "time_entry_require_description": true,
                "time_entry_description_min_length": 30,
                "default_daily_working_hours": "7.5",
                "daily_hour_limit": "9",
                "hour_limit_enforcement": "blocking",
                "compliance_enabled": true,
                "compliance_jurisdiction_preset": "belgium",
                "compliance_standard_daily_hours": "8",
                "auto_break_duration_minutes": 45
            }),
        )
        .await;
    assert_eq!(saved.status, 200, "{}", saved.json);
    assert_eq!(saved.json["time_entry_description_min_length"], 30);
    assert_eq!(saved.json["default_daily_working_hours"], json!(7.5));
    assert_eq!(saved.json["daily_hour_limit"], 9);
    assert_eq!(saved.json["compliance_jurisdiction_preset"], "belgium");
    let saved = admin
        .put(
            "/api/v1/settings/invoices",
            json!({
                "invoice_prefix": "BILL",
                "invoice_number_pattern": "BILL-{YYYY}-{SEQ}",
                "invoice_start_number": 500,
                "invoice_terms": "On receipt.",
                "invoice_pdf_template": "builtin:simple",
                "quote_prefix": "OFF"
            }),
        )
        .await;
    assert_eq!(saved.status, 200, "{}", saved.json);
    assert_eq!(saved.json["invoice_prefix"], "BILL");
    assert_eq!(saved.json["invoice_start_number"], 500);
    assert_eq!(saved.json["invoice_pdf_template"], "builtin:simple");
    let saved = admin
        .put(
            "/api/v1/settings/work",
            json!({
                "backup_time": "03:30",
                "export_delimiter": ";",
                "kiosk_default_movement_type": "sale",
                "ai_provider": "openai",
                "ai_routing_strategy": "balanced",
                "version_check_github_repo": "owner/repo"
            }),
        )
        .await;
    assert_eq!(saved.status, 200, "{}", saved.json);
    assert_eq!(saved.json["export_delimiter"], ";");
    assert_eq!(saved.json["ai_provider"], "openai");
    assert_eq!(saved.json["kiosk_default_movement_type"], "sale");
    let bad = admin
        .put(
            "/api/v1/settings/work",
            json!({"kiosk_default_movement_type": "teleport"}),
        )
        .await;
    assert_eq!(bad.status, 400);
}

#[tokio::test]
async fn email_threads_are_kept_once_and_move_to_the_newest_message() {
    let app = app().await;
    let first_at = twb_core::Instant::parse("2026-03-04T09:00:00Z").expect("instant");
    let newer_at = twb_core::Instant::parse("2026-03-04T10:00:00Z").expect("instant");
    let (id, created, same_id, created_again) = app
        .write(move |tx| {
            let input = || twb_settings::store::EmailThreadInput {
                provider: "gmail".to_owned(),
                external_thread_id: "T1".to_owned(),
                subject: Some("Hello".to_owned()),
                snippet: Some("First".to_owned()),
                participants: vec!["client@example.test".to_owned()],
                client_id: None,
                lead_id: None,
                deal_id: None,
            };
            let (id, created) = twb_settings::store::upsert_email_thread(tx, input())?;
            let mut changed = input();
            changed.subject = Some("Hello again".to_owned());
            changed.snippet = None;
            let (same, created_again) = twb_settings::store::upsert_email_thread(tx, changed)?;
            Ok((id, created, same, created_again))
        })
        .await;
    assert_eq!(id, same_id);
    assert!(created);
    assert!(!created_again);
    app.write(move |tx| {
        twb_settings::store::set_email_thread_last_message(tx, id, Some(first_at), first_at)?;
        twb_settings::store::set_email_thread_last_message(tx, id, Some(newer_at), newer_at)?;
        // An older message does not move it back.
        twb_settings::store::set_email_thread_last_message(tx, id, Some(first_at), newer_at)
    })
    .await;
    let (subject, participants, last): (Option<String>, Option<String>, Option<String>) = app
        .read(move |r| {
            Ok(r.query_row(
                "SELECT subject, participants, last_message_at FROM email_threads WHERE id = ?1",
                [id],
                |x| Ok((x.get(0)?, x.get(1)?, x.get(2)?)),
            )?)
        })
        .await;
    assert_eq!(subject.as_deref(), Some("Hello again"));
    assert!(
        participants
            .unwrap_or_default()
            .contains("client@example.test")
    );
    assert_eq!(last, Some(newer_at.to_string()));
}
