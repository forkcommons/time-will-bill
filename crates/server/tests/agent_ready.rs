//! ForkCommons Agent-Ready Standard v1.0 integration tests for Time Will Bill:
//! - Level 0/1/2 discovery (`/health`, `/robots.txt`, `/llms.txt`, `/api/public/info`, `/api/public/openapi.json`)
//! - Level 3 `/mcp` enforcement (default-disabled 403, 401 + WWW-Authenticate, 64 KiB cap, 429 + Retry-After,
//!   persisted audit trail with Standard fields, unattributed ping_count isolation)
//! - Hard human-only admin gate (Bearer API key rejected with `403 forbidden`)
//! - Corrupt/missing-field `agent-access.json` fail-closed + quarantine backup
//! - Typo'd env flag fail-closed parsing
//! - Non-mutating `twb doctor --json` CLI
//! - 50-loop Windows socket smoke check against a real TCP server

use std::net::SocketAddr;
use std::process::Command;

use twb_core::agent_access::{
    AgentAccessPolicyPatch, AgentAccessStore, ENV_AI_TRAINING, ENV_DELEGATED_AGENTS,
    ENV_PUBLIC_AGENTS, EnvOverrides, SIDECAR_FILENAME, check_sidecar_read_only,
};
use twb_core::serde_json::{Value, json};
use twb_core::testing::TestApp;

async fn full_app() -> TestApp {
    TestApp::new(twb_server::areas()).await
}

async fn make_admin_api_key(app: &TestApp) -> String {
    let admin = app.admin().await;
    let me = admin.get("/api/v1/me").await;
    let user_id = me.json["id"]
        .as_i64()
        .or_else(|| me.json["user"]["id"].as_i64())
        .expect("admin user_id");
    let reply = admin
        .post(
            "/api/v1/api-tokens",
            json!({
                "name": "Agent Audit Key",
                "user_id": user_id,
                "scopes": ["read:users", "read:projects", "read:tasks", "read:time_entries"],
            }),
        )
        .await;
    assert!(
        reply.status == 200 || reply.status == 201,
        "create token failed: {} {}",
        reply.status,
        reply.json
    );
    reply.json["token"]
        .as_str()
        .expect("plaintext token on create")
        .to_owned()
}

#[twb_core::tokio::test]
async fn level_0_to_2_public_discovery_and_zero_leak_openapi() {
    let app = full_app().await;
    let anon = app.anonymous();

    let health = anon.get("/health").await;
    assert_eq!(health.status, 200);
    assert_eq!(health.json["status"], "ok");
    assert_eq!(health.json["product"], "time-will-bill");

    // Existing /api/v1/health remains intact.
    assert_eq!(anon.get("/api/v1/health").await.status, 200);

    let robots = anon.get("/robots.txt").await;
    assert_eq!(robots.status, 200);
    assert!(
        robots
            .text()
            .contains("Content-Signal: ai-train=no, search=yes, ai-input=yes"),
        "robots.txt missing Content-Signal: {}",
        robots.text()
    );
    assert!(robots.text().contains("Allow: /api/public/"));
    assert!(robots.text().contains("Disallow: /api/v1/"));
    assert!(robots.text().contains("Disallow: /mcp"));

    let llms = anon.get("/llms.txt").await;
    assert_eq!(llms.status, 200);
    assert!(llms.text().contains("# Time Will Bill"));
    assert!(llms.text().contains("/api/public/openapi.json"));
    assert!(llms.text().contains("/mcp"));

    let info = anon.get("/api/public/info").await;
    assert_eq!(info.status, 200);
    assert_eq!(info.json["readiness_level"], 3);
    assert_eq!(info.json["policy"]["delegated_agents_enabled"], false);
    assert_eq!(info.json["policy"]["ai_training_allowed"], false);

    let oa = anon.get("/api/public/openapi.json").await;
    assert_eq!(oa.status, 200);
    let paths = oa.json["paths"].as_object().expect("openapi paths object");
    let mut keys: Vec<&str> = paths.keys().map(String::as_str).collect();
    keys.sort();
    assert_eq!(
        keys,
        vec!["/api/public/info", "/api/public/openapi.json", "/health"]
    );
    for item in paths.values() {
        let methods: Vec<&str> = item
            .as_object()
            .unwrap()
            .keys()
            .map(String::as_str)
            .collect();
        assert_eq!(methods, vec!["get"]);
    }
}

#[twb_core::tokio::test]
async fn mcp_defaults_off_enforces_human_only_gate_and_audits_when_enabled() {
    let app = full_app().await;
    let admin = app.admin().await;
    let key = make_admin_api_key(&app).await;
    let agent = app
        .anonymous()
        .with_header("authorization", format!("Bearer {key}"));

    // 1. Default OFF: POST /mcp returns 403 delegated_agents_disabled.
    let disabled = agent
        .post("/mcp", json!({"jsonrpc": "2.0", "id": 1, "method": "ping"}))
        .await;
    assert_eq!(disabled.status, 403);
    assert_eq!(disabled.json["error"], "delegated_agents_disabled");

    // 2. Oversized body (> 64 KiB) rejected with 413.
    let huge = "x".repeat(70 * 1024);
    let too_big = agent
        .post(
            "/mcp",
            json!({"jsonrpc": "2.0", "id": 2, "method": "ping", "pad": huge}),
        )
        .await;
    assert_eq!(too_big.status, 413);

    // 3. Hard human-only gate: Bearer API key CANNOT read or change policy, read audit,
    // or reach token/OAuth/user-mutation/role-mutation routes (even with admin:all).
    let key_get = agent.get("/api/v1/agent-access/policy").await;
    assert_eq!(key_get.status, 403);
    assert_eq!(key_get.json["code"], "forbidden");
    let key_patch = agent
        .patch(
            "/api/v1/agent-access/policy",
            json!({"delegated_agents_enabled": true}),
        )
        .await;
    assert_eq!(key_patch.status, 403);
    assert_eq!(key_patch.json["code"], "forbidden");
    let key_audit = agent.get("/api/v1/agent-access/audit").await;
    assert_eq!(key_audit.status, 403);
    assert_eq!(key_audit.json["code"], "forbidden");

    // 3b. B1 regression: even an admin:all Bearer key cannot escalate via users/roles/tokens/oauth.
    let me = admin.get("/api/v1/me").await;
    let user_id = me.json["id"]
        .as_i64()
        .or_else(|| me.json["user"]["id"].as_i64())
        .expect("admin user_id");
    let all_token_reply = admin
        .post(
            "/api/v1/api-tokens",
            json!({
                "name": "Admin All Probe",
                "user_id": user_id,
                "scopes": ["admin:all"],
            }),
        )
        .await;
    assert!(all_token_reply.status == 200 || all_token_reply.status == 201);
    let all_key = all_token_reply.json["token"].as_str().unwrap().to_owned();
    let all_agent = app
        .anonymous()
        .with_header("authorization", format!("Bearer {all_key}"));
    for (method, path, body) in [
        ("GET", "/api/v1/api-tokens", json!({})),
        (
            "POST",
            "/api/v1/api-tokens",
            json!({"name": "evil", "user_id": user_id, "scopes": ["admin:all"]}),
        ),
        (
            "POST",
            "/api/v1/users",
            json!({"username": "evil", "email": "evil@example.com", "password": "Password123!"}),
        ),
        (
            "PUT",
            &format!("/api/v1/users/{user_id}/roles") as &str,
            json!({"role_ids": []}),
        ),
        ("POST", "/api/v1/roles", json!({"name": "evil"})),
        ("POST", "/api/v1/users/me/erase", json!({})),
        (
            "POST",
            "/api/v1/oauth/applications",
            json!({"name": "evil"}),
        ),
    ] {
        let resp = match method {
            "GET" => all_agent.get(path).await,
            "PUT" => all_agent.put(path, body).await,
            _ => all_agent.post(path, body).await,
        };
        assert_eq!(
            resp.status, 403,
            "{method} {path} must reject admin:all key: {}",
            resp.json
        );
        assert_eq!(
            resp.json["code"], "forbidden",
            "{method} {path} code: {}",
            resp.json
        );
    }
    // N3 regression: a read:users API key cannot erase its own user either.
    let erase_read = agent.post("/api/v1/users/me/erase", json!({})).await;
    assert_eq!(erase_read.status, 403, "{}", erase_read.json);
    assert_eq!(erase_read.json["code"], "forbidden", "{}", erase_read.json);

    // 4. Human admin session enables delegated MCP access with low rate limit for testing.
    let patched = admin
        .patch(
            "/api/v1/agent-access/policy",
            json!({"delegated_agents_enabled": true, "rate_limit_per_minute": 3}),
        )
        .await;
    assert_eq!(patched.status, 200, "{}", patched.json);
    assert_eq!(patched.json["policy"]["delegated_agents_enabled"], true);

    // 5. Unauthenticated POST /mcp when enabled returns 401 with WWW-Authenticate.
    let unauth = app
        .anonymous()
        .post("/mcp", json!({"jsonrpc": "2.0", "id": 3, "method": "ping"}))
        .await;
    assert_eq!(unauth.status, 401);
    assert!(unauth.headers.get("www-authenticate").is_some());

    // 6. Authenticated ping increments ping_count without entering persisted audit log.
    let ping = agent
        .post("/mcp", json!({"jsonrpc": "2.0", "id": 4, "method": "ping"}))
        .await;
    assert_eq!(ping.status, 200, "{}", ping.json);

    // 7. Authenticated tools/call is persisted with Standard v1.0 fields.
    let call = agent
        .post(
            "/mcp",
            json!({"jsonrpc": "2.0", "id": 5, "method": "tools/call", "params": {"name": "whoami", "arguments": {}}}),
        )
        .await;
    assert_eq!(call.status, 200, "{}", call.json);

    // 8. Third call OK, fourth call hits rate limit (429 + Retry-After).
    let list_ok = agent
        .post(
            "/mcp",
            json!({"jsonrpc": "2.0", "id": 6, "method": "tools/list"}),
        )
        .await;
    assert_eq!(list_ok.status, 200);
    let limited = agent
        .post(
            "/mcp",
            json!({"jsonrpc": "2.0", "id": 7, "method": "tools/list"}),
        )
        .await;
    assert_eq!(limited.status, 429);
    assert!(limited.headers.get("retry-after").is_some());

    // Normal allowed /api/v1/* API-key call is audited by twb-core middleware.
    let me_key = agent.get("/api/v1/users/me").await;
    assert_eq!(me_key.status, 200, "{}", me_key.json);

    // Verify audit log and counters via human admin session.
    let audit = admin.get("/api/v1/agent-access/audit").await;
    assert_eq!(audit.status, 200);
    assert_eq!(audit.json["ping_count"], 1);
    assert_eq!(audit.json["rejected_summary"]["disabled"], 1);
    assert_eq!(audit.json["rejected_summary"]["unauthorized"], 1);
    assert_eq!(audit.json["rejected_summary"]["rate_limited"], 1);
    assert!(
        audit.json["rejected_summary"]["forbidden"]
            .as_u64()
            .unwrap_or(0)
            >= 1,
        "expected pre-handler 403s to increment rejected_summary.forbidden"
    );

    let entries = audit.json["entries"].as_array().expect("audit entries");
    assert!(
        entries.iter().any(|e| {
            e["path_or_tool"] == "tools/call:whoami"
                && e["token_name"] == "Agent Audit Key"
                && e["status_code"] == 200
                && e["method"] == "POST"
        }),
        "missing tools/call:whoami entry: {entries:?}"
    );
    assert!(
        !entries.iter().any(|e| e["path_or_tool"] == "ping"),
        "ping must not pollute audit entries: {entries:?}"
    );
    // Allowed /api/v1/* API-key calls are audited too.
    assert!(
        entries
            .iter()
            .any(|e| e["path_or_tool"] == "/api/v1/users/me" && e["status_code"] == 200),
        "expected /api/v1/users/me key call in audit log: {entries:?}"
    );

    // 9. B2 regression: JSON-RPC batch arrays are refused with 400 (cannot bypass rate limit/audit).
    let fresh_admin_key = app
        .anonymous()
        .with_header("authorization", format!("Bearer {all_key}"));
    let batch = fresh_admin_key
        .post(
            "/mcp",
            json!([
                {"jsonrpc": "2.0", "id": 10, "method": "tools/list"},
                {"jsonrpc": "2.0", "id": 11, "method": "tools/list"}
            ]),
        )
        .await;
    assert_eq!(batch.status, 400, "batch must be refused: {}", batch.json);

    // 10. M5 regression: oversized method names are clamped to <= 128 chars in audit log.
    let long_method = "a".repeat(10_000);
    let long_resp = fresh_admin_key
        .post(
            "/mcp",
            json!({"jsonrpc": "2.0", "id": 12, "method": long_method}),
        )
        .await;
    assert_eq!(long_resp.status, 200, "{}", long_resp.json);
    let audit2 = admin.get("/api/v1/agent-access/audit").await;
    let entries2 = audit2.json["entries"].as_array().unwrap();
    assert!(
        entries2
            .iter()
            .all(|e| e["path_or_tool"].as_str().unwrap_or("").len() <= 128),
        "audit path_or_tool exceeded 128 chars"
    );

    // 11. M4 regression: twb mcp stdio enforces policy, body cap, ping isolation, and audit trail.
    let stdio_backend = twb_mcp::backend::Backend {
        app: app.app.clone(),
        auth: format!("Bearer {key}"),
        caller: twb_mcp::backend::Caller {
            user_id: Some(user_id),
            is_admin: true,
            scopes: vec!["read:users".to_owned()],
        },
        http_mode: false,
        toolset_override: None,
        peer: None,
    };
    let stdio_batch = twb_mcp::cli::handle_line(
        &stdio_backend,
        r#"[{"jsonrpc":"2.0","id":1,"method":"ping"}]"#,
    )
    .await
    .unwrap();
    assert!(
        stdio_batch.contains("-32600"),
        "stdio batch must fail: {stdio_batch}"
    );
    let stdio_reply = twb_mcp::cli::handle_line(
        &stdio_backend,
        r#"{"jsonrpc":"2.0","id":2,"method":"tools/list"}"#,
    )
    .await
    .unwrap();
    assert!(
        stdio_reply.contains("tools"),
        "stdio tools/list failed: {stdio_reply}"
    );
    let stdio_big_line = format!(
        r#"{{"jsonrpc":"2.0","id":9,"method":"ping","pad":"{}"}}"#,
        "x".repeat(70 * 1024)
    );
    let stdio_too_big = twb_mcp::cli::handle_line(&stdio_backend, &stdio_big_line)
        .await
        .unwrap();
    assert!(
        stdio_too_big.contains("64 KiB"),
        "stdio >64 KiB must fail: {stdio_too_big}"
    );
    let audit3 = admin.get("/api/v1/agent-access/audit").await;
    assert!(
        audit3.json["rejected_summary"]["payload_too_large"]
            .as_u64()
            .unwrap_or(0)
            >= 1,
        "expected payload_too_large >= 1"
    );
    assert!(
        audit3.json["entries"]
            .as_array()
            .unwrap()
            .iter()
            .any(|e| e["method"] == "STDIO" && e["path_or_tool"] == "tools/list"),
        "expected STDIO entry in audit log"
    );
    // Turning delegated agents OFF immediately blocks stdio too.
    let _ = app
        .app
        .agent_access()
        .update_policy(AgentAccessPolicyPatch {
            delegated_agents_enabled: Some(false),
            ..Default::default()
        })
        .await;
    let stdio_off = twb_mcp::cli::handle_line(
        &stdio_backend,
        r#"{"jsonrpc":"2.0","id":3,"method":"tools/list"}"#,
    )
    .await
    .unwrap();
    assert!(
        stdio_off.contains("-32001"),
        "stdio must obey off switch: {stdio_off}"
    );
}

#[twb_core::tokio::test]
async fn public_discovery_routes_enforce_rate_limit() {
    let app = full_app().await;
    let _ = app
        .app
        .agent_access()
        .update_policy(AgentAccessPolicyPatch {
            rate_limit_per_minute: Some(2),
            ..Default::default()
        })
        .await;
    let anon = app.anonymous();
    assert_eq!(anon.get("/health").await.status, 200);
    assert_eq!(anon.get("/robots.txt").await.status, 200);
    let limited = anon.get("/api/public/info").await;
    assert_eq!(limited.status, 429);
    assert!(limited.headers.get("retry-after").is_some());
}

#[twb_core::tokio::test]
async fn corrupt_sidecar_fails_closed_and_quarantines() {
    let dir = std::env::temp_dir().join(format!(
        "twb-agent-corrupt-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join(SIDECAR_FILENAME);

    // Corrupt JSON
    std::fs::write(&path, b"{not json").unwrap();
    assert!(check_sidecar_read_only(&dir).is_err());

    let store = AgentAccessStore::load_with_env(&dir, EnvOverrides::default());
    let st = store.status();
    assert!(st.corrupt_state_detected);
    assert!(!st.policy.public_agents_enabled);
    assert!(!st.policy.ai_training_allowed);
    assert!(!st.policy.delegated_agents_enabled);

    let quarantined: Vec<_> = std::fs::read_dir(&dir)
        .unwrap()
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().contains(".corrupt."))
        .collect();
    assert_eq!(quarantined.len(), 1);

    // Reloading with the same corrupt bytes must NOT create duplicate backup files.
    let _ = AgentAccessStore::load_with_env(&dir, EnvOverrides::default());
    let quarantined_after: Vec<_> = std::fs::read_dir(&dir)
        .unwrap()
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().contains(".corrupt."))
        .collect();
    assert_eq!(quarantined_after.len(), 1);

    // Missing required field fails closed too.
    std::fs::write(
        &path,
        br#"{"schema_version": 1, "policy": {}, "audit": []}"#,
    )
    .unwrap();
    assert!(check_sidecar_read_only(&dir).is_err());

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn typo_env_flags_fail_closed() {
    let env = EnvOverrides::from_lookup(|k| match k {
        ENV_PUBLIC_AGENTS => Some("yesss".to_owned()),
        ENV_AI_TRAINING => Some("maybe".to_owned()),
        ENV_DELEGATED_AGENTS => Some("tru".to_owned()),
        _ => None,
    });
    let eff = env.apply(twb_core::agent_access::AgentAccessPolicy::default());
    assert!(!eff.public_agents_enabled);
    assert!(!eff.ai_training_allowed);
    assert!(!eff.delegated_agents_enabled);
}

#[test]
fn doctor_cli_is_non_mutating_and_reports_corrupt_sidecar() {
    let dir = std::env::temp_dir().join(format!(
        "twb-doctor-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    // Clean non-existent folder: must pass and NOT create the folder.
    let out = Command::new(env!("CARGO_BIN_EXE_twb"))
        .args(["doctor", "--data", dir.to_str().unwrap(), "--json"])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "doctor failed: {}",
        String::from_utf8_lossy(&out.stdout)
    );
    let json: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(json["ok"], true);
    assert_eq!(json["product"], "time-will-bill");
    assert!(!dir.exists(), "doctor must never create data directory");

    // Existing SQLite database: doctor must NOT create twb.db-shm or twb.db-wal.
    std::fs::create_dir_all(&dir).unwrap();
    let db_path = dir.join("twb.db");
    {
        let conn = twb_core::rusqlite::Connection::open(&db_path).unwrap();
        conn.execute_batch("PRAGMA journal_mode=WAL; CREATE TABLE t(x INT);")
            .unwrap();
    }
    let _ = std::fs::remove_file(dir.join("twb.db-shm"));
    let _ = std::fs::remove_file(dir.join("twb.db-wal"));
    let _ = std::fs::remove_file(dir.join(SIDECAR_FILENAME));
    let db_doc = Command::new(env!("CARGO_BIN_EXE_twb"))
        .args(["doctor", "--data", dir.to_str().unwrap(), "--json"])
        .output()
        .unwrap();
    assert!(
        db_doc.status.success(),
        "doctor on existing DB failed: {}",
        String::from_utf8_lossy(&db_doc.stdout)
    );
    assert!(
        !dir.join("twb.db-shm").exists(),
        "doctor must not create twb.db-shm"
    );
    assert!(
        !dir.join("twb.db-wal").exists(),
        "doctor must not create twb.db-wal"
    );

    // N2 regression: relative --data ./data path must resolve cleanly and pass doctor.
    let parent = dir.parent().unwrap();
    let rel_name = dir.file_name().unwrap().to_str().unwrap();
    let rel_arg = format!("./{rel_name}");
    let rel_doc = Command::new(env!("CARGO_BIN_EXE_twb"))
        .current_dir(parent)
        .args(["doctor", "--data", &rel_arg, "--json"])
        .output()
        .unwrap();
    assert!(
        rel_doc.status.success(),
        "doctor with relative path failed: {} {}",
        String::from_utf8_lossy(&rel_doc.stdout),
        String::from_utf8_lossy(&rel_doc.stderr)
    );
    let rel_json: Value = serde_json::from_slice(&rel_doc.stdout).unwrap();
    assert_eq!(rel_json["ok"], true);

    // Corrupt sidecar: must fail with exit 1.
    std::fs::write(dir.join(SIDECAR_FILENAME), b"broken").unwrap();
    let bad = Command::new(env!("CARGO_BIN_EXE_twb"))
        .args(["doctor", "--data", dir.to_str().unwrap(), "--json"])
        .output()
        .unwrap();
    assert!(!bad.status.success());
    let bad_json: Value = serde_json::from_slice(&bad.stdout).unwrap();
    assert_eq!(bad_json["ok"], false);

    let _ = std::fs::remove_dir_all(&dir);
}

#[twb_core::tokio::test]
async fn windows_socket_50_loop_smoke() {
    let app = full_app().await;
    let _ = app
        .app
        .agent_access()
        .update_policy(AgentAccessPolicyPatch {
            public_agents_enabled: Some(true),
            ..Default::default()
        })
        .await;
    let listener = twb_core::tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .unwrap();
    let addr: SocketAddr = listener.local_addr().unwrap();
    let router = twb_server::site(&app.app);
    let server = twb_core::tokio::spawn(async move {
        let _ = twb_core::axum::serve(
            listener,
            router.into_make_service_with_connect_info::<SocketAddr>(),
        )
        .await;
    });
    let client = reqwest::Client::builder().no_proxy().build().unwrap();
    let url = format!("http://{addr}/health");
    for _ in 0..50 {
        let resp = client.get(&url).send().await.unwrap();
        assert_eq!(resp.status().as_u16(), 200);
        let body: Value = serde_json::from_str(&resp.text().await.unwrap()).unwrap();
        assert_eq!(body["status"], "ok");
    }
    server.abort();
}

#[twb_core::tokio::test]
async fn cross_process_two_stores_off_switch_wins() {
    let dir = std::env::temp_dir().join(format!(
        "twb-agent-n1-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&dir).unwrap();

    // Simulate two independent processes (server + twb mcp) pointing at the same data folder.
    let server_store = AgentAccessStore::load_with_env(&dir, EnvOverrides::default());
    let stdio_store = AgentAccessStore::load_with_env(&dir, EnvOverrides::default());

    server_store
        .update_policy(AgentAccessPolicyPatch {
            delegated_agents_enabled: Some(true),
            ..Default::default()
        })
        .await
        .unwrap();
    stdio_store.refresh_from_disk();
    assert!(stdio_store.effective_policy().delegated_agents_enabled);

    // Server turns delegated access OFF while stdio_store still holds stale `true` in memory.
    server_store
        .update_policy(AgentAccessPolicyPatch {
            delegated_agents_enabled: Some(false),
            ..Default::default()
        })
        .await
        .unwrap();
    assert!(
        stdio_store.effective_policy().delegated_agents_enabled,
        "precondition: stale in-memory cache was true before disk refresh/audit"
    );

    // Stale stdio_store records an audit entry: must NOT flip disk policy back to true!
    stdio_store
        .record_audit(twb_core::agent_access::AgentAuditEntry {
            timestamp: "2026-12-31T00:00:00Z".to_owned(),
            token_id: "stdio".to_owned(),
            token_name: "stdio".to_owned(),
            method: "STDIO".to_owned(),
            path_or_tool: "tools/call:whoami".to_owned(),
            outcome: "ok".to_owned(),
            status_code: 200,
        })
        .await;

    let raw: Value =
        serde_json::from_slice(&std::fs::read(dir.join(SIDECAR_FILENAME)).unwrap()).unwrap();
    assert_eq!(
        raw["policy"]["delegated_agents_enabled"], false,
        "stale stdio store must NEVER revert operator OFF switch on disk: {raw}"
    );
    assert!(!stdio_store.effective_policy().delegated_agents_enabled);
    assert_eq!(raw["audit"].as_array().unwrap().len(), 1);

    // Fresh server refresh sees the audit entry written by stdio_store and stays OFF.
    server_store.refresh_from_disk();
    assert!(!server_store.effective_policy().delegated_agents_enabled);
    assert_eq!(server_store.audit_snapshot().entries.len(), 1);

    // Subsequent refresh_from_disk obeys OFF immediately.
    stdio_store.refresh_from_disk();
    assert!(!stdio_store.effective_policy().delegated_agents_enabled);

    let _ = std::fs::remove_dir_all(&dir);
}
