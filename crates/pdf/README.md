# twb-pdf — bills, designs and reports as PDF

PDF crate for Time Will Bill. Built with [Typst](https://typst.app) as a library (crate
`typst` 0.15.1, Apache-2.0) so the same input gives the same PDF on Windows, macOS and Linux.

Works alone: `Cargo.toml` has its own empty `[workspace]` table while the root workspace file
is being written. Remove that table when the crate is added to the root workspace.

## What it does

| Function | Purpose |
|---|---|
| `render_bill(&BillDoc, &Look) -> Result<Vec<u8>, PdfError>` | Invoice, quote or credit note: repeated table head on long tables, `Page x of y`, long words, RTL (Arabic/Hebrew, plus Greek/Cyrillic), PNG/JPG/SVG logo, extra pictures, payment QR (EPC/GiroCode or URL), formatted notes and terms, signature place, two taxes (incl. compound), discount, part payments, status stamp (`Draft`, `Paid`, `Overdue`, `WrittenOff`), A4/A5/A3/Letter/Legal/Tabloid. Money arrives as finished text; the crate does no money math. |
| `render_design(&Design, &BillDoc) -> Result<Vec<u8>, PdfError>` | The old free-placement designer JSON: text, image, rectangle, circle, line, spacer, table, QR, barcode, `{{ field }}` expressions. See [DESIGN.md](DESIGN.md). |
| `render_html_bill(&BillDoc, template, size, date_format, logo) -> Result<Vec<u8>, PdfError>` | The old HTML/CSS/Jinja bill templates (`app/utils/invoice_pdf_html.py`): MiniJinja in a sandbox (old names, helpers and filters; fuel, recursion, output and size limits; no file or network access) and `fulgur` (MIT OR Apache-2.0) for HTML/CSS to PDF. Scripts never run. Fonts are bundled (Liberation, Montserrat, Noto); only the program's own fonts, logo and small `data:` pictures are embedded. `validate_html_template` / `render_html_bill_checked` are the strict checks; `render_html_preview` / `render_html_source` return HTML. |
| `render_report(&ReportDoc) -> Result<Vec<u8>, PdfError>` | Report PDFs (time entries, mileage, per diem, summary, time-off form, purchase order): title, meta, filters, tables with group rows and sums, bar chart, key/value grid, formatted text, signature blocks. |
| `append_receipts(&[u8], &[Receipt]) -> Result<Vec<u8>, PdfError>` | Joins PDFs and pictures (PNG/JPG/SVG) behind a bill. Pictures become one page each (raster pages at 150 dpi like the old receipts, SVG on A4). |
| `embed_xml(&[u8], &[u8], &XmlEmbed) -> Result<Vec<u8>, PdfError>` | Attaches XML (ZUGFeRD/Factur-X) and writes PDF/A-3b identification, Factur-X XMP extension schema and an sRGB output intent. |

`preview_bill_png`, `preview_design_png` and `preview_report_png` turn the same pages into PNG
pictures with `typst-render` (used by the sample program and visual checks).

### Looks

`Look` has four built-in presets (`Classic`, `Modern`, `Minimal`, `Warm`) and can be customised
with `accent`, `font` (`Sans`/`Serif`), `page_size`, `margins_mm`, `show_logo`, `show_qr`,
`show_stamp`, `page_numbers`, `footer_text`, and `pdfa3` (write PDF/A-3b straight from Typst,
needed before `embed_xml` for strict PDF/A-3 bills).

### Fonts inside the crate

`fonts/` (7.6 MB, all SIL Open Font License 1.1, licence texts next to the files):

* Noto Sans Regular/Bold/Italic/BoldItalic — Latin, Greek, Cyrillic
* Noto Serif Regular/Bold/Italic/BoldItalic — Latin, Greek, Cyrillic
* Noto Sans Mono Regular/Bold
* Noto Sans Arabic Regular/Bold — Arabic
* Noto Sans Hebrew Regular/Bold — Hebrew
* NotoSansSymbols2-Regular — check marks and other symbols

No system fonts are used. The fonts are compiled into the binary (`include_bytes!`) and parsed
once per process.

### Safety

User text is always data: it goes into a JSON file read by Typst (`json("data.json")`) and is
printed as string values. It never becomes Typst source code. The Typst world is in memory and
only contains `main.typ`, `data.json` and the pictures passed in; there is no file-system or
network access. Tests cover code-injection text and bad image paths.

## Build, test, lint

```
cd crates/pdf
cargo build -j 6
cargo test -j 6
cargo clippy --all-targets -- -D warnings
cargo run --example samples -j 6 -- <folder>
```

`samples` writes sample PDFs (four looks, custom look, detail bill with two taxes/part
payments/stamps/signature, quote, credit note, RTL Arabic/Hebrew, long multi-page bill,
old visual design, long design table, time entries report, summary report with bar chart,
time-off form, appended receipts, ZUGFeRD/PDF/A-3 PDF) and PNG page pictures in
`<folder>/png/`.

## PDF/A-3 validation

Checked with veraPDF 1.30.4 (greenfield CLI, PDF/A-3b profile):

* `Look.pdfa3 = true` bill + `embed_xml` → **PASS**
* normal Typst bill + `embed_xml` (lopdf adds `pdfaid`, Factur-X XMP + extension schema, sRGB
  output intent and the attachment) → **PASS**

The validator is a development tool and is not part of the crate.

## Speed

One-page A4 bill, release build (`cargo run --release --example speed`), 20 renders with
different bill numbers and line text after the first render: min 6.1 ms, median 8.3 ms,
average 11.4 ms, max 69.6 ms on the development Windows machine (limit in the brief: 150 ms).
An earlier run on the same build gave a 4.9 ms average.

## Notes

* Append receipts keeps the base PDF's pages unchanged and adds the receipt pages. It refuses
  broken or encrypted PDFs with `PdfError::PdfEdit`.
* `embed_xml` defaults: file name `factur-x.xml`, MIME `text/xml`, relationship `Alternative`
  (the Factur-X/PDF-A-3 value; the old Python code used `Data`), `pdfa3 = true`,
  `facturx = true`, conformance level `EN 16931`.
