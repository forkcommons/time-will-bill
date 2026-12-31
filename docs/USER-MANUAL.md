# Time Will Bill — User Manual & Architecture Guide (v0.1.1)

Welcome to **Time Will Bill (`v0.1.1`)**, a self-hosted, open-source time tracking and billing system built by **Fork Commons** (`GPL-3.0-only`).

- **Website:** [forkcommons.github.io/time-will-bill](https://forkcommons.github.io/time-will-bill/)
- **Release Status & Scope:** [release-status.md](release-status.md)
- **Changelog:** [CHANGELOG.md](../CHANGELOG.md)
- **Downloads:** [GitHub Releases](https://github.com/forkcommons/time-will-bill/releases)

This manual has three parts:

1. **[Part 1: For Non-Technical Users](#part-1-for-non-technical-users)** — everyday workflows in plain English.
2. **[Part 2: For Technical Users & Self-Hosting Admins](#part-2-for-technical-users--self-hosting-admins)** — installation, HTTPS, CLI, security, backups, API, integrations, and building from source.
3. **[Part 3: Architecture & Pro-Level Diagrams](#part-3-architecture--pro-level-diagrams)** — system architecture, crate layers, security boundaries, idle sync, money pipeline, and release signing with both bespoke SVG figures and Mermaid source diagrams.

---

## Part 1: For Non-Technical Users

### 1. First-Time Setup

When you open Time Will Bill for the first time, it guides you through creating your office:

- **Office name** (for example, *Cedar & Finch Studio*)
- **Default currency** (such as `USD`, `EUR`, `GBP`, or `CAD`) and **time zone**
- **First administrator account** (username and password, 8+ characters)

If you installed Time Will Bill on your own Windows or Apple Silicon Mac computer, the setup page opens automatically in your browser. If an administrator set it up on a shared office server, they give you a one-time setup link or create your user account directly.

Time Will Bill has **no** license keys, **no** per-seat fees, **no** donation popups, and **no** usage tracking sent back to Fork Commons.

### 2. Tracking Your Time

![Time Will Bill live timer and daily timesheet](assets/screenshots/dashboard-timer.png)

You can log time whichever way suits your work:

- **Live timer:** Choose a client, project, and (optionally) task, enter a quick note, and press **Start**. The running elapsed clock stays visible in the top bar and your browser tab title. Use **Pause**, **Resume**, or **Stop** at any point.
- **Day & week timesheets:** Enter hours directly for today or fill in the Monday–Sunday grid at once. Click **Copy yesterday** or **Copy last week** to repeat regular project rows without retyping.
- **Calendar view:** View your logged hours alongside meetings, tasks, approved time off, and public holidays on one calendar.

![Time Will Bill weekly timesheet view](assets/screenshots/timesheet-week.png)

#### The "Still working?" Idle Check

If you leave a timer running and step away from your desk, Time Will Bill asks **Still working?**:

- Click **Yes, keep working** to keep every minute running.
- Click **No, stop timer** to stop cleanly.
- If nobody answers in time, the office rule applies automatically (flagging the entry for review or crediting up to your last active minute). Your prompt stays synced across the web app, browser extension, and desktop tray app so answering in one place clears it everywhere.

#### Smart Defaults & Time Rounding

- **Billable defaults:** Tasks can default to billable or non-billable so staff do not have to guess.
- **Required notes:** Administrators can require a note (or minimum character count) before saving.
- **Consistent rounding:** Office-wide rounding (for example, up to the nearest 6 or 15 minutes) applies across web, desktop, extension, and API entries.
- **Favourites & tags:** Star frequent projects for instant starts and attach tags for detailed reporting later.

### 3. Clients, Projects, Budgets & Retainers

- **Clients & contacts:** Store billing addresses, tax numbers, payment terms, default currencies, and multiple billing contacts per client. Archive completed clients instead of deleting them so past invoices stay intact.
- **Project billing models:**
  - **Hourly (time & materials):** Bill at project, task, person, client rate card, or dated override rates.
  - **Fixed fee:** Set one-time project fees, repeating monthly fees, or scheduled milestones.
  - **Non-billable / internal:** Track internal operations or unpaid hours without generating client bills.
- **Project access control:** Assign staff to specific projects so contractors or teammates only see the work assigned to them. Roles without price or cost permission see hours cleanly without seeing hourly billing rates or internal staff cost figures.
- **Duplicate a project:** Copy a project's tasks, assignments, rates, and budget settings into a fresh project without copying old hours.
- **Budgets & retainers:** Track project budgets in hours or money with optional monthly resets and threshold email alerts. Prepaid retainers track deposits and draw down balances automatically as bills go out.

### 4. Expenses, Mileage & Receipts

- Record project expenses with categories (including unit-rate items like mileage per mile/km or per-diem nights).
- Upload receipt images or PDF files straight onto each expense.
- Managers can approve, reject, or mark staff expenses as reimbursed.
- Include billable expenses directly on client invoices — Time Will Bill can automatically bundle the uploaded receipt files into the invoice PDF.

### 5. Quotes, Invoices & Getting Paid

![Time Will Bill invoice view with Total, Paid, Outstanding summary and billing line items](assets/screenshots/invoice-detail.png)

- **Quotes / Estimates:** Draft and send estimates to clients. Accepting a quote can spin up the matching project with one click.
- **Building invoices:** Create invoices automatically from unbilled hours, milestones, and expenses (grouped by task, person, project, or individual lines), issue free-form invoices not tied to a project, or combine several projects on a single client bill.
- **Draft safety:** Placing hours or expenses onto a draft invoice locks them from double-billing. Deleting or cancelling a draft unlocks those entries back to unbilled automatically.
- **Taxes, discounts & currencies:** Apply line-level or invoice-level discounts, multi-currency conversion, legal entity letterheads, and up to two taxes (simple or compound, down to thousandths of a percent).
- **PDFs & client links:** Customize your PDF branding (logo, colors, columns, footer notes), download a clean PDF, or email the bill directly with a private link where clients can view, download, or pay online via your Stripe, PayPal, or Mollie account.
- **Payments, credits & reminders:** Record partial payments, issue credit notes or write-offs, view receivables aging, and schedule automatic polite overdue reminders.

### 6. Reports, Approvals, Time Off & Team Planning

![Time Will Bill uninvoiced report showing filters, 22.50 uninvoiced hours, and $3,072.50 billable amount](assets/screenshots/reports-overview.png)

- **Reports:** Inspect time logs, uninvoiced balances, budget burn, project profitability, receivables aging, team utilization, and saved custom reports. Export to CSV, Excel (`.xlsx`), or PDF.
- **Weekly approvals:** Team members submit timesheets at week's end; managers approve or send back for edits. Closed periods lock approved history against accidental edits.
- **Time off & holidays:** Set up vacation/sick leave policies with monthly accrual and annual carryover, import country holiday calendars, and approve staff time-off requests.
- **Capacity planning:** Schedule people across projects week by week, map open placeholder hires and milestones, and spot over-booked staff on the capacity grid.

### 7. Moving In From Harvest

Switching from Harvest does not mean starting over:

1. Export your Harvest workspace data (or generate a read-only personal access token for the migration importer).
2. Open **Move in from Harvest** in Time Will Bill settings.
3. Preview the mapped clients, projects, tasks, people, rates, time entries, expenses, and invoices before importing into your local database.

### 8. Browser Extension (Chrome, Edge & Firefox)

The Time Will Bill browser extension (`v0.1.1`) puts a live timer right in your toolbar:

1. Open the extension **Settings** page (shows `v0.1.1` beside the title).
2. Enter your server address (for example `http://127.0.0.1:8088` or `https://time.yourcompany.com`).
3. Sign in with your username and password (including 2FA code if enabled), **or** paste an API token starting with `tt_`.
4. Optionally enable **Suggest project from active tab** so visiting a client's domain or repo highlights the matching project.
5. Start, pause, resume, or stop timers, filter clients, and create new clients, projects, or tasks inline.

### 9. Desktop Tray App (Windows & Apple Silicon macOS)

The **Time Will Bill Desktop (`v0.1.1`)** app lives in your system tray / menu bar:

- **Tray menu:** Show Timer, Start Timer, Pause Timer, Resume Timer, Stop Timer, Quit (hover tooltip displays `Time Will Bill v0.1.1` and running clock).
- **Global keyboard shortcuts:**
  - `Ctrl+Shift+T` (`Cmd+Shift+T` on Mac): toggle the active timer.
  - `Ctrl+Shift+.` (`Cmd+Shift+.` on Mac): show/focus the desktop window.
- **OS native idle awareness:** Reads keyboard/mouse idle seconds cleanly without polling in the background browser tab, and syncs every "Still working?" decision through your server.
- **Secure credential storage:** Stores your `tt_` API token in Windows Credential Manager or macOS Keychain, never in plaintext files.

### 10. Protecting Your Data (Backups)

Your administrator can download a complete **Backup** archive (`.zip`) at any time from **Settings → Backups** (or via CLI). Every backup holds your SQLite database, settings, and uploaded receipts. Keep a copy on an encrypted second drive or off-site storage, along with a copy of `secret.key`.

---

## Part 2: For Technical Users & Self-Hosting Admins

### 1. Installing & Upgrading (`v0.1.1`)

#### Windows (x64)
- **Server installer:** `TimeWillBill-0.1.1-windows-x64-setup.exe` (Azure Authenticode signed, `CN=Scott Converse`).
  - **Personal mode:** installs under `%LOCALAPPDATA%\Programs\Time Will Bill\twb.exe`, stores data in `%LOCALAPPDATA%\Time Will Bill\data`, and binds to `127.0.0.1:8088`.
  - **Office service mode:** registers the Windows Service `TimeWillBill` via `twb-service.exe`, with optional firewall prompt when binding `0.0.0.0`.
- **Desktop tray app installer:** `TimeWillBill-Desktop-0.1.1-windows-x64-setup.exe` (Azure Authenticode signed; checks for Microsoft Edge WebView2 Runtime and prompts with a download link if missing).
- **Upgrading:** Run the new `0.1.1` installer directly over `0.1.0`; user data and `twb.db` remain intact.

#### macOS (Apple Silicon `arm64` only)
- **Installer:** `TimeWillBill-0.1.1-macos-arm64.pkg` (Developer ID signed, Apple notarized, and stapled).
- Intel Macs (`x86_64`) are intentionally not built or supported.
- Installs `/Applications/Time Will Bill.app` and LaunchAgent `/Library/LaunchAgents/org.forkcommons.timewillbill.plist`.
- Default data folder: `~/Library/Application Support/Time Will Bill`.
- Uninstall cleanly without deleting data: `sudo bash packaging/macos/uninstall.sh`.

#### Linux (`amd64`)
- **Packages:** `TimeWillBill-0.1.1-linux-amd64.deb`, `TimeWillBill-0.1.1-linux-amd64.rpm`, and `TimeWillBill-0.1.1-linux-amd64.tar.gz` (with `install.sh`).
- Runs as an unprivileged system user `twb` under a hardened `systemd` unit (`twb.service`): `NoNewPrivileges=true`, `ProtectSystem=strict`, `PrivateTmp=true`, `UMask=0077`.
- Data directory: `/var/lib/twb` (`twb.db`, `secret.key`, and backup archives strictly `0600`).
- **Reverse proxy helper:** Run `sudo twb-configure --help` to configure Caddy or Cloudflare Tunnel HTTPS cleanly (or put Nginx in front and pass `--trusted-proxy` directly to `twb`).

### 2. Command-Line Reference

```text
twb [options]
twb setup-link [--data <folder>] [--user <name>] [--base <url>]
twb backup [--data <folder>] [--to <file>]
twb restore [--data <folder>] <backup.zip> [--secret-key <file>] [--without-key]
twb mcp [--data <folder>] [--api-key <key>]
twb doctor [--data <folder>] [--json]
```

| Flag / Environment Variable | Default | Purpose |
|---|---|---|
| `--data <folder>` / `TWB_DATA` | OS app data dir | Directory storing `twb.db`, `secret.key`, `logs/`, `backups/`, and uploads |
| `--listen <addr>` / `TWB_LISTEN` | `127.0.0.1` | Listen IP (`0.0.0.0` only behind firewall or trusted reverse proxy) |
| `--port <num>` / `TWB_PORT` | `8088` | HTTP listen port |
| `--trusted-proxy <cidr>` | none | Reverse-proxy IP/CIDR (repeatable) for `X-Forwarded-*` client IP trust |
| `--no-browser` | off | Skip opening default browser automatically at launch |
| `--describe` | off | Emit full JSON manifest of routes, owned tables, settings, jobs, events, and permissions |
| `--to <file>` / `-o <file>` | auto name | Write backup `.zip` copy to an explicit path |
| `--user <name>` | first active admin | Target administrator username for `setup-link` |
| `--base <url>` | `http://127.0.0.1:8088` | Public base URL embedded into `setup-link` recovery URL |
| `--secret-key <file>` | data dir key | Existing `secret.key` path when restoring onto a replacement host |
| `--without-key` | off | Restore archive without old `secret.key`; prints 2FA bypass & rotated-secret list |
| `--api-key <key>` / `TWB_API_TOKEN` | none | Scoped `tt_` Bearer token for stdio MCP mode |
| `--version` / `-V` | — | Print `twb 0.1.1` and exit |
| `--help` / `-h` | — | Print command usage and exit |

### 3. Security, Privacy & Recovery Model

- **Privacy by default. Tracking by choice. Data under your control.** Fork Commons collects zero telemetry, zero phone-home checks, and zero analytics. Optional operator monitoring (OpenTelemetry OTLP/HTTP, Sentry error reporting, and Prometheus `/metrics`) starts turned off; if turned on by your administrator, reports go only to your configured destination.
- **No expiring keys:** Free software under `GPL-3.0-only` ([LICENSE](../LICENSE)); compiled binaries run indefinitely on your infrastructure.
- **CSRF & Cookies:** Browser requests authenticate via `HttpOnly` SameSite cookies and require `X-TWB: 1` on state-changing routes.
- **Token hashing:** API tokens (`tt_...`) store only SHA-256 digests in SQLite; raw tokens are displayed once at creation and stored cleanly in OS credential stores by Desktop clients.
- **Secrets at rest:** OAuth tokens, SMTP passwords, payment merchant keys, and webhook signing secrets are encrypted using XChaCha20-Poly1305 with the local `secret.key` file.
- **SSRF boundary:** All outbound webhooks, OIDC discovery, Peppol bridges, and calendar/billing fetches route through `core::http`, which resolves DNS up front and rejects loopback, link-local, and RFC 1918 private addresses unless explicitly permitted by operator configuration.
- **SAML 2.0 hardening:** Enforces SHA-256+ XML digital signatures (`twb-saml` via pure-Rust `saml-rs` and `bergshamra`), rejects SHA-1 assertions/logout messages, and validates single-use logout IDs.
- **SSO lockout recovery:** If your external IdP goes offline, run `twb setup-link --data <folder> --base https://time.example.com` directly on the server host to generate a single-use, 15-minute admin recovery URL.
- **Backup & Restore:** `twb backup` creates an atomic consistent snapshot; `twb restore --secret-key /path/to/old/secret.key <backup.zip>` moves cleanly across servers. Use `--without-key` if the original key was lost to inspect which connected credentials need re-entry.

### 4. REST API, OpenAPI, Webhooks & MCP Server

- **Interactive API docs:** `/api/docs/` and `/api/openapi.json` (self-contained HTML/JSON, zero CDN dependencies).
- **Consistent JSON envelope & errors:** Standard `{"error": "...", "code": "...", "fields": {...}}` responses with HTTP `401`/`403`/`404`/`422`.
- **Idempotent time writes:** `POST /api/v1/time-entries` honors `Idempotency-Key` to prevent duplicate timer stops across retries.
- **MCP Server (61 tools, OFF by default on `rebuild`):**
  - Both HTTP (`POST /mcp`, `Authorization: Bearer tt_...`) and stdio (`twb mcp --data /var/lib/twb --api-key tt_...`) are disabled until an administrator flips **Delegated MCP agent access** on (or sets `TWB_DELEGATED_AGENTS_ENABLED=true`).
  - JSON-RPC batch arrays are refused; send one JSON-RPC object per request so every call is individually rate-limited and audited.
  - Write operations return structured previews and require confirmation unless explicitly confirmed.

### 5. Integrations & Synthetic Testing

- **Operator-configured connectors:** OIDC, SAML 2.0, LDAP, SMTP, Google Calendar, Outlook / Graph, CalDAV, Stripe, PayPal, Mollie, QuickBooks Online, Xero, Peppol (AS4 & bridges), Slack, Jira, Asana, Trello, Linear, GitLab, and Harvest import.
- **Zapier (`tools/zapier/`):** Exposes four REST hook triggers (`new_bill`, `bill_paid`, `new_client`, `new_hours`) and three actions (create time entry, client, task). Fork Commons does **not** run a live Zapier developer account; contract compatibility is permanently verified against synthetic stand-ins (`tools/services/zapier/`):
  ```bash
  cargo test -p twb-links zapier
  ```
- **Offline stand-in suite:** All external service connectors are verified deterministically offline under `tools/services/` (`TWB_NO_OUTSIDE=1` mode blocks accidental network calls during test runs).

### 6. Building & Verifying From Source

```bash
# 1. Version consistency across every manifest, client, packaging file, and doc
python tools/check_versions.py

# 2. Web frontend check & release bundle (enforces < 400 KB first-page gzip)
npm --prefix web ci
npm --prefix web run check
npm --prefix web run build

# 3. Rust server workspace & strict checks
cargo fmt --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace

# 4. Browser extension (Chrome/Edge & Firefox MV3 .zip bundles)
npm --prefix extension ci
npm --prefix extension run typecheck
npm --prefix extension run lint
npm --prefix extension run test
npm --prefix extension run package

# 5. Standalone Tauri v2 Desktop app (no GTK required for server builds)
npm --prefix desktop ci
npm --prefix desktop run typecheck
npm --prefix desktop run lint
npm --prefix desktop run test
npm --prefix desktop run build
cargo test --manifest-path desktop/src-tauri/Cargo.toml

# 6. Table ownership, parity index, and reference money comparison
python tools/check_tables.py
python tools/check_parity.py
python tools/compare/compare.py
```

---

## Part 3: Architecture & Pro-Level Diagrams

Time Will Bill is designed as a **single-binary modular monolith**: one Rust binary (`twb`) serves both the `/api/v1/*` API and the embedded React + TypeScript UI over SQLite WAL storage, accompanied by an MV3 browser extension and a standalone Tauri v2 desktop tray client.

Each architecture diagram below includes a publication-grade SVG figure (rendered identically offline and on the project site) paired with the corresponding Mermaid definition.

---

### 1. System Context — Single-Binary Modular Monolith

![System Context Architecture Diagram](assets/diagrams/system-context.svg)

```mermaid
flowchart LR
    subgraph Clients["Clients & Integrations"]
        Web["Web Browser SPA<br/>(Cookie + X-TWB)"]
        Ext["MV3 Extension<br/>(Bearer tt_)"]
        Desk["Tauri v2 Desktop<br/>(Rust reqwest IPC)"]
        MCP["REST Scripts & MCP<br/>(61 tools / OpenAPI)"]
    end

    subgraph Runtime["Single Self-Hosted Binary: twb (v0.1.1)"]
        API["Axum Router · Static Web UI · SSE · /mcp"]
        Core["twb-core<br/>(Auth, RBAC, Price Filter, Dec4, SSRF Guard, XChaCha20)"]
        Areas["65 Domain Area Crates (Layers 1..7)"]
        PDF["twb-pdf (Typst) & twb-saml (RustCrypto)"]
        SQL["SQLite Pool & Single-Writer Coordinator"]
        API --> Core --> Areas --> PDF
        Areas --> SQL
    end

    subgraph Data["Local Data Directory (mode 0600)"]
        DB[("twb.db (SQLite WAL)")]
        Key["secret.key · Receipts · Backup .zip"]
    end

    ExtSvc["Operator-Configured APIs<br/>(OIDC, SAML, SMTP, Stripe/PayPal/Mollie, Peppol, Zapier Stand-In)"]

    Web --> API
    Ext --> API
    Desk --> API
    MCP --> API
    SQL --> DB
    SQL --> Key
    Core -. "Outbound via core::http (SSRF guarded)" .-> ExtSvc
```

---

### 2. Seven-Layer Crate Graph & Single-Writer Ownership

Every domain crate sits strictly on one of seven layers above `twb-core` (`ARCHITECTURE.md`). Any area may **read** any SQLite table, while only the owning area crate may **write** to its owned tables (verified mechanically by `tools/check_tables.py`). Cross-area writes happen through public Rust crate APIs, in-transaction hooks (`Tx::in_tx`), or post-commit domain events (`tx.event`).

![Seven-Layer Crate Hierarchy Diagram](assets/diagrams/seven-layer-crates.svg)

```mermaid
flowchart TD
    L7["Layer 7 (14): onlinepay, reminders, dashboard, ownreports, timedreports, salesreports, leaderboard, ai, workflows, mcp, search, activity, backup, monitoring"]
    L6["Layer 6 (10): portal, reports, exchange, harvest, calsync, links, chat, kiosk, sso, frame"]
    L5["Layer 5 (9): quotes, credits, payments, repeatbills, einvoice, bank, crm, goals, belgium"]
    L4["Layer 4 (5): mileage, timerules, calendar, bills, design"]
    L3["Layer 3 (12): time, expenses, budgets, stock, workday, hourtemplates, projecttemplates, repeattasks, kanban, gantt, issues, planning"]
    L2["Layer 2 (6): clients, projects, tasks, webhooks, apikeys, timeoff"]
    L1["Layer 1 (9): settings, users, taxes, prices, approvals, entities, filters, notes, languages"]
    CORE["twb-core · twb-schema · twb-pdf · twb-saml"]

    L7 --> L6 --> L5 --> L4 --> L3 --> L2 --> L1 --> CORE
```

*One explicit exception:* `prices` updates `billable_rate`, `cost_rate`, and `billable` on `time_entries` inside the same database transaction as a price rule update so entry snapshots never drift out of sync.

---

### 3. Request Auth, Scope Isolation & Role-Based Price/Cost Redaction

![Authentication and Price/Cost Redaction Pipeline](assets/diagrams/auth-price-filter.svg)

```mermaid
sequenceDiagram
    participant C as Client (Web / Extension / Desktop)
    participant S as twb-server (Axum Router)
    participant G as Session, CSRF & Scope Guard
    participant H as Area Handler + SQLite
    participant R as Core Price/Cost Redactor

    C->>S: HTTP /api/v1/* request
    S->>G: Validate HttpOnly Cookie (+ X-TWB) or Bearer tt_ token
    alt Missing or invalid credentials
        G-->>C: 401 Unauthorized
    else Authenticated
        G->>G: Enforce Need::perm(...) & token scopes
        alt Forbidden or hidden project/client
            G-->>C: 403 Forbidden / 404 Not Found
        else Allowed
            G->>H: Execute handler (single-writer Tx on writes)
            H-->>R: JSON / CSV / Excel / PDF / MCP output
            R->>R: Redact money keys to null if lacking see_prices / see_costs
            R-->>C: Filtered response
        end
    end
```

---

### 4. Server-Authoritative "Still Working?" Idle Sync

Clients never terminate running timers locally and suppress heartbeats when paused or awaiting review. One server-owned `idle_notified_at` token ensures answering from any browser tab, extension popup, or desktop tray clears all connected devices consistently.

![Server-Authoritative Idle Timer Sync Diagram](assets/diagrams/idle-sync-flow.svg)

```mermaid
sequenceDiagram
    participant OS as OS / Browser Idle API
    participant Client as Web · Extension · Tauri Desktop
    participant Server as twb-server (/api/v1/timer/*)
    participant Sweep as Server Job (check_idle_timers)

    loop Active activity poll
        Client->>OS: Query idle seconds
        alt Active (< 60s idle) and not paused or flagged
            Client->>Server: POST /api/v1/timer/heartbeat
            Server-->>Client: 204 No Content
        else Idle or paused
            Client->>Client: Suppress heartbeat
        end
    end

    Sweep->>Server: Heartbeat gap > idle_timeout_minutes
    Server->>Server: Arm idle_notified + idle_notified_at token
    Client->>Server: GET /api/v1/timer/status (or SSE event)
    Server-->>Client: idle_notified=true, idle_notified_at=token
    Client->>Client: Prompt "Still working?" everywhere
    Client->>Server: POST /api/v1/timer/idle-response (keep | stop, token)
    Note over Server: First valid answer wins; stale tokens ignored
    Server-->>Client: Synchronized timer state across all devices
```

---

### 5. Exact Integer Money (`Dec4`) & Billing Pipeline

All prices, tax rates, discounts, currency exchanges, and totals run on `Dec4` integer arithmetic (`MONEY.md`) — zero binary floating-point rounding drift.

![Exact Dec4 Money and Invoicing Pipeline Diagram](assets/diagrams/money-billing-pipeline.svg)

```mermaid
flowchart LR
    R["1. Rate Precedence<br/>Override -> Member -> Client -> Task/Project -> Office"]
    S["2. Entry Snapshot<br/>Immutable rate & cost saved on time_entries"]
    D["3. Draft Invoice Lock<br/>Unbilled time, expenses & milestones locked"]
    M["4. Dec4 Arithmetic<br/>Discounts, up to 2 taxes (compound), retainers"]
    P["5. Output & Payment<br/>Typst PDF, receipts bundle, Portal / Stripe / Peppol"]

    R --> S --> D --> M --> P
```

---

### 6. Cross-Platform Build, Packaging & Signing Pipeline

`desktop/src-tauri` maintains an isolated Cargo `[workspace]` so headless Linux server builds never require GTK or WebKitGTK, while Windows and Apple Silicon binaries are signed/notarized before release checksum generation.

![Release Build and Signing Pipeline Diagram](assets/diagrams/release-signing-pipeline.svg)

```mermaid
flowchart LR
    Tag["Git Tag v0.1.1<br/>check_versions.py -> web/dist"]

    WinSrv["Windows x64 Server<br/>(Inno Setup + twb-service)"]
    WinDesk["Windows x64 Desktop<br/>(Tauri v2 + WebView2 Inno)"]
    Azure["Azure Code Signing<br/>Authenticode + Timestamp"]

    MacArm["macOS Apple Silicon (arm64)<br/>macos-15 runner · .pkg"]
    Notary["Apple Developer ID<br/>Notarize + Staple + spctl"]

    LinuxPkg["Linux amd64<br/>.deb, .rpm, .tar.gz + systemd"]
    ExtZip["MV3 Extensions (esbuild)<br/>Chrome/Edge .zip & Firefox .zip"]

    Out["GitHub Release v0.1.1 + SHA256SUMS<br/>GitHub Pages + forkcommons.org"]

    Tag --> WinSrv --> Azure --> Out
    Tag --> WinDesk --> Azure
    Tag --> MacArm --> Notary --> Out
    Tag --> LinuxPkg --> Out
    Tag --> ExtZip --> Out
```

*Intel macOS (`x86_64`) is excluded from release builds; native mobile apps (iOS / Android) are scheduled for v1.1.*

---

### 7. AI Agent Access Controls (Non-Technical, Technical & Architectural)

Tagged release **`v0.1.1`** publishes verified Level 1 download metadata in `install-manifest.json`. The unreleased **`rebuild`** branch adds full **Level 3** agent controls so administrators decide exactly what AI assistants may read or run:

- **Non-technical summary:** Open **AI Helper Tools (MCP)** in the admin menu. By default, live search/reading of public metadata is **on**, bulk AI model training is **off**, and **delegated MCP access for AI assistants is off** until you flip the switch on. API keys can never change these switches or turn themselves on.
- **Technical controls:** `GET/PATCH /api/v1/agent-access/policy` and `GET /api/v1/agent-access/audit` (plus API token, OAuth app, user mutation, and role mutation routes) require a signed-in human session (Bearer keys receive `403 forbidden` from `twb-core` middleware, with handler-level `human_only_gate` defense-in-depth on `/api/v1/agent-access/*`). Policy and the latest 500 authenticated API-key / HTTP MCP / stdio MCP calls persist atomically in `<data_dir>/agent-access.json` (`0600` on Unix). Run `twb doctor --data ./data --json` to check the folder, database (read-only immutable open, zero `-wal`/`-shm` files created), policy file, and listen port without changing any files.
- **Architectural boundary:**

```mermaid
flowchart TD
    caller["AI Agent / Setup Harness"]
    pub["Public Discovery: /health, /robots.txt, /llms.txt, /api/public/* (rate-limited)"]
    mcp["POST /mcp & twb mcp stdio (OFF by default; 64 KiB cap; object-only; rate limit)"]
    admin["Human-Only Admin: /api/v1/agent-access/*, api-tokens, oauth/apps, user/role writes"]
    sidecar["agent-access.json (fail-closed, atomic, Unix 0600)"]
    caller --> pub
    caller --> mcp
    mcp --> sidecar
    caller -. "403 forbidden" .-> admin
    admin --> sidecar
```

Full API details are in [docs/AGENT-API.md](AGENT-API.md).
