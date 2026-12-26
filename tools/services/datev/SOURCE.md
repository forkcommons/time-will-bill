# DATEV EXTF Buchungsstapel file export

- Read: 2026-12-26.
- Docs:
  - DATEV developer platform docs: `https://developer.datev.de/datev/platform/docs/`

## API version and addresses

No online API is used. The export is a semicolon-separated EXTF CSV (`"EXTF";700;21;"Buchungsstapel";...`) that the office uploads to DATEV Unternehmen online. Consultant (Berater-Nr) and client (Mandanten-Nr) numbers come from the integration settings.

## What we use

- Build one booking line per sent/paid invoice: amount, H (credit), EUR, revenue account (default 8400), receivables account (default 10000), Belegdatum DDMM, invoice number and client name.
- Write the file under `integration_exports/` and keep its stored path and filename so the detail page can download it.

## Limits and error replies

The file is generated locally; there is no service error. A missing consultant or client number makes the connection test fail with a clear message. Amounts use a comma as decimal separator and semicolons separate fields; text is cleaned of semicolons and line breaks.

## Where the docs leave a doubt

The exact column count expected by every DATEV import mode differs; this exporter keeps the subset used by the old program. The public developer page was read for the platform overview only.
