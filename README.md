# Time Will Bill

Self-hosted, open-source time tracking and billing built by **Fork Commons** as a free, private alternative to Harvest.

- **No subscriptions, no lock-in, no telemetry, no supporter nags.**
- **One program, one SQLite database file.** Runs on Windows, Apple Silicon macOS, and Linux — no Docker or separate database server required.
- **Exact money math.** Every price, tax, discount, and total is calculated in integer units (`Dec4`), never floating point.
- **Full client suite.** Web app (built into the server), Chrome/Edge & Firefox browser extension (`extension/`), and Tauri v2 desktop tray timer (`desktop/`).
- **GPL-3.0 licensed.**

> Branch note: **`rebuild`** is the current default branch (Rust + TypeScript + SQLite). Branch `main` keeps the earlier Python version strictly as historical reference.

---

## Documentation

- **[User Manual & Architecture Guide](docs/USER-MANUAL.md)** — Part 1 for everyday (non-technical) users, Part 2 for technical admins & self-hosting, Part 3 architecture with Mermaid diagrams.
- **[Architecture Contract](ARCHITECTURE.md)** — module boundaries, single-writer rules, security model, and API conventions.
- **[Money Rules](MONEY.md)** — exact rounding, tax, currency decimal, and invoice calculation rules.
- **[Packaging Guide](packaging/README.md)** — installers and test scripts for Windows, Apple Silicon macOS, and Linux.

---

## Supported Platforms

| Component | Platform | Packaging / Location |
|---|---|---|
| Server + Web App (`twb`) | Windows (x64) | Signed Inno Setup installer (personal or office service mode) |
| Server + Web App (`twb`) | macOS (Apple Silicon `arm64`) | Signed, notarized, stapled `.pkg` with LaunchAgent |
| Server + Web App (`twb`) | Linux (`amd64` / `arm64`) | `.deb`, `.rpm`, and `.tar.gz` with hardened `systemd` unit |
| Browser Extension | Chrome, Edge, Firefox (MV3) | `extension/` (`TimeWillBill-extension-{chrome,firefox}.zip`) |
| Desktop Tray Timer | Windows (x64) / macOS (`arm64`) | `desktop/` (Tauri v2 + native OS idle detection) |
| Mobile App | Planned for **v1.1** | Deferred (offline sync & app store onboarding) |

---

## What It Does

- **Track time:** one-click timer (web, browser toolbar, desktop tray), day & week timesheets, calendar view, copy yesterday/last week, tags, required notes, account-level rounding, and server-authoritative idle detection ("Still working?").
- **Prices, costs & expenses:** hourly, fixed-fee, monthly retainer, and milestone billing; rates by person, task, project, client rate card, or dated override; rate snapshots on entries; internal cost rates; expenses, mileage, and receipt uploads.
- **Bills & payments:** invoices from unbilled time/expenses (grouped by task, person, project, or detailed), free-form and multi-project bills, recurring invoices, quotes, credit notes, discounts, two taxes (including compound and per-line rates), multi-currency, legal entities, custom PDF designs, compiled receipt PDFs, approval workflows, email reminders, public payment links, Stripe/PayPal/Mollie online payments, and Peppol e-invoicing.
- **Reports & planning:** time, uninvoiced, budget, profitability, receivables aging, utilization, capacity, and custom saved reports; CSV/Excel/PDF exports; Harvest migration importer; time off policies, accrual, carryover, holiday calendars, and team forecast planning.
- **Control & security:** custom roles with hidden prices/costs, full audit log, backups & restore, two-factor authentication (TOTP), SSO (OIDC, SAML, LDAP), REST API with scoped `tt_` tokens, webhooks, and an MCP server.
- **Integrations:** Google Calendar, Outlook, CalDAV, QuickBooks Online, Xero, Slack, Jira, Asana, Trello, Linear, GitLab, and Zapier (tested locally against synthetic stand-ins built from official docs; no live Zapier account required).

---

## Quick Start (From Source)

Prerequisites: Rust (stable, edition 2024), Node.js 24+, Python 3.10+.

```bash
# 1. Build the React/TypeScript web UI (embedded into the server binary)
npm --prefix web ci
npm --prefix web run build

# 2. Build and start the server
cargo build --release -p twb-server
./target/release/twb --data ./data --listen 127.0.0.1 --port 8088
```

On first launch, Time Will Bill opens the first-time setup page (or prints a one-time setup link via `twb setup-link --data ./data`) so you can create the first administrator account.

### Run the Checks

```bash
cargo fmt --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace

npm --prefix web run check
npm --prefix extension run test
npm --prefix desktop run test

python tools/check_tables.py
python tools/check_parity.py
python tools/compare/compare.py
```

---

## Tech Stack

| Layer | Technology |
|---|---|
| Server core | Rust (`axum`, `tokio`, `rusqlite`) |
| Web UI | TypeScript + React (bundled into the server binary) |
| Database | SQLite (single file, WAL mode, `0600` permissions on Unix) |
| PDFs | Built-in Rust PDF renderer |
| Browser extension | TypeScript, Manifest V3 (Chrome/Edge & Firefox) |
| Desktop app | Tauri v2 (Rust host + React/TypeScript, native OS idle detection) |

---

## License

[GPL-3.0-only](LICENSE). Time Will Bill reproduces the feature set of TimeTracker (GPL-3.0) with a clean Rust + TypeScript + SQLite architecture.
