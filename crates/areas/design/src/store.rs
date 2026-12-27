//! The rows of the design area: `invoice_pdf_templates` (one free-placement design per page
//! size) and `invoice_html_templates` (saved templates and their versions).

use serde::{Deserialize, Serialize};
use ts_rs::TS;
use twb_core::rusqlite::{OptionalExtension, Row, params};
use twb_core::{Change, Error, Instant, Reader, Result, Tx};

/// The page sizes, in the order the screens show them.
pub const PAGE_SIZES: [&str; 6] = ["A4", "Letter", "Legal", "A3", "A5", "Tabloid"];

/// The page sizes old code created by default.
pub const DEFAULT_CREATED: [&str; 5] = ["A4", "Letter", "Legal", "A3", "A5"];

/// Standard page dimensions in millimetres (old `InvoicePDFTemplate.PAGE_SIZES`).
pub fn page_dimensions_mm(size: &str) -> (f64, f64) {
    match size.trim() {
        "A5" => (148.0, 210.0),
        "A3" => (297.0, 420.0),
        "Letter" => (216.0, 279.0),
        "Legal" => (216.0, 356.0),
        "Tabloid" => (279.0, 432.0),
        _ => (210.0, 297.0),
    }
}

/// Page dimensions in points (1 pt = 1/72 inch).
pub fn page_dimensions_points(size: &str) -> (f64, f64) {
    let (w, h) = page_dimensions_mm(size);
    (w / 25.4 * 72.0, h / 25.4 * 72.0)
}

pub fn is_page_size(size: &str) -> bool {
    PAGE_SIZES.contains(&size.trim())
}

pub fn checked_page_size(size: &str) -> Result<String> {
    let s = size.trim();
    if is_page_size(s) {
        Ok(s.to_owned())
    } else {
        Err(Error::field(
            "page_size",
            "Choose one of the page sizes: A4, Letter, Legal, A3, A5 or Tabloid.",
        ))
    }
}

// ---------------------------------------------------------------------------
// Free-placement design (`invoice_pdf_templates`)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, TS)]
pub struct PdfTemplate {
    pub id: i64,
    pub page_size: String,
    pub template_html: String,
    pub template_css: String,
    pub design_json: String,
    pub template_json: String,
    pub date_format: String,
    pub is_default: bool,
    pub created_at: Instant,
    pub updated_at: Instant,
}

const TEMPLATE_COLUMNS: &str = "id, page_size, coalesce(template_html, ''), coalesce(template_css, ''),
    coalesce(design_json, ''), coalesce(template_json, ''), date_format, is_default, created_at, updated_at";

fn read_pdf_template(row: &Row) -> rusqlite::Result<PdfTemplate> {
    Ok(PdfTemplate {
        id: row.get(0)?,
        page_size: row.get(1)?,
        template_html: row.get(2)?,
        template_css: row.get(3)?,
        design_json: row.get(4)?,
        template_json: row.get(5)?,
        date_format: row.get(6)?,
        is_default: row.get(7)?,
        created_at: row.get(8)?,
        updated_at: row.get(9)?,
    })
}

pub fn find_pdf_template(r: &Reader, size: &str) -> Result<Option<PdfTemplate>> {
    Ok(r.query_row(
        &format!("SELECT {TEMPLATE_COLUMNS} FROM invoice_pdf_templates WHERE page_size = ?1"),
        [size],
        read_pdf_template,
    )
    .optional()?)
}

pub fn list_pdf_templates(r: &Reader) -> Result<Vec<PdfTemplate>> {
    let mut q = r.prepare(&format!(
        "SELECT {TEMPLATE_COLUMNS} FROM invoice_pdf_templates ORDER BY page_size"
    ))?;
    let rows = q.query_map([], read_pdf_template)?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

/// The stored template, or a made-but-not-saved default for this page size.
pub fn template_or_default(r: &Reader, size: &str) -> Result<PdfTemplate> {
    if let Some(found) = find_pdf_template(r, size)? {
        return Ok(found);
    }
    let now = r.now();
    Ok(PdfTemplate {
        id: 0,
        page_size: size.to_owned(),
        template_html: String::new(),
        template_css: String::new(),
        design_json: String::new(),
        template_json: crate::default::default_template_json(size)?,
        date_format: "%d.%m.%Y".to_owned(),
        is_default: true,
        created_at: now,
        updated_at: now,
    })
}

/// The stored template of this page size; made from the default when it is not there yet.
pub fn get_pdf_template(tx: &Tx, size: &str) -> Result<PdfTemplate> {
    if let Some(found) = find_pdf_template(tx, size)? {
        return Ok(found);
    }
    let default_json = crate::default::default_template_json(size)?;
    let now = tx.now();
    tx.execute(
        "INSERT INTO invoice_pdf_templates (page_size, template_html, template_css, design_json,
             template_json, date_format, is_default, created_at, updated_at)
         VALUES (?1, '', '', '', ?2, '%d.%m.%Y', 1, ?3, ?3)",
        params![size, default_json, now],
    )?;
    let id = tx.last_insert_rowid();
    tx.log(Change::created("invoice_pdf_template", id, size))?;
    find_pdf_template(tx, size)?.ok_or_else(|| Error::internal("invoice_pdf_template missing"))
}

/// Input of a save. `template_json` may be a JSON string or an object.
#[derive(Debug, Clone, Default, Deserialize, TS)]
#[serde(default)]
pub struct PdfTemplateInput {
    #[serde(default)]
    #[ts(optional, type = "unknown")]
    pub template_json: Option<serde_json::Value>,
    #[ts(optional)]
    pub template_html: Option<String>,
    #[ts(optional)]
    pub template_css: Option<String>,
    #[ts(optional)]
    pub design_json: Option<String>,
    #[ts(optional)]
    pub date_format: Option<String>,
}

pub fn save_pdf_template(tx: &Tx, size: &str, input: &PdfTemplateInput) -> Result<PdfTemplate> {
    let size = checked_page_size(size)?;
    let old = find_pdf_template(tx, &size)?;
    let default_json = crate::default::default_template_json(&size)?;
    let incoming = match &input.template_json {
        Some(serde_json::Value::Null) | None => default_json.clone(),
        Some(serde_json::Value::String(text)) => {
            if text.trim().is_empty() {
                default_json.clone()
            } else {
                text.clone()
            }
        }
        Some(value) => value.to_string(),
    };
    let normalized = crate::default::normalize_template_json(&size, &incoming)?;
    let date_format = input
        .date_format
        .as_deref()
        .map(str::trim)
        .filter(|d| !d.is_empty())
        .map(str::to_owned)
        .unwrap_or_else(|| {
            old.as_ref()
                .map(|t| t.date_format.clone())
                .unwrap_or_else(|| "%d.%m.%Y".to_owned())
        });
    if date_format.chars().count() > 50
        || date_format.contains('\n')
        || !crate::doc::valid_date_format(&date_format)
    {
        return Err(Error::field(
            "date_format",
            "Use a short date format, like %d.%m.%Y.",
        ));
    }
    let now = tx.now();
    let html = input
        .template_html
        .clone()
        .or_else(|| old.as_ref().map(|t| t.template_html.clone()))
        .unwrap_or_default();
    let css = input
        .template_css
        .clone()
        .or_else(|| old.as_ref().map(|t| t.template_css.clone()))
        .unwrap_or_default();
    let design_json = input
        .design_json
        .clone()
        .or_else(|| old.as_ref().map(|t| t.design_json.clone()))
        .unwrap_or_default();
    let id = match &old {
        Some(t) => {
            tx.execute(
                "UPDATE invoice_pdf_templates SET template_html = ?1, template_css = ?2,
                     design_json = ?3, template_json = ?4, date_format = ?5, updated_at = ?6
                 WHERE id = ?7",
                params![html, css, design_json, normalized, date_format, now, t.id],
            )?;
            t.id
        }
        None => {
            tx.execute(
                "INSERT INTO invoice_pdf_templates (page_size, template_html, template_css, design_json,
                     template_json, date_format, is_default, created_at, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, 1, ?7, ?7)",
                params![size, html, css, design_json, normalized, date_format, now],
            )?;
            tx.last_insert_rowid()
        }
    };
    let saved = find_pdf_template(tx, &size)?.ok_or_else(|| Error::internal("template missing"))?;
    match &old {
        Some(_) => tx.log(
            Change::updated("invoice_pdf_template", id, &size)
                .before(&old)
                .after(&saved),
        )?,
        None => tx.log(Change::created("invoice_pdf_template", id, &size).after(&saved))?,
    }
    if size == "A4" {
        // The old editor kept the A4 sources in Settings too.
        tx.set_setting("invoice_pdf_template_html", &saved.template_html)?;
        tx.set_setting("invoice_pdf_template_css", &saved.template_css)?;
        tx.set_setting("invoice_pdf_design_json", &saved.design_json)?;
    }
    Ok(saved)
}

/// Clears the custom layout and writes the default design again.
pub fn reset_pdf_template(tx: &Tx, size: &str) -> Result<PdfTemplate> {
    let size = checked_page_size(size)?;
    let old = find_pdf_template(tx, &size)?;
    let default_json = crate::default::default_template_json(&size)?;
    let now = tx.now();
    let id = match &old {
        Some(t) => {
            tx.execute(
                "UPDATE invoice_pdf_templates SET template_html = '', template_css = '',
                     design_json = '', template_json = ?1, updated_at = ?2 WHERE id = ?3",
                params![default_json, now, t.id],
            )?;
            t.id
        }
        None => {
            tx.execute(
                "INSERT INTO invoice_pdf_templates (page_size, template_html, template_css, design_json,
                     template_json, date_format, is_default, created_at, updated_at)
                 VALUES (?1, '', '', '', ?2, '%d.%m.%Y', 1, ?3, ?3)",
                params![size, default_json, now],
            )?;
            tx.last_insert_rowid()
        }
    };
    let saved = find_pdf_template(tx, &size)?.ok_or_else(|| Error::internal("template missing"))?;
    tx.log(
        Change::updated("invoice_pdf_template", id, &size)
            .before(&old)
            .after(&saved),
    )?;
    if size == "A4" {
        tx.set_setting("invoice_pdf_template_html", "")?;
        tx.set_setting("invoice_pdf_template_css", "")?;
        tx.set_setting("invoice_pdf_design_json", "")?;
    }
    Ok(saved)
}

// ---------------------------------------------------------------------------
// Saved templates (`invoice_html_templates`): a name and the look it prints with
// ---------------------------------------------------------------------------

/// What a saved template changes about the bill look.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, TS)]
#[serde(default)]
pub struct LookConfig {
    #[serde(default)]
    #[ts(optional)]
    pub preset: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub accent: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub font: Option<String>,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct LookTemplate {
    pub id: i64,
    pub name: String,
    pub description: Option<String>,
    pub html: String,
    pub look: LookConfig,
    pub source: String,
    pub version_number: i64,
    pub reference: String,
    pub used_by: Vec<String>,
    pub created_at: Instant,
    pub updated_at: Instant,
}

#[derive(Debug, Clone, Default, Deserialize, TS)]
pub struct LookTemplateInput {
    pub name: Option<String>,
    pub description: Option<String>,
    pub html: Option<String>,
    pub look: Option<LookConfig>,
}

const LOOK_COLUMNS: &str = "t.id, t.name, t.description, coalesce(t.html, ''), t.look_json, t.source,
    coalesce((SELECT v.number FROM invoice_html_template_versions v WHERE v.id = t.current_version_id), 0),
    t.created_at, t.updated_at";

pub(crate) fn parse_look(text: Option<String>) -> LookConfig {
    text.and_then(|t| {
        if t.trim().is_empty() {
            None
        } else {
            serde_json::from_str::<LookConfig>(&t).ok()
        }
    })
    .unwrap_or_default()
}

fn read_look_template(row: &Row) -> rusqlite::Result<LookTemplate> {
    let id: i64 = row.get(0)?;
    let name: String = row.get(1)?;
    Ok(LookTemplate {
        id,
        name,
        description: row.get(2)?,
        html: row.get(3)?,
        look: parse_look(row.get(4)?),
        source: row.get(5)?,
        version_number: row.get(6)?,
        reference: format!("html:{id}"),
        used_by: Vec::new(),
        created_at: row.get(7)?,
        updated_at: row.get(8)?,
    })
}

pub fn find_look_template(r: &Reader, id: i64) -> Result<Option<LookTemplate>> {
    Ok(r.query_row(
        &format!(
            "SELECT {LOOK_COLUMNS} FROM invoice_html_templates t WHERE t.id = ?1 AND t.deleted_at IS NULL"
        ),
        [id],
        read_look_template,
    )
    .optional()?)
}

pub fn get_look_template(r: &Reader, id: i64) -> Result<LookTemplate> {
    find_look_template(r, id)?.ok_or_else(|| Error::not_found("Template not found"))
}

pub fn list_look_templates(r: &Reader) -> Result<Vec<LookTemplate>> {
    let mut q = r.prepare(&format!(
        "SELECT {LOOK_COLUMNS} FROM invoice_html_templates t WHERE t.deleted_at IS NULL ORDER BY t.name COLLATE NOCASE, t.id"
    ))?;
    let rows = q.query_map([], read_look_template)?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

fn name_taken(r: &Reader, name: &str, except: Option<i64>) -> Result<bool> {
    let name = name.trim().to_lowercase();
    let found: Option<i64> = r
        .query_row(
            "SELECT id FROM invoice_html_templates WHERE deleted_at IS NULL
               AND twb_lower(name) = ?1 AND (?2 IS NULL OR id <> ?2) LIMIT 1",
            params![name, except],
            |x| x.get(0),
        )
        .optional()?;
    Ok(found.is_some())
}

/// `name` when it is free, else `name (2)`, `name (3)`...
pub fn free_name(r: &Reader, name: &str) -> Result<String> {
    let base = match name.trim() {
        "" => "template",
        other => other,
    };
    if !name_taken(r, base, None)? {
        return Ok(base.to_owned());
    }
    let mut n = 2;
    loop {
        let candidate = format!("{base} ({n})");
        if !name_taken(r, &candidate, None)? {
            return Ok(candidate);
        }
        n += 1;
    }
}

fn clean_description(text: Option<&str>) -> Option<String> {
    text.map(str::trim)
        .filter(|t| !t.is_empty())
        .map(|t| t.chars().take(255).collect())
}

fn clean_name(text: Option<&str>) -> Result<String> {
    let name = text.unwrap_or("").trim();
    if name.is_empty() {
        return Err(Error::field("name", "Give the template a name."));
    }
    if name.chars().count() > 120 {
        return Err(Error::field(
            "name",
            "Use at most 120 letters for the name.",
        ));
    }
    Ok(name.to_owned())
}

fn clean_html(text: Option<&str>) -> Result<String> {
    let html = text.unwrap_or("").replace("\r\n", "\n");
    if html.len() > 512 * 1024 {
        return Err(Error::field("html", "Template is larger than 512 KB"));
    }
    Ok(html)
}

fn clean_look(look: Option<LookConfig>) -> Result<Option<String>> {
    let Some(look) = look else {
        return Ok(None);
    };
    if let Some(preset) = look.preset.as_deref() {
        let p = preset.trim();
        if !p.is_empty() && !["classic", "modern", "minimal", "warm"].contains(&p) {
            return Err(Error::field(
                "look",
                "Choose a look: classic, modern, minimal or warm.",
            ));
        }
    }
    if let Some(font) = look.font.as_deref() {
        let f = font.trim();
        if !f.is_empty() && !["sans", "serif"].contains(&f) {
            return Err(Error::field(
                "look",
                "Choose a letter style: sans or serif.",
            ));
        }
    }
    let cleaned = LookConfig {
        preset: look
            .preset
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned),
        accent: look
            .accent
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned),
        font: look
            .font
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned),
    };
    if cleaned == LookConfig::default() {
        Ok(None)
    } else {
        Ok(Some(
            serde_json::to_string(&cleaned).map_err(Error::internal)?,
        ))
    }
}

/// Adds a version when the HTML or the look differs from the current one. Returns the version id.
/// The look is kept on the version, so a frozen bill keeps the look it was sent with.
fn save_version(
    tx: &Tx,
    template_id: i64,
    html: &str,
    look: Option<&str>,
    user_id: Option<i64>,
) -> Result<i64> {
    let current: Option<(i64, String, Option<String>)> = tx
        .query_row(
            "SELECT v.id, v.html, v.look_json FROM invoice_html_templates t
                 JOIN invoice_html_template_versions v ON v.id = t.current_version_id
             WHERE t.id = ?1",
            [template_id],
            |x| Ok((x.get(0)?, x.get(1)?, x.get(2)?)),
        )
        .optional()?;
    if let Some((id, old_html, old_look)) = &current
        && old_html == html
        && old_look.as_deref() == look
    {
        return Ok(*id);
    }
    let number: i64 = tx.query_row(
        "SELECT coalesce(max(number), 0) + 1 FROM invoice_html_template_versions WHERE template_id = ?1",
        [template_id],
        |x| x.get(0),
    )?;
    tx.execute(
        "INSERT INTO invoice_html_template_versions (template_id, number, html, look_json, created_by, created_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        params![template_id, number, html, look, user_id, tx.now()],
    )?;
    let version_id = tx.last_insert_rowid();
    tx.execute(
        "UPDATE invoice_html_templates SET current_version_id = ?1 WHERE id = ?2",
        params![version_id, template_id],
    )?;
    Ok(version_id)
}

pub fn create_look_template(
    tx: &Tx,
    user_id: Option<i64>,
    input: LookTemplateInput,
    source: &str,
) -> Result<LookTemplate> {
    let name = clean_name(input.name.as_deref())?;
    if name_taken(tx, &name, None)? {
        return Err(Error::field(
            "name",
            "A template with this name already exists",
        ));
    }
    let html = clean_html(input.html.as_deref())?;
    let look = clean_look(input.look)?;
    let now = tx.now();
    tx.execute(
        "INSERT INTO invoice_html_templates (name, description, html, source, look_json,
             created_by, updated_by, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?6, ?7, ?7)",
        params![
            name,
            clean_description(input.description.as_deref()),
            html,
            source,
            look,
            user_id,
            now
        ],
    )?;
    let id = tx.last_insert_rowid();
    save_version(tx, id, &html, look.as_deref(), user_id)?;
    let saved = get_look_template(tx, id)?;
    tx.log(Change::created("invoice_html_template", id, &name).after(&saved))?;
    Ok(saved)
}

pub fn update_look_template(
    tx: &Tx,
    user_id: Option<i64>,
    id: i64,
    input: LookTemplateInput,
) -> Result<LookTemplate> {
    let old = get_look_template(tx, id)?;
    let name = match input.name.as_deref() {
        Some(_) => clean_name(input.name.as_deref())?,
        None => old.name.clone(),
    };
    if name_taken(tx, &name, Some(id))? {
        return Err(Error::field(
            "name",
            "A template with this name already exists",
        ));
    }
    let html = match input.html.as_deref() {
        Some(_) => clean_html(input.html.as_deref())?,
        None => old.html.clone(),
    };
    let look = match input.look {
        Some(look) => clean_look(Some(look))?,
        None => serde_json::from_str::<LookConfig>(
            &serde_json::to_string(&old.look).unwrap_or_default(),
        )
        .ok()
        .and_then(|l| {
            if l == LookConfig::default() {
                None
            } else {
                serde_json::to_string(&l).ok()
            }
        }),
    };
    let description = match input.description.as_deref() {
        Some(d) => clean_description(Some(d)),
        None => old.description.clone(),
    };
    tx.execute(
        "UPDATE invoice_html_templates SET name = ?1, description = ?2, html = ?3, look_json = ?4,
             updated_by = ?5, updated_at = ?6 WHERE id = ?7",
        params![name, description, html, look, user_id, tx.now(), id],
    )?;
    save_version(tx, id, &html, look.as_deref(), user_id)?;
    let saved = get_look_template(tx, id)?;
    tx.log(
        Change::updated("invoice_html_template", id, &saved.name)
            .before(&old)
            .after(&saved),
    )?;
    Ok(saved)
}

pub fn duplicate_look_template(tx: &Tx, user_id: Option<i64>, id: i64) -> Result<LookTemplate> {
    let old = get_look_template(tx, id)?;
    let name = free_name(tx, &format!("{} copy", old.name))?;
    create_look_template(
        tx,
        user_id,
        LookTemplateInput {
            name: Some(name),
            description: old.description.clone(),
            html: Some(old.html.clone()),
            look: Some(old.look.clone()),
        },
        "duplicated",
    )
}

pub fn upload_look_template(
    tx: &Tx,
    user_id: Option<i64>,
    filename: &str,
    bytes: &[u8],
) -> Result<LookTemplate> {
    if !filename.to_ascii_lowercase().ends_with(".html")
        && !filename.to_ascii_lowercase().ends_with(".htm")
    {
        return Err(Error::field("file", "Upload an .html file"));
    }
    if bytes.is_empty() {
        return Err(Error::field("file", "Choose an .html file"));
    }
    if bytes.len() > 512 * 1024 {
        return Err(Error::field("file", "Template is larger than 512 KB"));
    }
    let text = std::str::from_utf8(bytes)
        .map_err(|_| Error::field("file", "The file is not UTF-8 text"))?;
    let text = text.trim_start_matches('\u{feff}');
    let stem = filename
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or(filename)
        .rsplit_once('.')
        .map(|(s, _)| s)
        .unwrap_or(filename)
        .trim();
    let base = if stem.is_empty() {
        "template".to_owned()
    } else {
        stem.chars().take(120).collect::<String>()
    };
    let name = free_name(tx, &base)?;
    create_look_template(
        tx,
        user_id,
        LookTemplateInput {
            name: Some(name),
            description: None,
            html: Some(text.to_owned()),
            look: None,
        },
        "uploaded",
    )
}

/// Everything that pointed at a deleted template prints with the Visual layout.
pub fn delete_look_template(tx: &Tx, user_id: Option<i64>, id: i64) -> Result<()> {
    let old = get_look_template(tx, id)?;
    let now = tx.now();
    tx.execute(
        "UPDATE invoice_html_templates SET deleted_at = ?1, updated_by = ?2, updated_at = ?1 WHERE id = ?3",
        params![now, user_id, id],
    )?;
    let reference = old.reference.clone();
    let default_ref: String = tx.setting("invoice_pdf_template")?;
    if default_ref == reference {
        tx.set_setting("invoice_pdf_template", "visual")?;
        tx.log(
            Change::updated("setting", 0, "invoice_pdf_template")
                .before(&serde_json::json!({"value": default_ref}))
                .after(&serde_json::json!({"value": "visual"})),
        )?;
    }
    tx.log(Change::deleted("invoice_html_template", id, &old.name).before(&old))
}

/// The saved template behind a `html:<id>` reference, when it exists and is not deleted.
pub fn template_by_ref(r: &Reader, reference: &str) -> Result<Option<LookTemplate>> {
    let Some(rest) = reference.strip_prefix("html:") else {
        return Ok(None);
    };
    let Ok(id) = rest.parse::<i64>() else {
        return Ok(None);
    };
    find_look_template(r, id)
}

/// ref -> who prints with it: "Default" (Settings) and legal entity names.
pub fn used_by(r: &Reader) -> Result<std::collections::BTreeMap<String, Vec<String>>> {
    let mut out: std::collections::BTreeMap<String, Vec<String>> =
        std::collections::BTreeMap::new();
    let default_ref: String = r
        .query_row(
            "SELECT coalesce(nullif(trim(invoice_pdf_template), ''), 'visual') FROM settings ORDER BY id LIMIT 1",
            [],
            |row| row.get(0),
        )
        .optional()?
        .unwrap_or_else(|| "visual".to_owned());
    out.entry(default_ref)
        .or_default()
        .push("Default".to_owned());
    let mut q = r.prepare(
        "SELECT pdf_template, coalesce(nullif(short_name, ''), nullif(legal_name, ''), cast(id as text))
         FROM billing_entities WHERE pdf_template IS NOT NULL AND trim(pdf_template) <> '' ORDER BY id",
    )?;
    let rows = q.query_map([], |row| {
        Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
    })?;
    for row in rows {
        let (reference, name) = row?;
        out.entry(reference).or_default().push(name);
    }
    Ok(out)
}
