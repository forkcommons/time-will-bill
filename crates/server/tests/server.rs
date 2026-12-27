use std::io::{BufRead, BufReader};
use std::process::{Command, Stdio};

use twb_core::testing::TestApp;

/// Status, body and headers of a GET over a real connection.
fn get(url: &str) -> (u16, String, reqwest::header::HeaderMap) {
    let runtime = twb_core::tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    runtime.block_on(async {
        let r = reqwest::Client::builder()
            .no_proxy()
            .build()
            .unwrap()
            .get(url)
            .send()
            .await
            .unwrap();
        let (status, headers) = (r.status().as_u16(), r.headers().clone());
        (status, r.text().await.unwrap(), headers)
    })
}

/// A POST as it comes through a proxy.
fn post_from_outside(url: &str, body: &serde_json::Value) -> u16 {
    let runtime = twb_core::tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    runtime.block_on(async {
        let client = reqwest::Client::builder().no_proxy().build().unwrap();
        let request = client
            .post(url)
            .header("x-twb", "1")
            .header("x-forwarded-for", "192.0.2.9");
        let request = request
            .header("content-type", "application/json")
            .body(body.to_string());
        request.send().await.unwrap().status().as_u16()
    })
}

#[test]
fn every_area_of_the_list_has_its_crate_and_is_registered() {
    let file = concat!(env!("CARGO_MANIFEST_DIR"), "/../../tools/areas.json");
    let list: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(file).unwrap()).unwrap();
    let mut wanted: Vec<&str> = list
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .filter(|k| !["desktop", "phone", "extension"].contains(k))
        .collect();
    wanted.sort();
    let got: Vec<&str> = twb_server::areas().iter().map(|a| a.name).collect();
    assert_eq!(got, wanted);
}

#[test]
fn describe_prints_the_program_as_json() {
    let out = Command::new(env!("CARGO_BIN_EXE_twb"))
        .arg("--describe")
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    for part in [
        "routes",
        "settings",
        "jobs",
        "events",
        "permissions",
        "modules",
        "tables",
    ] {
        assert!(!v[part].is_null(), "{part}");
    }
    assert!(
        v["tables"]["weekly_time_goals"]
            .as_array()
            .unwrap()
            .iter()
            .any(|c| c == "target_hours")
    );
    let goals = v["routes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["path"] == "/api/v1/weekly-goals" && r["method"] == "GET")
        .unwrap();
    assert_eq!(
        (goals["need"].as_str(), goals["token_scope"].as_str()),
        (Some("signed_in"), Some("read:users"))
    );
}

#[test]
fn the_program_starts_and_answers_with_safe_headers() {
    let data = std::env::temp_dir().join(format!("twb-server-{}", std::process::id()));
    let mut child = Command::new(env!("CARGO_BIN_EXE_twb"))
        .args(["--port", "0", "--no-browser", "--data"])
        .arg(&data)
        .env_remove("TWB_LISTEN")
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let checks = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let mut line = String::new();
        BufReader::new(child.stdout.take().unwrap())
            .read_line(&mut line)
            .unwrap();
        let url = line.trim().rsplit(' ').next().unwrap().to_owned();
        assert!(url.starts_with("http://127.0.0.1:"), "{line}");

        let (status, body, headers) = get(&format!("{url}/api/v1/health"));
        assert_eq!(status, 200, "{body}");
        assert!(
            body.contains("\"status\":\"healthy\"") && body.contains("\"timestamp\""),
            "{body}"
        );
        let csp = headers["content-security-policy"].to_str().unwrap();
        assert!(csp.contains("default-src 'self'") && !csp.contains("unsafe-eval"));
        assert_eq!(headers["x-content-type-options"], "nosniff");
        assert_eq!(headers["cache-control"], "no-store");

        // Before the first setup only the setup door is open.
        assert_eq!(get(&format!("{url}/api/v1/me")).0, 401);
        assert!(
            get(&format!("{url}/api/v1/setup/state"))
                .1
                .contains("\"needed\":true")
        );
        assert_eq!(get(&format!("{url}/api/v1/nothing")).0, 404);
        assert_eq!(get(&format!("{url}/assets/none.js")).0, 404);
        let (status, page, _) = get(&format!("{url}/goals/3"));
        assert_eq!(status, 200);
        assert!(
            page.contains("<html") || page.contains("<!doctype"),
            "{page}"
        );
        assert!(data.join("twb.db").exists() && data.join("secret.key").exists());

        // `twb setup-link` prints the link; its code opens the setup, also through a proxy.
        let out = Command::new(env!("CARGO_BIN_EXE_twb"))
            .args(["setup-link", "--data"])
            .arg(&data)
            .output()
            .unwrap();
        let link = String::from_utf8_lossy(&out.stdout);
        let (start, code) = link.trim().split_once("#code=").expect("a link");
        assert_eq!(start, format!("{url}/setup"));
        for log in std::fs::read_dir(data.join("logs")).unwrap() {
            let text = std::fs::read_to_string(log.unwrap().path()).unwrap();
            assert!(!text.contains(code), "the code is not in the log");
            assert!(
                text.contains(&format!("twb setup-link --data {}", data.display())),
                "the log names the exact setup-link command: {text}"
            );
        }
        let setup = serde_json::json!({"office_name": "A Test Office", "username": "owner",
            "password": "a-test-password", "code": code});
        assert_eq!(
            post_from_outside(&format!("{url}/api/v1/setup"), &setup),
            201
        );
    }));
    // Only the process that was started here.
    child.kill().unwrap();
    child.wait().unwrap();
    let _ = std::fs::remove_dir_all(&data);
    if let Err(e) = checks {
        std::panic::resume_unwind(e);
    }
}

#[twb_core::tokio::test]
async fn the_first_setup_makes_the_admin_and_sign_in_has_a_limit() {
    let app = TestApp::new(twb_server::areas()).await;
    let nobody = app.anonymous();
    assert_eq!(nobody.get("/api/v1/me").await.status, 401);
    let mut setup = serde_json::json!({"office_name": "A Test Office", "username": "Owner", "password": "a-test-password",
        "currency": "usd", "timezone": "Europe/Rome"});
    // Without the code of the setup link nobody gets in, also not from this computer.
    let outside = app.anonymous().with_header("x-forwarded-for", "192.0.2.9");
    let refused = outside.post("/api/v1/setup", setup.clone()).await;
    assert_eq!(
        (refused.status, refused.json["fields"]["code"].is_string()),
        (400, true),
        "{}",
        refused.json
    );
    setup["code"] = app.setup_code().into();
    assert_eq!(
        nobody
            .clone()
            .without_header("x-twb")
            .post("/api/v1/setup", setup.clone())
            .await
            .status,
        403
    );

    let made = nobody.post("/api/v1/setup", setup.clone()).await;
    assert_eq!(made.status, 201, "{}", made.json);
    assert_eq!(made.json["user"]["username"], "owner");
    assert_eq!(made.json["settings"]["currency"], "USD");
    assert!(
        made.json["permissions"]
            .as_array()
            .unwrap()
            .iter()
            .any(|p| p == "manage_roles")
    );
    assert!(
        made.json["modules"]
            .as_array()
            .unwrap()
            .iter()
            .all(|m| m != "client_entities")
    );
    assert_eq!(nobody.post("/api/v1/setup", setup).await.status, 409);

    let cookie = made.headers["set-cookie"].to_str().unwrap();
    assert!(cookie.contains("HttpOnly") && cookie.contains("SameSite=Lax"));
    let session = cookie.split(';').next().unwrap().to_owned();
    let owner = app.anonymous().with_header("cookie", session);
    assert_eq!(owner.get("/api/v1/me").await.json["user"]["is_admin"], true);
    assert_eq!(
        owner.get("/api/v1/openapi.json").await.json["paths"]["/api/v1/weekly-goals"]["get"]["tags"]
            [0],
        "goals"
    );
    assert_eq!(
        owner
            .post("/api/v1/auth/logout", serde_json::Value::Null)
            .await
            .status,
        204
    );
    assert_eq!(owner.get("/api/v1/me").await.status, 401);

    // The wrong setup code above counted as a try from this address; start a new minute.
    app.set_now("2026-03-04T10:01:30Z");
    let login = |password: &str| serde_json::json!({"username": "OWNER", "password": password});
    assert_eq!(
        nobody
            .post("/api/v1/auth/login", login("a-test-password"))
            .await
            .status,
        200
    );
    for _ in 0..5 {
        assert_eq!(
            nobody
                .post("/api/v1/auth/login", login("wrong-password"))
                .await
                .status,
            401
        );
    }
    let blocked = nobody
        .post("/api/v1/auth/login", login("a-test-password"))
        .await;
    assert_eq!(blocked.status, 429);
    assert!(blocked.headers.contains_key("retry-after"));
    app.set_now("2026-03-04T10:03:00Z");
    assert_eq!(
        nobody
            .post("/api/v1/auth/login", login("a-test-password"))
            .await
            .status,
        200
    );
}

/// Through the whole program as it is served: compression must not hold live messages back.
#[twb_core::tokio::test]
async fn live_updates_are_not_compressed() {
    let app = TestApp::new(twb_server::areas()).await;
    let listener = twb_core::tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let site = twb_server::site(&app.app);
    let server = twb_core::tokio::spawn(async move { twb_core::axum::serve(listener, site).await });
    let client = reqwest::Client::builder().no_proxy().build().unwrap();
    let setup = serde_json::json!({"office_name": "A Test Office", "username": "owner",
        "password": "a-test-password", "code": app.setup_code()});
    let made = client
        .post(format!("{url}/api/v1/setup"))
        .header("x-twb", "1")
        .header("content-type", "application/json")
        .body(setup.to_string())
        .send()
        .await
        .unwrap();
    assert_eq!(made.status().as_u16(), 201);
    let cookie = made.headers()["set-cookie"]
        .to_str()
        .unwrap()
        .split(';')
        .next()
        .unwrap()
        .to_owned();
    let get = |path: &str| {
        client
            .get(format!("{url}{path}"))
            .header("cookie", &cookie)
            .header("accept-encoding", "gzip")
    };
    let other = get("/api/v1/openapi.json").send().await.unwrap();
    assert_eq!(other.headers()["content-encoding"], "gzip");
    let mut live = get("/api/v1/live").send().await.unwrap();
    assert!(!live.headers().contains_key("content-encoding"));
    app.app
        .write(|tx| tx.event("weekly_goal.deleted", serde_json::json!({"id": 3})))
        .await
        .unwrap();
    // Nothing runs the background task here: a request through TestApp hands the event on.
    app.anonymous().get("/api/v1/health").await;
    let frame = twb_core::tokio::time::timeout(std::time::Duration::from_secs(5), live.chunk())
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    assert!(
        String::from_utf8_lossy(&frame).contains("weekly_goal.deleted"),
        "{frame:?}"
    );
    server.abort();
}

#[twb_core::tokio::test]
async fn a_self_made_account_never_becomes_admin() {
    let app = TestApp::new(twb_server::areas()).await;
    app.admin().await;
    app.write(|tx| tx.set_setting("allow_self_register", "true"))
        .await;
    let default = app.read(|r| r.setting::<String>("admin_usernames")).await;
    assert_eq!(default, "", "no name is an administrator name by itself");
    let sign_up = |name: &str| serde_json::json!({"username": name, "password": "a-test-password"});
    let made = app
        .anonymous()
        .post("/api/v1/auth/login", sign_up("admin"))
        .await;
    assert_eq!(made.status, 200, "{}", made.json);
    assert_eq!(made.json["user"]["is_admin"], false);
    // A name that is kept for administrators cannot be taken at all.
    app.write(|tx| tx.set_setting("admin_usernames", "boss"))
        .await;
    let refused = app
        .anonymous()
        .post("/api/v1/auth/login", sign_up("Boss"))
        .await;
    assert_eq!(refused.status, 401, "{}", refused.json);
}

const SHORT_COMMON_NAMES: [&str; 7] = [
    "budget",
    "remaining",
    "total",
    "value",
    "hours",
    "quantity",
    "count",
];

#[test]
fn price_and_cost_keys_have_exact_names() {
    let out = Command::new(env!("CARGO_BIN_EXE_twb"))
        .arg("--describe")
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    let mut keys = Vec::new();
    for part in ["price_keys", "cost_keys"] {
        let list = v[part].as_array().unwrap_or_else(|| panic!("{part}"));
        assert!(!list.is_empty(), "{part}");
        for key in list {
            let key = key.as_str().unwrap();
            assert!(
                !SHORT_COMMON_NAMES.contains(&key),
                "{part} has the short common name {key}"
            );
            keys.push(key.to_owned());
        }
    }
    assert!(keys.contains(&"budget_amount".to_owned()), "{keys:?}");
    assert!(keys.contains(&"remaining_amount".to_owned()), "{keys:?}");
}

#[twb_core::tokio::test]
async fn project_health_keeps_the_hours_budget_and_remaining_for_a_member() {
    let app = TestApp::new(twb_server::areas()).await;
    let admin = app.admin().await;
    let client_id = app
        .write(|tx| {
            tx.execute(
                "INSERT INTO clients (name, billable, status, created_at, updated_at)
                 VALUES ('Harbour', 1, 'active', ?1, ?1)",
                [tx.now()],
            )?;
            Ok(tx.last_insert_rowid())
        })
        .await;
    let made = admin
        .post(
            "/api/v1/projects",
            serde_json::json!({"name": "Hours", "client_id": client_id, "budget_amount": 1000, "estimated_hours": 10}),
        )
        .await;
    assert_eq!(made.status, 201, "{}", made.json);
    let id = made.json["project"]["id"].as_i64().unwrap();
    let member = app
        .with_permissions(&["view_projects", "view_clients"])
        .await;
    let health = member.get(&format!("/api/v1/projects/{id}/health")).await;
    assert_eq!(health.status, 200, "{}", health.json);
    let hours = &health.json["health"]["hours"];
    assert_eq!(hours["budget"], serde_json::json!(10), "{}", health.json);
    assert_eq!(hours["remaining"], serde_json::json!(10), "{}", health.json);
}

#[twb_core::tokio::test]
async fn the_system_page_lists_the_jobs_of_all_areas() {
    let app = TestApp::new(twb_server::areas()).await;
    let admin = app.admin().await;
    let seen = admin.get("/api/v1/system").await;
    assert_eq!(seen.status, 200, "{}", seen.json);
    let jobs = seen.json["jobs"].as_array().unwrap();
    for name in [
        "core.mail",
        "core.cleanup",
        "prices.recurring_costs",
        "check_task_deadlines",
        "approvals.auto_lock",
    ] {
        assert!(
            jobs.iter().any(|j| j["name"] == name),
            "job {name} is missing: {jobs:?}"
        );
    }
    let project_job = jobs
        .iter()
        .find(|j| j["name"] == "prices.recurring_costs")
        .unwrap();
    assert_eq!(project_job["schedule"], "daily at 02:00");
}

#[test]
fn the_linux_service_trusts_the_local_proxy() {
    let unit = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../packaging/linux/twb.service"
    ))
    .unwrap();
    assert!(unit.contains("--trusted-proxy 127.0.0.1"), "{unit}");
    let guide = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../packaging/linux/GUIDE-OFFICE-TUNNEL.md"
    ))
    .unwrap();
    assert!(
        guide.contains("twb setup-link --data /var/lib/twb"),
        "{guide}"
    );
    let launcher = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../packaging/macos/launcher/src/main.rs"
    ))
    .unwrap();
    assert!(launcher.contains("setup.link"), "{launcher}");
    let windows = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../packaging/windows/TimeWillBill.iss"
    ))
    .unwrap();
    assert!(windows.contains("setup-link --data"), "{windows}");
}

#[test]
fn the_doors_that_show_money_without_see_prices_are_the_own_and_approve_doors() {
    let out = Command::new(env!("CARGO_BIN_EXE_twb"))
        .arg("--describe")
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    let mut doors: Vec<String> = v["routes"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|r| r["shows"].as_array().is_some_and(|keys| !keys.is_empty()))
        .map(|r| {
            format!(
                "{} {}",
                r["method"].as_str().unwrap(),
                r["path"].as_str().unwrap()
            )
        })
        .collect();
    doors.sort();
    println!(
        "Doors that keep price keys visible without see_prices ({}):\n{}",
        doors.len(),
        doors.join("\n")
    );
    // Every one of these gives the person's own rows or the rows they may approve. A new door
    // that names `shows` must be added here, with its scope test. The client-portal doors give a
    // client the rows of that client only (scope tests: crates/areas/portal/tests/portal.rs).
    let expected = [
        "GET /api/v1/client-portal/activity",
        "GET /api/v1/client-portal/approvals",
        "GET /api/v1/client-portal/approvals/{id}",
        "GET /api/v1/client-portal/dashboard",
        "GET /api/v1/client-portal/dashboard/preferences",
        "GET /api/v1/client-portal/documents",
        "GET /api/v1/client-portal/documents/{id}/download",
        "GET /api/v1/client-portal/invoices",
        "GET /api/v1/client-portal/invoices/{id}",
        "GET /api/v1/client-portal/invoices/{id}/pay",
        "GET /api/v1/client-portal/invoices/{id}/pdf",
        "GET /api/v1/client-portal/issues",
        "GET /api/v1/client-portal/issues/{id}",
        "GET /api/v1/client-portal/messages",
        "GET /api/v1/client-portal/messages/poll",
        "GET /api/v1/client-portal/messages/stream",
        "GET /api/v1/client-portal/notifications",
        "GET /api/v1/client-portal/payment/success",
        "GET /api/v1/client-portal/profile",
        "GET /api/v1/client-portal/projects",
        "GET /api/v1/client-portal/projects/{id}/comments",
        "GET /api/v1/client-portal/reports",
        "GET /api/v1/client-portal/time-entries",
        "POST /api/v1/client-portal/approvals/{id}/approve",
        "POST /api/v1/client-portal/approvals/{id}/reject",
        "POST /api/v1/client-portal/dashboard/preferences",
        "POST /api/v1/client-portal/invoices/{id}/checkout",
        "POST /api/v1/client-portal/issues",
        "POST /api/v1/client-portal/messages",
        "POST /api/v1/client-portal/notifications/mark-all-read",
        "POST /api/v1/client-portal/notifications/{id}/read",
        "POST /api/v1/client-portal/projects/{id}/comments",
        "GET /api/v1/client-portal/quotes",
        "GET /api/v1/client-portal/quotes/{id}",
        "GET /api/v1/expense-categories",
        "GET /api/v1/expense-categories/{id}",
        "GET /api/v1/expenses",
        "GET /api/v1/expenses/approvals",
        "GET /api/v1/expenses/dashboard",
        "GET /api/v1/expenses/export",
        "GET /api/v1/expenses/{id}",
        "GET /api/v1/inventory/purchase-orders",
        "GET /api/v1/inventory/purchase-orders/export.csv",
        "GET /api/v1/inventory/purchase-orders/{id}",
        "GET /api/v1/mileage",
        "GET /api/v1/mileage/export/csv",
        "GET /api/v1/mileage/export/pdf",
        "GET /api/v1/mileage/summary",
        "GET /api/v1/mileage/{id}",
        "GET /api/v1/per-diems",
        "GET /api/v1/per-diems/export/csv",
        "GET /api/v1/per-diems/export/pdf",
        "GET /api/v1/per-diems/summary",
        "GET /api/v1/per-diems/{id}",
        "GET /api/v1/project-costs/{id}",
        "GET /api/v1/projects/{id}/costs",
        "PATCH /api/v1/expenses/{id}",
        "PATCH /api/v1/inventory/purchase-orders/{id}",
        "PATCH /api/v1/mileage/{id}",
        "PATCH /api/v1/per-diems/{id}",
        "PATCH /api/v1/project-costs/{id}",
        "POST /api/v1/client-portal/quotes/{id}/accept",
        "POST /api/v1/client-portal/quotes/{id}/reject",
        "POST /api/v1/client-portal/quotes/{id}/sign",
        "POST /api/v1/expenses",
        "POST /api/v1/expenses/{id}/approve",
        "POST /api/v1/expenses/{id}/reimburse",
        "POST /api/v1/expenses/{id}/reject",
        "POST /api/v1/inventory/purchase-orders",
        "POST /api/v1/inventory/purchase-orders/{id}/cancel",
        "POST /api/v1/inventory/purchase-orders/{id}/receive",
        "POST /api/v1/inventory/purchase-orders/{id}/send",
        "POST /api/v1/mileage",
        "POST /api/v1/mileage/gps/{track_id}/expense",
        "POST /api/v1/mileage/{id}/approve",
        "POST /api/v1/mileage/{id}/reimburse",
        "POST /api/v1/mileage/{id}/reject",
        "POST /api/v1/per-diems",
        "POST /api/v1/per-diems/{id}/approve",
        "POST /api/v1/per-diems/{id}/reimburse",
        "POST /api/v1/per-diems/{id}/reject",
        "POST /api/v1/projects/{id}/costs",
        "PUT /api/v1/expenses/{id}",
        "PUT /api/v1/inventory/purchase-orders/{id}",
        "PUT /api/v1/mileage/{id}",
        "PUT /api/v1/per-diems/{id}",
        "PUT /api/v1/project-costs/{id}",
    ];
    let mut expected: Vec<String> = expected.iter().map(|s| (*s).to_owned()).collect();
    expected.sort();
    assert_eq!(doors, expected);
}

#[test]
fn the_doors_that_take_prices_without_see_prices_are_the_own_row_doors() {
    let out = Command::new(env!("CARGO_BIN_EXE_twb"))
        .arg("--describe")
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    let known: Vec<String> = ["price_keys", "cost_keys"]
        .iter()
        .flat_map(|part| {
            v[part]
                .as_array()
                .unwrap()
                .iter()
                .map(|k| k.as_str().unwrap().to_owned())
        })
        .collect();
    let mut doors: Vec<String> = Vec::new();
    for route in v["routes"].as_array().unwrap() {
        let method = route["method"].as_str().unwrap();
        let path = route["path"].as_str().unwrap();
        let takes = route["takes"].as_array().map(Vec::as_slice).unwrap_or(&[]);
        // A price or cost key is taken out of every write body unless the door names it in `takes`
        // or `shows`.
        for key in takes {
            let key = key.as_str().unwrap();
            assert!(
                known.iter().any(|x| x == key),
                "{method} {path} takes {key}, which is not a price or cost key"
            );
        }
        if takes.iter().any(|k| known.iter().any(|x| x == k)) {
            assert!(
                matches!(method, "POST" | "PUT" | "PATCH"),
                "{method} {path} takes a price key on a reading door"
            );
            doors.push(format!("{method} {path}"));
        }
    }
    doors.sort();
    println!(
        "Doors that take price or cost keys without see_prices ({}):\n{}",
        doors.len(),
        doors.join("\n")
    );
    // Doors that name the price keys they take from a person who may not see prices: the
    // person's own rows, the rows they may approve, and the forms that type a price, a cost or a
    // layout key. A new door that names `takes` must be added here with its scope test.
    let expected = [
        "PATCH /api/v1/clients/{id}",
        "PATCH /api/v1/credit-notes/{id}",
        "PATCH /api/v1/expense-categories/{id}",
        "PATCH /api/v1/expenses/{id}",
        "PATCH /api/v1/inventory/items/{id}",
        "PATCH /api/v1/inventory/purchase-orders/{id}",
        "PATCH /api/v1/invoices/{id}",
        "PATCH /api/v1/mileage/{id}",
        "PATCH /api/v1/payments/{id}",
        "PATCH /api/v1/per-diem-rates/{id}",
        "PATCH /api/v1/per-diems/{id}",
        "PATCH /api/v1/project-costs/{id}",
        "PATCH /api/v1/project-templates/{id}",
        "PATCH /api/v1/projects/{id}",
        "PATCH /api/v1/projects/{id}/fees/{fee_id}",
        "PATCH /api/v1/projects/{id}/goods/{good_id}",
        "PATCH /api/v1/projects/{project_id}/recurring-costs/{rid}",
        "PATCH /api/v1/quote-templates/{id}",
        "PATCH /api/v1/quotes/{id}",
        "PATCH /api/v1/rate-overrides/{id}",
        "PATCH /api/v1/recurring-costs/{id}",
        "POST /api/v1/clients",
        "POST /api/v1/credit-notes",
        "POST /api/v1/expense-categories",
        "POST /api/v1/expenses",
        "POST /api/v1/imports/wizard/load",
        "POST /api/v1/imports/wizard/preview",
        "POST /api/v1/inventory/items",
        "POST /api/v1/inventory/movements",
        "POST /api/v1/inventory/purchase-orders",
        "POST /api/v1/invoice-pdf-templates/{page_size}/preview",
        "POST /api/v1/invoices",
        "POST /api/v1/invoices/{id}/costs",
        "POST /api/v1/invoices/{id}/costs/not-logged",
        "POST /api/v1/invoices/{id}/costs/not-logged/recurring",
        "POST /api/v1/invoices/{id}/expenses",
        "POST /api/v1/invoices/{id}/goods",
        "POST /api/v1/invoices/{id}/goods/{good}",
        "POST /api/v1/invoices/{id}/lines",
        "POST /api/v1/invoices/{id}/step-1",
        "POST /api/v1/mileage",
        "POST /api/v1/mileage/gps/{track_id}/expense",
        "POST /api/v1/payments",
        "POST /api/v1/per-diem-rates",
        "POST /api/v1/per-diems",
        "POST /api/v1/project-templates",
        "POST /api/v1/project-templates/{id}/create-project",
        "POST /api/v1/projects",
        "POST /api/v1/projects/{id}/costs",
        "POST /api/v1/projects/{id}/fees",
        "POST /api/v1/projects/{id}/fees/monthly",
        "POST /api/v1/projects/{id}/goods",
        "POST /api/v1/projects/{id}/rate-overrides",
        "POST /api/v1/projects/{id}/recurring-costs",
        "POST /api/v1/quote-pdf-layout",
        "POST /api/v1/quote-pdf-layout/preview",
        "POST /api/v1/quote-templates",
        "POST /api/v1/quotes",
        "POST /api/v1/quotes/{id}/edit",
        "POST /api/v1/workflows/{workflow_id}/builder",
        "POST /api/workflows",
        "PUT /api/v1/clients/{id}",
        "PUT /api/v1/credit-notes/{id}",
        "PUT /api/v1/expense-categories/{id}",
        "PUT /api/v1/expenses/{id}",
        "PUT /api/v1/inventory/items/{id}",
        "PUT /api/v1/inventory/purchase-orders/{id}",
        "PUT /api/v1/invoice-pdf-templates/{page_size}",
        "PUT /api/v1/invoices/{id}",
        "PUT /api/v1/invoices/{id}/items",
        "PUT /api/v1/invoices/{id}/lines/{line}",
        "PUT /api/v1/invoices/{id}/step-1",
        "PUT /api/v1/mileage/{id}",
        "PUT /api/v1/payments/{id}",
        "PUT /api/v1/per-diem-rates/{id}",
        "PUT /api/v1/per-diems/{id}",
        "PUT /api/v1/project-costs/{id}",
        "PUT /api/v1/project-templates/{id}",
        "PUT /api/v1/projects/{id}",
        "PUT /api/v1/projects/{id}/fees/{fee_id}",
        "PUT /api/v1/projects/{id}/goods/{good_id}",
        "PUT /api/v1/projects/{project_id}/recurring-costs/{rid}",
        "PUT /api/v1/quote-pdf-layout",
        "PUT /api/v1/quote-templates/{id}",
        "PUT /api/v1/quotes/{id}",
        "PUT /api/v1/rate-overrides/{id}",
        "PUT /api/v1/recurring-costs/{id}",
        "PUT /api/workflows/{workflow_id}",
    ];
    let mut expected: Vec<String> = expected.iter().map(|s| (*s).to_owned()).collect();
    expected.sort();
    assert_eq!(doors, expected);
}

#[twb_core::tokio::test]
async fn every_write_door_of_describe_refuses_a_hidden_price_key_it_does_not_take() {
    let described = twb_core::describe::describe(twb_server::areas()).expect("describe");
    let app = TestApp::new(twb_server::areas()).await;
    // An administrator without the two money rights: this person may use every door, but may not
    // see or set prices and costs.
    app.write(|tx| {
        let now = tx.now();
        tx.execute(
            "DELETE FROM role_permissions
             WHERE role_id = (SELECT id FROM roles WHERE name = 'admin')
               AND permission_id IN (SELECT id FROM permissions WHERE name IN ('see_prices', 'see_costs'))",
            [],
        )?;
        tx.execute(
            "INSERT OR IGNORE INTO role_permissions (role_id, permission_id, created_at)
             SELECT r.id, p.id, ?1 FROM roles r, permissions p
             WHERE r.name = 'admin' AND p.name NOT IN ('see_prices', 'see_costs')",
            [now],
        )?;
        Ok(())
    })
    .await;
    let person = app.admin().await;
    let me = person.get("/api/v1/me").await;
    assert_eq!(me.status, 200, "{}", me.json);
    let permissions: Vec<&str> = me.json["permissions"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(serde_json::Value::as_str)
        .collect();
    assert!(!permissions.contains(&"see_prices"));
    assert!(!permissions.contains(&"see_costs"));

    let mut keys: Vec<String> = ["price_keys", "cost_keys"]
        .iter()
        .flat_map(|part| {
            described[part]
                .as_array()
                .unwrap()
                .iter()
                .map(|k| k.as_str().unwrap().to_owned())
        })
        .collect();
    keys.sort();
    keys.dedup();
    let mut checked = 0;
    for route in described["routes"].as_array().unwrap() {
        let method = route["method"].as_str().unwrap();
        if !matches!(method, "POST" | "PUT" | "PATCH") {
            continue;
        }
        let path = route["path"].as_str().unwrap();
        // An open door has no signed-in person for the price rights to apply to.
        if route["need"]
            .as_str()
            .is_some_and(|need| need.starts_with("public:"))
        {
            continue;
        }
        let takes: Vec<&str> = route["takes"]
            .as_array()
            .map(|list| list.iter().filter_map(serde_json::Value::as_str).collect())
            .unwrap_or_default();
        let Some(key) = keys.iter().find(|key| !takes.contains(&key.as_str())) else {
            panic!("{method} {path} takes every price key");
        };
        let url: String = path
            .split('/')
            .map(|part| {
                if part.starts_with('{') {
                    "999999"
                } else {
                    part
                }
            })
            .collect::<Vec<_>>()
            .join("/");
        let body = serde_json::json!({ key.as_str(): "1234.56" });
        let reply = match method {
            "POST" => person.post(&url, body).await,
            "PUT" => person.put(&url, body).await,
            "PATCH" => person.patch(&url, body).await,
            _ => unreachable!(),
        };
        assert_eq!(
            reply.status, 403,
            "{method} {path} with hidden {key} was not refused: {}",
            reply.json
        );
        assert_eq!(
            reply.json["code"], "price_not_allowed",
            "{method} {path} with hidden {key}: {}",
            reply.json
        );
        assert!(
            reply.json["fields"][key.as_str()].is_string(),
            "{method} {path} with hidden {key}: {}",
            reply.json
        );
        checked += 1;
    }
    assert!(checked > 200, "checked only {checked} write doors");
}

#[twb_core::tokio::test]
async fn the_menu_switches_of_expenses_and_goals_hide_in_me_for_the_person_alone() {
    let app = TestApp::new(twb_server::areas()).await;
    let admin = app.admin().await;
    let me = admin.get("/api/v1/me").await;
    assert_eq!(me.status, 200, "{}", me.json);
    assert_eq!(me.json["settings"]["ui_show_expenses"], true);
    assert_eq!(me.json["settings"]["ui_show_weekly_goals"], true);
    let off = admin
        .put(
            "/api/v1/settings/expenses",
            serde_json::json!({"ui_show_expenses": false}),
        )
        .await;
    assert_eq!(off.status, 200, "{}", off.json);
    let off = admin
        .put(
            "/api/v1/settings/goals",
            serde_json::json!({"ui_show_weekly_goals": false}),
        )
        .await;
    assert_eq!(off.status, 200, "{}", off.json);
    let me = admin.get("/api/v1/me").await;
    assert_eq!(me.json["settings"]["ui_show_expenses"], false);
    assert_eq!(me.json["settings"]["ui_show_weekly_goals"], false);
    let other = app.member().await;
    let theirs = other.get("/api/v1/me").await;
    assert_eq!(theirs.json["settings"]["ui_show_expenses"], true);
    assert_eq!(theirs.json["settings"]["ui_show_weekly_goals"], true);
    // The menu switch door lists both switches for the person.
    let switches = admin.get("/api/v1/settings/menu").await;
    assert_eq!(switches.status, 200, "{}", switches.json);
    let list = switches.json["switches"].as_array().unwrap();
    assert!(
        list.iter()
            .any(|s| s["key"] == "ui_show_expenses" && s["value"] == false)
    );
    assert!(
        list.iter()
            .any(|s| s["key"] == "ui_show_weekly_goals" && s["value"] == false)
    );
}

#[twb_core::tokio::test]
async fn an_app_sign_in_key_takes_its_end_date_from_the_setting() {
    let app = TestApp::new(twb_server::areas()).await;
    let admin = app.admin().await;
    let admin_id = admin.user_id;
    let name = admin.username.clone();
    let hash = twb_core::auth::hash_password("a-test-password").unwrap();
    app.write(move |tx| {
        tx.execute(
            "UPDATE users SET password_hash = ?1 WHERE id = ?2",
            (hash, admin_id),
        )?;
        Ok(())
    })
    .await;
    app.write(|tx| tx.set_setting("api_token_default_expiry_days", "7"))
        .await;
    let login = serde_json::json!({"username": name, "password": "a-test-password", "token": true});
    let reply = app
        .anonymous()
        .post("/api/v1/auth/login", login.clone())
        .await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    assert!(reply.json["token"].as_str().unwrap().starts_with("tt_"));
    let expires: Option<String> = app
        .read(|r| {
            Ok(r.query_row(
                "SELECT expires_at FROM api_tokens ORDER BY id DESC LIMIT 1",
                [],
                |x| x.get(0),
            )?)
        })
        .await;
    assert_eq!(expires.as_deref(), Some("2026-03-11T10:00:00Z"));
    // 0 means the key does not end.
    app.write(|tx| tx.set_setting("api_token_default_expiry_days", "0"))
        .await;
    let reply = app.anonymous().post("/api/v1/auth/login", login).await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    let expires: Option<String> = app
        .read(|r| {
            Ok(r.query_row(
                "SELECT expires_at FROM api_tokens ORDER BY id DESC LIMIT 1",
                [],
                |x| x.get(0),
            )?)
        })
        .await;
    assert!(expires.is_none(), "{expires:?}");
}

#[test]
fn the_command_line_makes_and_restores_a_backup() {
    let base = std::env::temp_dir().join(format!("twb-cli-backup-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    let data = base.join("data");
    let archive = base.join("my-backup.zip");
    make_office(&data);
    // A mark inside the office, to prove that restore brings the data back.
    {
        let conn = twb_core::rusqlite::Connection::open(data.join("twb.db")).unwrap();
        conn.execute(
            "INSERT INTO core_settings (key, value) VALUES ('cli_marker', 'from-office')
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            [],
        )
        .unwrap();
    }
    let made = Command::new(env!("CARGO_BIN_EXE_twb"))
        .args(["backup", "--data"])
        .arg(&data)
        .arg("--to")
        .arg(&archive)
        .output()
        .unwrap();
    assert!(
        made.status.success(),
        "{}",
        String::from_utf8_lossy(&made.stderr)
    );
    assert!(archive.is_file());
    assert_eq!(
        String::from_utf8_lossy(&made.stdout).trim(),
        archive.display().to_string()
    );
    let restored = base.join("restored");
    // A new data folder makes a new secret.key, so the old one goes with the restore.
    let old_key = base.join("old-secret.key");
    std::fs::copy(data.join("secret.key"), &old_key).unwrap();
    let done = Command::new(env!("CARGO_BIN_EXE_twb"))
        .args(["restore", "--data"])
        .arg(&restored)
        .arg(&archive)
        .arg("--secret-key")
        .arg(&old_key)
        .output()
        .unwrap();
    assert!(
        done.status.success(),
        "{}",
        String::from_utf8_lossy(&done.stderr)
    );
    assert!(
        String::from_utf8_lossy(&done.stdout).contains("Backup restored successfully"),
        "{}",
        String::from_utf8_lossy(&done.stdout)
    );
    assert!(restored.join("twb.db").is_file());
    // The mark of the old office is in the restored office.
    {
        let conn = twb_core::rusqlite::Connection::open(restored.join("twb.db")).unwrap();
        let marker: String = conn
            .query_row(
                "SELECT value FROM core_settings WHERE key = 'cli_marker'",
                [],
                |x| x.get(0),
            )
            .unwrap();
        assert_eq!(marker, "from-office");
    }
    let _ = std::fs::remove_dir_all(&base);
}

/// Starts the program once on this folder and stops it, so that a real office exists there.
fn make_office(data: &std::path::Path) {
    let mut child = Command::new(env!("CARGO_BIN_EXE_twb"))
        .args(["--port", "0", "--no-browser", "--data"])
        .arg(data)
        .env_remove("TWB_LISTEN")
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let mut line = String::new();
    BufReader::new(child.stdout.take().unwrap())
        .read_line(&mut line)
        .unwrap();
    assert!(line.contains("Time Will Bill runs at"), "{line}");
    child.kill().unwrap();
    let _ = child.wait();
    assert!(data.join("twb.db").is_file());
}

#[test]
fn the_backup_refuses_a_folder_without_an_office_and_makes_nothing() {
    let base = std::env::temp_dir().join(format!("twb-cli-nooffice-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    let empty = base.join("empty");
    std::fs::create_dir_all(&empty).unwrap();
    for folder in [&empty, &base.join("missing")] {
        let made = Command::new(env!("CARGO_BIN_EXE_twb"))
            .args(["backup", "--data"])
            .arg(folder)
            .arg("--to")
            .arg(base.join("out.zip"))
            .output()
            .unwrap();
        assert!(!made.status.success(), "backup must fail without an office");
        let text = String::from_utf8_lossy(&made.stderr);
        assert!(
            text.contains("No Time Will Bill office was found"),
            "{text}"
        );
    }
    assert!(!base.join("missing").exists());
    assert!(!empty.join("twb.db").exists());
    assert!(!empty.join("secret.key").exists());
    assert!(!empty.join("backups").exists());
    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn restore_refuses_while_a_server_uses_the_folder() {
    let base = std::env::temp_dir().join(format!("twb-cli-lock-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    let data = base.join("data");
    make_office(&data);
    let archive = base.join("office.zip");
    let made = Command::new(env!("CARGO_BIN_EXE_twb"))
        .args(["backup", "--data"])
        .arg(&data)
        .arg("--to")
        .arg(&archive)
        .output()
        .unwrap();
    assert!(
        made.status.success(),
        "{}",
        String::from_utf8_lossy(&made.stderr)
    );

    let mut child = Command::new(env!("CARGO_BIN_EXE_twb"))
        .args(["--port", "0", "--no-browser", "--data"])
        .arg(&data)
        .env_remove("TWB_LISTEN")
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let mut line = String::new();
    BufReader::new(child.stdout.take().unwrap())
        .read_line(&mut line)
        .unwrap();
    assert!(line.contains("Time Will Bill runs at"), "{line}");
    let busy = Command::new(env!("CARGO_BIN_EXE_twb"))
        .args(["restore", "--data"])
        .arg(&data)
        .arg(&archive)
        .output()
        .unwrap();
    assert!(
        !busy.status.success(),
        "restore must refuse a folder in use"
    );
    let text = String::from_utf8_lossy(&busy.stderr);
    assert!(
        text.contains("Time Will Bill is using this data folder now"),
        "{text}"
    );
    // A kill (like a crash) lets the system release the lock.
    child.kill().unwrap();
    let _ = child.wait();
    let done = Command::new(env!("CARGO_BIN_EXE_twb"))
        .args(["restore", "--data"])
        .arg(&data)
        .arg(&archive)
        .output()
        .unwrap();
    assert!(
        done.status.success(),
        "{}",
        String::from_utf8_lossy(&done.stderr)
    );
    let _ = std::fs::remove_dir_all(&base);
}

#[twb_core::tokio::test]
async fn deleting_a_project_clears_its_rows_in_the_areas_that_own_them() {
    use twb_core::rusqlite::{OptionalExtension, params};
    use twb_core::serde_json::json;

    let app = TestApp::new(twb_server::areas()).await;
    let admin = app.admin().await;
    let client_id = app
        .write(|tx| {
            let now = tx.now();
            tx.execute(
                "INSERT INTO clients (name, billable, status, created_at, updated_at)
                 VALUES ('Harbour', 1, 'active', ?1, ?1)",
                [now],
            )?;
            Ok(tx.last_insert_rowid())
        })
        .await;
    let created = admin
        .post(
            "/api/v1/projects",
            json!({"name": "Harbour lease", "client_id": client_id}),
        )
        .await;
    assert_eq!(created.status, 201, "{}", created.json);
    let project_id = created.json["project"]["id"].as_i64().unwrap();

    // The chat area made the project channel when the project was created.
    let channel_project: Option<i64> = app
        .read(move |r| {
            Ok(r.query_row(
                "SELECT project_id FROM chat_channels WHERE project_id = ?1",
                [project_id],
                |x| x.get(0),
            )
            .optional()?
            .flatten())
        })
        .await;
    assert_eq!(channel_project, Some(project_id));

    // A task and its copy: the tasks area copies its own rows in the project copy transaction.
    let task = admin
        .post(
            "/api/v1/tasks",
            json!({"name": "Design", "project_id": project_id}),
        )
        .await;
    assert_eq!(task.status, 201, "{}", task.json);
    let copy = admin
        .post(
            &format!("/api/v1/projects/{project_id}/duplicate"),
            json!({}),
        )
        .await;
    assert_eq!(copy.status, 201, "{}", copy.json);
    let copy_id = copy.json["project"]["id"].as_i64().unwrap();
    let copied_tasks: i64 = app
        .read(move |r| {
            Ok(r.query_row(
                "SELECT count(*) FROM tasks WHERE project_id = ?1 AND name = 'Design'",
                [copy_id],
                |x| x.get(0),
            )?)
        })
        .await;
    assert_eq!(copied_tasks, 1);

    // A milestone on the project, and a bill that points at it.
    let milestone = admin
        .post(
            &format!("/api/v1/projects/{project_id}/milestones"),
            json!({"name": "Stage 1"}),
        )
        .await;
    assert_eq!(milestone.status, 201, "{}", milestone.json);
    let invoice_id = app
        .write(move |tx| {
            let now = tx.now();
            tx.execute(
                "INSERT INTO invoices (invoice_number, client_name, client_id, project_id,
                     issue_date, due_date, status, created_by, created_at, updated_at)
                 VALUES ('INV-1', 'Harbour', ?1, ?2, '2026-03-01', '2026-03-31', 'draft', 1, ?3, ?3)",
                params![client_id, project_id, now],
            )?;
            Ok(tx.last_insert_rowid())
        })
        .await;

    let deleted = admin
        .post(&format!("/api/v1/projects/{project_id}/delete"), json!({}))
        .await;
    assert_eq!(deleted.status, 200, "{}", deleted.json);

    // The tasks and milestones went with the project through the tasks area.
    let (tasks, milestones): (i64, i64) = app
        .read(move |r| {
            Ok((
                r.query_row(
                    "SELECT count(*) FROM tasks WHERE project_id = ?1",
                    [project_id],
                    |x| x.get(0),
                )?,
                r.query_row(
                    "SELECT count(*) FROM milestones WHERE project_id = ?1",
                    [project_id],
                    |x| x.get(0),
                )?,
            ))
        })
        .await;
    assert_eq!((tasks, milestones), (0, 0));
    // The channel still exists, cleared of its project.
    let channel_project: Option<i64> = app
        .read(move |r| {
            Ok(r.query_row(
                "SELECT project_id FROM chat_channels WHERE name = 'harbour-lease'",
                [],
                |x| x.get::<_, Option<i64>>(0),
            )?)
        })
        .await;
    assert_eq!(channel_project, None);
    // The bill keeps its row and its project link is cleared.
    let invoice_project: Option<i64> = app
        .read(move |r| {
            Ok(r.query_row(
                "SELECT project_id FROM invoices WHERE id = ?1",
                [invoice_id],
                |x| x.get(0),
            )?)
        })
        .await;
    assert_eq!(invoice_project, None);
}

/// Closed unless opened: a client session is refused with 403 by every door of the program except
/// the client doors (`Need::client()` / marked open to clients) and sign-out.
#[tokio::test]
async fn a_client_session_gets_403_on_every_door_that_does_not_open_to_clients() {
    use twb_core::rusqlite::params;
    use twb_core::serde_json::json;

    let app = TestApp::new(twb_server::areas()).await;
    let _admin = app.admin().await;
    let hash = twb_core::auth::hash_password("clientpass1").expect("hash");
    app.write(move |tx| {
        tx.execute(
            "INSERT INTO clients (name, email, status, portal_enabled, portal_username,
                 portal_password_hash, created_at, updated_at)
             VALUES ('Acme', 'client@example.test', 'active', 1, 'acme-portal', ?1, ?2, ?2)",
            params![hash, tx.now()],
        )?;
        Ok(())
    })
    .await;
    let login = app
        .anonymous()
        .post(
            "/api/v1/client-portal/login",
            json!({"username": "ACME-PORTAL", "password": "clientpass1"}),
        )
        .await;
    assert_eq!(login.status, 200, "{}", login.json);
    let cookie = login
        .headers
        .get_all("set-cookie")
        .iter()
        .filter_map(|v| v.to_str().ok())
        .find_map(|text| {
            text.split(';')
                .next()?
                .strip_prefix("twb_session=")
                .map(str::to_owned)
        })
        .expect("a session cookie");
    let client = app
        .anonymous()
        .with_header("cookie", format!("twb_session={cookie}"));
    // The client doors work for this session.
    assert_eq!(
        client.get("/api/v1/client-portal/profile").await.status,
        200
    );
    // A client-bound API key has the same rule: closed on office doors, the MCP door and web push.
    let hash = twb_core::auth::hash_password("keypass123").unwrap();
    let key_token = app
        .write(move |tx| {
            let admin_id: i64 =
                tx.query_row("SELECT id FROM users ORDER BY id LIMIT 1", [], |x| x.get(0))?;
            tx.execute(
                "INSERT INTO clients (name, email, status, portal_enabled, portal_username,
                     portal_password_hash, created_at, updated_at)
                 VALUES ('Key Client', 'key@example.test', 'active', 1, 'key-portal', ?1, ?2, ?2)",
                params![hash, tx.now()],
            )?;
            let cid = tx.last_insert_rowid();
            let (_, token) = twb_core::auth::create_api_token(
                tx,
                admin_id,
                "Client key",
                &["portal:read", "read:users"],
                None,
            )?;
            tx.execute(
                "UPDATE api_tokens SET client_id = ?1 WHERE id = (SELECT max(id) FROM api_tokens)",
                [cid],
            )?;
            Ok(token)
        })
        .await;
    let key = app
        .anonymous()
        .with_header("authorization", format!("Bearer {key_token}"));
    for (method, path, body) in [
        ("GET", "/api/v1/invoices", twb_core::serde_json::Value::Null),
        (
            "GET",
            "/api/v1/push/config",
            twb_core::serde_json::Value::Null,
        ),
        ("GET", "/api/v1/live", twb_core::serde_json::Value::Null),
        (
            "POST",
            "/mcp",
            json!({"jsonrpc": "2.0", "id": 1, "method": "tools/list"}),
        ),
    ] {
        let reply = if method == "GET" {
            key.get(path).await
        } else {
            key.post(path, body).await
        };
        assert_eq!(reply.status, 403, "{method} {path}: {}", reply.json);
    }

    let described = twb_core::describe::describe(twb_server::areas()).expect("describe");
    let routes = described["routes"].as_array().expect("routes");
    let mut checked = 0;
    for route in routes {
        if route["client"].as_bool() == Some(true) {
            continue;
        }
        let method = route["method"].as_str().expect("method");
        let path = route["path"].as_str().expect("path");
        let concrete = path
            .split('/')
            .map(|part| {
                if part.starts_with('{') && part.ends_with('}') {
                    "1"
                } else {
                    part
                }
            })
            .collect::<Vec<_>>()
            .join("/");
        let reply = match method {
            "GET" => client.get(&concrete).await,
            "POST" => client.post(&concrete, json!({})).await,
            "PUT" => client.put(&concrete, json!({})).await,
            "PATCH" => client.patch(&concrete, json!({})).await,
            "DELETE" => client.delete(&concrete).await,
            other => panic!("unexpected method {other}"),
        };
        assert_eq!(
            reply.status, 403,
            "{method} {path} answered {}: {}",
            reply.status, reply.json
        );
        checked += 1;
    }
    assert!(checked > 100, "only {checked} doors checked");
}

#[twb_core::tokio::test]
async fn setup_link_makes_a_one_time_admin_link_after_setup() {
    let app = TestApp::new(twb_server::areas()).await;
    let admin = app.admin().await;
    let admin_name = admin.username.clone();
    let out = Command::new(env!("CARGO_BIN_EXE_twb"))
        .args(["setup-link", "--data"])
        .arg(app.app.data_dir())
        .args(["--user", &admin_name, "--base", "http://office.test"])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let link = String::from_utf8_lossy(&out.stdout).trim().to_owned();
    assert!(
        link.starts_with("http://office.test/sign-in#recovery="),
        "{link}"
    );
    let code = link.split_once("#recovery=").unwrap().1.to_owned();
    let reply = app
        .anonymous()
        .post("/api/v1/auth/recovery", serde_json::json!({"code": code}))
        .await;
    assert_eq!(reply.status, 200, "{}", reply.text());
    let token = reply.headers["set-cookie"]
        .to_str()
        .unwrap()
        .split(';')
        .next()
        .unwrap()
        .to_owned();
    let me = app
        .anonymous()
        .with_header("cookie", token)
        .get("/api/v1/me")
        .await;
    assert_eq!(me.status, 200, "{}", me.text());
    assert_eq!(me.json["user"]["username"], admin_name);
    let again = app
        .anonymous()
        .post("/api/v1/auth/recovery", serde_json::json!({"code": code}))
        .await;
    assert_eq!(again.status, 401, "the link works once");
}
