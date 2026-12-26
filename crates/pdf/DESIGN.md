# Free-placement design (`Design` / `render_design`)

This crate renders the JSON that the old visual designer produced
(`app/templates/admin/pdf_layout.html`, `generateCode()`), which the old program drew with
`ReportLabTemplateRenderer` (`app/utils/pdf_generator_reportlab.py`) and saved in
`invoice_pdf_templates.template_json`. `pdf_template_schema.py` has the same element list.
The HTML/Jinja invoice templates (`invoice_pdf_html.py`) are a separate system and are not
this JSON.

Parse it with `Design::from_json` or `Design::from_value`. Numbers may be JSON numbers or
numeric strings (the old code called `float(...)`). Unknown element types are skipped.
`Design` is plain data; give pictures with `with_asset(name, ImageData)`.

## Page

```json
{ "page": { "size": "A4", "margin": { "top": 20, "right": 20, "bottom": 20, "left": 20 } },
  "elements": [ ... ],
  "styles": { ... } }
```

* `size`: `A4`, `A5`, `A3`, `Letter`, `Legal`, `Tabloid` (unknown → `A4`).
* `margin`: millimetres; used to limit table width and as the top/bottom room when a long
  table flows across pages. Elements may still sit anywhere on the page.
* `styles`: parsed and ignored, as in the old canvas renderer (element `style` is what
  prints). Older ReportLab story code used the named styles only for `spaceAfter`, which the
  canvas renderer never read.

All element coordinates are **points** (1/72 inch) from the **top-left** of the page, y going
down, as in the old JSON.

## Properties common to elements

| Property | Support |
|---|---|
| `x`, `y` | Position in points. Out-of-page values are clamped/skipped like the old code. |
| `width`, `height` | Points. Defaults follow the old element (text 400, image 100×100, rect 100×100, circle 100 wide, line 100, table 515, QR 80, barcode 200×50). |
| `hidden` | `true` skips the element. |
| `rotation` | Degrees clockwise around the top-left corner. (The HTML preview honoured it; the old ReportLab canvas ignored it; here it is drawn.) |
| `opacity` (element or `style.opacity`) | 0..1, applied to text/fills/strokes/QR/barcode. Raster images are composited over white; SVG gets an `opacity` attribute on `<svg>`. |
| `group_id` / `groupId`, `locked` | Kept in the parsed structs; they are editor metadata and do not change the page. |

## Element kinds

### `text`

| Field | Support |
|---|---|
| `text` | `{{ ... }}` fields are replaced (see below). `\n` starts a new line. Text wraps at `width`. |
| `style.font` | `Helvetica`/`Arial` → Noto Sans; `Times…` → Noto Serif; `Courier…` → Noto Sans Mono; `Bold` → bold weight; `Oblique`/`Italic` → italic. Arabic, Hebrew and symbols fall back to the bundled Noto fonts. |
| `style.size` | Points, default 10. |
| `style.color` | `#rgb`, `#rrggbb`, `rgb(r,g,b)`, named colours from `_normalize_color`; unknown → black. |
| `style.align` | `left`, `center`, `right`, `justify` (justify wraps and justifies). |
| `style.verticalAlign` / `style.valign` | `top`, `middle`/`center`, `bottom`, used when `height` > 0. |
| `style.opacity` | 0..1. |
| `style.spaceAfter` | Accepted; no effect in free placement. |
| `width`, `height` | `height` 0/absent = auto height. |

### `image`

| Field | Support |
|---|---|
| `source` | After `{{ ... }}` replacement: `data:image/png|jpeg|svg;base64,...`; `logo` or a `get_logo_base64(...)` result (uses `BillDoc::logo`); a name in `Design.assets` (exact or file basename); a name in `BillDoc::pictures`. Empty, unreadable or unknown sources are skipped (old behaviour), never read from disk or network. |
| `width`, `height` | Box size in points. |
| `decorative` | `true` stretches to the box (`fit: stretch`); otherwise the picture keeps its aspect ratio inside the box (`fit: contain`). |
| `opacity` | 0..1. |
| `rotation` | Degrees. |

### `rectangle`

| Field | Support |
|---|---|
| `style.fill` or `fill` | Colour; `null`, missing, `transparent`/`none` = no fill. |
| `style.stroke` or `stroke` | Colour; default black; `transparent`/`none` = no stroke. |
| `style.strokeWidth` or `strokeWidth` | Points, default 1; 0 = no stroke. |
| `style.opacity` / `opacity` | 0..1. |
| `width`, `height`, `rotation` | Supported. |

### `circle`

Same style fields as `rectangle`. `x`, `y`, `width` describe the top-left corner and the
diameter of the bounding square (the old canvas: centre at `x + width/2, y + width/2`).
`height` is not used for an ellipse (the old renderer did not draw ellipses).

### `line`

Horizontal line at `y` from `x` to `x + width`. `style.stroke` (default black),
`style.strokeWidth` (default 1, 0 → 1), `style.opacity`, `rotation`.

### `spacer`

Accepted and ignored, as the old free-placement renderer did (it was only used by the older
story-based path).

### `table`

| Field | Support |
|---|---|
| `x`, `y`, `width` | Position and target width in points. The width is capped to the remaining page width at `x` (`page width - x - page.margin.right`, at least 10 pt), like the old `_table_max_width`. |
| `columns[]` | `header` (fields allowed), `width` (relative points, default 100), `field` (key in the row object), `align` (`left`/`center`/`right`/`justify`). Column widths are scaled to the target width; each column keeps at least 10 pt (old `_scaled_table_col_widths`). |
| `data` | Field expression that resolves to a list (for example `{{ invoice.all_line_items }}` or `{{ invoice.expenses }}`). A single object becomes one row. An empty/missing data string prints the header only; a data source that resolves to nothing prints a row with `No data` in the first cell (old behaviour). |
| `row_template` | Map `field` → template string; `item` and `expense` both name the current row. Without a template the field is read directly from the row. |
| `style.headerBackground`, `headerTextColor`, `rowBackground`, `rowTextColor` | Colours; old defaults `#f8f9fa`, `#000000`, `#ffffff`, `#000000`. |
| `style.borderColor`, `borderWidth` | Grid lines; old defaults `#e2e8f0`, 0.5 pt (≤ 0 also becomes 0.5 pt). |
| `style.altRowBackground` / `alternateRowBackground` | Optional second row colour for alternating data rows. |
| `style.headerFont`, `rowFont` | Font names mapped as for text; old defaults `Helvetica-Bold`, `Helvetica`. |
| `style.headerFontSize`, `rowFontSize` | Points; old defaults 12 and 10. |
| `style.opacity` / `opacity` | 0..1. |
| `rotation` | Degrees. A rotated table is placed at its coordinates without reflow. |

Table layout follows the old canvas: cell padding 6 pt left/right, 3 pt top/bottom for data
rows and 12 pt top/bottom for the header; text wraps inside cells and newlines are kept.

**Long tables.** When the design has exactly one unrotated table and it does not fit between
its `y` and the first element below it (or the bottom margin), the table flows across pages:
the header repeats on every page, the table continues from the top margin of the next page,
and elements below the table (same column, `y` greater than the table's) move after it with a
15 pt gap, keeping their spacing to each other; if they do not fit, they start on a new page.
Elements beside or above the table stay at their page-1 positions. With several tables, or a
rotated table, tables stay at their coordinates (the old code also only reflowed one table).

### `qr_code`

| Field | Support |
|---|---|
| `value`, `text`, `dataField` | Payload after field replacement. First non-empty one wins, as in the old code. |
| `epc` / `sepa` / `girocode` / `mode` / `barcodeType` | Set to `true` or `epc`/`sepa`/`girocode`/`epc_sepa` → build the EPC/GiroCode SEPA payload (version 002). Name, IBAN and BIC come from `BillDoc.payment_qr` when it is `Epc`, else are read from `payment_details`/seller bank details (`IBAN:`, `BIC:` lines). Amount is `BillDoc.total` with spaces removed; remittance is `BillDoc.number`. |
| `width`, `height` | Default 80 pt; missing/0 height = width. Drawn as vector modules with a 4-module white quiet zone and a white background. |
| `rotation`, `opacity` | Supported (opacity applies to the dark modules). |
| Empty payload or bad payload | Skipped. |

### `barcode`

Code 128 (automatic code set, from the `code128` crate) with the 10-module quiet zones
included. Payload resolution and EPC flags are the same as for `qr_code`. Defaults 200×50 pt;
bars fill the element height. `rotation`, `opacity` supported.

## Field expressions (`{{ ... }}`)

The old designer JSON evaluates Jinja2 expressions in text, headers, row templates, image
sources and data sources. This crate evaluates a safe subset in Rust; user text is never
parsed as Typst code.

Supported:

* Paths: `invoice.number`, `settings.company_name`, `item.description`, `a.b[0]`, `a['key']`.
* Literals: `'text'`, `"text"`, numbers, `true`, `false`, `none`/`null`, lists `[a, b]`.
* Operators: `+ - * /`, `~` (text join), `== != < <= > >=`, `and`, `or`, `not`,
  `is none`, `is not none`, parentheses.
* Conditional expression: `a if condition else b` (nested allowed, `else` optional → empty).
* Filters after `|`: `select`, `join(sep)`, `upper`, `lower`, `title`, `trim`, `length`,
  `first`, `last`, `default(x)`, `safe`, `string`, `int`, `format_tax_rate`, `format_money`,
  `money`, `qty`, `format_date`, `doc_date`.
* Functions: `format_money(x)` / `money(x)` (a string is returned unchanged — money arrives
  as finished text; a number is formatted with 2 decimals), `format_date(x)` / `doc_date(x)`
  (text unchanged), `format_tax_rate`, `qty`, `lines`, `paragraphs` (text unchanged),
  `len(x)`, `has_logo()`, `get_logo_path()`, `get_logo_base64(x)`, `get_image_base64(x)`.
* `get_logo_path()` is `"logo"` when `BillDoc.logo` is set; `get_logo_base64(...)` returns
  `"logo"` then, otherwise `""`. The image resolver turns `"logo"` into `BillDoc.logo`.

Missing fields print empty text. A broken expression is left as written (like the old
try/except logging path). Jinja statements (`{% if %}`, `{% for %}`) are not part of the
designer JSON and are not supported; conditions are written as expressions.

## Context (what `{{ ... }}` can see)

Built in Rust from `BillDoc`; `invoice` and `quote` hold the same data.

* `invoice` / `quote`: `id` (null), `number`, `invoice_number`, `display_number`,
  `issue_date`, `due_date`, `status`, `client_id` (null), `client_name`, `client_email`,
  `client_address`, `subtotal`, `tax_rate`, `tax2_rate`, `tax2_compound`, `tax_amount`
  (`BillDoc.tax_total`, else the single tax amount), `tax2_amount`, `total_amount`,
  `discount_amount`, `discount_value`, `discount_percent` (empty), `notes`, `terms`,
  `items`, `all_line_items`, `rows` (all lines), `extra_goods` (kind `goods`), `expenses`
  (kind `expense`), `project` (`name`, `code`, `description`, `billing_ref`, `id`),
  `client`, `tax_lines`, `tax_rows` (kind, label, rate, compound, taxable, amount),
  `has_second_tax`, `show_breakdown`, `show_hours`, `currency_code`, `currency`,
  `payment_details_text`, `payment_purpose`, `terms_text`, `vat_category`,
  `buyer_snapshot`, `reference`, `reason`, `kind`.
* Row objects (`item` and `expense`): `number` (1-based), `description`, `quantity`,
  `unit_price`, `total_amount`, `amount`, `kind`, `is_hours`, `note`, `title`
  (`BillLine.title` or description), `expense_date` (`BillLine.date` or empty), `category`,
  `date`.
* `settings`: `company_name`, `company_address`, `company_email`, `company_phone`,
  `company_website`, `company_tax_id`, `company_vat_number`, `company_registration_number`,
  `company_bank_info`, `company_iban`, `company_bic`, `company_country`, `currency`,
  `invoice_terms`, `logo` (`"logo"` or empty).

## Safety

* All text (element text, headers, templates, field values) is JSON data. Typst reads it with
  `json("data.json")` and prints string values; no user text is put into Typst source.
* Only numbers formatted by this crate (coordinates, sizes, colours after normalisation) and
  generated file names reach Typst source.
* The Typst world is in memory: `main.typ`, `data.json` and the pictures the crate put in.
  There is no file-system or network access, so `../../...` or `file:///...` sources fail to
  resolve and are skipped.
* `user_text_never_becomes_typst_code` and
  `design_empty_table_prints_no_data_and_bad_image_sources_are_skipped` in `tests/pdf.rs`
  test this.

## Known differences from the old ReportLab canvas

* Text wraps at `width` (the HTML preview already did; the old canvas only wrapped
  justified text and let other long lines run past the box). Very long words are broken with
  zero-width spaces so they stay inside tables and cells.
* `rotation` is drawn (the HTML preview honoured it, the old canvas ignored it).
* Circle `height` does not make an ellipse.
* Multiple tables and rotated tables do not reflow across pages.
* SVG pictures use Typst's SVG reader; text in SVG relies on the bundled fonts, so logos with
  outlined paths are safest.
