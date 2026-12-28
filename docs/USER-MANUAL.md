# Time Will Bill — User Manual & Architecture Guide

Welcome to **Time Will Bill**, a self-hosted, open-source time tracking and billing system built by **Fork Commons** (GPL-3.0).

This manual has three parts:
1. **[Part 1: For Non-Technical Users](#part-1-for-non-technical-users)** — everyday tasks in plain language.
2. **[Part 2: For Technical Users & Self-Hosting Admins](#part-2-for-technical-users--self-hosting-admins)** — installation, HTTPS, CLI, backups, API, integrations, and building from source.
3. **[Part 3: Architecture & Diagrams](#part-3-architecture--diagrams)** — how the system fits together, with Mermaid diagrams.

---

## Part 1: For Non-Technical Users

### 1. First-Time Setup

When you open Time Will Bill for the first time, it asks for a few basics:
- Your **office name**
- Your **currency** (for example, `USD` or `EUR`) and **time zone**
- Your **administrator username and password** (at least 8 characters)

If you opened Time Will Bill using the installer on your own computer, the setup page opens automatically in your browser. On a shared office server, your admin gives you the one-time setup link. Once set up, you sign in normally.

Time Will Bill does **not** collect usage statistics, show donation popups, or lock any features behind a paid key.

### 2. Tracking Time

You can track time in three ways:
- **Live timer:** Pick a client, project, and (optionally) task, add a short note, and click **Start**. The running time also shows in your browser tab title so you never forget it. Use **Pause**, **Resume**, or **Stop** anytime.
- **Day & week timesheets:** Enter hours directly for today or fill in the whole weekly grid at once. Use **Copy yesterday** or **Copy last week** to repeat routine work in one click.
- **Calendar view:** See your logged time, meetings, tasks, holidays, and approved leave on one calendar.

#### "Still working?" Idle Check
If you step away while a timer is running, Time Will Bill asks **Still working?**:
- **Yes, keep working** keeps the timer going.
- **No, stop timer** stops it cleanly.
- If you do not answer, the server follows your office rule (flagging the entry for review or crediting time up to your last activity). It keeps your timer in sync across the web app, browser extension, and desktop app so answering in one place clears the prompt everywhere.

#### Smart Defaults & Rounding
- **Billable flag:** Each task can default to billable or non-billable.
- **Required notes:** Admins can require a note (or a minimum length) before an entry saves.
- **Time rounding:** Account-level rounding (such as nearest 6 or 15 minutes) is applied consistently everywhere.
- **Favourites & tags:** Star frequent projects for quick start and add tags to filter reports later.

### 3. Clients, Projects & Budgets

- **Clients & contacts:** Store billing details, addresses, payment terms, and multiple contacts per client. Archive old clients instead of deleting them so history stays intact.
- **Project types:** Choose **Hourly (time & materials)**, **Fixed fee** (one-time, monthly, or split into billable milestones), or **Non-billable / internal**.
- **Team access:** Assign specific people to a project so only assigned staff can log time against it.
- **Duplicate a project:** Copy a project along with its tasks, rates, and budgets (without copying old hours).
- **Budgets & retainers:** Track budgets by hours, money, person, or task with optional monthly reset and email alerts. Set up prepaid retainer hours that draw down automatically as bills are issued.

### 4. Expenses & Receipts

- Log expenses against any project with a category (including unit-priced categories like mileage per mile or nights at a hotel).
- Upload receipt images or PDFs directly to an expense.
- Managers can approve, reject, or mark expenses as reimbursed.
- Billable expenses can be added to an invoice, and receipt images can be compiled straight into the invoice PDF.

### 5. Quotes, Invoices & Payments

- **Quotes / Estimates:** Draft and send quotes; accepting a quote can create the project automatically.
- **Creating bills:** Generate an invoice directly from unbilled hours and expenses (grouped by task, person, project, or detailed line items), create a free-form invoice with no project, or combine several projects on one bill.
- **Editing & locks:** Draft invoices mark hours and expenses as billed. Cancelling or deleting a draft releases those entries so they can be billed again.
- **Taxes & discounts:** Apply line-level or invoice-level discounts, multi-currency rates, and up to two taxes (simple or compound, with decimal precision down to thousandths of a percent).
- **PDFs & sending:** Customize your invoice look (colors, logo, layout, legal entity), download a PDF, or email it directly with message history and automatic overdue reminders.
- **Getting paid:** Record partial or full payments, issue credit notes or write-offs, share a private client link to view/pay a bill, or enable Stripe, PayPal, or Mollie online payments.

### 6. Time Off, Approvals & Planning

- **Weekly approvals:** Staff submit timesheets for the week; managers approve or reject them. Closed periods lock past entries against accidental edits.
- **Time off:** Configure leave types with monthly accrual and carryover rules, import public holiday calendars by country, submit requests, and view leave balances.
- **Team planning:** Plan who is working on what by week, add open placeholder roles and milestones, and spot overloaded team members with the capacity heatmap.

### 7. Browser Extension (Chrome, Edge & Firefox)

The Time Will Bill browser extension puts a live timer right in your toolbar:
1. Open the extension **Settings** page.
2. Enter your server address (for example, `http://127.0.0.1:8088` or `https://time.yourcompany.com`).
3. Sign in with your username and password (including 2FA code if enabled), **or** paste an API token starting with `tt_`.
4. Use the popup to search or create clients, projects, and tasks, start/pause/resume/stop timers, and optionally suggest a project from the active tab's URL.

### 8. Desktop Tray App (Windows & Apple Silicon macOS)

The desktop app sits quietly in your system tray/menu bar:
- **Tray menu:** Show Timer, Start Timer, Pause Timer, Resume Timer, Stop Timer, Quit.
- **Global shortcuts:**
  - `Ctrl+Shift+T` (`Cmd+Shift+T` on Mac): toggle the timer.
  - `Ctrl+Shift+.` (`Cmd+Shift+.` on Mac): show/focus the window.
- **Idle detection:** Reads your computer's native idle time to know when you are active, while keeping all "Still working?" decisions synchronized through your server.
- **Secure storage:** Your sign-in token is saved in your computer's OS keychain / Windows Credential Manager, never in plaintext.

### 9. Protecting Your Data (Backups)

Your office administrator can create and download full backup archives from **Backups** in the web interface. Each backup contains your database, settings, and uploaded receipts/files. Keep backups in a safe second location.

---

## Part 2: For Technical Users & Self-Hosting Admins

### 1. Installing the Server

#### Windows (x64)
- Installer: `TimeWillBill-<version>-windows-x64-setup.exe` (Authenticode-signed).
- Supports two modes:
  - **Personal mode:** installs per user under `%LOCALAPPDATA%\Programs\Time Will Bill\twb.exe`, stores data in `%LOCALAPPDATA%\Time Will Bill\data`, and binds to `127.0.0.1:8088`.
  - **Office service mode:** installs as a Windows Service (`TimeWillBill`) via `twb-service.exe`.
- Desktop tray installer: `TimeWillBill-Desktop-<version>-windows-x64-setup.exe` (Authenticode-signed; checks for Microsoft Edge WebView2 Runtime).

#### macOS (Apple Silicon `arm64` only)
- Installer: `TimeWillBill-<version>-macos-arm64.pkg` (Developer ID signed, Apple notarized, and stapled).
- Intel Macs are not built or supported.
- Installs `/Applications/Time Will Bill.app` and LaunchAgent `/Library/LaunchAgents/org.forkcommons.timewillbill.plist`.
- Default data directory: `~/Library/Application Support/Time Will Bill`.
- To uninstall (keeps your data): `sudo bash packaging/macos/uninstall.sh`.

#### Linux (`amd64` / `arm64`)
- Packages: `.deb`, `.rpm`, and `.tar.gz` (with `install.sh`).
- Runs as a dedicated unprivileged `twb` user under a hardened `systemd` unit (`twb.service`) with `NoNewPrivileges=true`, `ProtectSystem=strict`, `PrivateTmp=true`, and `UMask=0077`.
- Data directory: `/var/lib/twb` (verified `0600` file permissions on `twb.db`, `secret.key`, and backup archives).
- Helper CLI: `twb-configure --help` for reverse-proxy / Cloudflare Tunnel configuration.

### 2. Command-Line Reference

```text
twb [options]
twb setup-link [--data <folder>] [--user <name>] [--base <url>]
twb backup [--data <folder>] [--to <file>]
twb restore [--data <folder>] <backup.zip> [--secret-key <file>] [--without-key]
twb mcp [--data <folder>] [--api-key <key>]
```

| Flag / Environment Variable | Default | Purpose |
|---|---|---|
| `--data <folder>` / `TWB_DATA` | OS app data dir | Folder holding `twb.db`, `secret.key`, `logs/`, `backups/`, and uploads |
| `--listen <addr>` / `TWB_LISTEN` | `127.0.0.1` | Bind address (`0.0.0.0` only when behind a firewall/proxy) |
| `--port <num>` / `TWB_PORT` | `8088` | HTTP listen port |
| `--trusted-proxy <cidr>` | none | Reverse proxy IP/CIDR (repeatable) for forwarded client IPs |
| `--no-browser` | off | Do not auto-open a browser on startup |
| `--describe` | off | Print JSON manifest of routes, tables, settings, jobs, events, and permissions |
| `--to <file>` / `-o <file>` | auto path | Copy backup archive to an extra path |
| `--user <name>` | first active admin | For `setup-link`: choose which administrator receives the recovery link |
| `--base <url>` | `http://127.0.0.1:8088` | For `setup-link`: public base URL embedded in the recovery link |
| `--secret-key <file>` | data dir key | Supply old `secret.key` when restoring onto a new server |
| `--without-key` | off | Restore without old `secret.key` (prints recovery code for 2FA & list of secrets to re-enter) |
| `--api-key <key>` / `TWB_API_TOKEN` | none | API key (`tt_...`) for stdio MCP server mode |
| `--version` / `-V` | — | Print version and exit |
| `--help` / `-h` | — | Print CLI help and exit |

### 3. Security Model & Secrets

- **Network exposure:** Binds to `127.0.0.1` by default. For multi-user office access, run behind a TLS-terminating reverse proxy (Caddy, Nginx, Traefik) or Cloudflare Tunnel and pass `--trusted-proxy`.
- **Encryption at rest:** Service secrets stored in SQLite (OAuth tokens, SMTP credentials, payment keys) are encrypted using `secret.key` in the data directory. Always back up `secret.key` separately from database archives.
- **File permissions:** On Unix, `twb` sets `umask 0077` so `twb.db`, `secret.key`, logs, and backups are mode `0600` (owner read/write only).
- **Authentication:**
  - Browser sessions use HTTP-only cookies plus a required `X-TWB` header on state-changing requests (CSRF protection).
  - API clients (extension, desktop, scripts, MCP) use `Authorization: Bearer tt_...` scoped API tokens (hashes only are stored in SQLite).
  - Local passwords are hashed with Argon2id.
  - Supports TOTP two-factor authentication (with admin enforcement option), OIDC, SAML (SHA-256+ signatures; SHA-1 refused), and LDAP.
  - If an office locks itself out of external SSO, run `twb setup-link --data <folder>` locally on the server to print a 15-minute, single-use recovery link for an active administrator.
- **Role-based price & cost hiding:** Every `/api/v1/*` JSON reply and every CSV/Excel/PDF export passes through a core filter. Users without `see_prices` or `see_costs` receive `null` instead of monetary figures, and sending `null` back on updates preserves the stored values.
- **SSRF protection:** Outbound HTTP calls go through `core::http`, which blocks private/loopback IP ranges by default unless explicitly enabled in settings.

### 4. REST API, Webhooks & MCP Server

- **Interactive docs & OpenAPI:** `/api/docs/` and `/api/openapi.json` (served locally with zero external requests).
- **Base path:** `/api/v1/` (consistent JSON errors: `{"error": "...", "code": "...", "fields": {...}}`).
- **Pagination:** `page`, `per_page` (max `100`), `sort`, `q`.
- **Idempotency:** `POST /api/v1/time-entries` supports the `Idempotency-Key` header.
- **Webhooks:** Configure signed outgoing webhooks with delivery history and automatic retry/backoff.
- **MCP Server:** Available over HTTP (`POST /mcp` with Bearer token) or over stdio (`twb mcp --data <folder> --api-key tt_...`), exposing 61 tools with preview/confirm safety for writes.

### 5. Integrations & Synthetic Testing

- **Built-in integrations:** Google Calendar, Outlook / Microsoft Graph, CalDAV, QuickBooks Online, Xero, Slack, Jira, Asana, Trello, Linear, GitLab, Stripe, PayPal, Mollie, Peppol e-invoicing (AS4 & bridge providers), and Harvest CSV/API import.
- **Zapier (`tools/zapier/`):** Four REST hook triggers (`new_bill`, `bill_paid`, `new_client`, `new_hours`) and three actions (create hours, client, task). Time Will Bill does **not** use a live Zapier account; the integration is permanently verified against a synthetic stand-in built from Zapier's documented REST hook contract (`tools/services/zapier/`):
  ```bash
  cargo test -p twb-links zapier
  ```
- **Offline stand-ins:** All external service integrations are tested locally against documented stand-in servers under `tools/services/<service>/` with synthetic data.

### 6. Building & Verifying From Source

```bash
# Web screens
npm --prefix web ci && npm --prefix web run build && npm --prefix web run check

# Server workspace
cargo fmt --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace

# Browser extension (Chrome/Edge + Firefox MV3 zips)
npm --prefix extension ci
npm --prefix extension run typecheck
npm --prefix extension run lint
npm --prefix extension run test
npm --prefix extension run build -- --zip

# Tauri v2 desktop app (standalone Cargo package)
npm --prefix desktop ci
npm --prefix desktop run typecheck
npm --prefix desktop run lint
npm --prefix desktop run test
npm --prefix desktop run build   # builds React frontend into desktop/dist/
cargo test --manifest-path desktop/src-tauri/Cargo.toml
cargo build --release --manifest-path desktop/src-tauri/Cargo.toml

# Parity, table-ownership, and money comparison checks
python tools/check_tables.py
python tools/check_parity.py
python tools/compare/compare.py
```

---

## Part 3: Architecture & Diagrams

Time Will Bill is a **modular monolith**: one Rust executable (`twb`) embeds the compiled React + TypeScript web UI and manages a single SQLite database in WAL mode. It ships with two companion clients: a Manifest V3 browser extension and a Tauri v2 desktop tray app (kept as its own Cargo package so headless Linux server builds never require GTK or WebKitGTK).

### 1. System Context

```mermaid
flowchart TD
    Web["Web Browser (React + TypeScript SPA)"]
    Ext["Browser Extension (Chrome / Edge / Firefox MV3)"]
    Desk["Desktop App (Tauri v2: React UI + Rust IPC Proxy)"]
    ExtSvc["External Services / Stand-Ins (SSO, Calendars, Payments, Peppol, Zapier)"]

    subgraph Host["Single Self-Hosted Binary (twb)"]
        API["Axum HTTP API (/api/v1/*) + Static Web UI + MCP (/mcp)"]
        Core["twb-core (Auth, Permissions, Price Filter, Events, Jobs, Seal, HTTP)"]
        Areas["65 Domain Area Crates (crates/areas/*)"]
        PDF["twb-pdf (Built-in Invoice & Report PDFs)"]
    end

    DB[("SQLite DB (twb.db, WAL, mode 0600)")]
    Key["secret.key (mode 0600) & Uploads"]
    Bak[("Backup Archives (.zip, mode 0600)")]

    Web -->|"Cookie + X-TWB header"| API
    Ext -->|"Bearer tt_ token"| API
    Desk -->|"Rust reqwest proxy (Bearer tt_, no CORS)"| API
    API --> Core
    Core --> Areas
    Areas --> PDF
    Areas --> DB
    Core --> Key
    Areas --> Bak
    Core -->|"Outbound via core::http (SSRF guarded)"| ExtSvc
```

### 2. Seven-Layer Area & Single-Writer Architecture

To prevent circular dependencies and keep data ownership strict, every domain crate sits on one of seven layers (`ARCHITECTURE.md`). An area may **read** any table, but may **write only its own tables** (enforced automatically by `tools/check_tables.py`). Cross-area writes go through public crate functions, transactional hooks (`Area::on_in_tx` / `Tx::in_tx`), or post-commit events (`tx.event`).

```mermaid
flowchart TD
    L1["Layer 1: settings, users, taxes, prices, approvals, entities, filters, notes, languages"]
    L2["Layer 2: clients, projects, tasks, webhooks, apikeys, timeoff"]
    L3["Layer 3: time, expenses, budgets, stock, workday, hourtemplates, projecttemplates, repeattasks, kanban, gantt, issues, planning"]
    L4["Layer 4: mileage, timerules, calendar, bills, design"]
    L5["Layer 5: quotes, credits, payments, repeatbills, einvoice, bank, crm, goals, belgium"]
    L6["Layer 6: portal, reports, exchange, harvest, calsync, links, chat, kiosk, sso, frame"]
    L7["Layer 7: onlinepay, reminders, dashboard, ownreports, timedreports, salesreports, leaderboard, ai, workflows, mcp, search, activity, backup, monitoring"]
    CORE["twb-core: Dec4 exact integer money, Instant/UTC, SQLite pool, tx.log, tx.event"]

    L7 --> L6
    L6 --> L5
    L5 --> L4
    L4 --> L3
    L3 --> L2
    L2 --> L1
    L1 --> CORE
```

*Exception:* `prices` alone updates `billable_rate`, `cost_rate`, and `billable` on `time_entries` inside the same database transaction as the rate change so saved prices never drift.

### 3. Auth, Permissions & Role-Based Price/Cost Filtering

```mermaid
sequenceDiagram
    participant C as Client (Web, Extension, Desktop)
    participant S as twb-server (Axum Router)
    participant A as Auth & Scope Guard
    participant H as Area Handler + SQLite
    participant F as Core Price/Cost Filter

    C->>S: HTTP Request (/api/v1/*)
    S->>A: Check cookie (+ X-TWB) or Bearer tt_ token
    alt Invalid or missing credentials
        A-->>C: 401 Unauthorized
    else Authenticated
        A->>A: Verify route Need::perm(...) & user.scope()
        alt Missing permission
            A-->>C: 403 Forbidden
        else Allowed
            A->>H: Execute handler (hidden rows return 404)
            H-->>F: JSON reply or export columns
            F->>F: Replace money keys with null if lacking see_prices / see_costs
            F-->>C: Filtered JSON / CSV / Excel / PDF response
        end
    end
```

### 4. Server-Authoritative Idle Timer Sync

All clients share one idle check token (`idle_notified_at`) owned by `twb-server`. Clients never stop a timer locally and never heartbeat while paused or flagged for review.

```mermaid
sequenceDiagram
    participant OS as OS / Browser Idle Monitor
    participant Client as Web / Extension / Tauri Desktop
    participant Server as twb-server (/api/v1/timer/*)
    participant Sweep as Server Job (check_idle_timers)

    loop Active working poll
        Client->>OS: Read idle seconds
        alt OS active (under 60s) and not paused or flagged
            Client->>Server: POST /api/v1/timer/heartbeat
            Server-->>Client: 204 No Content
        else OS idle or paused
            Client->>Client: Suppress heartbeat
        end
    end

    Sweep->>Server: No heartbeat past idle_timeout_minutes
    Server->>Server: Arm idle_notified + idle_notified_at token
    Client->>Server: GET /api/v1/timer/status
    Server-->>Client: idle_notified=true, idle_notified_at=token
    Client->>Client: Show Still working? prompt
    Client->>Server: POST /api/v1/timer/idle-response (answer, notified_at)
    Note over Server: First answer from any device wins; stale tokens ignored
    Server-->>Client: Updated timer state (resolved everywhere)
```

### 5. Cross-Platform Build, Packaging & Signing Pipeline

```mermaid
flowchart LR
    Src["Source Tag (forkcommons/time-will-bill)"]
    WebBuild["Build Web UI (npm run build -> web/dist)"]

    WinSrv["Windows x64 Server Setup (Inno Setup)"]
    WinDesk["Windows x64 Tauri Desktop Setup (Inno Setup)"]
    AzSign["Azure Code Signing (Authenticode + Timestamp)"]

    MacBuild["Apple Silicon macOS arm64 (.pkg via macos-15)"]
    MacSign["Developer ID Sign + Apple Notarize + Staple"]

    LinBuild["Linux amd64 / arm64 (.deb, .rpm, .tar.gz via nfpm)"]
    ExtBuild["MV3 Browser Extension (Chrome/Edge & Firefox .zip)"]

    Src --> WebBuild
    WebBuild --> WinSrv --> AzSign
    Src --> WinDesk --> AzSign
    WebBuild --> MacBuild --> MacSign
    WebBuild --> LinBuild
    Src --> ExtBuild
```

*Intel macOS (`x86_64-apple-darwin`) is intentionally excluded; Time Will Bill targets Apple Silicon (`arm64`) on macOS.*
