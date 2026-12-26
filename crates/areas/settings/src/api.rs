//! The doors of the settings area.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use ts_rs::TS;
use twb_core::axum::http::StatusCode;
use twb_core::axum::response::{IntoResponse, Response};
use twb_core::serde_json::{Value, json};
use twb_core::{Change, Ctx, Error, Json, ListQuery, Mail, Path, Query, Result, Upload};

use crate::rules;
use crate::store::{
    self, EmailConfig, EmailStatus, LogoState, ModulesView, SystemInfo, VersionCheck,
};

#[derive(Debug, Clone, Serialize, TS)]
pub struct MessageReply {
    pub success: bool,
    pub message: String,
}

#[derive(Debug, Deserialize, TS)]
pub struct ModulesInput {
    pub disabled_module_ids: Vec<String>,
    #[serde(default)]
    #[ts(optional)]
    pub locked_client_id: Option<i64>,
}

#[derive(Debug, Deserialize, TS)]
pub struct PresetInput {
    pub preset: String,
}

#[derive(Debug, Deserialize, TS)]
pub struct TemplateInput {
    pub name: String,
    #[serde(default)]
    #[ts(optional)]
    pub description: Option<String>,
    #[serde(default)]
    pub html: String,
    #[serde(default)]
    #[ts(optional)]
    pub css: Option<String>,
    #[serde(default)]
    pub is_default: bool,
}

#[derive(Debug, Deserialize, TS)]
pub struct TemplateTestInput {
    #[serde(default)]
    #[ts(optional)]
    pub recipient: Option<String>,
    #[serde(default, deserialize_with = "maybe_int")]
    #[ts(optional)]
    pub invoice_id: Option<i64>,
    #[serde(default)]
    #[ts(optional)]
    pub custom_message: Option<String>,
}

#[derive(Debug, Deserialize, TS)]
pub struct EmailConfigInput {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default)]
    pub server: String,
    #[serde(default = "default_port", deserialize_with = "int_or_text")]
    pub port: i64,
    #[serde(default = "default_true")]
    pub use_tls: bool,
    #[serde(default)]
    pub use_ssl: bool,
    #[serde(default)]
    pub username: String,
    #[serde(default)]
    pub password: String,
    #[serde(default)]
    pub default_sender: String,
    #[serde(default)]
    pub test_recipient: String,
}

fn default_port() -> i64 {
    587
}

fn default_true() -> bool {
    true
}

/// A whole number sent as a number or as text (a form sends text).
fn int_or_text<'de, D: serde::Deserializer<'de>>(d: D) -> std::result::Result<i64, D::Error> {
    use serde::de::Error as _;
    let value = Value::deserialize(d)?;
    match value {
        Value::Number(n) => n
            .as_i64()
            .ok_or_else(|| D::Error::custom("Enter a whole number.")),
        Value::String(s) => s
            .trim()
            .parse::<i64>()
            .map_err(|_| D::Error::custom("Enter a whole number.")),
        Value::Null => Ok(0),
        _ => Err(D::Error::custom("Enter a whole number.")),
    }
}

fn maybe_int<'de, D: serde::Deserializer<'de>>(d: D) -> std::result::Result<Option<i64>, D::Error> {
    use serde::de::Error as _;
    let value = Value::deserialize(d)?;
    match value {
        Value::Null => Ok(None),
        Value::Number(n) => {
            Ok(Some(n.as_i64().ok_or_else(|| {
                D::Error::custom("Enter a whole number.")
            })?))
        }
        Value::String(s) if s.trim().is_empty() => Ok(None),
        Value::String(s) => Ok(Some(
            s.trim()
                .parse::<i64>()
                .map_err(|_| D::Error::custom("Enter a whole number."))?,
        )),
        _ => Err(D::Error::custom("Enter a whole number.")),
    }
}

#[derive(Debug, Deserialize)]
pub struct TestEmailInput {
    #[serde(default)]
    recipient: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct ThemeInput {
    #[serde(default)]
    theme: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct VersionDismissInput {
    #[serde(default)]
    latest_version: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct LogQuery {
    lines: Option<usize>,
}

#[derive(Debug, Serialize, TS)]
pub struct Logs {
    pub file: Option<String>,
    pub items: Vec<String>,
}

#[derive(Debug, Serialize)]
pub struct InfoReply {
    pub api_version: String,
    pub app_version: String,
    pub setup_required: bool,
    pub enabled_modules: Vec<String>,
    pub documentation_url: String,
    pub authentication: String,
    pub endpoints: BTreeMap<String, String>,
    pub timezone: String,
    /// The default language of the office, for the sign-in page and the other open screens.
    pub default_locale: String,
}

// ---------- Health and info ----------

pub async fn live_health() -> Json<Value> {
    Json(json!({"status": "healthy"}))
}

pub async fn health_ok(c: Ctx) -> Result<Json<Value>> {
    let now = c.read(|r| Ok(r.now())).await?;
    Ok(Json(json!({"status": "ok", "timestamp": now})))
}

pub async fn ready(c: Ctx) -> Result<Response> {
    match c.read(|r| Ok(r.now())).await {
        Ok(now) => Ok(Json(json!({"status": "ready", "timestamp": now})).into_response()),
        Err(_) => Ok((
            StatusCode::SERVICE_UNAVAILABLE,
            Json(json!({"status": "not_ready", "error": "db_unreachable"})),
        )
            .into_response()),
    }
}

pub async fn info(c: Ctx) -> Result<Json<InfoReply>> {
    let reply = c
        .read(|r| {
            let mut endpoints = BTreeMap::new();
            for (name, path) in [
                ("health", "/api/v1/health"),
                ("info", "/api/v1/info"),
                ("setup", "/api/v1/setup"),
                ("login", "/api/v1/auth/login"),
                ("logout", "/api/v1/auth/logout"),
                ("me", "/api/v1/me"),
                ("settings", "/api/v1/settings/{page}"),
                ("live", "/api/v1/live"),
                ("openapi", "/api/v1/openapi.json"),
                ("theme", "/api/theme"),
                ("system", "/api/v1/system"),
                ("modules", "/api/v1/admin/modules"),
                ("email", "/api/v1/admin/email/config"),
                ("email_templates", "/api/v1/email-templates"),
                ("version_check", "/api/version/check"),
            ] {
                endpoints.insert(name.to_owned(), path.to_owned());
            }
            let default_locale: String = if r.registry().settings.contains_key("default_locale") {
                let code: String = r.setting("default_locale")?;
                let code = code.trim();
                if code.is_empty() {
                    "en".to_owned()
                } else {
                    code.to_owned()
                }
            } else {
                "en".to_owned()
            };
            Ok(InfoReply {
                api_version: "v1".to_owned(),
                app_version: env!("CARGO_PKG_VERSION").to_owned(),
                setup_required: store::setup_required(r)?,
                enabled_modules: store::office_enabled_modules(r)?
                    .into_iter()
                    .map(str::to_owned)
                    .collect(),
                documentation_url: "/api/v1/openapi.json".to_owned(),
                authentication: "API Token (Bearer or X-API-Key header)".to_owned(),
                endpoints,
                timezone: r.setting("timezone")?,
                default_locale,
            })
        })
        .await?;
    Ok(Json(reply))
}

// ---------- Look ----------

pub async fn set_theme(c: Ctx, Json(input): Json<ThemeInput>) -> Result<Json<Value>> {
    let user = c.user()?;
    let chosen = match input.theme.as_deref().unwrap_or("system").trim() {
        "" | "system" => "system",
        "light" => "light",
        "dark" => "dark",
        _ => return Err(Error::field("theme", "Invalid theme")),
    };
    c.write(move |tx| tx.set_person_setting(user.id, "theme_preference", chosen))
        .await?;
    Ok(Json(json!({"success": true, "theme": chosen})))
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct ThemeVar {
    pub name: String,
    pub value: String,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct LookReply {
    pub theme_preference: String,
    pub theme_name: String,
    pub theme_accent_color: String,
    pub theme_sidebar_style: String,
    pub theme_font_size: String,
    pub theme_border_radius: String,
    pub theme_vars: Vec<ThemeVar>,
}

#[derive(Debug, Deserialize, TS)]
pub struct LookInput {
    #[serde(default)]
    #[ts(optional)]
    pub theme_preference: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub theme_name: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub theme_accent_color: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub theme_sidebar_style: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub theme_font_size: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub theme_border_radius: Option<String>,
}

fn read_look(r: &twb_core::Reader, user_id: i64) -> Result<LookReply> {
    let text = |key: &str| r.person_setting::<String>(user_id, key);
    let theme_preference = text("theme_preference")?;
    let theme_name = text("theme_name")?;
    let theme_accent_color = text("theme_accent_color")?;
    let theme_sidebar_style = text("theme_sidebar_style")?;
    let theme_font_size = text("theme_font_size")?;
    let theme_border_radius = text("theme_border_radius")?;
    let theme_vars = rules::theme_vars(
        &theme_name,
        &theme_accent_color,
        &theme_sidebar_style,
        &theme_font_size,
        &theme_border_radius,
    )
    .into_iter()
    .map(|(name, value)| ThemeVar {
        name: name.to_owned(),
        value,
    })
    .collect();
    Ok(LookReply {
        theme_preference,
        theme_name,
        theme_accent_color,
        theme_sidebar_style,
        theme_font_size,
        theme_border_radius,
        theme_vars,
    })
}

pub async fn get_look(c: Ctx) -> Result<Json<LookReply>> {
    let user = c.user()?;
    c.read(move |r| read_look(r, user.id)).await.map(Json)
}

pub async fn put_look(c: Ctx, Json(input): Json<LookInput>) -> Result<Json<LookReply>> {
    let user = c.user()?;
    if let Some(accent) = &input.theme_accent_color
        && !accent.trim().is_empty()
        && !rules::valid_accent(accent)
    {
        return Err(Error::field(
            "theme_accent_color",
            "Use six hex digits, like #1b4d89.",
        ));
    }
    c.write(move |tx| {
        for (key, value) in [
            ("theme_preference", input.theme_preference),
            ("theme_name", input.theme_name),
            ("theme_accent_color", input.theme_accent_color),
            ("theme_sidebar_style", input.theme_sidebar_style),
            ("theme_font_size", input.theme_font_size),
            ("theme_border_radius", input.theme_border_radius),
        ] {
            if let Some(value) = value {
                tx.set_person_setting(user.id, key, value.trim())?;
            }
        }
        read_look(tx, user.id)
    })
    .await
    .map(Json)
}

// ---------- Logo ----------

pub async fn logo_file(c: Ctx, Path(filename): Path<String>) -> Result<Response> {
    let name = filename.trim();
    if name.is_empty()
        || name.contains(['/', '\\', ':'])
        || name.contains("..")
        || name.starts_with('.')
    {
        return Err(Error::not_found("The file was not found."));
    }
    let configured = c.read(store::logo_path).await?;
    let current = configured.rsplit('/').next().unwrap_or("");
    if current.is_empty() || current != name {
        return Err(Error::not_found("The file was not found."));
    }
    c.app.files().download(&format!("logos/{name}"), name).await
}

pub async fn logo_state(c: Ctx) -> Result<Json<LogoState>> {
    c.read(store::logo_state).await.map(Json)
}

pub async fn upload_logo(c: Ctx, upload: Upload) -> Result<Json<LogoState>> {
    let _user = c.user()?;
    let file = upload
        .files
        .iter()
        .find(|f| f.field == "logo")
        .or_else(|| upload.files.first())
        .ok_or_else(|| Error::field("logo", "No logo file selected"))?;
    if file.name.trim().is_empty() {
        return Err(Error::field("logo", "No logo file selected"));
    }
    let stored = c
        .app
        .files()
        .save(
            "logos",
            &file.name,
            &file.bytes,
            twb_core::files::Rules::IMAGES,
        )
        .await?;
    let path = stored.path.clone();
    let old = c
        .write(move |tx| {
            let old = store::logo_path(tx)?;
            tx.set_setting("company_logo_filename", &path)?;
            tx.log(
                Change::updated("setting", 0, "company_logo_filename")
                    .before(&json!({"value": old}))
                    .after(&json!({"value": path})),
            )?;
            Ok(old)
        })
        .await?;
    if !old.is_empty() && old != stored.path {
        let _ = c.app.files().delete(&old).await;
    }
    Ok(Json(LogoState {
        has_logo: true,
        logo_url: store::logo_url_of(&stored.path),
    }))
}

pub async fn remove_logo(c: Ctx) -> Result<Json<LogoState>> {
    let _user = c.user()?;
    let old = c
        .write(|tx| {
            let old = store::logo_path(tx)?;
            if !old.is_empty() {
                tx.set_setting("company_logo_filename", "")?;
                tx.log(
                    Change::updated("setting", 0, "company_logo_filename")
                        .before(&json!({"value": old}))
                        .after(&json!({"value": ""})),
                )?;
            }
            Ok(old)
        })
        .await?;
    if !old.is_empty() {
        let _ = c.app.files().delete(&old).await;
    }
    Ok(Json(LogoState {
        has_logo: false,
        logo_url: None,
    }))
}

// ---------- Modules ----------

pub async fn modules(c: Ctx) -> Result<Json<ModulesView>> {
    c.read(store::modules_view).await.map(Json)
}

pub async fn save_modules(c: Ctx, Json(input): Json<ModulesInput>) -> Result<Json<ModulesView>> {
    let _user = c.user()?;
    c.write(move |tx| {
        store::save_modules(tx, &input.disabled_module_ids, input.locked_client_id)?;
        store::modules_view(tx)
    })
    .await
    .map(Json)
}

pub async fn apply_preset(c: Ctx, Json(input): Json<PresetInput>) -> Result<Json<ModulesView>> {
    let _user = c.user()?;
    let preset = input.preset.trim().to_owned();
    if !rules::PRESETS.iter().any(|p| p.value == preset) {
        return Err(Error::field("preset", "Unknown module preset"));
    }
    let disabled = rules::disabled_for_preset(&preset);
    c.write(move |tx| {
        let locked = store::locked_client_id(tx)?;
        store::save_modules(tx, &disabled, locked)?;
        store::modules_view(tx)
    })
    .await
    .map(Json)
}

// ---------- Mail ----------

pub async fn email_config(c: Ctx) -> Result<Json<EmailConfig>> {
    c.read(store::email_config).await.map(Json)
}

pub async fn email_status(c: Ctx) -> Result<Json<EmailStatus>> {
    c.read(store::email_status).await.map(Json)
}

pub async fn save_email_config(
    c: Ctx,
    Json(input): Json<EmailConfigInput>,
) -> Result<Json<MessageReply>> {
    let _user = c.user()?;
    let enabled = input.enabled;
    let server = input.server.trim().to_owned();
    let port = input.port;
    let username = input.username.trim().to_owned();
    let password = input.password.trim().to_owned();
    let default_sender = input.default_sender.trim().to_owned();
    let test_recipient = input.test_recipient.trim().to_owned();
    if (enabled || !server.is_empty()) && server.is_empty() {
        return Err(Error::field(
            "server",
            "Mail server is required when email is enabled",
        ));
    }
    if !(1..=65535).contains(&port) {
        return Err(Error::field("port", "Enter a port number."));
    }
    if input.use_tls && input.use_ssl {
        return Err(Error::field(
            "use_ssl",
            "Cannot use both TLS and SSL. Please choose one.",
        ));
    }
    if !test_recipient.is_empty() && !rules::valid_email(&test_recipient) {
        return Err(Error::field(
            "test_recipient",
            "Invalid test recipient email address",
        ));
    }
    c.write(move |tx| {
        tx.set_setting("mail_enabled", if enabled { "true" } else { "false" })?;
        tx.set_setting("mail_server", &server)?;
        tx.set_setting("mail_port", &port.to_string())?;
        tx.set_setting("mail_use_tls", if input.use_tls { "true" } else { "false" })?;
        tx.set_setting("mail_use_ssl", if input.use_ssl { "true" } else { "false" })?;
        tx.set_setting("mail_username", &username)?;
        if !password.is_empty() {
            tx.set_setting("mail_password", &password)?;
        }
        tx.set_setting("mail_default_sender", &default_sender)?;
        tx.set_setting("mail_test_recipient", &test_recipient)
    })
    .await?;
    Ok(Json(MessageReply {
        success: true,
        message: "Email configuration saved successfully".to_owned(),
    }))
}

pub async fn test_email(c: Ctx, Json(input): Json<TestEmailInput>) -> Result<Json<MessageReply>> {
    let user = c.user()?;
    let recipient = input.recipient.unwrap_or_default().trim().to_owned();
    if recipient.is_empty() {
        return Err(Error::field("recipient", "Recipient email is required"));
    }
    if !rules::valid_email(&recipient) {
        return Err(Error::field("recipient", "Invalid recipient email address"));
    }
    let setup = c.read(store::mail_setup).await?;
    if setup.server.trim().is_empty() {
        return Err(Error::field(
            "server",
            "Mail server not configured. Set it up first.",
        ));
    }
    let now = c.read(|r| Ok(r.now())).await?;
    let sender_name = user.username.clone();
    let subject = "Time Will Bill Email Test";
    let text = format!(
        "\nHello,\n\nThis is a test email from Time Will Bill to verify your email configuration is working correctly.\n\nIf you received this email, your email settings are properly configured!\n\nTest Details:\n- Sent at: {} UTC\n- Sent by: {sender_name}\n- Mail Server: {}:{}\n- TLS Enabled: {}\n- SSL Enabled: {}\n\n---\nTime Will Bill - Time Tracking & Project Management\n",
        now, setup.server, setup.port, setup.use_tls, setup.use_ssl
    );
    let html = format!(
        "<p>This is a test email from Time Will Bill to verify your email configuration is working correctly.</p><p>If you received this email, your email settings are properly configured!</p><ul><li>Sent at: {now} UTC</li><li>Sent by: {sender_name}</li><li>Mail Server: {}:{}</li><li>TLS Enabled: {}</li><li>SSL Enabled: {}</li></ul>",
        setup.server, setup.port, setup.use_tls, setup.use_ssl
    );
    let mut mail = Mail::to(recipient, subject, text);
    mail.html = Some(html);
    twb_core::mail::send_now(&c.app, &mail).await?;
    Ok(Json(MessageReply {
        success: true,
        message: "Test email sent successfully".to_owned(),
    }))
}

// ---------- Mail texts ----------

pub async fn list_templates(c: Ctx, Query(query): Query<ListQuery>) -> Result<Json<Value>> {
    let user = c.user()?;
    let page = c
        .read(move |r| store::template_page(r, &user, &query))
        .await?;
    Ok(Json(page.also_as("templates")?))
}

pub async fn create_template(
    c: Ctx,
    Json(input): Json<TemplateInput>,
) -> Result<(StatusCode, Json<Value>)> {
    let _user = c.user()?;
    let template = c
        .write(move |tx| {
            store::template_create(
                tx,
                store::TemplateData {
                    name: input.name,
                    description: input.description,
                    html: Some(input.html),
                    css: input.css,
                    is_default: input.is_default,
                },
            )
        })
        .await?;
    Ok((
        StatusCode::CREATED,
        Json(json!({"email_template": template})),
    ))
}

pub async fn get_template(c: Ctx, Path(id): Path<i64>) -> Result<Json<Value>> {
    let template = c.read(move |r| store::template_get(r, id)).await?;
    Ok(Json(json!({"email_template": template})))
}

pub async fn update_template(
    c: Ctx,
    Path(id): Path<i64>,
    Json(input): Json<TemplateInput>,
) -> Result<Json<Value>> {
    let _user = c.user()?;
    let template = c
        .write(move |tx| {
            store::template_update(
                tx,
                id,
                store::TemplateData {
                    name: input.name,
                    description: input.description,
                    html: Some(input.html),
                    css: input.css,
                    is_default: input.is_default,
                },
            )
        })
        .await?;
    Ok(Json(json!({"email_template": template})))
}

pub async fn delete_template(c: Ctx, Path(id): Path<i64>) -> Result<StatusCode> {
    let _user = c.user()?;
    c.write(move |tx| store::template_delete(tx, id)).await?;
    Ok(StatusCode::NO_CONTENT)
}

pub async fn test_template(
    c: Ctx,
    Path(id): Path<i64>,
    Json(input): Json<TemplateTestInput>,
) -> Result<Json<MessageReply>> {
    let _user = c.user()?;
    let settings_recipient = c
        .read(|r| r.setting::<String>("mail_test_recipient"))
        .await?;
    let recipient = input
        .recipient
        .map(|r| r.trim().to_owned())
        .filter(|r| !r.is_empty())
        .unwrap_or_else(|| settings_recipient.trim().to_owned());
    if recipient.is_empty() {
        return Err(Error::field("recipient", "Recipient email is required"));
    }
    if !rules::valid_email(&recipient) {
        return Err(Error::field("recipient", "Invalid recipient email address"));
    }
    let setup = c.read(store::mail_setup).await?;
    if setup.server.trim().is_empty() || setup.server == "localhost" {
        return Err(Error::field("server", "Mail server not configured"));
    }
    let custom_message = input
        .custom_message
        .map(|m| m.trim().to_owned())
        .filter(|m| !m.is_empty());
    let template = c.read(move |r| store::template_get(r, id)).await?;
    let Some(html) = template
        .html
        .as_deref()
        .map(str::trim)
        .filter(|h| !h.is_empty())
    else {
        return Err(Error::field("html", "Email template has no HTML content"));
    };
    let invoice_id = input.invoice_id;
    let (company_name, vars) = c
        .read(move |r| {
            let found = match invoice_id {
                Some(wanted) => match store::find_invoice(r, Some(wanted))? {
                    Some(found) => Some(found),
                    None => {
                        return Err(Error::not_found(
                            "Invoice not found for the given invoice_id.",
                        ));
                    }
                },
                None => store::find_invoice(r, None)?,
            };
            let Some((_, vars)) = found else {
                return Err(Error::new(
                    StatusCode::BAD_REQUEST,
                    "no_invoice",
                    "No invoice found. Create an invoice first to test with real data.",
                ));
            };
            let company: String = r.setting("company_name")?;
            Ok((company, vars))
        })
        .await?;
    let message = custom_message.unwrap_or_default();
    let rendered = rules::render_template(
        html,
        &[
            ("invoice.display_number", &vars.display_number),
            ("invoice.invoice_number", &vars.invoice_number),
            ("invoice.issue_date", &vars.issue_date),
            ("invoice.due_date", &vars.due_date),
            ("invoice.total_amount", &vars.total_amount),
            ("invoice.currency_code", &vars.currency_code),
            ("invoice.client_name", &vars.client_name),
            ("company_name", &company_name),
            ("custom_message", &message),
        ],
    );
    let html_body = rules::with_css(rendered, template.css.as_deref());
    let text_body = format!(
        "Invoice {} - Please see attached PDF for details.",
        vars.display_number
    );
    let subject = format!("Invoice template test: {}", template.name);
    let mut mail = Mail::to(recipient.clone(), subject, text_body);
    mail.html = Some(html_body);
    twb_core::mail::send_now(&c.app, &mail).await?;
    Ok(Json(MessageReply {
        success: true,
        message: format!("Test email sent successfully to {recipient}"),
    }))
}

// ---------- System ----------

pub async fn system(c: Ctx) -> Result<Json<SystemInfo>> {
    let folder = c.app.data_dir().to_path_buf();
    c.read(move |r| store::system_info(r, &folder))
        .await
        .map(Json)
}

pub async fn logs(c: Ctx, Query(q): Query<LogQuery>) -> Result<Json<Logs>> {
    let folder = c.app.data_dir().to_path_buf();
    let lines = q.lines.unwrap_or(200).clamp(1, 1000);
    let (file, items) =
        twb_core::tokio::task::spawn_blocking(move || store::read_logs(&folder, lines))
            .await
            .map_err(Error::internal)?;
    Ok(Json(Logs { file, items }))
}

pub async fn run_job(c: Ctx, Path(name): Path<String>) -> Result<Json<Value>> {
    let _user = c.user()?;
    twb_core::jobs::run_job(&c.app, &name).await?;
    Ok(Json(json!({"ok": true, "name": name})))
}

// ---------- Update check ----------

pub async fn version_check(c: Ctx) -> Result<Json<VersionCheck>> {
    let user = c.user()?;
    let id = user.id;
    let dismissed: String = c
        .read(move |r| r.person_setting::<String>(id, "dismissed_release_version"))
        .await?;
    let release = store::latest_release(&c.app).await?;
    let dismissed = (!dismissed.trim().is_empty()).then_some(dismissed);
    Ok(Json(store::version_reply(release, dismissed.as_deref())))
}

pub async fn version_dismiss(
    c: Ctx,
    Json(input): Json<VersionDismissInput>,
) -> Result<Json<Value>> {
    let user = c.user()?;
    let raw = input.latest_version.unwrap_or_default();
    c.write(move |tx| store::dismiss_version(tx, &user, &raw))
        .await?;
    Ok(Json(json!({"ok": true})))
}
