# tools/compare — the money check between the old and the new program

The old Python program (`C:\dev\time-and-billing`) is the reference. This tool puts
the same neutral test scenarios into the old program and into the new one (`twb`)
and shows every difference in hours and money, to the cent.

Status (Dec 27 2026):
- **Old side works.** `scenarios/*.json` (46 scenarios) and `results/old/*.json`
  (the committed reference) are complete and reproducible. `full_week_mixed.json`
  is the larger scenario: two people track a full week (rounding on and off)
  across three projects priced by project, by task and by person override, with
  one bill, a part payment and an amount credit note.
- **New side works through the real doors.** Every door in `new.py` (`DOORS`)
  is checked against `twb --describe` and the running program's OpenAPI
  description; a door the program lacks fails the scenario with a clear reason
  and is never faked. `new.py` signs in with a session cookie and the `X-TWB`
  header. The report totals are read through the real report doors of the new
  program: `/api/v1/reports/time` (by client, project, task and person),
  `/api/v1/reports/uninvoiced`, `/api/v1/reports/receivables`,
  `/api/v1/reports/profit`, `/api/v1/reports/expenses`,
  `/api/v1/budgets/summary`, `/api/v1/payments` and `/api/v1/payments/stats`.
  The tax summary is summed from the printed tax rows and credit note tax rows
  returned by the bill and credit-note doors (the old program had no tax
  summary report either).
- All 46 scenarios run in one command in under 2 minutes: at most 4 scenarios
  at once, each on its own port and temporary data folder
  (`TWB_COMPARE_JOBS`, default 4).
- Each scenario starts `twb` on its own empty temp data folder and a free port,
  does the first setup through `POST /api/v1/setup` with the code in
  `setup.code`, stops the program cleanly (Ctrl+Break, by PID) and removes the
  folder.
- Fields the new program cannot show through a door, or that depend on the day
  the program runs instead of the scenario clock, are counted and not compared
  (see `SKIP_PATTERNS` in `compare.py` and `not_compared` in `new.py`). The
  remaining groups and their true reasons:
  - `hours[].prepaid_hours`: no door shows how much of one entry the prepaid
    hours cover; only the monthly client totals are shown
    (`/api/v1/clients/{id}/prepaid`).
  - `bills[].prepaid_links`: no door shows the prepaid links of a bill (a fully
    prepaid entry is on no line).
  - `report.prepaid`: the old per-entry prepaid ledger has no door in the new
    program.
  - `report.prepaid_summaries`: the new prepaid door shows only the current
    period and the two before it and has no ledger; old summaries include every
    month with client entries, also older or future ones.
  - `report.budget_money`: the old total of saved-price money for all hours
    (including fixed-fee projects and hours without a project) has no single
    door; `/api/v1/budgets/summary` gives budget money only per project that
    has a budget amount.
  - Day-dependent fields when the build ignores `TWB_TEST_NOW` (a release
    build): `clock`, `report.today`, bill `is_overdue`, milestone
    `status`/`is_overdue`.

## Commands

Old side (use the old program's venv Python; it never writes in the old folder):

```bash
C:/dev/time-and-billing/.venv/Scripts/python tools/compare/old.py --all --jobs 10
C:/dev/time-and-billing/.venv/Scripts/python tools/compare/old.py scenarios/rate_basic.json
```

Each scenario runs in its own fresh temporary SQLite file and temporary data
folder. `PYTHONDONTWRITEBYTECODE=1` is set. The clock is frozen to the scenario's
`clock`, so two runs are byte-identical.

Compare (needs the new `twb` binary; `TWB_BIN` overrides the search):

```bash
python tools/compare/compare.py
python tools/compare/compare.py --scenario rate_basic
python tools/compare/compare.py --scenario rate_basic --old-dir <copy of results/old>
```

`compare.py` makes an empty temporary data folder and a free port
(127.0.0.1:0), starts `twb --no-browser --data <folder> --listen 127.0.0.1
--port <port>`, waits for `GET /api/v1/health`, makes the first setup through
`POST /api/v1/setup` with the folder's setup code, runs `new.py`, compares
every value with `results/old/<scenario>.json`, prints only the differences,
stops the process it started (by its PID) and removes the folder. Workers are
`TWB_COMPARE_JOBS` (default 4; never more than 4 at once).

Every scenario prints `same`, `allowed` or `wrong`, plus `wrong (run failed)`
when the new program refuses an input or lacks a door. Exit 1 on an unknown
difference, a known difference that no longer occurs, a bad known reason or a
run failure; 0 when only known old faults differ; 2 when `twb` is missing.
`--old-dir` points at a copy of the reference results, so a changed expected
number can show the failure without touching the committed reference.

Run `python tools/compare/new.py --print-doors` to list the doors table.

## Files

- `scenarios/*.json` — 46 neutral scenarios (test data, not old or new code).
- `old.py` — runs one scenario on the old services and models in a fresh
  temporary SQLite database; writes `results/old/<scenario>.json`.
- `results/old/*.json` — the reference results, kept in git so the reference
  works without Python and without the old program.
- `new.py` — HTTP client for `twb`: `DOORS` table + one method per action +
  `run_scenario` writing the same JSON shape as `old.py`. Bill numbers have
  their date token masked (old is frozen to the scenario clock; the new
  program uses this computer's day). `tax_lines`/`tax_breakdown` are worked out
  from the bill's door lines and rates with the rules of MONEY.md 1, 4, 5
  because the bill door returns only the printed tax rows.
- `compare.py` — starts `twb`, runs `new.py`, diffs the results, applies
  `known.json`.
- `known.json` — differences that are old FAULTS, not rules. Shape:
  `[{"scenario": "name", "path": "bills[0].total_amount", "old": "10.00", "new": "10.01", "reason": "MONEY.md line 4: ..."}]`.
  Values and path must match exactly. Every reason must point to a real line of
  `MONEY.md` (or an existing DECISION file); an unproven reason fails the run.
  A known difference that no longer occurs fails the run. Known differences are
  always printed with their reason.

Paths in diffs are JSON paths with list indexes, e.g.
`bills[0].lines[2].total_amount`, `hours[3].rate`.

## What a result holds

- `hours[]`: each time entry with `duration_seconds`, rounded `hours`
  (2 places, half up), saved and resolved `rate`, `rate_found`, `amount`,
  `billable`, `paid`, cost rate/amount and prepaid hours.
- `bills[]`: each bill with stored lines (`position`, `kind`, `description`,
  `quantity`, `unit_price`, `total_amount`, discounts, per-line tax, linked
  entry keys), `prepaid_links`, `tax_lines`, `tax_breakdown`, `tax_rows`,
  payments, credit notes, billed expenses, totals, paid, outstanding, status.
- `recurring[]`, `fee_checks[]`, `events[]` (refused payments, warnings, skipped
  repeat bills).
- `report`: hours total, `billable_money`, `budget_money`, labour cost, weekly
  sums, project and client money, prepaid ledger and summaries, expenses,
  mileage, per diem, fees, milestones, currencies.
- `reports`: the report totals compared through the report doors: time by
  client/project/task/person, uninvoiced, receivables by age, profit, tax
  summary, expenses, budgets used, and payments with their statistics. The old
  side works them out from the old program's own services and tables; the old
  program did not have every one of these pages (for example receivables
  aging), so the old figures are summed from its bills, payments, credit notes,
  hours, expenses and costs with the same rules.

## Scenario JSON

All fields are neutral test data. `clock` freezes the old program's clock
(`freezegun`). Times are naive local dates in `office.timezone`.

| Key | Meaning |
|---|---|
| `name` | must equal the file name |
| `clock` | fixed local time, e.g. `2026-06-15T10:00:00` |
| `office` | timezone, currency, `invoice_group_time_entries`, rounding (minutes/method/minimum/enforce_global), date format, invoice prefix/start number |
| `currencies` | `{code, name, symbol, decimal_places}` |
| `users` | `key, name, full_name, role, rounding, cost_rates[{from, rate}]` |
| `clients` | `key, name, default_hourly_rate, billable, prepaid_hours_monthly, prepaid_reset_day, currency, tax_rate` |
| `projects` | `key, name, client, hourly_rate, billable, is_fixed_fee, budget_amount, budget_threshold_percent, estimated_hours, status` |
| `tasks` | `key, name, project, hourly_rate, milestone, status` |
| `rate_overrides` | `project, user? (null = project), rate, from, to` |
| `tax_rules` | `name, client?, project?, rate, active, from, to, compound, inclusive` |
| `milestones` | `key, project, name, due_date, status, description` |
| `time_entries` | `key, user, project? or client?, task?, start, end, duration_seconds?, break_seconds?, notes?, billable, paid, saved_rate?, cost_rate?` |
| `expenses` | `key, user, project?, client?, title, category, amount, tax_amount, tax_rate, date, billable, reimbursable, currency, status` |
| `mileage` | `key, user, project?, date, purpose, start_location, end_location, distance_km, rate_per_km, is_round_trip, currency, create_expense` |
| `per_diems` | `key, user, project?, purpose, start, end, country, city, full_day_rate, half_day_rate, full_days, half_days, meal counts/deductions, currency, create_expense` |
| `project_costs` | `key, project, user, description, category, amount, date, billable, currency` |
| `fees` / `monthly_fees` | single fee or monthly fees (same day each month, clamped to month end) |
| `bills` | see below |
| `recurring_bills` | template fields + `generations: [{force}]` |
| `fee_checks` | `{key, action: update/delete, fee: name, ...}` to check that a billed fee is refused |

A bill: `key, client, project (null = no project), issue_date, due_date,
currency, tax_rate, tax2_rate, tax2_compound, discount_percent,
discount_amount, hours {projects, period {start, end}, layout, template,
client_entries}, lines [{description, quantity, unit_price, tax_rate,
tax2_applies, vat_category, discount_percent, discount_amount, kind, hours}],
fees (["*"] or names), costs {layout, items}, expenses (["*"] or titles),
status (draft/issued/sent/paid/cancelled), payments [{amount, date, method,
status}], credits [{kind: full/partial/amount, ...}]`.

## Old faults seen in the reference results (candidates for known.json)

These are differences inside the old program itself, not new-program diffs.
The ones the new program reproduces are in `known.json` with the line of
`MONEY.md` that makes the new value right. Report sums that the new program
does not show yet are in the skip list above.

1. `hours_rounding_quantities`: bill lines use `PrepaidHoursAllocator._hours_from_entry`,
   which quantizes 0.125 h half-even to 0.12; the hour list and `billable_money`
   round 0.125 half-up to 0.13. Result: bill subtotal 187.00 vs report
   `billable_money` 191.00 for the same hours. (MONEY.md line 3; in `known.json`.)
2. `rounding_half_cents`: SQLite `Numeric` storage rounds through a float
   (`0.005→0.01`, `0.015→0.01`, `2.675→2.67`); a line can show stored
   `total_amount` 10.05 with reloaded `line_net` 10.00 (quantity 1.005 h
   stored as 1.00, line total stored as 10.05). (MONEY.md line 4; in `known.json`.)
3. `prepaid_full_partial`: `billable_money`/weekly sums and the report totals
   use entry `billable` and the full entry hours, so an entry partly covered by
   prepaid hours counts its whole hours (e.g. 6.00 h money) although only 2.00 h
   are billable. (MONEY.md line 5; in `known.json` for `report.billable_money`,
   the weekly sums, the time report, and the profit report.)
4. `currency_decimals`: money is always stored with 2 decimals even when the
   currency has 0 (JPY) or 3 (BHD) decimals; BHD 10.555 stored as 10.55.
   (MONEY.md line 6; in `known.json`.)
5. `tax_line_rates_mixed`: the printed first-tax group for 21 % is reduced to
   20.99 to make the printed rows add up to the total tax 30.03 (raw sum);
   the 21 % group's own rounded tax is 21.00. (MONEY.md line 7; in `known.json`.)
6. `fixed_fees_milestones`: milestone status stays `upcoming` when 1 of 2 linked
   tasks is done (`refresh_status()` is not called automatically). (MONEY.md
   line 8; the new programme also reads today's day here, so status is skipped
   while there is no way to set the clock.)
7. `time_rounding_settings`: a `down` rounding of 13 minutes gives a finished
   entry with `duration_seconds=0` and `billable=true` (billed nowhere).
   (MONEY.md line 9; the warning event is in `known.json`.)
