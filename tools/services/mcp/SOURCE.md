# Model Context Protocol (MCP)

This is not an outside service we call: it is the protocol our program serves on `POST /mcp` and on
`twb mcp` (stdin/stdout). The docs were read to get the wire format right.

- Read: 2026-12-26.
- Docs:
  - `https://modelcontextprotocol.io/specification/2025-06-18/basic/transports`
  - `https://modelcontextprotocol.io/specification/2025-06-18/basic/lifecycle`
  - `https://modelcontextprotocol.io/specification/2025-06-18/server/tools`
- Protocol versions we answer: `2025-06-18`, `2025-03-26`, `2024-11-05` (newest first). A client
  version we do not know gets `2025-06-18`.
- Endpoint: `/mcp` for Streamable HTTP; stdin/stdout for `twb mcp`.

## What we use from the docs

- **Streamable HTTP**: `POST /mcp` takes one JSON-RPC message (or a batch) per request. A request
  gets `application/json` with the JSON-RPC reply. A notification (no `id`) or a client reply gets
  `202 Accepted` with no body. `GET` and `DELETE` get `405 Method Not Allowed` (axum's answer: we
  keep no session and no server-initiated stream; `stateless_http` as the old FastMCP server).
- **Protocol version header**: `MCP-Protocol-Version` is checked when present; an unknown value is
  `400 Bad Request`.
- **Origin**: the `Origin` header is checked when present: our own host, loopback, `app_base_url`
  and the addresses of `cors_allowed_origins`. Anything else is `403`.
- **Auth**: `Authorization: Bearer <API key>` on every HTTP call (old MCP server). Without the
  header: `401` with `WWW-Authenticate: Bearer realm="TimeTracker MCP", resource_metadata="<base>/.well-known/oauth-protected-resource"`. A bad key: `401` with `WWW-Authenticate: Bearer`.
- **Lifecycle**: `initialize` answers `protocolVersion`, `capabilities.tools`, `serverInfo`
  (`TimeTracker`) and `instructions`. `notifications/initialized` is accepted with `202` and
  ignored. `ping` answers `{}`.
- **Tools**: `tools/list` gives `{tools: [{name, description, inputSchema, annotations}]}` (no
  paging: all tools fit on one page). `tools/call` takes `{name, arguments}` and answers
  `{content: [{type: "text", text: "<pretty JSON>"}], isError: false}`; a tool execution error has
  `isError: true` and the message in `text`. An unknown or not-allowed tool is a JSON-RPC error
  `-32602` `Unknown tool: <name>`. Unknown method: `-32601`. Wrong JSON: `-32700` with HTTP 400.
- `resources/list`, `resources/templates/list`, `prompts/list` answer empty lists;
  `logging/setLevel` answers `{}`. The old server offered no resources or prompts.
- **stdio**: one JSON-RPC message per line, no embedded newlines; only MCP messages on stdout;
  notes on stderr.

## Limits and error replies

- No session id (`Mcp-Session-Id`) and no SSE stream (stateless). Clients that accept the
  documented single JSON reply work; the docs say clients must accept both `application/json` and
  `text/event-stream`.
- No JSON-RPC batching on stdio (one message per line, as the 2025-06-18 stdio transport).
- Accept header is not enforced (clients that send only `application/json` work; the docs require
  both).
- Each tool goes through the program's API doors with the caller's key, so the API's 400/401/403/404
  answers become text of an `isError: true` result (old MCP showed `API <METHOD> <path> failed
  (<status>): <text>`).
- The rate limits of the key apply to the `/mcp` call and to its API calls (two or three counts
  for one tool call; the old sidecar counted each API call once).

## Doubts

- The docs say GET on the endpoint must open an SSE stream or answer 405. We answer 405 as the old
  FastMCP server with `stateless_http=True`.
- The docs require clients to send `Accept: application/json, text/event-stream`; older clients
  often do not. We accept any Accept header.
- The `Origin` allow-list uses `cors_allowed_origins`; browser assistants from other sites need
  that setting, while assistant backends send no `Origin` header.
- The old DCR redirect allow-list and `MCP_RESOURCE_URL` belong to the `sso` area in this program
  (they are built there); see its parity file.
