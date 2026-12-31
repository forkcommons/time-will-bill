//! Level 0-3 ForkCommons Agent-Ready Standard v1.0 routes:
//! - Public discovery: `/health`, `/robots.txt`, `/llms.txt`, `/api/public/info`, `/api/public/openapi.json`
//! - Human-only admin controls: `GET/PATCH /api/v1/agent-access/policy`, `GET /api/v1/agent-access/audit`

use serde_json::json;
use twb_core::agent_access::{
    AgentAccessPolicyPatch, AgentAccessStatus, AgentAuditResponse, HUMAN_ONLY_GATES,
    render_llms_txt, render_robots_txt,
};
use twb_core::axum::http::{StatusCode, header};
use twb_core::axum::response::{IntoResponse, Response};
use twb_core::{Ctx, Error, Json, Result};

fn require_human_admin(c: &Ctx) -> Result<()> {
    if c.via_key {
        return Err(Error::new(
            StatusCode::FORBIDDEN,
            "human_only_gate",
            "Agent Access policy and audit controls require a signed-in human administrator session.",
        ));
    }
    Ok(())
}

fn check_public_rate_limit(c: &Ctx) -> Option<Response> {
    let key = match c.ip {
        Some(ip) => format!("ip:{ip}"),
        None => "ip:unknown".to_owned(),
    };
    match c.app.agent_access().check_rate_limit(&key) {
        Ok(()) => None,
        Err(retry_after) => {
            c.app.agent_access().record_rejected("rate_limited");
            let body = serde_json::to_vec(&json!({
                "error": "rate_limited",
                "message": "Too many discovery requests. Please slow down.",
            }))
            .unwrap_or_default();
            let mut resp = Response::builder()
                .status(StatusCode::TOO_MANY_REQUESTS)
                .header(header::CONTENT_TYPE, "application/json")
                .header(header::CACHE_CONTROL, "no-store")
                .body(twb_core::axum::body::Body::from(body))
                .unwrap_or_else(|_| StatusCode::TOO_MANY_REQUESTS.into_response());
            if let Ok(val) = header::HeaderValue::from_str(&retry_after.to_string()) {
                resp.headers_mut().insert(header::RETRY_AFTER, val);
            }
            Some(resp)
        }
    }
}

/// `GET /health`: unauthenticated JSON liveness check (existing `/api/v1/health` remains intact).
pub async fn health(c: Ctx) -> Result<Response> {
    if let Some(resp) = check_public_rate_limit(&c) {
        return Ok(resp);
    }
    Ok(Json(json!({
        "status": "ok",
        "product": "time-will-bill",
        "version": env!("CARGO_PKG_VERSION"),
    }))
    .into_response())
}

/// `GET /robots.txt`: crawler rules with `Content-Signal` matching live operator policy.
pub async fn robots_txt(c: Ctx) -> Result<Response> {
    if let Some(resp) = check_public_rate_limit(&c) {
        return Ok(resp);
    }
    let policy = c.app.agent_access().effective_policy();
    let body = render_robots_txt(&policy);
    Ok(([(header::CONTENT_TYPE, "text/plain; charset=utf-8")], body).into_response())
}

/// `GET /llms.txt`: plain-Markdown summary of public endpoints, MCP, and human-only gates.
pub async fn llms_txt(c: Ctx) -> Result<Response> {
    if let Some(resp) = check_public_rate_limit(&c) {
        return Ok(resp);
    }
    let policy = c.app.agent_access().effective_policy();
    let company_name: String = c
        .read(|r| r.setting("company_name"))
        .await
        .unwrap_or_default();
    let body = render_llms_txt(&company_name, env!("CARGO_PKG_VERSION"), &policy);
    Ok((
        [(header::CONTENT_TYPE, "text/markdown; charset=utf-8")],
        body,
    )
        .into_response())
}

/// `GET /api/public/info`: structured public discovery metadata.
pub async fn public_info(c: Ctx) -> Result<Response> {
    if let Some(resp) = check_public_rate_limit(&c) {
        return Ok(resp);
    }
    let policy = c.app.agent_access().effective_policy();
    if !policy.public_agents_enabled {
        return Err(Error::new(
            StatusCode::FORBIDDEN,
            "public_agents_disabled",
            "Public agent discovery is disabled by the operator.",
        ));
    }
    Ok(Json(json!({
        "product": "time-will-bill",
        "version": env!("CARGO_PKG_VERSION"),
        "agent_ready_standard": "1.0",
        "readiness_level": 3,
        "policy": {
            "public_agents_enabled": policy.public_agents_enabled,
            "ai_training_allowed": policy.ai_training_allowed,
            "delegated_agents_enabled": policy.delegated_agents_enabled,
            "rate_limit_per_minute": policy.rate_limit_per_minute,
        },
        "public_routes": [
            "/health",
            "/robots.txt",
            "/llms.txt",
            "/api/public/info",
            "/api/public/openapi.json"
        ],
        "mcp_endpoint": "/mcp",
        "human_only_gates": HUMAN_ONLY_GATES,
    }))
    .into_response())
}

/// `GET /api/public/openapi.json`: strictly allowlisted public GET routes only (zero `/api/v1/*`).
pub async fn public_openapi(c: Ctx) -> Result<Response> {
    if let Some(resp) = check_public_rate_limit(&c) {
        return Ok(resp);
    }
    let policy = c.app.agent_access().effective_policy();
    if !policy.public_agents_enabled {
        return Err(Error::new(
            StatusCode::FORBIDDEN,
            "public_agents_disabled",
            "Public agent discovery is disabled by the operator.",
        ));
    }
    Ok(Json(json!({
        "openapi": "3.1.0",
        "info": {
            "title": "Time Will Bill Public Discovery API",
            "version": env!("CARGO_PKG_VERSION"),
            "description": "Public read-only discovery endpoints only. All /api/v1/* and /mcp operations require operator authorization."
        },
        "paths": {
            "/health": {
                "get": {
                    "operationId": "get_health",
                    "summary": "Liveness check",
                    "responses": {
                        "200": { "description": "Service is running." },
                        "429": { "description": "Discovery rate limit exceeded." }
                    }
                }
            },
            "/api/public/info": {
                "get": {
                    "operationId": "get_public_info",
                    "summary": "Public agent policy and endpoint metadata",
                    "responses": {
                        "200": { "description": "Public metadata JSON." },
                        "403": { "description": "Public agent discovery is disabled." },
                        "429": { "description": "Discovery rate limit exceeded." }
                    }
                }
            },
            "/api/public/openapi.json": {
                "get": {
                    "operationId": "get_public_openapi",
                    "summary": "Filtered OpenAPI schema for public GET routes",
                    "responses": {
                        "200": { "description": "OpenAPI 3.1 JSON schema." },
                        "403": { "description": "Public agent discovery is disabled." },
                        "429": { "description": "Discovery rate limit exceeded." }
                    }
                }
            }
        }
    }))
    .into_response())
}

/// `GET /api/v1/agent-access/policy`: human admin session only.
pub async fn get_policy(c: Ctx) -> Result<Json<AgentAccessStatus>> {
    require_human_admin(&c)?;
    Ok(Json(c.app.agent_access().status()))
}

/// `PATCH /api/v1/agent-access/policy`: human admin session only.
pub async fn patch_policy(
    c: Ctx,
    Json(patch): Json<AgentAccessPolicyPatch>,
) -> Result<Json<AgentAccessStatus>> {
    require_human_admin(&c)?;
    let status = c
        .app
        .agent_access()
        .update_policy(patch)
        .await
        .map_err(Error::invalid)?;
    Ok(Json(status))
}

/// `GET /api/v1/agent-access/audit`: human admin session only.
pub async fn get_audit(c: Ctx) -> Result<Json<AgentAuditResponse>> {
    require_human_admin(&c)?;
    Ok(Json(c.app.agent_access().audit_snapshot()))
}
