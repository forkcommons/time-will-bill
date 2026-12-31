# Changelog

All notable changes to **Time Will Bill** are documented in this file.

## Unreleased

### Breaking Change (Upgrade Notice)
- **Delegated MCP access (`POST /mcp` and `twb mcp` stdio) now defaults to OFF.** Existing MCP clients will receive `403 delegated_agents_disabled` (HTTP) or an error exit / JSON-RPC `-32001` (stdio) after upgrading until an administrator flips **Delegated MCP agent access** on in **Admin → AI Helper Tools (MCP)** or sets `TWB_DELEGATED_AGENTS_ENABLED=true`.
- **JSON-RPC batch arrays are no longer accepted** on `POST /mcp` or `twb mcp` stdio (`400` / `-32600`); send one JSON-RPC object per request.
- **Human-only admin lock:** API tokens (`admin:all`) can no longer manage `/api/v1/api-tokens*` or mutate OAuth apps, users, or roles (`/api/v1/oauth/applications*` writes, `/api/v1/users*` writes, `/api/v1/roles*` writes).

### Added
- **Agent-Ready Standard v1.0 (Level 3 on unreleased `rebuild`; `v0.1.1` release assets are Level 1):**
  - Added root `install-manifest.json` pinned to verified `v0.1.1` downloads and `SHA256SUMS` (`agent_readiness_level: 1`, `unreleased_main_level: 3`, `health_endpoints: ["/api/v1/health"]`, `doctor_command: null`), validated via SHA-pinned `.github/workflows/agent-manifest.yml`.
  - Added fail-closed atomic sidecar store `crates/core/src/agent_access.rs` (`<data_dir>/agent-access.json`, Unix `0600` + dir sync, content-hash-deduplicated corrupt quarantine refusing overwrite on backup failure, `public_agents_enabled=true`, `ai_training_allowed=false`, `delegated_agents_enabled=false`, bounded 500-entry audit trail, unattributed `ping_count`, bounded in-memory `rejected_summary`, LRU-bounded monotonic 4096-key rate limiter).
  - Added rate-limited public discovery endpoints (`GET`/`HEAD`): `/health` (preserving `/api/v1/health`), `/robots.txt` (`Content-Signal`), `/llms.txt`, `/api/public/info`, and filtered `/api/public/openapi.json` (zero `/api/v1/*` leakage; preserves `/api/openapi.json`).
  - Integrated policy, router-level 64 KiB `.body_limit`, object-only validation, `401` `WWW-Authenticate`, rate limiting (`429` + `Retry-After`), `ping` isolation, and sanitized audit logging into `POST /mcp`, `twb mcp` stdio, and `/api/v1/*` API-key routes.
  - Added hard human-only admin policy routes (`GET/PATCH /api/v1/agent-access/policy`, `GET /api/v1/agent-access/audit`) rejecting Bearer API keys with `403 forbidden` (`twb-core` middleware; handler-level `human_only_gate` defense-in-depth).
  - Added non-mutating `twb doctor --json` CLI check (read-only immutable SQLite URI open; zero `-wal`/`-shm` files created).
  - Added **Agent Access Controls** and **Recent Agent Audit Log** (admin-gated, env-override aware, refreshable) to **AI Helper Tools (MCP)** (`web/src/areas/mcp/List.tsx`).
  - Added `docs/AGENT-API.md` and updated `README.md`, `ARCHITECTURE.md`, `docs/USER-MANUAL.md`, `docs/index.html`, and `docs/llms.txt`.

## [0.1.1] — 2026-12-28

### Added
- **Visible version indicators across every client surface:**
  - Web app navigation rail footer badge (`v0.1.1` linking to About) and sign-in/setup footer.
  - Tauri v2 Desktop app sidebar version badge, Settings **About** card showing Desktop and connected Server versions, and versioned system tray tooltip.
  - Chrome/Edge and Firefox MV3 browser extension `v0.1.1` badge in popup and settings headers.
  - Mechanical version consistency verifier (`tools/check_versions.py`) covering Rust manifests, npm packages, installers, docs, and static site.
- **Public documentation, diagrams, and static website (`docs/`):**
  - Six bespoke architecture SVG diagrams in `docs/assets/diagrams/` paired with Mermaid source diagrams in `docs/USER-MANUAL.md`.
  - Current-version synthetic demo screenshots in `docs/assets/screenshots/`.
  - Product website under `docs/` (`index.html`, `styles.css`, `site.js`) ready for GitHub Pages.
  - Publication maturity matrix in `docs/release-status.md`.

### Changed
- Aligned all workspace crates, web/desktop/extension manifests, Inno Setup scripts, and packaging metadata cleanly at `0.1.1`.
- Expanded `docs/USER-MANUAL.md` with plain-language step-by-step guides, operator recovery runbooks, and full architecture walkthroughs.

---

## [0.1.0] — 2026-12-27

### Added
- Initial public release of the Rust + TypeScript + SQLite **Time Will Bill** rebuild on branch `rebuild`:
  - Single-binary `twb` server (`crates/server`, `crates/core`, `crates/schema`, `crates/pdf`, `crates/saml`, and 65 layered domain crates) with SQLite WAL storage and integer `Dec4` money arithmetic.
  - Embedded React 19 + TypeScript web interface.
  - Chrome/Edge and Firefox Manifest V3 browser extension (`extension/`).
  - Standalone Tauri v2 desktop tray app (`desktop/`) with native Rust HTTP proxy, OS keychain credential storage, global shortcuts, and native idle reporting.
  - Windows Azure-signed server and desktop installers, Apple Silicon (`arm64`) signed/notarized/stapled macOS `.pkg`, and hardened Linux `.deb`, `.rpm`, and `.tar.gz` packages.
  - REST API v1 (`/api/v1/*`), OpenAPI spec, signed outgoing webhooks, MCP server (HTTP + stdio), Harvest migration importer, and synthetic stand-in test suites.
