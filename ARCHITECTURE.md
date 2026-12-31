# How Time Will Bill is built

This is the contract for everybody who writes code here. If code and this file differ, fix one of them in the same change.

Rust core, TypeScript + React screens, one SQLite file, one program. Runs on Windows, Mac and Linux.
The old Python program (branch `main`) is the guide for WHAT the program does. It is never the guide for how it is written.

## Layout
```
Cargo.toml                 workspace
crates/core/               database, money, time, sign-in, permissions, registry, events, jobs, mail, files, settings
crates/schema/             all SQL migrations (one folder per area)
crates/pdf/                bill and report PDFs
crates/areas/<area>/       one crate per area: the rules and the API of that area
crates/server/             the program: puts the areas together, serves the screens, command line for the setup
web/src/kit/               shared screen parts (table, form, dialog, menu, date, money, charts)
web/src/areas/<area>/      screens of one area; index.ts exports routes and menu entries, found automatically; mock.ts is its pretend data
web/src/app, web/mock, web/scripts   frame and sign-in; pretend program for development; checks
parity/<area>.csv          which old function is where in the new program
tools/                     checks and generators (Python or TypeScript)
```
One area = one crate + one screen folder + one parity file. A worker changes only its own area.
Shared places (core, schema, pdf, server, kit, tools) are changed only by the coordinator, or by a worker whose brief says so.
An area may READ tables of any area with SQL. It may WRITE only its own tables. To change another area's data, call that crate's public function. Where the line order forbids the call, the owner area registers a listener with `Area::on_in_tx` and the lower area calls `Tx::in_tx` inside its transaction; the listener runs once per call and is not retried, a listener that fails fails the whole write, and a call with no listener is an error. Exception: `prices` alone writes `billable_rate`, `cost_rate` and `billable` of `time_entries`, in the same transaction as the change that causes it (a saved price must never differ from the row).

## Rules for data
- **Decimals:** `core::Dec4`, an i64 that counts ten-thousandths. All prices, amounts, hours-as-decimals, quantities and percentages use it, in Rust and in SQLite (INTEGER column). Multiply through i128. Never f32/f64 for these, also not "only for display". Rounding is half-up, away from zero, to the decimals of the currency, at the same place where the old program rounds. JSON out: a number (as the old API). JSON in: number or string.
- **Durations:** whole seconds, INTEGER.
- **Instants:** TEXT, UTC, `YYYY-MM-DDTHH:MM:SSZ`, type `core::Instant`. Shown in the time zone of the person, else of the office. **Dates:** TEXT `YYYY-MM-DD`. `time_entries.work_date` holds the local date of the entry, so that day and week sums do not depend on the reader.
- **Tables and columns** keep the old names. The baseline schema is generated from the old program by `tools/make_schema.py`.
- Map positions are REAL. `exchange_rates.rate` counts hundred-millionths (`Dec8`).
- Foreign keys are ON. Every write goes through `db.write(|tx| ...)`, one transaction for the whole action. Reads go through `db.read(|c| ...)`. Both run on the blocking pool.
- SQL only with bound parameters. A column name that comes from outside goes through an allow-list.

## Rules for the API
- All under `/api/v1/`. Where the old program has a door there, path, method, field names and status codes stay the same. Doors that the old screens used elsewhere get a clear `/api/v1/` path.
- Every route is declared through the registry, with its permission. A route without one does not compile:
  `r.get("/api/v1/projects", Need::perm("view_projects"), list_projects)`; `Need::signed_in()`, `Need::admin()`, `Need::public("reason")`.
- Permission says who may use a door. **Scope** says which rows: use `user.scope()` helpers for "own", "my clients", "my projects", "all". Test it with a second person who must NOT see the row. Not visible = 404.
- Errors: `core::Error` → `{"error": "...", "code": "...", "fields": {...}}`. Text for people, no inner details. Never `unwrap`/`expect`/`panic` outside tests.
- **Hidden prices and costs (line 92):** every JSON reply passes the price filter in core. An area lists its price and cost keys in its registry entry; a listed key is hidden in the replies of **all** areas, so never use such a name for something else. Files (CSV, Excel, PDF) are built from `core::table` columns that carry the same mark. Search, sort and totals must not give a hidden number away.
- Lists: `page`, `per_page` (max 100), `sort`, `q`, reply `{items, total, page, per_page}` plus the old key where the old door had one.
- Sign-in by cookie needs the `X-TWB` header on every change (against forged requests), on public routes too when there is a session. API keys use `Authorization: Bearer`; on a public route a key counts only when the route names a token scope the key has.
- A person with `password_change_required` gets only `/api/v1/me`, `/api/v1/auth/change-password` and sign-out; on public routes they are nobody.
- Company sign-in only (`auth_method` `oidc`, `saml` or `ldap`): a local password never opens a session or an app token. `none` signs in a person without a password, never an administrator. An account that signs in from outside never gets a local password. The way back when the sign-in service is lost: `twb setup-link` on the server computer prints a one-time link for an active administrator (`/sign-in#recovery=...`, 15 minutes, one use).
- A screen that may not see a price gets `null`; a change that sends it back as `null` must leave the stored value.
- List search and `twb_lower(..)` in SQL ignore case in every language; `lower` and `LIKE` of SQLite know only a to z.

## Activity log, events, jobs, settings
- Each create, change, delete calls `tx.log(...)` with before and after. No secrets in it.
- Things that others react to (webhooks, workflows, mails, live updates) are written with `tx.event("invoice.paid", json)` in the same transaction. Listeners read them after commit.
- Live screens get the name and `id` of an event, only when they may use the area (one of its GET routes; none: admins). Rows of one person, project or client: `tx.event_for(name, json, &Audience::new().user(id).or_can("view_all_..."))`. After taking rights or archiving a person call `app.recheck_live()`.
- A listener that fails is tried again for about two days, and later events wait behind it, so it must be safe to run twice.
- Clock jobs are declared in the registry: name, schedule, function. A job must be safe to run twice; with many items it stops between two when `app.stopping()`.
- Settings are declared in the registry: key, type (`Setting::timezone`, `::currency`, `::int(..).range(a, b)` check the value), default, who may change it, label. A price setting is listed in the price keys under its own name. No loose environment variables; only data folder, address and port come from the command line or environment.
- Secrets in the database are sealed with the key file in the data folder (`core::seal`).
- Calls to other programs go through `core::http`, which blocks private addresses unless the setting allows it, has timeouts, and can be pointed to a stand-in server in tests.

## Rules for screens
- React + TypeScript strict, no `any`. Types of the API come from Rust (`ts-rs`), in `types/` of the area. Never write them by hand.
- Use the kit. No own table, form, dialog, button or colors. Light and dark. Works at 375 px wide. Every input has a label; everything works with the keyboard.
- Every visible text goes through `t("English text")`. The English text is the key; the old translations use the same keys.
- Plain words for lawyers and accountants. No code boxes, no typed commands, no internal names.
- An empty list says what to do next. An error says what happened and what to do. A delete asks first and says what will be lost.
- No requests to other servers: fonts, icons and scripts are in the program.
- No donation prompts, no usage statistics.

## Tests
- Each area has tests in `crates/areas/<area>/tests/`, through the real API with `core::testing::TestApp` (its own temporary database). At least: the normal way, a wrong input, a person without the permission, a person who may not see the row, hidden prices where there are prices.
- Test names say the rule: `a_locked_week_refuses_changes`.
- A worker runs only `cargo test -p <its crate>`, `cargo clippy -p <its crate> --all-targets -- -D warnings`, `cargo fmt`, `npm run check -- <area>` in `web/`.
- Money rules are also compared with the old program by `tools/compare/`.
  Where the old program was wrong: MONEY.md.

## Parity file
`parity/<area>.csv`: `id,where,note`. `id` is from `parity/functions.csv`. `where` is one or more of:
`route:GET /api/v1/...`, `column:table.column`, `screen:/path`, `test:crate::test_name`, `setting:key`, `job:name`, `event:name`, `perm:name`, `kit:Part`, `merged:<other id>`, `none:reason`.
`tools/check_parity.py` checks each pointer against the program itself (`twb --describe`), the schema and the test list. `none:` needs a reason that is true: the function did only exist because of Flask, Docker or Postgres. Anything else is a lost function.

## Which area may call which
An area may call only areas on a lower line (add the crate in its own Cargo.toml). This keeps circles out. For anything upward: read with SQL, or write an event that the upper area listens to.
1. settings, users, taxes, prices, approvals (`is_locked`), entities, filters, notes, languages
2. clients, projects (`may_track`), tasks, webhooks, apikeys, timeoff
3. time (`save_entry`, `release_billed`), expenses, budgets, stock, workday, hourtemplates, projecttemplates, repeattasks, kanban, gantt, issues, planning
4. mileage, timerules, calendar, bills (`math`, `create_bill`), design
5. quotes, credits, payments, repeatbills, einvoice, bank, crm, goals, belgium
6. portal, reports, exchange, harvest, calsync, links, chat, kiosk, sso, frame
7. onlinepay, reminders, dashboard, ownreports, timedreports, salesreports, leaderboard, ai, workflows, mcp, search, activity, backup, monitoring

`bills` does not depend on `design` (both are on line 4). `design` gives `bills` its printing
hook through the registry (`BillPrintHook`): print a bill with its chosen design, and freeze that
design when the bill leaves draft. Without the design area (small test programs), `bills` prints
with its own built-in layout.

## Agent-Ready Standard v1.0 (unreleased `rebuild`)

`crates/core/src/agent_access.rs` stores operator-controlled agent policy and bounded audit entries in `<data_dir>/agent-access.json` (atomic write, Unix `0600` at creation, fail-closed quarantine backup on corruption). Defaults match the ForkCommons Agent-Ready Standard v1.0: `public_agents_enabled=true`, `ai_training_allowed=false`, `delegated_agents_enabled=false`, `rate_limit_per_minute=60`.

```mermaid
flowchart LR
  agent["AI Agent or Harness"]
  subgraph publicDoors["Level 0-2 Public Discovery"]
    health["GET /health & /api/v1/health"]
    robots["GET /robots.txt (Content-Signal)"]
    llms["GET /llms.txt"]
    pubInfo["GET /api/public/info"]
    pubOpenApi["GET /api/public/openapi.json"]
  end
  subgraph mcpGate["Level 3 Delegated MCP"]
    mcp["POST /mcp (64 KiB cap, Bearer key, rate limit)"]
    store["agent-access.json (Unix 0600, 500-entry audit)"]
    ping["In-memory ping_count & rejected_summary"]
  end
  subgraph humanOnly["Human-Only Admin Gate"]
    policy["GET/PATCH /api/v1/agent-access/policy"]
    audit["GET /api/v1/agent-access/audit"]
  end
  agent --> publicDoors
  agent --> mcp
  mcp --> store
  mcp --> ping
  agent -. "Blocked (403 human_only_gate)" .-> policy
  agent -. "Blocked (403 human_only_gate)" .-> audit
```

See [docs/AGENT-API.md](docs/AGENT-API.md) for endpoint contracts, env overrides, and `twb doctor --json`.

Mileage is on line 4 and expenses on line 3 on purpose: a mileage entry or a per diem claim can
make an expense (`create_expense`), and expenses never calls mileage. The call goes one way only,
so there is no circle. `portal` is on line 6 and `onlinepay` on line 7 because the portal starts
the online payment of a bill through `twb_onlinepay::checkout`. `reminders` is on line 7 because
an overdue client notice goes through the portal's notify function.
