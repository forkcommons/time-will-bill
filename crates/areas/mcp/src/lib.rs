//! Area `mcp`: the AI helper tools (Model Context Protocol) of the old `mcp_server/`.
//!
//! `POST /mcp` is the streamable HTTP endpoint of the running program; every call sends an API key
//! as `Authorization: Bearer`. `twb mcp` speaks the same protocol over stdin and stdout. The 61
//! tools have the names and inputs of the old MCP server and go through the real `/api/v1` doors,
//! with the same rules, token scopes and permissions as any other API call.

pub mod agent_api;
pub mod api;
pub mod backend;
pub mod catalog;
pub mod cli;
pub mod protocol;
pub mod tools;

use twb_core::{Area, Need};

pub fn area() -> Area {
    Area::new("mcp").routes(|r| {
        r.get(
            "/health",
            Need::public("liveness check for automated installers and monitoring").before_setup(),
            agent_api::health,
        )
        .get(
            "/robots.txt",
            Need::public("crawler rules and Content-Signal policy directive").before_setup(),
            agent_api::robots_txt,
        )
        .get(
            "/llms.txt",
            Need::public("plain-Markdown summary for AI agents and harnesses").before_setup(),
            agent_api::llms_txt,
        )
        .get(
            "/api/public/info",
            Need::public("public agent policy and discovery metadata").before_setup(),
            agent_api::public_info,
        )
        .get(
            "/api/public/openapi.json",
            Need::public("filtered OpenAPI schema for public GET routes only").before_setup(),
            agent_api::public_openapi,
        )
        .post(
            "/mcp",
            Need::public("AI helper tools over MCP; every call sends an API key")
                .token("read:users")
                .body_limit(twb_core::agent_access::MAX_MCP_BODY_BYTES),
            api::mcp_post,
        )
        .get(
            "/api/v1/mcp/info",
            Need::admin_or("manage_api_tokens"),
            api::info,
        )
        .get(
            "/api/v1/mcp/tools",
            Need::admin_or("manage_api_tokens"),
            api::tools,
        )
        .get(
            "/api/v1/agent-access/policy",
            Need::admin(),
            agent_api::get_policy,
        )
        .patch(
            "/api/v1/agent-access/policy",
            Need::admin(),
            agent_api::patch_policy,
        )
        .get(
            "/api/v1/agent-access/audit",
            Need::admin(),
            agent_api::get_audit,
        )
    })
}

twb_core::export_types!(
    "mcp",
    api::McpInfo,
    api::ToolInfo,
    twb_core::Page<api::ToolInfo>,
    twb_core::agent_access::AgentAccessPolicy,
    twb_core::agent_access::AgentAccessPolicyPatch,
    twb_core::agent_access::AgentAccessStatus,
    twb_core::agent_access::AgentAuditEntry,
    twb_core::agent_access::AgentAuditResponse,
    twb_core::agent_access::RejectedCallSummary,
);
