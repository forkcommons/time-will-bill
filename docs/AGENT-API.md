# Time Will Bill Agent API & Access Control Guide

Time Will Bill implements the [ForkCommons Agent-Ready Standard v1.0](https://github.com/forkcommons/.github/blob/main/docs/AGENT-READY-STANDARD.md).

- **Tagged release `v0.1.1`:** Level 1 (`install-manifest.json` describes verified `v0.1.1` downloads and `SHA256SUMS`).
- **Unreleased `rebuild` branch:** Level 3 runtime discovery, fail-closed policy store, human-only admin gate, MCP policy enforcement & audit trail, `twb doctor --json`, and **AI Helper Tools (MCP)** operator UI controls.

## Default Operator Controls

| Control | Ship Default | Environment Override | Invalid/Typo Behavior |
| :--- | :--- | :--- | :--- |
| Public live-agent read access (`ai-input`) | **ON** (`true`) | `TWB_PUBLIC_AGENTS_ENABLED` | Fails closed to `false` |
| AI model training crawlers (`ai-train`) | **OFF** (`false`) | `TWB_AI_TRAINING_ALLOWED` | Fails closed to `false` |
| Delegated MCP agent access (`POST /mcp`) | **OFF** (`false`) | `TWB_DELEGATED_AGENTS_ENABLED` | Fails closed to `false` |
| MCP rate limit (per token/min) | `60` (`1..=600`) | `TWB_AGENT_RATE_LIMIT_PER_MINUTE` | Falls back to `60` |

Policy and recent audit entries persist atomically to `<data_dir>/agent-access.json` with Unix `0600` permissions at creation time. Corrupt or missing-field files fail closed (all toggles `false`) and are quarantined to `<data_dir>/agent-access.json.corrupt-<ms>-<hash12>`. If quarantine backup fails, mutating overwrites are refused.

## Level 0–2 Public Discovery Endpoints

| Method & Path | Purpose |
| :--- | :--- |
| `GET /health` | Unauthenticated JSON liveness probe (`status`, `product`, `version`) |
| `GET /api/v1/health` | Existing health check including `failed_events` count |
| `GET /robots.txt` | Crawler rules + `Content-Signal` directive matching live policy |
| `GET /llms.txt` | Plain-Markdown overview of public endpoints, MCP, and human-only gates |
| `GET /api/public/info` | Structured JSON policy and endpoint summary (`403` when public access is OFF) |
| `GET /api/public/openapi.json` | Filtered OpenAPI 3.1 schema containing **only** `/health`, `/api/public/info`, and `/api/public/openapi.json` |
| `GET /api/docs/` | Existing offline REST API documentation page |

## Level 3 Delegated Agent Access (`POST /mcp`)

- **Body size cap:** 64 KiB (`413 payload_too_large`).
- **Default disabled:** When `delegated_agents_enabled` is `false`, `POST /mcp` returns `403 delegated_agents_disabled`.
- **Auth when enabled:** Missing or invalid Bearer API key returns `401 unauthorized` with `WWW-Authenticate`.
- **Rate limit:** Monotonic sliding-window limiter (max 4096 keys) returns `429 rate_limited` with `Retry-After`.
- **Audit trail:** Every authenticated non-`ping`, non-`429` call records `timestamp`, `token_id`, `token_name`, `method`, `path_or_tool`, `outcome`, and `status_code` (bounded to 500 entries). JSON-RPC `ping` increments an unattributed in-memory `ping_count` so pings never evict tool audit records. Rejected probes increment bounded in-memory `rejected_summary` counters with zero disk churn.
- **Local stdio:** `twb mcp --data <folder> --api-key <key>` continues to expose the 61 tools locally over stdin/stdout.

## Human-Only Admin Policy Routes

These routes require a signed-in **human administrator browser session** (`Need::admin()` + explicit `via_key` rejection returning `403 human_only_gate`):

| Method & Path | Purpose |
| :--- | :--- |
| `GET /api/v1/agent-access/policy` | Read effective policy, `Content-Signal`, `ping_count`, `rejected_summary`, and env overrides |
| `PATCH /api/v1/agent-access/policy` | Atomically update toggles and/or `rate_limit_per_minute` |
| `GET /api/v1/agent-access/audit` | Read bounded persisted audit entries plus in-memory counters |

Delegated API keys can **never** toggle `delegated_agents_enabled`, widen their own rate limit, or alter agent policy.

## Non-Mutating Diagnostic CLI (`twb doctor --json`)

```bash
twb doctor --data ./data --json
```

Read-only check of listen address, data directory, SQLite readability (read-only open if present), and `agent-access.json` validity. Never creates directories or files; exits `0` when all checks pass and `1` otherwise.

## Verification

```bash
python tools/forkcommons-agent-check/agent_check.py verify-manifest install-manifest.json
python tools/forkcommons-agent-check/agent_check.py verify-live http://127.0.0.1:8088 --require-level 3 --public-openapi-path /api/public/openapi.json --check-unauth-mcp-path /mcp --allow-disabled-mcp
```
