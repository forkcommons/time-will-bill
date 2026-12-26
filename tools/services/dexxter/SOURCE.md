# Dexxter sales invoice upload (file export)

- Read: 2026-12-26.
- Docs:
  - Dexxter: `https://dexxter.be/`

## API version and addresses

Dexxter has no public API used by the old program. The connector builds a ZIP with a PDF (and optional basic UBL 2.1 XML) per sent/paid invoice plus `manifest.csv`; the office uploads it under Inkomsten, Verkoopfacturen, Factuur uploaden.

## What we use

- Render each invoice PDF with the bills area (`twb-bills` PDF render) and add the basic UBL XML when `include_ubl` is on.
- Write `manifest.csv` with `;` delimiter and columns invoice_number, issue_date, client_name, client_vat, currency, net, tax_rate, tax_amount, gross, status.
- Pack `manifest.csv`, PDFs and XMLs into a ZIP, store it under `integration_exports/`, and remember the filename on the invoice links so the next sync skips it unless `include_previously_exported` is on.

## Limits and error replies

No outside request is made; there is no rate limit or error reply. Missing invoice data or a PDF that cannot be rendered skips that invoice and reports it in the sync errors list.

## Where the docs leave a doubt

Dexxter upload steps are described on its public site; there is no API contract to verify. The old program used a richer Peppol UBL through the einvoice area; that area is empty in this build, so the XML here is a basic UBL 2.1 invoice with the same totals and lines.
