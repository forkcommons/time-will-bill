//! What went to the client is kept: the e-mailed file, or, for a bill only marked as sent or
//! issued, what it said at that moment. The latter prints with the design that was frozen on the
//! bill when it left draft (the same design the bill was sent with), never with a newer one.

use serde::{Deserialize, Serialize};
use ts_rs::TS;
use twb_core::rusqlite::{OptionalExtension, params};
use twb_core::{App, Dec4, Error, Instant, Reader, Result, Tx};
use twb_pdf::{BillDoc, Design, FontChoice, ImageData, Look, LookPreset};

use crate::store::Invoice;

#[derive(Debug, Clone, Serialize, TS)]
pub struct SentCopy {
    pub id: i64,
    pub number: String,
    pub total_amount: Dec4,
    pub currency_code: String,
    /// `issued`, `sent`, `paid` or `email`.
    pub how: String,
    pub created_at: Instant,
}

/// The design a copy was sent with: its frozen template and the date style it printed with.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct StoredDesign {
    pub reference: String,
    pub html: Option<String>,
    pub template_json: Option<String>,
    pub date_format: String,
}

impl StoredDesign {
    fn from_resolution(
        reference: &str,
        html: Option<String>,
        template_json: Option<String>,
        date_format: String,
    ) -> Self {
        Self {
            reference: reference.to_owned(),
            html,
            template_json,
            date_format,
        }
    }
}

/// The `doc` column: the bill as it said it, with the design it printed with. Old rows hold the
/// bare [`BillDoc`] and no design.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(untagged)]
pub enum StoredCopy {
    Snapshot {
        doc: BillDoc,
        #[serde(default)]
        design: Option<StoredDesign>,
    },
    Plain(BillDoc),
}

fn insert(
    tx: &Tx,
    inv: &Invoice,
    how: &str,
    pdf: Option<&[u8]>,
    doc: Option<String>,
) -> Result<()> {
    tx.execute(
        "INSERT INTO invoice_sent_copies (invoice_id, pdf, doc, number, total_amount, currency_code,
           how, created_by, created_at) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9)",
        params![
            inv.id,
            pdf,
            doc,
            inv.display_number(),
            inv.total_amount,
            inv.currency_code,
            how,
            tx.actor().user_id,
            tx.now()
        ],
    )?;
    Ok(())
}

fn html_date_format(r: &Reader) -> String {
    let office: String = r.setting("date_format").unwrap_or_default();
    let key = office.trim();
    if key.is_empty() || key == "YYYY-MM-DD" {
        "%d/%m/%Y".to_owned()
    } else {
        crate::lines::date_pattern(key).to_owned()
    }
}

/// The design that prints for this bill now: the template frozen on it, else `visual` for a bill
/// that left draft (the old order of the design area).
fn resolve_design(r: &Reader, inv: &Invoice) -> Result<Option<StoredDesign>> {
    let version_id: Option<i64> = r
        .query_row(
            "SELECT pdf_template_version_id FROM invoices WHERE id = ?1",
            [inv.id],
            |row| row.get(0),
        )
        .optional()?
        .flatten();
    let frozen = inv
        .pdf_template_ref
        .as_deref()
        .map(str::trim)
        .filter(|f| !f.is_empty());
    let reference = match frozen {
        Some(reference) => reference.to_owned(),
        None if inv.status() != crate::math::Status::Draft => "visual".to_owned(),
        None => return Ok(None),
    };
    if let Some(id) = reference.strip_prefix("html:") {
        let html = match version_id {
            Some(version_id) => r
                .query_row(
                    "SELECT html FROM invoice_html_template_versions WHERE id = ?1",
                    [version_id],
                    |row| row.get::<_, String>(0),
                )
                .optional()?,
            None => id
                .parse::<i64>()
                .ok()
                .map(|template_id| {
                    r.query_row(
                        "SELECT html FROM invoice_html_templates WHERE id = ?1 AND deleted_at IS NULL",
                        [template_id],
                        |row| row.get::<_, String>(0),
                    )
                    .optional()
                })
                .transpose()?
                .flatten(),
        };
        if let Some(html) = html {
            return Ok(Some(StoredDesign::from_resolution(
                &reference,
                Some(html),
                None,
                html_date_format(r),
            )));
        }
        return Ok(None);
    }
    if let Some(name) = reference.strip_prefix("builtin:") {
        return Ok(twb_pdf::builtin_html(name).map(|html| {
            StoredDesign::from_resolution(
                &reference,
                Some(html.to_owned()),
                None,
                html_date_format(r),
            )
        }));
    }
    // `visual`: the free-placement design of the default A4 page.
    let row: Option<(Option<String>, String)> = r
        .query_row(
            "SELECT template_json, date_format FROM invoice_pdf_templates WHERE page_size = 'A4'",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()?;
    let (template_json, date_format) = match row {
        Some((json, format)) => (
            json.map(|text| text.trim().to_owned())
                .filter(|t| !t.is_empty()),
            if format.trim().is_empty() {
                "%d.%m.%Y".to_owned()
            } else {
                format
            },
        ),
        None => (None, "%d.%m.%Y".to_owned()),
    };
    Ok(Some(StoredDesign::from_resolution(
        "visual",
        None,
        template_json,
        date_format,
    )))
}

/// Keeps what the bill says now, with the design frozen on it.
pub fn keep(tx: &Tx, inv: &Invoice, how: &str) -> Result<()> {
    let doc = crate::pdf::collect(tx, inv.id, false)?.doc;
    let design = resolve_design(tx, inv)?;
    let stored = StoredCopy::Snapshot { doc, design };
    insert(
        tx,
        inv,
        how,
        None,
        Some(twb_core::serde_json::to_string(&stored)?),
    )
}

/// Keeps the file that was e-mailed.
pub fn keep_file(tx: &Tx, inv: &Invoice, pdf: &[u8]) -> Result<()> {
    insert(tx, inv, "email", Some(pdf), None)
}

pub fn list(r: &Reader, invoice: i64) -> Result<Vec<SentCopy>> {
    let mut q = r.prepare(
        "SELECT id, number, total_amount, currency_code, how, created_at FROM invoice_sent_copies
         WHERE invoice_id = ?1 ORDER BY id DESC",
    )?;
    let rows = q.query_map([invoice], |x| {
        Ok(SentCopy {
            id: x.get(0)?,
            number: x.get(1)?,
            total_amount: x.get(2)?,
            currency_code: x.get(3)?,
            how: x.get(4)?,
            created_at: x.get(5)?,
        })
    })?;
    Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
}

fn row_of(r: &Reader, invoice: i64, copy: i64) -> Result<(Option<Vec<u8>>, Option<String>)> {
    r.query_row(
        "SELECT pdf, doc FROM invoice_sent_copies WHERE id = ?1 AND invoice_id = ?2",
        [copy, invoice],
        |x| Ok((x.get(0)?, x.get(1)?)),
    )
    .optional()?
    .ok_or_else(|| Error::not_found("Copy not found."))
}

fn office_look(r: &Reader) -> Look {
    let text = |key: &str| r.setting::<String>(key).unwrap_or_default();
    let preset = match text("invoice_look_preset")
        .trim()
        .to_ascii_lowercase()
        .as_str()
    {
        "classic" => LookPreset::Classic,
        "minimal" => LookPreset::Minimal,
        "warm" => LookPreset::Warm,
        _ => LookPreset::Modern,
    };
    let accent = text("invoice_look_accent");
    let accent = (!accent.trim().is_empty()).then(|| accent.trim().to_owned());
    let font = match text("invoice_look_font")
        .trim()
        .to_ascii_lowercase()
        .as_str()
    {
        "sans" => Some(FontChoice::Sans),
        "serif" => Some(FontChoice::Serif),
        _ => None,
    };
    let credit = r.setting::<bool>("pdf_credit_line").unwrap_or(false);
    Look {
        preset,
        accent,
        font,
        footer_text: credit.then(|| "Generated with Time Will Bill".to_owned()),
        ..Look::default()
    }
}

fn parse_doc(text: &str) -> Result<StoredCopy> {
    twb_core::serde_json::from_str(text).map_err(|e| Error::internal(format!("Sent copy: {e}")))
}

/// Renders a stored copy with its saved design when that is enough. `None`: the caller must use
/// the design area's print hook (visual design without a stored template) or the built-in look.
fn render_sync(doc: &mut BillDoc, design: &StoredDesign) -> Result<Option<Vec<u8>>> {
    if let Some(html) = design.html.as_deref().filter(|h| !h.trim().is_empty()) {
        let bytes =
            twb_pdf::render_html_bill(doc, html, "A4", &design.date_format, doc.logo.as_ref())
                .map_err(|e| Error::internal(format!("PDF: {e}")))?;
        return Ok(Some(bytes));
    }
    if let Some(text) = design
        .template_json
        .as_deref()
        .filter(|t| !t.trim().is_empty())
        && let Ok(parsed) = Design::from_json(text)
        && !parsed.elements.is_empty()
    {
        let bytes = twb_pdf::render_design(&parsed, doc)
            .map_err(|e| Error::internal(format!("PDF: {e}")))?;
        return Ok(Some(bytes));
    }
    Ok(None)
}

/// Loads the seller logo the bill had (seller snapshot, else the office setting).
async fn load_logo(app: &App, invoice_id: i64) -> Option<ImageData> {
    let name = app
        .read(move |r| {
            let snapshot: Option<Option<String>> = r
                .query_row(
                    "SELECT seller_snapshot FROM invoices WHERE id = ?1",
                    [invoice_id],
                    |row| row.get(0),
                )
                .optional()?;
            if let Some(Some(text)) = snapshot
                && let Ok(value) =
                    twb_core::serde_json::from_str::<twb_core::serde_json::Value>(&text)
                && let Some(name) = value.get("logo_filename").and_then(|v| v.as_str())
            {
                return Ok(Some(name.to_owned()));
            }
            let setting: String = r.setting("company_logo_filename").unwrap_or_default();
            Ok((!setting.trim().is_empty()).then_some(setting))
        })
        .await
        .ok()
        .flatten()?;
    let name = name.trim();
    if name.is_empty() {
        return None;
    }
    let mut bytes = app.files().read(name).await;
    if bytes.is_err() {
        bytes = app.files().read(&format!("logos/{name}")).await;
    }
    let bytes = bytes.ok()?;
    let lower = name.to_ascii_lowercase();
    if lower.ends_with(".png") {
        Some(ImageData::png(bytes))
    } else if lower.ends_with(".jpg") || lower.ends_with(".jpeg") {
        Some(ImageData::jpg(bytes))
    } else if lower.ends_with(".svg") {
        Some(ImageData::svg(bytes))
    } else {
        None
    }
}

async fn render_doc(
    app: &App,
    invoice_id: i64,
    mut doc: BillDoc,
    design: Option<StoredDesign>,
) -> Result<Vec<u8>> {
    if doc.logo.is_none() {
        doc.logo = load_logo(app, invoice_id).await;
    }
    if let Some(design) = design
        && let Some(bytes) = render_sync(&mut doc, &design)?
    {
        return Ok(bytes);
    }
    // The visual default design (no template row yet): the design area's hook prints it, else
    // the office's own look on the built-in layout.
    if let Some(hook) = app.registry().bill_print().cloned() {
        let printed = (hook.render)(app.clone(), invoice_id, "A4".to_owned(), false).await?;
        return Ok(printed.bytes);
    }
    let look = app.read(|r| Ok(office_look(r))).await?;
    twb_pdf::render_bill(&doc, &look).map_err(|e| Error::internal(format!("PDF: {e}")))
}

/// The PDF of one kept copy, as it was sent.
pub async fn render(app: &App, invoice: i64, copy: i64) -> Result<Vec<u8>> {
    let row = app.read(move |r| row_of(r, invoice, copy)).await?;
    let (pdf, doc) = row;
    if let Some(bytes) = pdf {
        return Ok(bytes);
    }
    let text = doc.unwrap_or_default();
    let (stored, old_design) = app
        .read(move |r| {
            let stored = parse_doc(&text)?;
            let needs_design = match &stored {
                StoredCopy::Snapshot { design, .. } => design.is_none(),
                StoredCopy::Plain(_) => true,
            };
            let old_design = if needs_design {
                let inv = crate::store::get(r, invoice)?;
                resolve_design(r, &inv)?
            } else {
                None
            };
            Ok((stored, old_design))
        })
        .await?;
    match stored {
        StoredCopy::Snapshot { doc, design } => {
            render_doc(app, invoice, doc, design.or(old_design)).await
        }
        StoredCopy::Plain(doc) => render_doc(app, invoice, doc, old_design).await,
    }
}

/// The PDF of one kept copy without the async print hook (kept for callers with only a reader).
pub fn file(r: &Reader, invoice: i64, copy: i64) -> Result<Vec<u8>> {
    let (pdf, doc) = row_of(r, invoice, copy)?;
    if let Some(bytes) = pdf {
        return Ok(bytes);
    }
    let stored = parse_doc(&doc.unwrap_or_default())?;
    let inv = crate::store::get(r, invoice).ok();
    let old_design = match &inv {
        Some(inv) => resolve_design(r, inv)?,
        None => None,
    };
    let (mut doc, design) = match stored {
        StoredCopy::Snapshot { doc, design } => (doc, design.or(old_design)),
        StoredCopy::Plain(doc) => (doc, old_design),
    };
    if let Some(design) = &design
        && let Some(bytes) = render_sync(&mut doc, design)?
    {
        return Ok(bytes);
    }
    let look = office_look(r);
    twb_pdf::render_bill(&doc, &look).map_err(|e| Error::internal(format!("PDF: {e}")))
}
