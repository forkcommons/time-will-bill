//! Printing a bill with the resolved template: the free-placement design (`render_design`) or
//! the chosen look (`render_bill`), plus the previews of the design and look screens.

use twb_core::rusqlite::OptionalExtension;
use twb_core::{App, Error, Reader, Result};
use twb_pdf::{Design, ImageData, Look, Receipt};

use crate::doc::{self, Collected};
use crate::looks;
use crate::store::{self, LookConfig};
use crate::templates::{self, ResolvedTemplate};

/// A finished bill PDF and what could not be put into it.
pub struct Rendered {
    pub bytes: Vec<u8>,
    pub number: String,
    pub page_size: String,
    pub reference: String,
    pub not_attached: Vec<String>,
}

struct Plan {
    resolved: ResolvedTemplate,
    template_json: String,
    look: Look,
    collected: Collected,
}

fn read_plan(
    r: &Reader,
    invoice_id: i64,
    page_size: &str,
    as_sent: bool,
    force_ref: Option<&str>,
) -> Result<Plan> {
    let resolved = match force_ref {
        Some(reference) => templates::load_ref(r, Some(reference))?,
        None => templates::resolve_invoice_template(r, invoice_id)?,
    };
    if resolved.is_visual() {
        let template = store::template_or_default(r, page_size)?;
        let raw = template.template_json;
        let template_json = if raw.trim().is_empty() {
            crate::default::default_template_json(page_size)?
        } else {
            // A stored template from an older page size is put right; a broken one prints the default.
            crate::default::normalize_template_json(page_size, &raw)
                .unwrap_or(crate::default::default_template_json(page_size)?)
        };
        let format = doc::date_pattern(r, Some(&template.date_format))?;
        let collected = doc::collect(r, invoice_id, &format, as_sent)?;
        Ok(Plan {
            resolved,
            template_json,
            look: Look::default(),
            collected,
        })
    } else {
        let look = looks::look_for(r, page_size, resolved.look.as_ref())?;
        let format = doc::date_pattern(r, None)?;
        let collected = doc::collect(r, invoice_id, &format, as_sent)?;
        Ok(Plan {
            resolved,
            template_json: String::new(),
            look,
            collected,
        })
    }
}

fn image(name: &str, bytes: Vec<u8>) -> Option<ImageData> {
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

async fn load_logo(app: &App, name: &Option<String>) -> Option<ImageData> {
    let name = name.as_deref()?.trim();
    if name.is_empty() {
        return None;
    }
    let mut bytes = app.files().read(name).await;
    if bytes.is_err() {
        bytes = app.files().read(&format!("logos/{name}")).await;
    }
    bytes.ok().and_then(|b| image(name, b))
}

async fn append_attachments(app: &App, bytes: &mut Vec<u8>, collected: &Collected) -> Vec<String> {
    let mut not_attached = Vec::new();
    for (label, path) in &collected.attachments {
        let bytes_of = match path {
            Some(path) => app.files().read(path).await.ok().map(|b| (path, b)),
            None => None,
        };
        let receipt = bytes_of.and_then(|(path, b)| {
            if path.to_ascii_lowercase().ends_with(".pdf") {
                Some(Receipt::Pdf(b))
            } else {
                image(path, b).map(Receipt::Image)
            }
        });
        match receipt {
            Some(r) => match twb_pdf::append_receipts(bytes, &[r]) {
                Ok(joined) => *bytes = joined,
                Err(_) => not_attached.push(label.clone()),
            },
            None => not_attached.push(label.clone()),
        }
    }
    not_attached
}

/// Prints one bill: the resolved template, or `force_ref` when the caller asks for one.
pub async fn render_with_ref(
    app: &App,
    invoice_id: i64,
    page_size: &str,
    as_sent: bool,
    force_ref: Option<&str>,
) -> Result<Rendered> {
    let size = if store::is_page_size(page_size) {
        page_size.trim().to_owned()
    } else {
        "A4".to_owned()
    };
    let forced = force_ref.map(str::to_owned);
    let plan = app
        .read(move |r| read_plan(r, invoice_id, &size, as_sent, forced.as_deref()))
        .await?;
    let page_size = if store::is_page_size(page_size) {
        page_size.trim().to_owned()
    } else {
        "A4".to_owned()
    };
    let mut collected = plan.collected;
    if let Some(logo) = load_logo(app, &collected.logo).await {
        collected.doc.logo = Some(logo);
    }
    let doc = collected.doc.clone();
    let number = doc.number.clone();
    let reference = plan.resolved.reference.clone();
    let mut bytes = if plan.resolved.is_visual() {
        let design = Design::from_json(&plan.template_json)
            .map_err(|e| Error::invalid(format!("Invalid template JSON: {e}")))?;
        twb_core::tokio::task::spawn_blocking(move || twb_pdf::render_design(&design, &doc))
            .await
            .map_err(Error::internal)?
            .map_err(|e| Error::internal(format!("PDF: {e}")))?
    } else {
        let look = plan.look;
        twb_core::tokio::task::spawn_blocking(move || twb_pdf::render_bill(&doc, &look))
            .await
            .map_err(Error::internal)?
            .map_err(|e| Error::internal(format!("PDF: {e}")))?
    };
    let not_attached = append_attachments(app, &mut bytes, &collected).await;
    Ok(Rendered {
        bytes,
        number,
        page_size,
        reference,
        not_attached,
    })
}

/// Prints a bill with the template it gets now (frozen, legal entity, office setting).
pub async fn render_invoice(
    app: &App,
    invoice_id: i64,
    page_size: &str,
    as_sent: bool,
) -> Result<Rendered> {
    render_with_ref(app, invoice_id, page_size, as_sent, None).await
}

fn latest_invoice(r: &Reader) -> Result<Option<i64>> {
    Ok(r.query_row("SELECT max(id) FROM invoices", [], |x| {
        x.get::<_, Option<i64>>(0)
    })?)
}

fn exists(r: &Reader, id: i64) -> Result<bool> {
    let found: Option<i64> = r
        .query_row("SELECT id FROM invoices WHERE id = ?1", [id], |x| x.get(0))
        .optional()?;
    Ok(found.is_some())
}

fn preview_collect(r: &Reader, invoice_id: Option<i64>, format: &str) -> Result<Collected> {
    let chosen = match invoice_id {
        Some(id) => {
            if exists(r, id)? {
                Some(id)
            } else {
                return Err(Error::not_found("Invoice not found"));
            }
        }
        None => latest_invoice(r)?,
    };
    match chosen {
        Some(id) => doc::collect(r, id, format, false),
        None => {
            let (doc, logo) = doc::sample(format, r.today()?);
            Ok(Collected {
                doc,
                logo,
                attachments: Vec::new(),
            })
        }
    }
}

/// Renders a design JSON (the designer canvas, maybe not saved yet) on a bill, or on the
/// sample bill when the program has no bills.
pub async fn render_design_preview(
    app: &App,
    page_size: &str,
    design_json: &str,
    invoice_id: Option<i64>,
) -> Result<Vec<u8>> {
    let size = store::checked_page_size(page_size)?;
    let text = crate::default::normalize_template_json(&size, design_json)?;
    let design =
        Design::from_json(&text).map_err(|e| Error::field("template_json", e.to_string()))?;
    let plan_size = size.clone();
    let mut collected = app
        .read(move |r| {
            let saved_format: Option<String> = r
                .query_row(
                    "SELECT date_format FROM invoice_pdf_templates WHERE page_size = ?1",
                    [&plan_size],
                    |x| x.get(0),
                )
                .optional()?;
            let format = doc::date_pattern(r, saved_format.as_deref())?;
            preview_collect(r, invoice_id, &format)
        })
        .await?;
    if let Some(logo) = load_logo(app, &collected.logo).await {
        collected.doc.logo = Some(logo);
    }
    let doc = collected.doc;
    twb_core::tokio::task::spawn_blocking(move || twb_pdf::render_design(&design, &doc))
        .await
        .map_err(Error::internal)?
        .map_err(|e| Error::internal(format!("PDF: {e}")))
}

/// Renders the chosen look (maybe not saved yet) on a bill, or on the sample bill.
pub async fn preview_look(
    app: &App,
    page_size: &str,
    config: &LookConfig,
    invoice_id: Option<i64>,
) -> Result<Vec<u8>> {
    let size = if store::is_page_size(page_size) {
        page_size.trim().to_owned()
    } else {
        "A4".to_owned()
    };
    let config = config.clone();
    let (mut collected, look) = app
        .read(move |r| {
            let format = doc::date_pattern(r, None)?;
            let collected = preview_collect(r, invoice_id, &format)?;
            let look = looks::look_from_config(r, &size, &config)?;
            Ok((collected, look))
        })
        .await?;
    if let Some(logo) = load_logo(app, &collected.logo).await {
        collected.doc.logo = Some(logo);
    }
    let doc = collected.doc;
    twb_core::tokio::task::spawn_blocking(move || twb_pdf::render_bill(&doc, &look))
        .await
        .map_err(Error::internal)?
        .map_err(|e| Error::internal(format!("PDF: {e}")))
}
