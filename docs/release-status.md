# Time Will Bill — Release Status (`0.1.1`)

**Current Release:** `0.1.1`  
**License:** `GPL-3.0-only` ([LICENSE](../LICENSE))  
**Repository:** `forkcommons/time-will-bill` (default branch: `rebuild`)

This page states honestly what is built, verified, and shipped in **Time Will Bill v0.1.1**, what requires operator credentials or hardware, and what is intentionally out of scope for this release.

---

## 1. Platform & Client Availability

| Component | Target | Status in `0.1.1` | Delivery Format |
|---|---|---|---|
| **Server + Embedded Web UI (`twb`)** | Windows x64 | **Built in** (Azure Authenticode signed) | `TimeWillBill-0.1.1-windows-x64-setup.exe` |
| **Server + Embedded Web UI (`twb`)** | macOS Apple Silicon (`arm64`) | **Built in** (Developer ID signed, notarized, stapled) | `TimeWillBill-0.1.1-macos-arm64.pkg` |
| **Server + Embedded Web UI (`twb`)** | macOS Intel (`x86_64`) | **Not supported** | Excluded from builds and CI |
| **Server + Embedded Web UI (`twb`)** | Linux (`amd64`) | **Built in** (`systemd`, mode `0600` data files) | `.deb`, `.rpm`, `.tar.gz` |
| **Desktop Tray App** | Windows x64 (Tauri v2) | **Built in** (Azure Authenticode signed, WebView2 check) | `TimeWillBill-Desktop-0.1.1-windows-x64-setup.exe` |
| **Desktop Tray App** | macOS Apple Silicon (`arm64`) | **Built in** (build from `desktop/`) | Source build (`npm --prefix desktop run build`) |
| **Browser Extension (MV3)** | Chrome / Edge | **Built in** | `TimeWillBill-0.1.1-extension-chrome.zip` |
| **Browser Extension (MV3)** | Firefox (`121+`) | **Built in** | `TimeWillBill-0.1.1-extension-firefox.zip` |
| **Mobile Apps (iOS / Android)** | Phones & tablets | **Planned for v1.1** | Web UI works in mobile browsers today; native offline app deferred |

---

## 2. Capability & Integration Maturity

Labels follow Fork Commons release definitions:

- **Built in** — runs locally inside `twb` with no external service required.
- **Operator-configured** — included in `twb`; requires your office's own server URL, SMTP mail relay, DNS, or identity provider.
- **Connected service** — included in `twb`; requires an API account or merchant credentials managed by your organization.
- **Self-hosted integration** — runs locally or against your own self-hosted infrastructure.
- **Beta** — implemented and verified against synthetic stand-ins built from official provider specs; no live vendor account is operated by Fork Commons.

| Area | Capabilities Included | Maturity | Operator Requirements / Notes |
|---|---|---|---|
| **Time & Idle Sync** | Live timer, day/week timesheets, calendar view, copy yesterday/week, rounding, server-authoritative "Still working?" sync | **Built in** | None |
| **Rates & Money (`Dec4`)** | Person/task/project/client/dated override rates, immutable entry rate snapshots, two taxes, discounts, retainers | **Built in** | None |
| **Expenses & Receipts** | Expense categories, unit-rate mileage, receipt upload, approval/reimbursement, compiled receipt PDFs | **Built in** | Local disk space for uploaded files |
| **Invoicing, Quotes & Credits** | Multi-project/free-form invoices, recurring invoices, quotes-to-projects, credit notes, write-offs, built-in Typst PDFs | **Built in** | None |
| **Approvals, Time Off & Planning** | Weekly submissions, locked periods, leave accrual/carryover, country holidays, capacity heatmap, Kanban/Gantt | **Built in** | None |
| **Security, Roles & Backups** | Argon2id passwords, TOTP 2FA, price/cost role hiding, XChaCha20-Poly1305 encrypted secrets, audit logs (`activities` & `audit_logs` tables), `0600` DB/key files, zip backup/restore | **Built in** | Caddy / Cloudflare Tunnel via `twb-configure`, or manual Nginx with `--trusted-proxy` |
| **API, Webhooks & MCP** | `/api/v1/*` REST API, local OpenAPI UI (`/api/docs/`), signed webhooks, HTTP & stdio MCP (61 tools) | **Built in** | Scoped `tt_` tokens generated per user |
| **Harvest Migration** | Import clients, projects, tasks, users, hours, expenses, and invoices from Harvest export / API | **Built in** / **Connected service** | Export archive or your own Harvest token |
| **Email Reminders & Sending** | Invoice emails, overdue reminders, password resets | **Operator-configured** | Your own SMTP server credentials |
| **Single Sign-On (SSO)** | OpenID Connect (OIDC), SAML 2.0 (SHA-256+), LDAP | **Self-hosted integration** / **Operator-configured** | Your identity provider metadata/credentials |
| **Online Payments** | Public client invoice portal + Stripe, PayPal, and Mollie checkout links | **Connected service** | Your own Stripe/PayPal/Mollie merchant credentials |
| **Calendars & Work Tools** | Google Calendar, Outlook / Graph, CalDAV, Slack, Jira, Asana, Trello, Linear, GitLab | **Connected service** / **Beta** | Tested locally against synthetic API stand-ins |
| **Accounting & E-Invoicing** | QuickBooks Online, Xero, Peppol (AS4 & bridge providers) | **Connected service** / **Beta** | Tested locally against synthetic stand-ins; requires operator accounts |
| **Observability & Error Tracking** | Optional OpenTelemetry (`OTLP/HTTP`), Sentry DSN, and Prometheus `/metrics` | **Operator-configured** | Off by default; enabled only when your admin sets an endpoint or token |
| **Zapier Connector (`tools/zapier/`)** | 4 REST hook triggers (`new_bill`, `bill_paid`, `new_client`, `new_hours`), 3 create actions | **Beta** (synthetic-verified) | Verified strictly against synthetic contract stand-ins (`cargo test -p twb-links zapier`); no Fork Commons Zapier account |

---

## 3. Privacy & Operator Control

- **Privacy by default. Tracking by choice. Data under your control.**
- Fork Commons does not collect telemetry, crash reports, license checks, or analytics from any installation of Time Will Bill.
- Optional operational monitoring (OpenTelemetry `OTLP/HTTP`, Sentry error reporting, and Prometheus `/metrics`) starts off by default; if an administrator enables it, data is sent strictly to the office's configured endpoint and never to Fork Commons.
- No expiring license keys exist. If you stop updating, your installed version and database continue operating on your hardware.
- Audit records (`activities` and `audit_logs` tables) and diagnostic logs stay strictly inside your office's local data directory (`twb.db` and `logs/`).
- Hardware, backups, TLS termination, and any connected third-party accounts remain under the operator's control and responsibility.

---

## 4. Technical Documentation Links

- [User Manual & Architecture Guide](USER-MANUAL.md)
- [Architecture Contract (`ARCHITECTURE.md`)](../ARCHITECTURE.md)
- [Money Math Specification (`MONEY.md`)](../MONEY.md)
- [Packaging Guide (`packaging/README.md`)](../packaging/README.md)
- [Changelog (`CHANGELOG.md`)](../CHANGELOG.md)
