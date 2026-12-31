//! ForkCommons Agent-Ready Standard v1.0 integration tests for Time Will Bill:
//! - Level 0/1/2 discovery (`/health`, `/robots.txt`, `/llms.txt`, `/api/public/info`, `/api/public/openapi.json`)
//! - Level 3 `/mcp` enforcement (default-disabled 403, 401 + WWW-Authenticate, 64 KiB cap, 429 + Retry-After,
//!   persisted audit trail with Standard fields, unattributed ping_count isolation)
//! - Hard human-only admin gate (Bearer API key rejected with `403 human_only_gate`)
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

    // 3. Hard human-only gate: Bearer API key CANNOT read or change policy or read audit.
    let key_get = agent.get("/api/v1/agent-access/policy").await;
    assert_eq!(key_get.status, 403);
    let key_patch = agent
        .patch(
            "/api/v1/agent-access/policy",
            json!({"delegated_agents_enabled": true}),
        )
        .await;
    assert_eq!(key_patch.status, 403);
    let key_audit = agent.get("/api/v1/agent-access/audit").await;
    assert_eq!(key_audit.status, 403);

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

    // Verify audit log and counters via human admin session.
    let audit = admin.get("/api/v1/agent-access/audit").await;
    assert_eq!(audit.status, 200);
    assert_eq!(audit.json["ping_count"], 1);
    assert_eq!(audit.json["rejected_summary"]["disabled"], 1);
    assert_eq!(audit.json["rejected_summary"]["payload_too_large"], 1);
    assert_eq!(audit.json["rejected_summary"]["unauthorized"], 1);
    assert_eq!(audit.json["rejected_summary"]["rate_limited"], 1);

    let entries = audit.json["entries"].as_array().expect("audit entries");
    assert_eq!(
        entries.len(),
        2,
        "ping must not pollute audit entries: {entries:?}"
    );
    assert!(entries.iter().any(|e| {
        e["path_or_tool"] == "tools/call:whoami"
            && e["token_name"] == "Agent Audit Key"
            && e["status_code"] == 200
            && e["method"] == "POST"
    }));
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
        .filter(|e| e.file_name().to_string_lossy().contains(".corrupt-"))
        .collect();
    assert_eq!(quarantined.len(), 1);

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

    // Corrupt sidecar: must fail with exit 1.
    std::fs::create_dir_all(&dir).unwrap();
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
