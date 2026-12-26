# tools/compare — the money check between the old and the new program

The old Python program (`C:\dev\time-and-billing`) is the reference. This tool puts
the same neutral test scenarios into the old program and into the new one (`twb`)
and shows every difference in hours and money, to the cent.

Status (Dec 26 2026):
- **Old side works.** `scenarios/*.json` (45 scenarios) and `results/old/*.json`
  (the committed reference) are complete and reproducible.
- **New side waits for `twb`.** `new.py` has one client method per action and a
  doors table at the top (old API paths from `parity/functions.csv`, kind API;
  everything else is marked `GUESS`). `compare.py` starts `twb`, runs `new.py`,
  compares and prints differences. It stops with exit code 2 while `twb` is
  not built. The read-back part of `new.py` for report sums that have no old
  API door is marked `GUESS` and still needs finishing once the new doors exist.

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
```

`compare.py` makes a temporary data folder and a free port (127.0.0.1:0), starts
`twb --data <folder> --listen 127.0.0.1 --port <port>` (these flags are a GUESS,
see `TWB_ARGS`), waits for `GET /api/v1/health`, runs `new.py`, compares every
value with `results/old/<scenario>.json`, prints only the differences, and
stops the process it started by its PID. Exit 1 on an unknown difference or a
run failure, 0 when only known old faults differ, 2 when `twb` is missing.

Run `python tools/compare/new.py --print-doors` to list the doors table.

## Files

- `scenarios/*.json` — 45 neutral scenarios (test data, not old or new code).
- `old.py` — runs one scenario on the old services and models in a fresh
  temporary SQLite database; writes `results/old/<scenario>.json`.
- `results/old/*.json` — the reference results, kept in git so the reference
  works without Python and without the old program.
- `new.py` — HTTP client for `twb`: `DOORS` table + one method per action +
  `run_scenario` writing the same JSON shape as `old.py`.
- `compare.py` — starts `twb`, runs `new.py`, diffs the results, applies
  `known.json`.
- `known.json` — differences that are old FAULTS, not rules. Shape:
  `[{"scenario": "name", "path": "bills[0].total_amount", "old": "10.00", "new": "10.01", "reason": "..."}]`.
  Values and path must match exactly. Known differences are always printed
  with their reason; the coordinator decides what to do with them. Currently
  `[]` because there is no new program yet.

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
They are noted here for the coordinator; none is in `known.json` yet because
`known.json` needs the exact new value too.

1. `hours_rounding_quantities`: bill lines use `PrepaidHoursAllocator._hours_from_entry`,
   which quantizes 0.125 h half-even to 0.12; the hour list and `billable_money`
   round 0.125 half-up to 0.13. Result: bill subtotal 187.00 vs report
   `billable_money` 191.00 for the same hours.
2. `rounding_half_cents`: SQLite `Numeric` storage rounds through a float
   (`0.005→0.01`, `0.015→0.01`, `2.675→2.67`); a line can show stored
   `total_amount` 10.05 with reloaded `line_net` 10.00 (quantity 1.005 h
   stored as 1.00, line total stored as 10.05).
3. `prepaid_full_partial`: `billable_money`/weekly sums use entry `billable`
   and the full entry hours, so an entry partly covered by prepaid hours counts
   its whole hours (e.g. 6.00 h money) although only 2.00 h are billable.
4. `currency_decimals`: money is always stored with 2 decimals even when the
   currency has 0 (JPY) or 3 (BHD) decimals; BHD 10.555 stored as 10.55.
5. `tax_line_rates_mixed`: the printed first-tax group for 21 % is reduced to
   20.99 to make the printed rows add up to the total tax 30.03 (raw sum);
   the 21 % group's own rounded tax is 21.00.
6. `fixed_fees_milestones`: milestone status stays `upcoming` when 1 of 2 linked
   tasks is done (`refresh_status()` is not called automatically).
7. `time_rounding_settings`: a `down` rounding of 13 minutes gives a finished
   entry with `duration_seconds=0` and `billable=true` (billed nowhere).
