# Changelog

All notable changes to **Time Will Bill** are documented in this file.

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
