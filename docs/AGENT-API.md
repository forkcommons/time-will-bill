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
| MCP rate limit (per token/min, per IP/min, or stdio) | `60` (`1..=600`) | `TWB_AGENT_RATE_LIMIT_PER_MINUTE` | Clamps to `min(persisted, 60)` (never widens a stricter limit) |

Policy and recent audit entries persist atomically to `<data_dir>/agent-access.json` with Unix `0600` permissions at creation time (and parent-directory sync on Unix). Corrupt, symlinked, over-limit (`> 500` audit entries), or missing-field files fail closed (all toggles `false`) and are quarantined once per content hash to `<data_dir>/agent-access.json.corrupt.<hash12>`. If quarantine backup fails, mutating overwrites are refused.

## Level 0–2 Public Discovery Endpoints

All five public discovery endpoints share per-IP sliding-window rate limiting (`429 rate_limited` with `Retry-After`) and support `GET` and `HEAD`.

> **Release note (`v0.1.1` vs `rebuild`):** Tagged release `v0.1.1` ships `/api/v1/health` only (no `/health` or `twb doctor`). Accordingly, `install-manifest.json` lists `health_endpoints: ["/api/v1/health"]` and `doctor_command: null`. The endpoints and `twb doctor --json` below are implemented on unreleased `rebuild`.

| Method & Path | Purpose |
| :--- | :--- |
| `GET/HEAD /health` | Unauthenticated JSON liveness probe (`status`, `product`, `version`) |
| `GET/HEAD /api/v1/health` | Existing health check including `failed_events` count |
| `GET/HEAD /robots.txt` | Crawler rules + `Content-Signal` directive matching live policy |
| `GET/HEAD /llms.txt` | Plain-Markdown overview of public endpoints, MCP, and human-only gates |
| `GET/HEAD /api/public/info` | Structured JSON policy and endpoint summary (`403` when public access is OFF) |
| `GET/HEAD /api/public/openapi.json` | Filtered OpenAPI 3.1 schema containing **only** `/health`, `/api/public/info`, and `/api/public/openapi.json` |
| `GET /api/docs/` | Existing offline REST API documentation page |

## Level 3 Delegated Agent Access (`POST /mcp`, `twb mcp`, and `/api/v1/*` API Keys)

- **Body size cap:** 64 KiB enforced at router level via `.body_limit(65536)` and inside the handler (`413 payload_too_large`).
- **Pre-setup behavior:** Before the first administrator account is created, `twb-core` middleware rejects `POST /mcp` with `401 setup_required` (without `WWW-Authenticate`).
- **Default disabled (after setup):** When `delegated_agents_enabled` is `false`, both `POST /mcp` and `twb mcp` stdio reject requests (`403 delegated_agents_disabled` on HTTP; exit error / JSON-RPC `-32001` on stdio).
- **Single message only:** JSON-RPC batch arrays are rejected (`400` / JSON-RPC `-32600`) so every tool call is individually rate-limited and audited.
- **Auth when enabled:** Missing or invalid Bearer API key returns `401 unauthorized` with `WWW-Authenticate`.
- **Rate limit:** Monotonic LRU-bounded sliding-window limiter (max 4096 keys) returns `429 rate_limited` with `Retry-After` (JSON-RPC `-32002` on stdio).
- **Audit trail:** Every allowed/handler-handled authenticated non-`ping`, non-`429` call on `POST /mcp`, `twb mcp` stdio (`method: "STDIO"`), and `/api/v1/*` API-key routes records `timestamp`, `token_id`, `token_name`, `method`, `path_or_tool` (tool names allowlisted against the 61-tool catalog; other labels ASCII-sanitized and capped at 128 chars), `outcome`, and `status_code` (bounded to 500 entries). Cross-process policy and audit writes synchronize via a file lock so `twb mcp` always re-reads disk policy and can never revert an operator's OFF switch. JSON-RPC `ping` increments an unattributed in-memory `ping_count` so pings never evict tool audit records. Pre-handler rejected probes (including `403 forbidden` API-key rejections) increment bounded in-memory `rejected_summary` counters with zero disk churn.

## Human-Only Admin Gates

The following routes require a signed-in **human administrator browser session**. Bearer API keys are rejected at `twb-core` middleware with HTTP `403` and JSON `code: "forbidden"` (`"API keys cannot be used here."`; `/api/v1/agent-access/*` also keeps a handler-level `human_only_gate` check as defense-in-depth):

| Area | Routes |
| :--- | :--- |
| Agent Access controls | `GET/PATCH /api/v1/agent-access/policy`, `GET /api/v1/agent-access/audit` |
| API token administration | All `/api/v1/api-tokens*` routes |
| OAuth application mutations | `POST /api/v1/oauth/applications`, `POST /api/v1/oauth/applications/{id}/rotate`, `DELETE /api/v1/oauth/applications/{id}` |
| User & role mutations | `POST/PUT/DELETE /api/v1/users*` (incl. `archive`, `restore`, `erase`, `me/erase`, `invite`, `PUT .../roles`), `POST/PUT/DELETE /api/v1/roles*` (except user-scoped `POST/DELETE /api/v1/users/me/favorites/projects`, which take `write:projects`) |

Delegated API keys can **never** toggle `delegated_agents_enabled`, widen their own rate limit, mint new API tokens, register OAuth apps, or create/elevate user accounts or roles. Scoped API keys may continue calling read/business `/api/v1/*` routes allowed by their granted scopes (for example `GET /api/v1/users` with `admin:all` or time/expense/invoice routes).

## Non-Mutating Diagnostic CLI (`twb doctor --json`)

```bash
twb doctor --data ./data --json
```

Read-only check of listen port, data directory, SQLite readability (opened with URI `mode=ro&immutable=1` so no `-wal`/`-shm` sidecar files are created), and `agent-access.json` validity. Never creates directories or files; exits `0` when all checks pass and `1` otherwise.

## Verification

`agent_check.py` lives in [`forkcommons/.github`](https://github.com/forkcommons/.github/tree/main/tools/forkcommons-agent-check) (not inside this repository):

```bash
python <path-to-forkcommons-.github>/tools/forkcommons-agent-check/agent_check.py verify-manifest install-manifest.json
python <path-to-forkcommons-.github>/tools/forkcommons-agent-check/agent_check.py verify-live http://127.0.0.1:8088 --require-level 3 --public-openapi-path /api/public/openapi.json --check-unauth-mcp-path /mcp --allow-disabled-mcp
```
