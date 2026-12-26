//! Area `mcp`: the AI helper tools (Model Context Protocol) of the old `mcp_server/`.
//!
//! `POST /mcp` is the streamable HTTP endpoint of the running program; every call sends an API key
//! as `Authorization: Bearer`. `twb mcp` speaks the same protocol over stdin and stdout. The 61
//! tools have the names and inputs of the old MCP server and go through the real `/api/v1` doors,
//! with the same rules, token scopes and permissions as any other API call.

pub mod api;
pub mod backend;
pub mod catalog;
pub mod cli;
pub mod protocol;
pub mod reports;
pub mod tools;

use twb_core::{Area, Need};

pub fn area() -> Area {
    Area::new("mcp").routes(|r| {
        r.post(
            "/mcp",
            Need::public("AI helper tools over MCP; every call sends an API key")
                .token("read:users"),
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
    })
}

twb_core::export_types!(
    "mcp",
    api::McpInfo,
    api::ToolInfo,
    twb_core::Page<api::ToolInfo>,
);
