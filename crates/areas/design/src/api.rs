//! The doors of the design area.

use serde::{Deserialize, Serialize};
use ts_rs::TS;
use twb_core::axum::http::{StatusCode, header};
use twb_core::axum::response::{IntoResponse, Response};
use twb_core::serde_json::Value;
use twb_core::{Ctx, Error, Json, Path, Result, Upload, files};

use crate::render;

/// A PDF or HTML preview shows the bill's prices: it needs `see_prices`.
fn require_prices(c: &Ctx, what: &str) -> Result<()> {
    let user = c.user()?;
    if user.see_prices() {
        Ok(())
    } else {
        Err(Error::new(
            StatusCode::FORBIDDEN,
            "forbidden",
            format!("You may not see prices, so the {what} cannot be made."),
        ))
    }
}
use crate::store::{
    self, LookConfig, LookTemplate, LookTemplateInput, PdfTemplate, PdfTemplateInput,
};

#[derive(Debug, Serialize, TS)]
pub struct PdfTemplateList {
    pub templates: Vec<PdfTemplate>,
}

#[derive(Debug, Serialize, TS)]
pub struct PdfTemplateReply {
    pub template: PdfTemplate,
}

#[derive(Debug, Serialize, TS)]
pub struct LookTemplateList {
    pub templates: Vec<LookTemplate>,
    pub items: Vec<LookTemplate>,
    pub total: usize,
}

#[derive(Debug, Serialize, TS)]
pub struct LookTemplateReply {
    pub template: LookTemplate,
}

#[derive(Debug, Serialize, TS)]
pub struct HtmlVariable {
    pub code: String,
    pub hint: String,
}

#[derive(Debug, Serialize, TS)]
pub struct BuiltinTemplateView {
    pub name: String,
    pub description: String,
    pub html: String,
}

#[derive(Debug, Serialize, TS)]
pub struct HtmlHelp {
    pub variables: Vec<HtmlVariable>,
    pub fonts: Vec<String>,
    pub builtin: Vec<BuiltinTemplateView>,
}

#[derive(Debug, Serialize, TS)]
pub struct HtmlPreviewReply {
    pub html: String,
}

#[derive(Debug, Default, Deserialize, TS)]
#[serde(default)]
pub struct HtmlSourceInput {
    #[serde(default)]
    #[ts(optional)]
    pub html: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub invoice_id: Option<i64>,
    #[serde(default)]
    #[ts(optional)]
    pub size: Option<String>,
}

async fn validate_html(c: &Ctx, source: &str, invoice_id: Option<i64>) -> Result<()> {
    if source.trim().is_empty() {
        return Ok(());
    }
    render::validate_source(&c.app, source, invoice_id).await
}

fn with_asset_base(html: &str) -> String {
    let base = "<base href=\"/api/v1/invoice-look-templates/html-assets/\">";
    let lower = html.to_ascii_lowercase();
    if let Some(i) = lower.find("<head>") {
        let at = i + "<head>".len();
        format!("{}{base}{}", &html[..at], &html[at..])
    } else {
        format!("{base}{html}")
    }
}

fn design_text(value: Option<&Value>) -> String {
    match value {
        Some(Value::String(text)) => text.clone(),
        Some(Value::Null) | None => String::new(),
        Some(other) => other.to_string(),
    }
}

fn with_used_by(
    r: &twb_core::Reader,
    mut templates: Vec<LookTemplate>,
) -> Result<Vec<LookTemplate>> {
    let used = store::used_by(r)?;
    for template in &mut templates {
        template.used_by = used.get(&template.reference).cloned().unwrap_or_default();
    }
    Ok(templates)
}

// ---------------------------------------------------------------------------
// Free-placement designs (old `invoice-pdf-templates` API and designer screens)
// ---------------------------------------------------------------------------

pub async fn list_pdf_templates(c: Ctx) -> Result<Json<PdfTemplateList>> {
    let templates = c.read(store::list_pdf_templates).await?;
    Ok(Json(PdfTemplateList { templates }))
}

pub async fn get_pdf_template(
    c: Ctx,
    Path(page_size): Path<String>,
) -> Result<Json<PdfTemplateReply>> {
    let size = store::checked_page_size(&page_size)?;
    let template = c
        .write(move |tx| store::get_pdf_template(tx, &size))
        .await?;
    Ok(Json(PdfTemplateReply { template }))
}

pub async fn save_pdf_template(
    c: Ctx,
    Path(page_size): Path<String>,
    Json(input): Json<PdfTemplateInput>,
) -> Result<Json<PdfTemplateReply>> {
    let size = page_size.clone();
    let template = c
        .write(move |tx| store::save_pdf_template(tx, &size, &input))
        .await?;
    Ok(Json(PdfTemplateReply { template }))
}

pub async fn reset_pdf_template(
    c: Ctx,
    Path(page_size): Path<String>,
) -> Result<Json<PdfTemplateReply>> {
    let size = page_size.clone();
    let template = c
        .write(move |tx| store::reset_pdf_template(tx, &size))
        .await?;
    Ok(Json(PdfTemplateReply { template }))
}

/// The default design for a page size (old `/admin/pdf-layout/default`, now JSON).
pub async fn default_pdf_template(_c: Ctx, Path(page_size): Path<String>) -> Result<Json<Value>> {
    let size = store::checked_page_size(&page_size)?;
    Ok(Json(crate::default::default_template(&size)))
}

pub async fn export_pdf_template(
    c: Ctx,
    Path(page_size): Path<String>,
) -> Result<twb_core::axum::response::Response> {
    let size = store::checked_page_size(&page_size)?;
    let template = c
        .read(move |r| store::find_pdf_template(r, &size))
        .await?
        .ok_or_else(|| Error::not_found("Template not found for this page size"))?;
    let body = if template.template_json.trim().is_empty() {
        "{}".to_owned()
    } else {
        template.template_json
    };
    files::download(
        body.into_bytes(),
        &format!("invoice_pdf_template_{}.json", template.page_size),
    )
}

pub async fn import_pdf_template(
    c: Ctx,
    Path(page_size): Path<String>,
    upload: Upload,
) -> Result<Json<PdfTemplateReply>> {
    let file = upload
        .files
        .iter()
        .find(|f| f.field == "json_file")
        .or_else(|| upload.files.first())
        .ok_or_else(|| Error::field("json_file", "Choose a JSON file"))?;
    let text = std::str::from_utf8(&file.bytes)
        .map_err(|_| Error::field("json_file", "The file is not UTF-8 text"))?
        .trim_start_matches('\u{feff}')
        .to_owned();
    let parsed: Value =
        serde_json::from_str(&text).map_err(|_| Error::field("json_file", "Invalid JSON file."))?;
    let Some(obj) = parsed.as_object() else {
        return Err(Error::field(
            "json_file",
            "Invalid template JSON format. Missing 'page' property.",
        ));
    };
    if !obj.get("page").is_some_and(Value::is_object) {
        return Err(Error::field(
            "json_file",
            "Invalid template JSON format. Missing 'page' property.",
        ));
    }
    let from_json = parsed
        .get("page")
        .and_then(|p| p.get("size"))
        .and_then(Value::as_str)
        .filter(|s| store::is_page_size(s))
        .map(str::to_owned);
    let size = match from_json {
        Some(size) => size,
        None => store::checked_page_size(&page_size)?,
    };
    let normalized = crate::default::normalize_template_json(&size, &text)?;
    let input = PdfTemplateInput {
        template_json: Some(Value::String(normalized)),
        ..PdfTemplateInput::default()
    };
    let saved = c
        .write(move |tx| store::save_pdf_template(tx, &size, &input))
        .await?;
    Ok(Json(PdfTemplateReply { template: saved }))
}

#[derive(Debug, Deserialize, TS)]
pub struct DesignPreviewInput {
    #[serde(default)]
    #[ts(type = "unknown")]
    pub template_json: Value,
    #[serde(default)]
    #[ts(optional)]
    pub invoice_id: Option<i64>,
}

pub async fn preview_pdf_template(
    c: Ctx,
    Path(page_size): Path<String>,
    Json(input): Json<DesignPreviewInput>,
) -> Result<twb_core::axum::response::Response> {
    require_prices(&c, "design preview")?;
    let size = store::checked_page_size(&page_size)?;
    let text = design_text(Some(&input.template_json));
    let bytes = render::render_design_preview(&c.app, &size, &text, input.invoice_id).await?;
    files::download(bytes, "invoice-preview.pdf")
}

// ---------------------------------------------------------------------------
// The office look and its preview
// ---------------------------------------------------------------------------

#[derive(Debug, Deserialize, TS)]
pub struct LookPreviewInput {
    #[serde(default)]
    #[ts(optional)]
    pub preset: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub accent: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub font: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub invoice_id: Option<i64>,
    #[serde(default)]
    #[ts(optional)]
    pub size: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub page_size: Option<String>,
}

pub async fn preview_look(
    c: Ctx,
    Json(input): Json<LookPreviewInput>,
) -> Result<twb_core::axum::response::Response> {
    require_prices(&c, "look preview")?;
    let size = input
        .size
        .or(input.page_size)
        .unwrap_or_else(|| "A4".to_owned());
    let config = LookConfig {
        preset: input.preset,
        accent: input.accent,
        font: input.font,
    };
    let bytes = render::preview_look(&c.app, &size, &config, input.invoice_id).await?;
    files::download(bytes, "invoice-preview.pdf")
}

// ---------------------------------------------------------------------------
// Saved templates (`invoice_html_templates`): names and the look each prints with
// ---------------------------------------------------------------------------

pub async fn list_look_templates(c: Ctx) -> Result<Json<LookTemplateList>> {
    let templates = c
        .read(|r| with_used_by(r, store::list_look_templates(r)?))
        .await?;
    let total = templates.len();
    Ok(Json(LookTemplateList {
        items: templates.clone(),
        templates,
        total,
    }))
}

pub async fn get_look_template(c: Ctx, Path(id): Path<i64>) -> Result<Json<LookTemplateReply>> {
    let template = c
        .read(move |r| {
            let mut template = with_used_by(r, vec![store::get_look_template(r, id)?])?;
            template
                .pop()
                .ok_or_else(|| Error::not_found("Template not found"))
        })
        .await?;
    Ok(Json(LookTemplateReply { template }))
}

pub async fn create_look_template(
    c: Ctx,
    Json(input): Json<LookTemplateInput>,
) -> Result<(StatusCode, Json<LookTemplateReply>)> {
    let user = c.user()?;
    if let Some(html) = input.html.as_deref() {
        validate_html(&c, html, None).await?;
    }
    let template = c
        .write(move |tx| store::create_look_template(tx, Some(user.id), input, "created"))
        .await?;
    Ok((StatusCode::CREATED, Json(LookTemplateReply { template })))
}

pub async fn update_look_template(
    c: Ctx,
    Path(id): Path<i64>,
    Json(input): Json<LookTemplateInput>,
) -> Result<Json<LookTemplateReply>> {
    let user = c.user()?;
    let existing = c.read(move |r| store::get_look_template(r, id)).await?;
    let source = match input.html.as_deref() {
        Some(html) => html.to_owned(),
        None => existing.html.clone(),
    };
    validate_html(&c, &source, None).await?;
    let template = c
        .write(move |tx| store::update_look_template(tx, Some(user.id), id, input))
        .await?;
    Ok(Json(LookTemplateReply { template }))
}

pub async fn delete_look_template(c: Ctx, Path(id): Path<i64>) -> Result<StatusCode> {
    let user = c.user()?;
    c.write(move |tx| store::delete_look_template(tx, Some(user.id), id))
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

pub async fn duplicate_look_template(
    c: Ctx,
    Path(id): Path<i64>,
) -> Result<(StatusCode, Json<LookTemplateReply>)> {
    let user = c.user()?;
    let template = c
        .write(move |tx| store::duplicate_look_template(tx, Some(user.id), id))
        .await?;
    Ok((StatusCode::CREATED, Json(LookTemplateReply { template })))
}

pub async fn upload_look_template(
    c: Ctx,
    upload: Upload,
) -> Result<(StatusCode, Json<LookTemplateReply>)> {
    let user = c.user()?;
    let file = upload
        .files
        .iter()
        .find(|f| f.field == "file")
        .or_else(|| upload.files.first())
        .ok_or_else(|| Error::field("file", "Choose an .html file"))?;
    let filename = file.name.clone();
    let bytes = file.bytes.clone();
    if !filename.to_ascii_lowercase().ends_with(".html")
        && !filename.to_ascii_lowercase().ends_with(".htm")
    {
        return Err(Error::field("file", "Upload an .html file"));
    }
    if bytes.is_empty() {
        return Err(Error::field("file", "Choose an .html file"));
    }
    if bytes.len() > twb_pdf::MAX_TEMPLATE_BYTES {
        return Err(Error::field("file", "Template is larger than 512 KB"));
    }
    let text = std::str::from_utf8(&bytes)
        .map_err(|_| Error::field("file", "The file is not UTF-8 text"))?
        .trim_start_matches('\u{feff}')
        .to_owned();
    validate_html(&c, &text, None).await?;
    let template = c
        .write(move |tx| store::upload_look_template(tx, Some(user.id), &filename, &bytes))
        .await?;
    Ok((StatusCode::CREATED, Json(LookTemplateReply { template })))
}

/// Copy a built-in template so it can be changed (`simple copy`, ...).
pub async fn duplicate_builtin_template(
    c: Ctx,
    Path(name): Path<String>,
) -> Result<(StatusCode, Json<LookTemplateReply>)> {
    let user = c.user()?;
    let source = twb_pdf::builtin_html(&name)
        .ok_or_else(|| Error::not_found("Template not found"))?
        .to_owned();
    let template = c
        .write(move |tx| {
            let free = store::free_name(tx, &format!("{name} copy"))?;
            store::create_look_template(
                tx,
                Some(user.id),
                LookTemplateInput {
                    name: Some(free),
                    description: Some(crate::templates::BUILTIN_DESCRIPTION.to_owned()),
                    html: Some(source),
                    look: None,
                },
                "duplicated",
            )
        })
        .await?;
    Ok((StatusCode::CREATED, Json(LookTemplateReply { template })))
}

pub async fn download_builtin_template(Path(name): Path<String>) -> Result<Response> {
    let source =
        twb_pdf::builtin_html(&name).ok_or_else(|| Error::not_found("Template not found"))?;
    files::download(source.as_bytes().to_vec(), &format!("{name}.html"))
}

pub async fn view_builtin_template(Path(name): Path<String>) -> Result<Json<BuiltinTemplateView>> {
    let source =
        twb_pdf::builtin_html(&name).ok_or_else(|| Error::not_found("Template not found"))?;
    Ok(Json(BuiltinTemplateView {
        name: name.clone(),
        description: crate::templates::BUILTIN_DESCRIPTION.to_owned(),
        html: source.to_owned(),
    }))
}

/// Variables, fonts and built-in templates for the administrators' HTML editor page.
pub async fn html_help() -> Result<Json<HtmlHelp>> {
    Ok(Json(HtmlHelp {
        variables: twb_pdf::TEMPLATE_VARIABLES
            .iter()
            .map(|(code, hint)| HtmlVariable {
                code: (*code).to_owned(),
                hint: (*hint).to_owned(),
            })
            .collect(),
        fonts: twb_pdf::available_fonts()
            .into_iter()
            .map(str::to_owned)
            .collect(),
        builtin: twb_pdf::builtin_names()
            .into_iter()
            .map(|name| BuiltinTemplateView {
                name: name.to_owned(),
                description: crate::templates::BUILTIN_DESCRIPTION.to_owned(),
                html: twb_pdf::builtin_html(name).unwrap_or("").to_owned(),
            })
            .collect(),
    }))
}

/// Render a template source to HTML in strict mode (old preview).
pub async fn preview_html_source(
    c: Ctx,
    Json(input): Json<HtmlSourceInput>,
) -> Result<Json<HtmlPreviewReply>> {
    require_prices(&c, "template preview")?;
    let html = render::preview_source_html(
        &c.app,
        input.html.as_deref().unwrap_or(""),
        input.invoice_id,
    )
    .await?;
    Ok(Json(HtmlPreviewReply {
        html: with_asset_base(&html),
    }))
}

/// Build the PDF of a template source in strict mode (old preview.pdf).
pub async fn preview_html_pdf(c: Ctx, Json(input): Json<HtmlSourceInput>) -> Result<Response> {
    require_prices(&c, "template preview")?;
    let size = input.size.unwrap_or_else(|| "A4".to_owned());
    let bytes = render::preview_source_pdf(
        &c.app,
        input.html.as_deref().unwrap_or(""),
        input.invoice_id,
        &size,
    )
    .await?;
    files::download(bytes, "preview.pdf")
}

/// Fonts and the logo for the editor's browser preview (never any other file).
pub async fn html_asset(c: Ctx, Path(path): Path<String>) -> Result<Response> {
    let path = path.trim_start_matches('/').to_owned();
    if path == "logo" {
        let name: String = c
            .read(|r| r.setting::<String>("company_logo_filename"))
            .await?;
        if name.trim().is_empty() {
            return Err(Error::not_found("Not found"));
        }
        let mut bytes = c.app.files().read(&name).await;
        if bytes.is_err() {
            bytes = c.app.files().read(&format!("logos/{name}")).await;
        }
        let bytes = bytes.map_err(|_| Error::not_found("Not found"))?;
        let lower = name.to_ascii_lowercase();
        let kind = if lower.ends_with(".jpg") || lower.ends_with(".jpeg") {
            "image/jpeg"
        } else if lower.ends_with(".svg") {
            "image/svg+xml"
        } else {
            "image/png"
        };
        return Ok(([(header::CONTENT_TYPE, kind)], bytes).into_response());
    }
    if let Some(font) = path.strip_prefix("fonts/")
        && let Some(bytes) = twb_pdf::html_font_bytes(font)
    {
        return Ok(([(header::CONTENT_TYPE, "font/ttf")], bytes.to_vec()).into_response());
    }
    Err(Error::not_found("Not found"))
}

pub async fn download_look_template(
    c: Ctx,
    Path(id): Path<i64>,
) -> Result<twb_core::axum::response::Response> {
    let template = c.read(move |r| store::get_look_template(r, id)).await?;
    if !template.html.trim().is_empty() {
        files::download(
            template.html.into_bytes(),
            &format!("{}.html", template.name),
        )
    } else {
        let mut look = template.look;
        if look == LookConfig::default() {
            look = LookConfig {
                preset: Some("modern".to_owned()),
                accent: None,
                font: None,
            };
        }
        let body = serde_json::to_string_pretty(&look).map_err(Error::internal)?;
        files::download(body.into_bytes(), &format!("{}.json", template.name))
    }
}
