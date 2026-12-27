//! Which template a bill prints with (old `app/utils/invoice_templates.py`).
//!
//! - `visual`          – the free-placement designer (`invoice_pdf_templates` per page size)
//! - `builtin:<name>`  – a built-in template (the stock "simple" look)
//! - `html:<id>`       – a saved template (`invoice_html_templates`)
//!
//! Order: the template frozen on the bill when it left draft, then the bill's legal entity,
//! then the office setting `invoice_pdf_template`, else `visual`. Unknown or deleted
//! references print as `visual`.

use twb_core::rusqlite::OptionalExtension;
use twb_core::{Reader, Result};

use crate::store::{self, LookConfig, LookTemplate};

pub const VISUAL: &str = "visual";
pub const DRAFT: &str = "draft";

pub const BUILTIN_DESCRIPTION: &str =
    "Logo, seller and client, line table with hours and rate, totals with VAT, bank details";

#[derive(Debug, Clone)]
pub struct ResolvedTemplate {
    pub reference: String,
    pub html: Option<String>,
    pub version_id: Option<i64>,
    pub name: String,
    pub look: Option<LookConfig>,
}

impl ResolvedTemplate {
    pub fn is_visual(&self) -> bool {
        self.reference == VISUAL
    }
}

fn visual() -> ResolvedTemplate {
    ResolvedTemplate {
        reference: VISUAL.to_owned(),
        html: None,
        version_id: None,
        name: "Visual layout".to_owned(),
        look: None,
    }
}

/// `(kind, value)`: `builtin`, `html` or `visual`.
pub fn parse_ref(reference: Option<&str>) -> (&'static str, Option<String>) {
    let text = reference.unwrap_or("").trim();
    if let Some(name) = text.strip_prefix("builtin:") {
        return ("builtin", Some(name.to_owned()));
    }
    if let Some(id) = text.strip_prefix("html:") {
        return ("html", Some(id.to_owned()));
    }
    ("visual", None)
}

pub fn builtin_names() -> Vec<&'static str> {
    twb_pdf::builtin_names()
}

pub fn builtin_source(name: &str) -> Option<&'static str> {
    twb_pdf::builtin_html(name)
}

/// The current state of a reference; unknown or deleted -> visual.
pub fn load_ref(r: &Reader, reference: Option<&str>) -> Result<ResolvedTemplate> {
    let (kind, value) = parse_ref(reference);
    match (kind, value) {
        ("builtin", Some(name)) => {
            if let Some(html) = builtin_source(&name) {
                return Ok(ResolvedTemplate {
                    reference: format!("builtin:{name}"),
                    html: Some(html.to_owned()),
                    version_id: None,
                    name: format!("{name} (built-in)"),
                    look: None,
                });
            }
        }
        ("html", Some(id)) => {
            if let Ok(template_id) = id.parse::<i64>()
                && let Some(tpl) = store::find_look_template(r, template_id)?
            {
                return Ok(from_template(tpl));
            }
        }
        _ => {}
    }
    Ok(visual())
}

fn from_template(tpl: LookTemplate) -> ResolvedTemplate {
    ResolvedTemplate {
        reference: tpl.reference,
        html: Some(tpl.html),
        version_id: None,
        name: tpl.name,
        look: Some(tpl.look),
    }
}

pub fn ref_exists(r: &Reader, reference: Option<&str>) -> Result<bool> {
    if reference.map(str::trim) == Some(VISUAL) || reference.map(str::trim).unwrap_or("").is_empty()
    {
        return Ok(true);
    }
    Ok(!load_ref(r, reference)?.is_visual())
}

pub fn ref_label(r: &Reader, reference: Option<&str>) -> Result<String> {
    Ok(load_ref(r, reference)?.name)
}

/// The template set in Settings for bills whose legal entity has none.
pub fn default_template_ref(r: &Reader) -> Result<String> {
    let value: Option<String> = r
        .query_row(
            "SELECT invoice_pdf_template FROM settings ORDER BY id LIMIT 1",
            [],
            |row| row.get(0),
        )
        .optional()?;
    Ok(value
        .map(|v| v.trim().to_owned())
        .filter(|v| !v.is_empty())
        .unwrap_or_else(|| VISUAL.to_owned()))
}

/// The template chosen on the bill's legal entity, when it has one.
fn entity_ref(r: &Reader, billing_entity_id: Option<i64>) -> Result<Option<String>> {
    let Some(entity_id) = billing_entity_id else {
        return Ok(None);
    };
    let value: Option<Option<String>> = r
        .query_row(
            "SELECT pdf_template FROM billing_entities WHERE id = ?1",
            [entity_id],
            |row| row.get(0),
        )
        .optional()?;
    Ok(value
        .flatten()
        .map(|v| v.trim().to_owned())
        .filter(|v| !v.is_empty()))
}

struct BillTemplateFields {
    status: String,
    billing_entity_id: Option<i64>,
    pdf_template_ref: Option<String>,
    pdf_template_version_id: Option<i64>,
}

fn bill_fields(r: &Reader, invoice_id: i64) -> Result<Option<BillTemplateFields>> {
    Ok(r.query_row(
        "SELECT coalesce(status, 'draft'), billing_entity_id, pdf_template_ref, pdf_template_version_id
         FROM invoices WHERE id = ?1",
        [invoice_id],
        |row| {
            Ok(BillTemplateFields {
                status: row.get(0)?,
                billing_entity_id: row.get(1)?,
                pdf_template_ref: row.get(2)?,
                pdf_template_version_id: row.get(3)?,
            })
        },
    )
    .optional()?)
}

/// The template the bill would get now, ignoring anything frozen on it.
pub fn current_choice(r: &Reader, invoice_id: i64) -> Result<ResolvedTemplate> {
    let Some(fields) = bill_fields(r, invoice_id)? else {
        return Ok(visual());
    };
    let reference = match entity_ref(r, fields.billing_entity_id)? {
        Some(reference) => reference,
        None => default_template_ref(r)?,
    };
    load_ref(r, Some(&reference))
}

/// The template the bill prints with.
pub fn resolve_invoice_template(r: &Reader, invoice_id: i64) -> Result<ResolvedTemplate> {
    let Some(fields) = bill_fields(r, invoice_id)? else {
        return Ok(visual());
    };
    if let Some(frozen) = fields
        .pdf_template_ref
        .as_deref()
        .map(str::trim)
        .filter(|f| !f.is_empty())
    {
        let (kind, _) = parse_ref(Some(frozen));
        if kind == "html" {
            if let Some(version_id) = fields.pdf_template_version_id {
                let version: Option<(String, Option<String>, i64)> = r
                    .query_row(
                        "SELECT html, look_json, template_id FROM invoice_html_template_versions WHERE id = ?1",
                        [version_id],
                        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
                    )
                    .optional()?;
                if let Some((html, look_json, template_id)) = version {
                    let name: Option<String> = r
                        .query_row(
                            "SELECT name FROM invoice_html_templates WHERE id = ?1",
                            [template_id],
                            |row| row.get(0),
                        )
                        .optional()?;
                    // The look stored with the version is the one the bill was frozen with.
                    // Old versions have none: use the template's current look when it has no HTML.
                    let look = if look_json.is_some() {
                        Some(store::parse_look(look_json))
                    } else {
                        store::find_look_template(r, template_id)?.map(|t| t.look)
                    }
                    .filter(|l| *l != LookConfig::default());
                    return Ok(ResolvedTemplate {
                        reference: frozen.to_owned(),
                        html: Some(html),
                        version_id: Some(version_id),
                        name: name.unwrap_or_else(|| frozen.to_owned()),
                        look,
                    });
                }
            }
            return load_ref(r, Some(frozen));
        }
        if kind == "builtin" {
            return load_ref(r, Some(frozen));
        }
        return Ok(visual());
    }
    if !fields.status.trim().is_empty() && fields.status != DRAFT {
        // Left draft before templates were frozen: prints as it always did.
        return Ok(visual());
    }
    current_choice(r, invoice_id)
}

/// The template a bill leaving draft must keep: `(reference, version_id)`. The bills area
/// writes these into `invoices.pdf_template_ref` and `invoices.pdf_template_version_id` when
/// the bill stops being a draft. `None` when it is already frozen.
pub fn freeze_value(r: &Reader, invoice_id: i64) -> Result<Option<(String, Option<i64>)>> {
    let Some(fields) = bill_fields(r, invoice_id)? else {
        return Ok(None);
    };
    if fields
        .pdf_template_ref
        .as_deref()
        .map(str::trim)
        .is_some_and(|f| !f.is_empty())
    {
        return Ok(None);
    }
    let resolved = current_choice(r, invoice_id)?;
    let version_id = if resolved.reference.starts_with("html:") {
        resolved.version_id.or_else(|| {
            resolved
                .reference
                .strip_prefix("html:")
                .and_then(|id| id.parse::<i64>().ok())
                .and_then(|id| {
                    r.query_row(
                        "SELECT current_version_id FROM invoice_html_templates WHERE id = ?1",
                        [id],
                        |row| row.get::<_, Option<i64>>(0),
                    )
                    .optional()
                    .ok()
                    .flatten()
                    .flatten()
                })
        })
    } else {
        None
    };
    Ok(Some((resolved.reference, version_id)))
}

/// Does this bill print with the free-placement designer?
pub fn uses_visual_layout(r: &Reader, invoice_id: i64) -> Result<bool> {
    Ok(resolve_invoice_template(r, invoice_id)?.is_visual())
}

/// (ref, label) for select boxes: saved templates, built-ins, then the Visual layout.
pub fn template_choices(r: &Reader) -> Result<Vec<(String, String)>> {
    let mut out: Vec<(String, String)> = store::list_look_templates(r)?
        .into_iter()
        .map(|t| (t.reference.clone(), t.name))
        .collect();
    for name in builtin_names() {
        out.push((format!("builtin:{name}"), format!("{name} (built-in)")));
    }
    out.push((VISUAL.to_owned(), "Visual layout".to_owned()));
    Ok(out)
}

/// Legal entities that picked their own template: `(id, name, reference)`.
pub fn entities_with_own_template(r: &Reader) -> Result<Vec<(i64, String, String)>> {
    let mut q = r.prepare(
        "SELECT id, coalesce(nullif(short_name, ''), nullif(legal_name, ''), cast(id as text)), pdf_template
         FROM billing_entities WHERE pdf_template IS NOT NULL AND trim(pdf_template) <> '' ORDER BY id",
    )?;
    let rows = q.query_map([], |row| {
        Ok((
            row.get::<_, i64>(0)?,
            row.get::<_, String>(1)?,
            row.get::<_, String>(2)?,
        ))
    })?;
    Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
}

/// Ref -> who prints with it: "Default" (Settings) and legal entity names.
pub fn used_by(r: &Reader) -> Result<std::collections::BTreeMap<String, Vec<String>>> {
    store::used_by(r)
}
