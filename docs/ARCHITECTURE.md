# Time Will Bill architecture

Time Will Bill 0.1.0 is a Flask web app for time tracking and billing. Fork Commons makes it. It is a fork of TimeTracker 5.25.0 by Dries Peeters (DryTrix) and uses the GPL-3.0 license. This document describes what the code does today. For install and operations, read [TECHNICAL-GUIDE.md](TECHNICAL-GUIDE.md).

## 1. Overview

Time Will Bill is one Python process that serves HTML pages, JSON endpoints and a REST API. The same code runs in two shapes:

- **Windows office PC:** a Windows service (`TimeWillBill`) runs `scripts/windows-installer/server.py run`. The app uses a SQLite file (`timewillbill.db`) and serves plain HTTP on a local port.
- **Linux server:** Docker Compose runs an app container with gunicorn (a Python web server) and one gevent worker, a PostgreSQL 16 database, and an edge proxy: Caddy for a public server or cloudflared for a Cloudflare tunnel.

The main parts:

| Part | Real path | Role |
| --- | --- | --- |
| App factory | `app/__init__.py` (`create_app`) | Creates the Flask app, loads config, starts extensions, logging, audit hooks and the background scheduler |
| Blueprint list | `app/blueprint_registry.py` (`register_all_blueprints`) | Imports and registers all route groups |
| Routes | `app/routes/` | HTTP handlers: HTML pages and JSON endpoints |
| Services | `app/services/` | Business rules, transactions, invoice and billing logic |
| Repositories | `app/repositories/` | Query helpers used by some services |
| Models | `app/models/` | SQLAlchemy (ORM, object-relational mapping) classes and database tables |
| Schemas | `app/schemas/` | Marshmallow schemas for API input and output |
| Templates | `app/templates/` | Jinja2 HTML templates. Layout in `app/templates/base.html` |
| Static files | `app/static/` | CSS, JavaScript, images and service worker |
| Utilities | `app/utils/` | Numbering, backups, logging, permissions, PDF, e-mail and other helpers |
| Migrations | `migrations/versions/` | Alembic database schema changes. Newest revision: `239_pdf_credit_line` |
| Tests | `tests/` | pytest suite, including setup and Harvest tests |
| Windows installer | `scripts/windows-installer/` | Inno Setup script, `server.py` helper, `product.json` and `build.py` |
| Linux setup | `docker/server/` | `setup.sh`, `update.sh`, `backup.sh`, `restore.sh`, `compose.yml`, `Caddyfile` |

Web pages use server-rendered Jinja2 HTML with Tailwind CSS and JavaScript. There is no separate single-page app. Flask-SocketIO (WebSocket support for Flask) sends live updates such as timer and chat events.

## 2. Diagrams

### Windows

```mermaid
flowchart LR
  Browser["Browser on the PC or office network"] --> Service["Windows service TimeWillBill (WinSW 2.12.0)"]
  Service --> Server["server.py run (gevent + Socket.IO)"]
  Server --> App["Flask app (create_app)"]
  App --> Routes["app/routes blueprints"]
  Routes --> Services["app/services"]
  Services --> Repos["app/repositories"]
  Services --> Models["app/models"]
  Repos --> Models
  Models --> DB[("SQLite timewillbill.db in ProgramData")]
  App --> Templates["app/templates"]
  App --> Static["app/static"]
  App --> Config["settings.json in ProgramData"]
  Service --> Logs["logs in ProgramData"]
```

### Linux

```mermaid
flowchart LR
  Browser["Browser"] -->|"HTTPS, public mode"| Caddy["caddy container"]
  Browser -->|"HTTPS via Cloudflare, tunnel mode"| Tunnel["cloudflared container"]
  Caddy -->|"app:8080"| AppContainer["app container: gunicorn + gevent, 1 worker"]
  Tunnel -->|"app:8080"| AppContainer
  AppContainer --> FlaskApp["Flask app (create_app)"]
  FlaskApp --> Routes["app/routes blueprints"]
  Routes --> Services["app/services"]
  Services --> Models["app/models"]
  Models --> PG[("PostgreSQL 16 service db")]
  AppContainer --> Volumes["volumes: app_data /data, app_files /app/uploads, app_static_uploads, app_logs"]
```

In public mode, Caddy gets and renews the HTTPS certificate and sends requests to `app:8080`. In tunnel mode, cloudflared holds an outbound connection to Cloudflare and sends requests to `app:8080`. No ports open on the office machine.

## 3. Layers and real paths

### Entry points and app creation

- `app/__init__.py`: `create_app()` builds the Flask app, loads `app/config.py` (`Config` and `ProductionConfig`), sets up `ProxyFix` (a middleware that reads forwarded headers from one reverse proxy), SQLAlchemy, Flask-Migrate, Flask-Login, Flask-Babel, Flask-Limiter, CSRF protection, Flask-Mail and `SocketIO`.
- `app/blueprint_registry.py`: `register_all_blueprints(app)` imports and registers every blueprint. A blueprint is a named group of routes in Flask.
- `app.py`: local entry point that calls `create_app()`.
- `scripts/windows-installer/server.py`: Windows helper. `run` builds the environment from `settings.json`, removes client `Forwarded` and `X-Forwarded-*` headers with `ForwardedHeaderStripMiddleware`, and runs `socketio.run(app, host=..., port=...)`.
- `docker/start-fixed.py`: Linux start script inside the image. It waits for the database, runs Alembic migrations to `heads` in bootstrap mode, ensures the settings row, and starts `gunicorn --worker-class gevent --workers 1 app:create_app()`. `docker/entrypoint_fixed.sh` is the container entrypoint and runs this script.

### Routes

`app/routes/` holds the HTTP handlers. Each page area has a module and a blueprint. Examples: `app/routes/timer.py` (`timer_bp`), `app/routes/invoices.py` (`invoices_bp`), `app/routes/payments.py` (`payments_bp`), `app/routes/reports.py` (`reports_bp`), `app/routes/admin.py` (`admin_bp`), `app/routes/harvest_move_in.py` (`harvest_move_in_bp`), `app/routes/api_v1.py` (`api_v1_bp`) and the `api_v1_*` modules.

### Services

`app/services/` holds business rules. Routes call services and services own the database transaction. Key billing services:

- `app/services/invoice_service.py`: `InvoiceService` creates invoices and changes invoice status.
- `app/services/invoice_time_service.py`: `InvoiceTimeService` decides which time entries are billed, builds hours lines and owns `InvoiceTimeLink`.
- `app/services/invoice_costs_service.py`: `InvoiceCostsService` adds project costs and expenses to a bill.
- `app/services/project_fee_service.py`: fixed fees on fixed-fee projects.
- `app/services/payment_service.py`: `PaymentService` records payments.
- `app/services/entry_rate_service.py`: saves the billable rate on time entries.
- `app/services/entry_cost_service.py`: saves the cost rate on time entries.
- `app/services/entry_money_service.py`: money totals for billable time from resolved rates.
- `app/services/harvest_move/`: Harvest move-in (`fetch.py`, `files.py`, `load.py`, `load_money.py`, `jobs.py`, `cli.py`).

### Repositories

`app/repositories/` holds query and data-access helpers, such as `invoice_repository.py`, `payment_repository.py` and `time_entry_repository.py`. Not every service uses a repository. Many use SQLAlchemy models directly.

### Models

`app/models/` holds the SQLAlchemy classes and maps them to tables. `app/models/__init__.py` exports the classes. Billing models:

| Class | Table | Use |
| --- | --- | --- |
| `TimeEntry` | `time_entries` | Logged time, saved billable and cost rates, paid flag and invoice number |
| `Project` | `projects` | Project, hourly rate and `is_fixed_fee` |
| `Task` | `tasks` | Task and optional `hourly_rate` |
| `Client` | `clients` | Client and `default_hourly_rate` |
| `RateOverride` | `rate_overrides` | Dated project and person rate overrides |
| `UserCostRate` | `user_cost_rates` | Dated person cost rows |
| `ProjectFee` | `project_fees` | Fixed fee rows and their bill line |
| `Invoice` | `invoices` | Bill header, totals, both taxes, status and snapshots |
| `InvoiceItem` | `invoice_items` | Bill lines, kind, quantity, unit price and per-line tax |
| `InvoiceTimeLink` | `invoice_time_links` | Links a time entry to the invoice line that bills it |
| `Expense` | `expenses` | Expense rows; `Expense.invoice_id` bills one |
| `ProjectCost` | `project_costs` | Project costs; `invoice_item_id` bills one |
| `ExtraGood` | `extra_goods` | Extra goods on an invoice |
| `Payment` | `payments` | Payments against an invoice |
| `CreditNote` | `credit_notes` | Credit notes |
| `BillingEntity` | `billing_entities` | Legal entity that issues invoices |
| `BillingEntityNumberSeries` | `billing_entity_number_series` | Number series and formats |
| `BillingEntityNumberCounter` | `billing_entity_number_counters` | Last sequence number per year |
| `Settings` | `settings` | Company, tax, mail, numbering and module settings |
| `User` | `users` | User account, password hash, 2FA, role field |
| `Role`, `Permission` | `roles`, `permissions`, `user_roles`, `role_permissions` | Role-based permissions |
| `ApiToken` | `api_tokens` | Hashed API tokens and scopes |

### Templates and static files

- Jinja2 templates: `app/templates/`. The base layout is `app/templates/base.html`. Admin pages include `app/templates/admin/settings.html`, `app/templates/admin/modules.html`, `app/templates/admin/backups.html`, `app/templates/admin/email_support.html` and `app/templates/admin/user_form.html`. The Harvest page is `app/templates/harvest_move_in/index.html`. The profit report is `app/templates/reports/profit_report.html`.
- Static files: `app/static/`. The image build produces `dist` and `vendor` folders inside the app image and in the Windows stage. `app/utils/assets.py` resolves content-hashed files. The app serves fonts and libraries from its own files, not from public CDNs.

### Utilities and configuration

- `app/config.py`: environment-driven configuration class.
- `app/utils/module_registry.py` and `app/utils/module_helpers.py`: module list and `@module_enabled` guard.
- `app/utils/permissions.py`, `app/utils/permissions_seed.py` and `app/utils/decorators.py`: roles, permissions and access decorators.
- `app/utils/invoice_numbering.py` and `app/utils/billing_entities.py`: bill numbering.
- `app/utils/tax_rates.py`: tax rate type and printed tax rows.
- `app/utils/backup.py`: zip backups and restore.
- `app/utils/setup_logging.py`: rotating app log and JSON log.
- `app/utils/installation.py`: `installation.json` setup state.
- `app/utils/cli.py`: `flask first-setup` and other CLI commands.

## 4. Request path from browser to database

### Windows

1. The browser sends an HTTP request to `http://localhost:<port>` or `http://<computer name>:<port>`.
2. The `TimeWillBill` service runs `server.py run`. `ForwardedHeaderStripMiddleware` removes client-supplied `Forwarded` and `X-Forwarded-*` headers before Flask sees them.
3. `socketio.run` passes the request to the Flask app. The app factory added `ProxyFix`.
4. Flask matches the URL to a blueprint route in `app/routes/`.
5. Decorators check access: `login_required`, `admin_required` or `admin_or_permission_required`, and `module_enabled` when the page belongs to a module.
6. The route calls a service in `app/services/` (or uses a repository or model). The service changes ORM objects and commits.
7. SQLAlchemy sends SQL to the SQLite file `C:\ProgramData\Time Will Bill\timewillbill.db`.
8. The route renders a Jinja2 template from `app/templates/` or returns JSON. Static files come from `app/static/`.

### Linux

1. The browser reaches Caddy or Cloudflare. Caddy sends the request to `app:8080`.
2. gunicorn with one gevent worker accepts the request and calls `app:create_app()`. `ProxyFix` trusts one proxy hop.
3. Steps 4 to 8 are the same as on Windows, with these differences:
   - The database is PostgreSQL in the `db` service, reached on the internal `db_internal` network.
   - `SocketIO` uses gevent as its async mode. There is one worker, because realtime Socket.IO updates do not cross workers without a message queue.
   - Uploads go to `/data/uploads` in the `app_data` volume, and logs go to `/app/logs` in the `app_logs` volume.

### REST API path

`/api/v1/*` routes use `require_api_token` from `app/utils/api_auth.py`. It reads `Authorization: Bearer <token>` or `X-API-Key: <token>`, validates the hash and expiry, and checks the required scope. `/api/*` outside `/api/v1` uses the browser session and serves page fragments and helpers. Those routes may change with the UI.

## 5. From time to bill to payment

This is the main money path. Class names and table names are real.

### 5.1 Log time

- A timer starts at `/timer/start` and stops at `/timer/stop` in `app/routes/timer.py`. The route writes a `TimeEntry` row in `time_entries` with `start_time`, `end_time`, `duration_seconds`, `project_id`, `client_id`, `task_id`, `user_id` and `billable`.
- A user can also log time by hand on the same model.

### 5.2 Save the price on the entry

`TimeEntry.billable_rate` is a `Numeric(12, 4)` column. The SQLAlchemy `before_flush` hook in `app/models/time_entry.py` calls `save_rates_before_flush` in `app/services/entry_rate_service.py`.

- On a new time entry, or when the entry moves to another project, task, client or person, the hook resolves a rate and saves it in `billable_rate`.
- A billed entry keeps its rate. An explicit rate is never overwritten.
- The rate chain in `RateOverride.resolve_rate_with_source` is:
  1. A `RateOverride` for this project and this person, inside its date window.
  2. `Task.hourly_rate`, when the task belongs to the project.
  3. A project-level `RateOverride` (no user).
  4. `Project.hourly_rate`.
  5. `Client.default_hourly_rate`.
- An entry with no project takes the client default rate from `Client.default_hourly_rate`.
- `fill_missing_rates` fills a missing saved rate on unbilled entries. `reprice_unbilled` gives the unbilled entries of one project the configured rate of the current settings. Both skip entries on a draft invoice and entries marked paid.
- On a bill, `resolve_entry_rate` in `app/utils/invoice_time_entry_items.py` uses the saved `billable_rate` first, rounded to whole cents, and falls back to the configured chain only when the saved rate is empty.

### 5.3 Save the cost on the entry

`TimeEntry.cost_rate` is another `Numeric(12, 4)` column. The same `before_flush` hook calls `save_costs_before_flush` in `app/services/entry_cost_service.py`.

- The person's cost comes from `UserCostRate` rows in `user_cost_rates`. The rate for the entry date is the newest dated row with `start_date <= entry date`, else the undated row (`start_date` empty).
- Admin > Users (`/admin/users/<id>/edit`) edits cost rates. The preview and apply routes call `set_cost_rate` and `delete_cost_rate`. `set_cost_rate` saves the row and pins matching entries in its date window to the new value. The preview shows the count first.
- `resolve_entry_cost` uses the saved `cost_rate` first, then the person's row.
- Cost does not change a bill. It feeds the profit report at `/reports/profit` (`MetricsService.profitability_by_project`), together with hours, expenses and project costs.

### 5.4 Build lines on a draft bill

- `InvoiceService.create_invoice_from_time_entries` in `app/services/invoice_service.py` bills chosen time entries. The invoice routes `/invoices/new` and `/invoices/<id>/step-1` also build drafts.
- `InvoiceTimeService` in `app/services/invoice_time_service.py` picks eligible entries, then `build_time_entry_lines` in `app/utils/invoice_time_entry_items.py` turns them into `InvoiceItem` rows in `invoice_items`.
- Each line stores `description`, `quantity` (hours rounded to 2 places, half up), `unit_price` (the entry rate) and `total_amount`. `InvoiceItem.kind` is `time`, `manual`, `manual_hours` or `cost`. `time_entry_ids` is a text cache of the entries on the line.
- `InvoiceTimeLink` rows in `invoice_time_links` are the source of truth for "is this entry billed?". Each link stores `time_entry_id`, `invoice_id`, `invoice_item_id`, `hours` and `released_at`. A unique partial index allows at most one active line link per entry, and at most one active prepaid link without a line. Links are created and removed only by `InvoiceTimeService`.
- A cancelled invoice releases its links by setting `released_at` and `released_reason`. The history stays, and the hours can go on another bill.
- Fixed fees: `ProjectFee` rows in `project_fees` belong to a project with `Project.is_fixed_fee` true. `add_fees_to_invoice` in `app/services/project_fee_service.py` puts each fee on one ordinary `InvoiceItem` line with quantity 1 and `unit_price` equal to the fee amount, and sets `ProjectFee.invoice_id` and `ProjectFee.invoice_item_id`. A fee with `invoice_item_id` set is billed and cannot be changed or deleted until it is taken off the draft.
- Project costs and expenses: `InvoiceCostsService` puts `ProjectCost` rows on `InvoiceItem` lines of kind `cost` (`ProjectCost.invoice_item_id`) or on one shared line by layout. An `Expense` stays its own row with `Expense.invoice_id`. `ExtraGood` rows are extra goods on the bill.

### 5.5 Save the tax

Taxes are stored on the invoice header and on each line:

- On `Invoice` (`invoices`): `tax_rate` and `tax2_rate` are `TaxRateType` (four decimals, `Numeric(7, 4)`), `tax2_compound` is a boolean, `tax2_amount` is the second tax, `tax_amount` is the total of both taxes, and `total_amount` is `subtotal + tax_amount`.
- On `InvoiceItem` (`invoice_items`): `tax_rate` (empty means use the invoice rate) and `tax2_applies` (default true).
- `Invoice.calculate_totals()` calls `_tax_source()` and groups lines by VAT category and first tax rate. It applies invoice discount percent or amount to the groups. The first tax is summed per group and rounded half up to cents. If `tax2_rate` is set, the second tax applies to the lines where `tax2_applies` is true. With `tax2_compound` true, the second tax base also includes the first tax. Rounding differences in the first tax go to the largest group so printed tax lines add up to `tax_amount`.
- `Invoice.first_tax_amount()` is `tax_amount - tax2_amount`. `Invoice.tax_lines()` and `Invoice.tax_rows()` build the printed rows.

### 5.6 Leave draft, send, get paid

1. **Draft.** The invoice is editable. Lines, links, fees, costs and expenses can change on a draft only. `InvoiceTimeService._require_draft` refuses changes on any other status.
2. **Issue or send.** `InvoiceService.transition_status` allows `draft` to `issued`, `sent` or `cancelled`; `issued` to `sent` or `cancelled`; `sent` to `paid`, `overdue` or `cancelled`; `overdue` to `paid` or `cancelled`. A paid invoice has no next status. A cancelled invoice cannot go back. A sent, paid, overdue or cancelled invoice cannot revert to `draft` or `issued`.
3. **Numbering.** When the invoice leaves draft, the `before_flush` hook in `app/models/billing_entity_number_series.py` calls `numbering_before_flush`. That may allocate a series number. See section 6.
4. **Lock hours.** For statuses `issued`, `sent`, `overdue` and `paid` (`ISSUED_STATUSES`), `mark_time_entries_as_paid` sets `TimeEntry.paid = true` and `TimeEntry.invoice_number` for the entries on the invoice lines. `InvoiceTimeService.edit_lock` then refuses edits or deletes on those entries.
5. **Snapshots.** The invoice keeps `buyer_snapshot` and `seller_snapshot` (JSON copies of client and seller details), `payment_details_text`, `client_name`, `client_email` and `client_address`. Invoice lines also keep `unit_price`, `quantity` and `tax_rate` in their own columns.
6. **Payment.** `PaymentService.create_payment` in `app/services/payment_service.py` creates a `Payment` row in `payments`, sums completed payments into `Invoice.amount_paid` and calls `Invoice.update_payment_status`. The states are `unpaid`, `partially_paid`, `fully_paid` and `overpaid`. A partial payment keeps the invoice status. When payments cover the invoice, `_mark_paid_by_payments` calls `transition_status(invoice, "paid", force=True)`. That marks the time entries paid and sets the status to `paid`. A cancelled invoice refuses new payments.
7. **Cancel and credit.** Cancelling an invoice releases its time links. `CreditNoteService` creates credit notes; a full credit cancels the invoice. `InvoiceCorrectionService` cancels an issued invoice with a reason, or cancels it and reissues it as a new draft. `CreditNote` and `CreditNoteItem` live in `payment` models (`app/models/payments.py`).

### 5.7 Why old bills do not change

| Thing | Where it is saved | What keeps it fixed |
| --- | --- | --- |
| Hourly price | `TimeEntry.billable_rate` and `InvoiceItem.unit_price` | Saved on the entry when it is logged or moved. Saved again on the bill line. Billed entries keep their rate and are locked |
| Cost | `TimeEntry.cost_rate` | Saved on the entry. `resolve_entry_cost` reads the saved value first. Cost is not part of the bill |
| Fixed fee | `ProjectFee.amount` and the `InvoiceItem.unit_price` of its line | A fee with `invoice_item_id` set cannot change or be deleted |
| Tax rate and tax | `Invoice.tax_rate`, `tax2_rate`, `tax2_compound`, `tax2_amount`, `tax_amount`; `InvoiceItem.tax_rate` | Saved on the header and lines. Lines and header can change only in draft. Once sent, the invoice cannot return to draft |
| Client and seller details | `Invoice.client_name`, `client_email`, `client_address`, `buyer_snapshot`, `seller_snapshot`, `payment_details_text` | Copied onto the invoice and templates print the copy |
| Printed number | `Invoice.printed_number` | Fixed when the invoice leaves draft. `printed_number_edited` stops automatic edits |
| Billed hours | `InvoiceTimeLink` active rows | Entries on an issued invoice cannot be edited or deleted. A cancel releases the link instead of deleting it |

Migrations `234_entry_billable_rate` through `239_pdf_credit_line` added these fields and tables: the saved entry rate (`234`), task rate (`235`), cost rates (`236`), four-decimal tax rates and the second tax (`237`), fixed fees (`238`), and the `pdf_credit_line` setting (`239`).

## 6. Numbering of bills

Two paths exist. Settings choose which one runs.

### 6.1 Number series of a billing entity

When the `billing_entities` module is on (`numbering_on` in `app/utils/billing_entities.py`), invoices numbered by series get their number when they leave draft.

- Tables: `billing_entity_number_series` (`BillingEntityNumberSeries`) and `billing_entity_number_counters` (`BillingEntityNumberCounter`).
- A series has `number_format`, `printed_format` (default `{NUMBER}`), `reset_yearly`, a `billing_entity_id`, and optionally a `client_id` and `client_entity_id`.
- `resolve_series` picks the series in this order: the series for the client's Bill to legal entity, then the client's series ("Any legal entity"), then the entity's default series (no client).
- A draft holds the placeholder number `DRAFT-<id>`. `allocate_for_invoice` runs from the `before_flush` hook. It locks the counter row (`billing_entity_number_counters`), takes the next `{SEQ}`, and writes `Invoice.invoice_number`. A number already held by another invoice is skipped. If the invoice already has a number set by hand, the number stays and its `{SEQ}` is claimed; the counter only moves forward.
- `number_format` tokens: `{YYYY}`, `{YY}`, `{MM}`, `{DD}`, `{SEQ}`. `printed_format` also allows `{NUMBER}`.
- `reset_yearly` is allowed only for the default series and needs `{YYYY}` or `{YY}` in the format. The counter row uses the issue date's year; otherwise year 0.
- `printed_format` makes `Invoice.printed_number`. A printed number already used for the same client raises a duplicate error unless the caller passes `confirm_duplicate_printed`.
- PDF templates print `Invoice.display_number` (property) or `pdf_display_number`: the printed number when present, else `invoice_number`. With the ZUGFeRD PDF setting on, it prints both.

### 6.2 Settings pattern

When series numbering is off, or the entity has no series, the invoice gets its number at creation with `Invoice.generate_invoice_number()`, which calls `allocate_next_invoice_number` in `app/utils/invoice_numbering.py`.

- Settings: `invoice_prefix` (default `INV`), `invoice_number_pattern` (default `{PREFIX}-{YYYY}{MM}{DD}-{SEQ}`), `invoice_start_number` (default `1000`).
- Allowed tokens: `{PREFIX}`, `{YYYY}`, `{YY}`, `{MM}`, `{DD}`, `{SEQ}`. `{SEQ}` is required. Sequence width is at least 3 digits. An empty pattern falls back to `{SEQ}`.
- To avoid two invoices getting the same number, the code locks the `Settings` row (`SELECT FOR UPDATE` on PostgreSQL, `BEGIN IMMEDIATE` on SQLite), scans existing numbers that match the pattern, and takes the highest sequence plus one. `generate_next_invoice_number_with_retry` retries up to 5 times on a unique `invoice_number` conflict.
- Quotes use the same helper with `quote_prefix` (default `QUO`) and `quote_number_pattern`. Credit notes use `CN-YYYY-#####` with `credit_note_prefix` when present, default `CN`.

The unique constraint is on `invoices.invoice_number`. `printed_number` has its own duplicate check per client when series numbering is on.

## 7. Background jobs

The app runs APScheduler's `BackgroundScheduler` inside the Flask process (`app/__init__.py`).

- The scheduler starts unless `TESTING` is set, `SCHEDULER_ENABLED` is false, or the app runs in migrate bootstrap mode.
- With PostgreSQL, `try_acquire_scheduler_leadership` in `app/utils/scheduler_lock.py` takes a session advisory lock (`pg_try_advisory_lock`, key `874512039`) on a dedicated connection. Only one process starts the scheduler. With SQLite or another database, the app assumes one process and returns true.
- `register_scheduled_tasks` in `app/utils/scheduled_tasks.py` registers each job with `max_instances=1` and `coalesce=True`, so a missed run does not pile up.

Jobs and times read from `scheduled_tasks.py`:

| Job id | When | What it does |
| --- | --- | --- |
| `scheduled_backup` | Daily at `Settings.backup_time` (default `02:00`) | Creates a zip backup and deletes archives older than `backup_retention_days` (default 30) |
| `check_overdue_invoices` | Daily 09:00 | Marks overdue invoices and sends notices |
| `send_weekly_summaries` | Monday 08:00 | Weekly time summary e-mails |
| `check_budget_alerts` | Every 6 hours | Project budget alerts |
| `check_task_deadlines` | Daily 08:30 | Approaching task deadlines |
| `generate_recurring_invoices` | Daily 08:00 | Creates recurring invoices |
| `generate_recurring_project_costs` | Daily 08:15 | Creates recurring project costs |
| `send_monthly_unpaid_hours_reports` | Day 1, 09:00 | Monthly unpaid hours reports |
| `retry_failed_webhooks` | Every 5 minutes | Retries failed webhook deliveries |
| `poll_peppol_inbox` | Every 10 minutes | Polls the Peppol bridge inbox |
| `poll_sdi_status` | Every 15 minutes | Polls SDI transmission status |
| `check_expiring_quotes` | Daily 09:30 | Expiring quote notices |
| `sync_integrations` | Hourly | Syncs active integrations |
| `process_scheduled_reports` | Hourly | Runs scheduled reports |
| `process_remind_to_log` | Hourly | End-of-day time logging reminders |
| `process_missed_clock_in` | Hourly | Missed clock-in e-mail reminders |
| `smart_reminder_push` | Every 15 minutes | Browser push reminders |
| `check_idle_timers` | Every 5 minutes | Stops idle timers after a grace period |
| `check_working_time_limits` | Every 15 minutes | Working time limits and stale workdays |
| `send_base_telemetry_heartbeat` | Daily 03:00 | Telemetry heartbeat; sends only when telemetry is on |
| `recalculate_gamification_leaderboards` | Daily 03:15 | Recalculates leaderboards |
| Google Calendar, e-mail thread and Slack sync jobs | Registered by the same function | Sync connectors |

The Harvest move-in does not use APScheduler. `app/services/harvest_move/jobs.py` runs each step as a separate child process:

- `start_job` takes a lock file `.lock`, writes `status.json`, and launches `flask harvest-move-in-run --step <step>` with the export folder.
- The child writes a heartbeat every 15 seconds. A status or lock older than 120 seconds counts as stale.
- One move-in job runs at a time. The page polls `/admin/harvest-move-in/status`.

## 8. Files on disk

| Data | Windows | Linux |
| --- | --- | --- |
| Database | `C:\ProgramData\Time Will Bill\timewillbill.db` | PostgreSQL volume `db_data` |
| App settings row | Database table `settings` | Database table `settings` |
| Installer secrets and port | `C:\ProgramData\Time Will Bill\settings.json` | `.env` in `docker/server` |
| Setup state | `C:\ProgramData\Time Will Bill\installation.json` | `/data/installation.json` in `app_data` |
| Uploads | `C:\ProgramData\Time Will Bill\uploads` | `/data/uploads` in `app_data` |
| Files behind the program upload link | `C:\ProgramData\Time Will Bill\files` | `/app/uploads` in `app_files` |
| Static uploads (logos, pages) | `C:\ProgramData\Time Will Bill\static_uploads` | `/app/app/static/uploads` in `app_static_uploads` |
| In-app backups | `C:\ProgramData\Time Will Bill\backups` | `/data/uploads/backups` in `app_data` |
| Server script backups | `backups\before-update-*.db` and `settings-copy.json` in the same folder | `backups` folder in `docker/server` (or `BACKUP_DIR`) |
| Logs | `C:\ProgramData\Time Will Bill\logs` | `/app/logs` in `app_logs` |
| Harvest move-in working files | `C:\ProgramData\Time Will Bill\uploads\harvest_move_in` | `/data/uploads/harvest_move_in` |

The Windows setup makes two directory junctions: `program\uploads` points to `C:\ProgramData\Time Will Bill\files`, and `program\app\static\uploads` points to `C:\ProgramData\Time Will Bill\static_uploads`. Uninstall removes the junctions first, then the program folders.

## 9. Sign-in and permissions

### Sign-in methods

- `AUTH_METHOD` selects the method: `none`, `local`, `oidc`, `ldap`, `saml`, `both` or `all`. The default is `local`.
- Local accounts live in `users`. `User.password_hash` stores a Werkzeug password hash. `/login` accepts the form; `/logout` ends the session.
- Time-based 2FA (two-factor authentication) is stored on the user: `two_factor_enabled`, `two_factor_secret` and `two_factor_confirmed_at`. Users turn it on at `/profile/2fa`. The code step page is `/login/2fa`.
- OIDC: `/login/oidc` starts the flow, `/auth/oidc/callback` handles the callback, upserts the user and maps groups to roles. Settings are `OIDC_*`, including `OIDC_ROLE_GROUP_MAP` and `OIDC_ROLE_SYNC_MODE`.
- LDAP: `LDAPService` in `app/services/ldap_service.py` binds against the directory. Settings are `LDAP_*`.
- SAML: `app/routes/auth_saml.py`.
- Sessions use Flask-Login and a signed cookie. The cookie holds the user id and a mark of the password hash (`app/utils/session_user.py`), so a new password ends all other sessions. `login_manager.login_view` is `auth.login`.

### Permissions

- `User.role` is a legacy `user` or `admin` field. `User.is_admin` accepts `role == "admin"` or a role named `admin` or `super_admin`. `is_super_admin` checks the `super_admin` role.
- `Role` and `Permission` in `app/models/permission.py` form the RBAC (role-based access control) layer. Roles hold many permissions through `role_permissions`; users hold many roles through `user_roles`. A role can also hide modules with `hidden_module_ids`.
- `app/utils/permissions_seed.py` seeds permissions and system roles: `super_admin`, `admin`, `manager`, `user` and `viewer`.
- Route guards:
  - `login_required` from Flask-Login.
  - `admin_required` in `app/utils/decorators.py`.
  - `admin_or_permission_required("<perm>")` in `app/utils/permissions.py`, such as `manage_settings` and `manage_backups`.
  - `module_enabled("<module_id>")` in `app/utils/module_helpers.py`.

### API tokens

- `ApiToken` in `api_tokens` stores `token_hash`, `token_prefix`, `user_id`, `scopes`, `expires_at` and `is_active`.
- `ApiToken.generate_token` makes `tt_<32 chars>`. The plain token is shown once. The stored hash uses HMAC with a pepper from `API_TOKEN_PEPPER` or `SECRET_KEY`.
- `require_api_token(required_scope)` in `app/utils/api_auth.py` checks the header token, the hash, expiry and scope. Rate limits default to 100 per minute and 1000 per hour.
- The API description is built in `app/routes/api_docs.py` and served at `/api/docs` and `/api/openapi.json`.

## 10. Modules

`app/utils/module_registry.py` defines modules as `ModuleDefinition` records: `id`, `name`, `category`, `blueprint_name`, dependencies, routes, icon, order and `presets`. `ModuleRegistry` answers `is_enabled`, `get_enabled_modules` and `validate_module_disable`.

- Module visibility is stored in `Settings.disabled_module_ids`, a JSON list of disabled module ids. Empty means all modules are on.
- Core modules (category `CORE`) are always enabled. Admin-only modules need an admin user. A role can hide a module for its users with `hidden_module_ids`, unless the user is a super admin.
- Presets in `ModulePreset`: `solo`, `team`, `compliance`, `office` and `everything`. `get_disabled_ids_for_preset` computes the complement and removes any module that cannot be disabled because another module depends on it.
- Admin > Modules at `/admin/modules` applies a preset or saves checkbox changes. Changes are checked against dependencies before saving.
- Routes use `@module_enabled("<module_id>")`. Disabled modules return 403 to API callers and redirect or abort for pages.
- The web setup wizard at `/setup` asks for a preset, with `solo` as the default. The two installers do not use that wizard. They run `flask first-setup`, which applies the `office` preset: time, clients, projects, bills, payments, expenses and quotes are on, the rest is off.

## 11. Move-in from Harvest

The page is `/admin/harvest-move-in` (also `/harvest-move-in`). It needs an admin login. The routes are in `app/routes/harvest_move_in.py`; the template is `app/templates/harvest_move_in/index.html`.

The page has these steps:

1. **Copy.** The admin enters the Harvest Account ID and API token. `fetch.fetch_all` in `app/services/harvest_move/fetch.py` reads the account through the Harvest API v2. It is read-only and uses `User-Agent: time-will-bill-move-in`. It fetches company, users, billable rates, cost rates, clients, contacts, projects, assignments, tasks, roles, time entries, expense categories, expenses, invoices, invoice payments, estimates and PTO resources. The same Copy step then calls `files.fetch_files` in `app/services/harvest_move/files.py` to download invoice PDFs and expense receipts. It retries, limits redirects, and skips files over 25 MB.
2. **Check.** The check step validates the copied export and writes a report. Run this before loading.
3. **Bring in.** `load.load_export` in `app/services/harvest_move/load.py` imports people, clients, contacts, projects, tasks, rates and time entries. `load_money.py` imports expense categories, expenses, invoices, invoice lines and payments. `HarvestImportMap` in `harvest_import_map` stores the id map. The load needs a successful check for the same export.
4. **Retry files / start over.** The page can retry missing files against the same export, or start over and delete an unloaded export.
5. **Download old bill PDFs.** The page serves a zip of the old Harvest bill PDFs at `/admin/harvest-move-in/bill-pdfs.zip`.

Storage and job control:

- Working files live under `UPLOAD_FOLDER/harvest_move_in/export-*`, with `status.json`, `.lock`, check and load results, and a downloaded files manifest.
- Each step runs as a child process through `flask harvest-move-in-run`, with a lock, a heartbeat and stale detection. See section 7.
- CLI commands in `app/services/harvest_move/cli.py`: `harvest-fetch` (options `--out`, `--no-files`, `--files-only`) and `harvest-load` (options `--from`, `--admin`, `--dry-run`, `--report`).
- Time off (PTO) is fetched and reported but not loaded yet. A Harvest project that is fixed fee but exists here as hourly logs a warning and its fees are not loaded.
- The old Harvest import on the import/export page was removed. The move-in page replaces it.

## 12. Differences from TimeTracker 5.25.0

Fork Commons started changing TimeTracker in December 2026. The main differences in the code are:

1. **Name and money prompts.** The product is Time Will Bill. `product.json` holds the name, version and publisher. The About page credits TimeTracker. `SUPPORT_UI_ENABLED` defaults to false, so pages and prompts that ask for money for the original project are off.
2. **First setup.** `flask first-setup` creates the first admin with a password and the business details, then marks setup complete. Both installers set `CREATE_DEFAULT_ADMIN=false` and `ALLOW_SELF_REGISTER=false`.
3. **Phone-home defaults.** Telemetry is opt-in and off by default (`ENABLE_TELEMETRY=false`, `TELE_ENABLED_DEFAULT = "false"`). `VERSION_CHECK_GITHUB_REPO` defaults to empty, so the update check is off.
4. **Two install paths.** A Windows setup with WinSW service, firewall rule and rollback (`scripts/windows-installer/`), and Linux server scripts for public or tunnel mode (`docker/server/`). Before this fork those were not in the tree.
5. **Saved price and cost.** `TimeEntry.billable_rate`, `Task.hourly_rate`, `UserCostRate` rows and `TimeEntry.cost_rate` store the price and cost rules and the snapshots on each entry. The profit report at `/reports/profit` and the admin cost-rate editor with preview are new. Reports and bills use the same resolved rates.
6. **Two taxes with four decimals.** `Invoice.tax2_rate`, `tax2_compound`, `tax2_amount` and `InvoiceItem.tax2_applies` add an optional second tax, simple or compound. Tax rate columns use four decimals (`Numeric(7, 4)`).
7. **Fixed fees and bills without a project.** `Project.is_fixed_fee` and `ProjectFee` let a project bill by fee. `Invoice.project_id` can be empty, so a bill can be made without a project.
8. **Bill correctness fixes.** Credit notes cover extra goods, expenses and minus lines (`CreditNoteService`, `CreditNote`). PDF text prints a plain `&` (`app/utils/pdf_paragraph.py`). The overdue check uses the office time zone. `pdf_credit_line` adds an optional small credit line at the bottom of PDFs; it is off by default.
9. **Harvest move-in.** A new admin page and service (`app/services/harvest_move/`) import a Harvest account. The old Harvest import was removed.
10. **Naming in files.** Downloaded files, backup names (`timewillbill_backup_*.zip`), the app manifest and exports use the new name.
11. **Office defaults.** `flask first-setup` applies the `office` preset and the bill design `builtin:simple`. Forms start with the money and the day of the office (`app/utils/office_money.py`). Bills in USD, CAD, AUD and NZD say "Tax" (`tax_word` in `app/utils/tax_rates.py`).
12. **Bill and quote PDFs.** Long tables go on to the next page (`_lay_out_long_table` in `app/utils/pdf_generator_reportlab.py`). Quotes have their own layout (`get_default_quote_template` in `app/utils/pdf_template_schema.py`).
13. **Names for screen readers.** `app/static/js/field-names.js` gives a name to fields and buttons that have none in the template.

## 13. Where to add a new page, table or migration

### New page

1. Make a blueprint module in `app/routes/<name>.py`. Create a `Blueprint`, add a route with `@<blueprint>.route(...)`, and render a template or return JSON.
2. Register it in `app/blueprint_registry.py` inside `register_all_blueprints` with `app.register_blueprint(...)`.
3. Put the template in `app/templates/<name>/index.html`. Extend `base.html` and use the macros in `app/templates/components/ui.html`.
4. Add access guards: `@login_required`, `@admin_or_permission_required("...")` or `@module_enabled("<module_id>")`.
5. For a module with a navigation entry, add a `ModuleDefinition` in `ModuleRegistry.initialize_defaults` in `app/utils/module_registry.py`, and put the id in the right preset sets if it belongs to one.
6. Add tests in `tests/`.

### New table

1. Add a model in `app/models/<name>.py` with `db.Model` and `__tablename__`.
2. Export the class in `app/models/__init__.py`.
3. Add a migration (next section).

### New migration

1. Add a file in `migrations/versions/`, for example `240_<short_name>.py`.
2. Set `revision` to the new id and `down_revision = "239_pdf_credit_line"`. Add `upgrade()` and `downgrade()`. Use `op.batch_alter_table` for table changes so SQLite can copy the table.
3. Keep the chain single-headed. The current head is `239_pdf_credit_line`.
4. Apply it with `flask db upgrade`, which the Linux start script and the Windows `server.py upgrade` also run. Add tests and, when a migration is involved, run `migrations` validation.

### New service or API endpoint

- Business rules go in `app/services/<name>.py`. Routes stay thin.
- REST API endpoints go in the matching `app/routes/api_v1_*.py` module, use `@require_api_token("<scope>")`, and add their paths to the OpenAPI spec in `app/routes/api_docs.py` for `/api/docs`.

## 14. Known limits

- **One app process.** Linux runs gunicorn with one gevent worker (`docker/start-fixed.py`). Windows runs one `server.py` process. Flask-SocketIO realtime events do not work across multiple workers without a message queue. The scheduler leadership lock only works on PostgreSQL; on SQLite the app assumes one process.
- **Windows database.** Windows uses one SQLite file. Backup and upgrade copies wait up to 60 seconds when the file is busy and then fail with "The database is busy. Try again later."
- **Plain HTTP on Windows.** The Windows app serves HTTP. The office network choice is not encrypted. The setup warns about this. HTTPS on Linux comes from Caddy or Cloudflare.
- **Port search.** New Windows installs try only ports 8080 to 8099. A busy range stops setup.
- **Two numbering paths.** Series numbering runs only when the `billing_entities` module is on (it is off by default). Without it, numbers come from the `Settings` pattern. Drafts with series numbering hold `DRAFT-<id>` numbers.
- **Final invoice states.** A sent, paid, overdue or cancelled invoice cannot return to draft or issued. A paid invoice has no outgoing status change. A cancelled invoice releases its hours.
- **Harvest move-in.** One job runs at a time. PTO is reported but not loaded. A fixed-fee Harvest project loaded into an hourly project does not load its fees. Downloads skip files over 25 MB. The import is read-only on the Harvest side.
- **Workers see all clients.** A person with the `user` role can see the names of all clients and their standard rates in pick lists. Hours, bills and reports of other people stay closed to them.
- **Telemetry and update checks.** Both are off by default. Updates are manual: run the new Windows setup or `./update.sh`.
- **E-mail.** E-mail features need a working SMTP server. Reminders and reports also need the background scheduler running.
- **Backup contents.** `backup.sh` on Linux backs up the database, `.env`, `/data`, `/app/uploads` and `/app/app/static/uploads`. It does not include `/app/logs`. The Windows zip backup does not include the log folder.
