# MCP examples (made up, in the documented shape)

Initialize request:

```http
POST /mcp
Host: office.example.test
Authorization: Bearer tt_example_key
Content-Type: application/json
Accept: application/json, text/event-stream
MCP-Protocol-Version: 2025-06-18

{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"ExampleAssistant","version":"1.0.0"}}}
```

Reply (`200`, `application/json`):

```json
{
  "jsonrpc": "2.0",
  "id": 1,
  "result": {
    "protocolVersion": "2025-06-18",
    "capabilities": {"tools": {}},
    "serverInfo": {"name": "TimeTracker", "version": "0.1.0"},
    "instructions": "TimeTracker MCP server. Time-tracking tools never take user_id for regular users. Destructive and log_time writes require confirm=true. No tools send email, Peppol, SDI, or charge payments."
  }
}
```

Ready notification:

```json
{"jsonrpc":"2.0","method":"notifications/initialized"}
```

Reply: `202 Accepted`, no body.

List tools:

```http
POST /mcp
Authorization: Bearer tt_example_key
Content-Type: application/json

{"jsonrpc":"2.0","id":2,"method":"tools/list"}
```

Reply (`200`):

```json
{"jsonrpc":"2.0","id":2,"result":{"tools":[{"name":"whoami","description":"Current user, timezone, standard hours per day, roles, and enabled modules.","inputSchema":{"type":"object","properties":{},"required":[]},"annotations":{"readOnlyHint":true}}]}}
```

Call a tool:

```json
{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"log_time","arguments":{"project_id":7,"date":"2026-03-04","duration_seconds":3600,"confirm":false}}}
```

Reply (`200`):

```json
{"jsonrpc":"2.0","id":3,"result":{"content":[{"type":"text","text":"{\n  \"preview\": true,\n  \"hint\": \"Call again with confirm=true to write this entry.\"\n}"}],"isError":false}}
```

Tool error (for example a key without the scope of an API door):

```json
{"jsonrpc":"2.0","id":4,"result":{"content":[{"type":"text","text":"API GET /api/v1/users failed (403): You do not have permission to do this."}],"isError":true}}
```

Unknown tool (JSON-RPC error):

```json
{"jsonrpc":"2.0","id":5,"error":{"code":-32602,"message":"Unknown tool: list_clients"}}
```

No token:

```http
POST /mcp
Content-Type: application/json

{"jsonrpc":"2.0","id":1,"method":"tools/list"}
```

Reply: `401 Unauthorized`

```http
WWW-Authenticate: Bearer realm="TimeTracker MCP", resource_metadata="https://office.example.test/.well-known/oauth-protected-resource"
Content-Type: application/json

{"error":"unauthorized","message":"Bearer token required"}
```

Unknown protocol version header:

```http
POST /mcp
MCP-Protocol-Version: 1999-01-01
```

Reply: `400 Bad Request`

```json
{"error":"unsupported_protocol_version","message":"Unsupported protocol version: 1999-01-01"}
```

stdio lines (`twb mcp`):

```
{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-03-26"}}
{"jsonrpc":"2.0","id":1,"result":{"protocolVersion":"2025-03-26","capabilities":{"tools":{}},"serverInfo":{"name":"TimeTracker","version":"0.1.0"},"instructions":"..."}}
```
