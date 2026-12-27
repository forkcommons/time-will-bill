//! Reading and writing the data of the settings area: the settings table, `invoice_templates` (the mail
//! texts), modules on and off, the logo, the system page, the reminder job and the update check.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};
use ts_rs::TS;
use twb_core::rusqlite::{OptionalExtension, params};
use twb_core::{
    App, Change, Date, Error, Instant, ListQuery, ListSpec, Mail, Page, Reader, Result, Tx, User,
    list, modules,
};

use crate::rules;

#[derive(Debug, Clone, Serialize, TS)]
pub struct EmailTemplate {
    pub id: i64,
    pub name: String,
    pub description: Option<String>,
    pub html: Option<String>,
    pub css: Option<String>,
    pub is_default: bool,
    pub created_at: Instant,
    pub updated_at: Instant,
}

const TEMPLATE_COLUMNS: &str =
    "id, name, description, html, css, is_default, created_at, updated_at";

fn read_template(row: &twb_core::rusqlite::Row) -> rusqlite::Result<EmailTemplate> {
    Ok(EmailTemplate {
        id: row.get(0)?,
        name: row.get(1)?,
        description: row.get(2)?,
        html: row.get(3)?,
        css: row.get(4)?,
        is_default: row.get(5)?,
        created_at: row.get(6)?,
        updated_at: row.get(7)?,
    })
}

pub fn template_find(r: &Reader, id: i64) -> Result<Option<EmailTemplate>> {
    Ok(r.query_row(
        &format!("SELECT {TEMPLATE_COLUMNS} FROM invoice_templates WHERE id = ?1"),
        [id],
        read_template,
    )
    .optional()?)
}

pub fn template_get(r: &Reader, id: i64) -> Result<EmailTemplate> {
    template_find(r, id)?.ok_or_else(|| twb_core::Error::not_found("Email template not found"))
}

/// One page of mail texts, sorted by name unless the query says else.
pub fn template_page(r: &Reader, user: &User, query: &ListQuery) -> Result<Page<EmailTemplate>> {
    const SPEC: ListSpec = ListSpec {
        select: TEMPLATE_COLUMNS,
        from: "invoice_templates",
        sort: &[
            ("name", "name"),
            ("is_default", "is_default"),
            ("created_at", "created_at"),
            ("updated_at", "updated_at"),
        ],
        default_sort: "name",
        search: &["name", "description"],
        ..ListSpec::DEFAULT
    };
    list(
        r,
        user,
        &SPEC,
        query,
        twb_core::Filter::new(),
        read_template,
    )
}

pub fn template_name_taken(r: &Reader, name: &str, except: Option<i64>) -> Result<bool> {
    let found: Option<i64> = r
        .query_row(
            "SELECT id FROM invoice_templates WHERE name = ?1 AND id <> ?2 LIMIT 1",
            params![name, except.unwrap_or(0)],
            |x| x.get(0),
        )
        .optional()?;
    Ok(found.is_some())
}

pub struct TemplateData {
    pub name: String,
    pub description: Option<String>,
    pub html: Option<String>,
    pub css: Option<String>,
    pub is_default: bool,
}

fn clean_text(text: Option<String>) -> Option<String> {
    text.map(|t| t.trim().to_owned()).filter(|t| !t.is_empty())
}

pub fn template_create(tx: &Tx, data: TemplateData) -> Result<EmailTemplate> {
    let name = data.name.trim().to_owned();
    if name.is_empty() {
        return Err(twb_core::Error::field("name", "Template name is required"));
    }
    if data.html.as_deref().map(str::trim).unwrap_or("").is_empty() {
        return Err(twb_core::Error::field(
            "html",
            "HTML template content is required",
        ));
    }
    if template_name_taken(tx, &name, None)? {
        return Err(twb_core::Error::field(
            "name",
            "A template with this name already exists",
        ));
    }
    let now = tx.now();
    if data.is_default {
        tx.execute(
            "UPDATE invoice_templates SET is_default = 0, updated_at = ?1",
            [now],
        )?;
    }
    tx.execute(
        "INSERT INTO invoice_templates (name, description, html, css, is_default, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?6)",
        params![
            name,
            clean_text(data.description),
            clean_text(data.html),
            clean_text(data.css),
            data.is_default,
            now
        ],
    )?;
    let id = tx.last_insert_rowid();
    let template = template_get(tx, id)?;
    tx.log(Change::created("email_template", id, &template.name).after(&template))?;
    Ok(template)
}

pub fn template_update(tx: &Tx, id: i64, data: TemplateData) -> Result<EmailTemplate> {
    let old = template_get(tx, id)?;
    let name = data.name.trim().to_owned();
    if name.is_empty() {
        return Err(twb_core::Error::field("name", "Template name is required"));
    }
    if template_name_taken(tx, &name, Some(id))? {
        return Err(twb_core::Error::field(
            "name",
            "A template with this name already exists",
        ));
    }
    let now = tx.now();
    if data.is_default {
        tx.execute(
            "UPDATE invoice_templates SET is_default = 0, updated_at = ?1 WHERE id <> ?2",
            params![now, id],
        )?;
    }
    tx.execute(
        "UPDATE invoice_templates SET name = ?1, description = ?2, html = ?3, css = ?4, is_default = ?5,
             updated_at = ?6 WHERE id = ?7",
        params![
            name,
            clean_text(data.description),
            clean_text(data.html),
            clean_text(data.css),
            data.is_default,
            now,
            id
        ],
    )?;
    let template = template_get(tx, id)?;
    tx.log(
        Change::updated("email_template", id, &template.name)
            .before(&old)
            .after(&template),
    )?;
    Ok(template)
}

/// True when an invoice or a repeating bill names this template.
pub fn template_in_use(r: &Reader, id: i64) -> Result<bool> {
    let count: i64 = r.query_row(
        "SELECT (SELECT count(*) FROM invoices WHERE template_id = ?1) +
                (SELECT count(*) FROM recurring_invoices WHERE template_id = ?1)",
        [id],
        |x| x.get(0),
    )?;
    Ok(count > 0)
}

pub fn template_delete(tx: &Tx, id: i64) -> Result<()> {
    let old = template_get(tx, id)?;
    if template_in_use(tx, id)? {
        return Err(twb_core::Error::conflict(
            "Cannot delete template that is in use by invoices or recurring invoices",
        ));
    }
    tx.execute("DELETE FROM invoice_templates WHERE id = ?1", [id])?;
    tx.log(Change::deleted("email_template", id, &old.name).before(&old))
}

/// The values of an invoice for the variables of a mail template.
#[derive(Default)]
pub struct InvoiceVars {
    pub invoice_number: String,
    pub display_number: String,
    pub issue_date: String,
    pub due_date: String,
    pub total_amount: String,
    pub currency_code: String,
    pub client_name: String,
}

fn dec_text(raw: i64) -> String {
    twb_core::Dec4::from_raw(raw).to_string()
}

pub fn find_invoice(r: &Reader, id: Option<i64>) -> Result<Option<(i64, InvoiceVars)>> {
    let sql = "SELECT id, invoice_number, printed_number, issue_date, due_date, total_amount, currency_code, client_name
               FROM invoices";
    let map = |row: &twb_core::rusqlite::Row| -> rusqlite::Result<(i64, InvoiceVars)> {
        let id: i64 = row.get(0)?;
        let number: String = row.get(1)?;
        let printed: Option<String> = row.get(2)?;
        let total: i64 = row.get(5)?;
        Ok((
            id,
            InvoiceVars {
                display_number: printed
                    .filter(|p| !p.is_empty())
                    .unwrap_or_else(|| number.clone()),
                invoice_number: number,
                issue_date: row.get(3)?,
                due_date: row.get(4)?,
                total_amount: dec_text(total),
                currency_code: row.get(6)?,
                client_name: row.get(7)?,
            },
        ))
    };
    match id {
        Some(id) => Ok(r
            .query_row(&format!("{sql} WHERE id = ?1"), [id], |row| map(row))
            .optional()?),
        None => Ok(r
            .query_row(&format!("{sql} ORDER BY id DESC LIMIT 1"), [], |row| {
                map(row)
            })
            .optional()?),
    }
}

pub fn latest_invoice_id(r: &Reader) -> Result<Option<i64>> {
    Ok(r.query_row(
        "SELECT id FROM invoices ORDER BY id DESC LIMIT 1",
        [],
        |x| x.get(0),
    )
    .optional()?)
}

// ---------- Modules ----------

#[derive(Debug, Clone, Serialize, TS)]
pub struct ModuleInfo {
    pub id: String,
    pub name: String,
    pub description: String,
    pub category: String,
    pub default_enabled: bool,
    pub requires_admin: bool,
    pub admin_only_when_disabled: bool,
    pub depends_on: Vec<String>,
    pub enabled: bool,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct PresetInfo {
    pub value: String,
    pub label: String,
    pub description: String,
    pub enabled_count: i64,
    pub total_count: i64,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct ClientChoice {
    pub id: i64,
    pub name: String,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct ModulesView {
    pub modules: Vec<ModuleInfo>,
    pub categories: Vec<String>,
    pub disabled_module_ids: Vec<String>,
    pub presets: Vec<PresetInfo>,
    pub locked_client_id: Option<i64>,
    pub clients: Vec<ClientChoice>,
}

pub fn disabled_ids(r: &Reader) -> Result<Vec<String>> {
    let text: String = r.setting("disabled_module_ids")?;
    Ok(serde_json::from_str(&text).unwrap_or_default())
}

pub fn locked_client_id(r: &Reader) -> Result<Option<i64>> {
    Ok(r.query_row(
        "SELECT locked_client_id FROM settings ORDER BY id LIMIT 1",
        [],
        |x| x.get::<_, Option<i64>>(0),
    )
    .optional()?
    .flatten())
}

pub fn active_clients(r: &Reader) -> Result<Vec<ClientChoice>> {
    let mut q =
        r.prepare("SELECT id, name FROM clients WHERE status = 'active' ORDER BY name, id")?;
    let rows = q.query_map([], |x| {
        Ok(ClientChoice {
            id: x.get(0)?,
            name: x.get(1)?,
        })
    })?;
    Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
}

pub fn modules_view(r: &Reader) -> Result<ModulesView> {
    let disabled = disabled_ids(r)?;
    let set: BTreeSet<String> = disabled.iter().cloned().collect();
    let mut categories: Vec<String> = Vec::new();
    let mut list = Vec::new();
    for m in modules::MODULES {
        if !categories.contains(&m.category.to_owned()) {
            categories.push(m.category.to_owned());
        }
        list.push(ModuleInfo {
            id: m.id.to_owned(),
            name: m.name.to_owned(),
            description: m.description.to_owned(),
            category: m.category.to_owned(),
            default_enabled: m.default_enabled,
            requires_admin: m.requires_admin,
            admin_only_when_disabled: m.admin_only_when_disabled,
            depends_on: m.depends_on.iter().map(|d| (*d).to_owned()).collect(),
            enabled: !set.contains(m.id) || m.category == "core",
        });
    }
    let total = modules::MODULES.len() as i64;
    let presets = rules::PRESETS
        .iter()
        .map(|p| {
            let off = rules::disabled_for_preset(p.value);
            PresetInfo {
                value: p.value.to_owned(),
                label: p.label.to_owned(),
                description: p.description.to_owned(),
                enabled_count: total - off.len() as i64,
                total_count: total,
            }
        })
        .collect();
    Ok(ModulesView {
        modules: list,
        categories,
        disabled_module_ids: disabled,
        presets,
        locked_client_id: locked_client_id(r)?,
        clients: active_clients(r)?,
    })
}

/// Saves the switched-off modules (with the dependency check) and the locked client.
pub fn save_modules(tx: &Tx, disabled: &[String], locked: Option<i64>) -> Result<Vec<String>> {
    let mut list: Vec<String> = Vec::new();
    for id in disabled {
        let id = id.trim();
        if id.is_empty() || list.iter().any(|x| x == id) {
            continue;
        }
        if let Some(m) = modules::module(id) {
            if m.category == "core" {
                return Err(twb_core::Error::field(
                    "disabled_module_ids",
                    format!("Core modules cannot be disabled: {}", m.name),
                ));
            }
        } else {
            return Err(twb_core::Error::field(
                "disabled_module_ids",
                format!("There is no module {id}."),
            ));
        }
        list.push(id.to_owned());
    }
    let errors = rules::validate_disabled(&list);
    if let Some(error) = errors.first() {
        return Err(twb_core::Error::field("disabled_module_ids", error));
    }
    if let Some(client_id) = locked {
        let active: Option<i64> = tx
            .query_row(
                "SELECT id FROM clients WHERE id = ?1 AND status = 'active'",
                [client_id],
                |x| x.get(0),
            )
            .optional()?;
        if active.is_none() {
            return Err(twb_core::Error::field(
                "locked_client_id",
                "Selected locked client does not exist or is not active.",
            ));
        }
    }
    let old_disabled = disabled_ids(tx)?;
    let old_locked = locked_client_id(tx)?;
    let json = serde_json::to_string(&list)?;
    tx.set_setting("disabled_module_ids", &json)?;
    tx.execute(
        "UPDATE settings SET locked_client_id = ?1, updated_at = ?2",
        params![locked, tx.now()],
    )?;
    tx.log(
        Change::updated("module_settings", 0, "Modules")
            .before(&serde_json::json!({"disabled_module_ids": old_disabled, "locked_client_id": old_locked}))
            .after(&serde_json::json!({"disabled_module_ids": list, "locked_client_id": locked})),
    )?;
    Ok(list)
}

// ---------- Mail configuration ----------

#[derive(Debug, Clone, Serialize, TS)]
pub struct EmailConfig {
    pub enabled: bool,
    pub server: String,
    pub port: i64,
    pub use_tls: bool,
    pub use_ssl: bool,
    pub username: String,
    pub password_set: bool,
    pub default_sender: String,
    pub test_recipient: String,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct EmailStatusSettings {
    pub server: String,
    pub port: String,
    pub username: String,
    pub password_set: bool,
    pub use_tls: bool,
    pub use_ssl: bool,
    pub default_sender: String,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct EmailStatus {
    pub configured: bool,
    pub settings: EmailStatusSettings,
    pub errors: Vec<String>,
    pub warnings: Vec<String>,
    pub source: String,
}

pub fn email_config(r: &Reader) -> Result<EmailConfig> {
    let password_set = !r.secret_setting("mail_password")?.is_empty();
    Ok(EmailConfig {
        enabled: r.setting("mail_enabled")?,
        server: r.setting("mail_server")?,
        port: r.setting::<i64>("mail_port")?,
        use_tls: r.setting("mail_use_tls")?,
        use_ssl: r.setting("mail_use_ssl")?,
        username: r.setting("mail_username")?,
        password_set,
        default_sender: r.setting("mail_default_sender")?,
        test_recipient: r.setting("mail_test_recipient")?,
    })
}

pub fn mail_setup(r: &Reader) -> Result<rules::MailSetup> {
    let config = email_config(r)?;
    Ok(rules::MailSetup {
        server: config.server,
        port: config.port,
        username: config.username,
        password_set: config.password_set,
        use_tls: config.use_tls,
        use_ssl: config.use_ssl,
        default_sender: config.default_sender,
    })
}

pub fn email_status(r: &Reader) -> Result<EmailStatus> {
    let config = email_config(r)?;
    let setup = mail_setup(r)?;
    let (configured, errors, warnings) = rules::check_email(&setup);
    let not_set = "Not configured".to_owned();
    Ok(EmailStatus {
        configured,
        settings: EmailStatusSettings {
            server: if config.server.trim().is_empty() {
                not_set.clone()
            } else {
                config.server.clone()
            },
            port: if config.port == 0 {
                not_set.clone()
            } else {
                config.port.to_string()
            },
            username: if config.username.trim().is_empty() {
                not_set.clone()
            } else {
                config.username.clone()
            },
            password_set: config.password_set,
            use_tls: config.use_tls,
            use_ssl: config.use_ssl,
            default_sender: if config.default_sender.trim().is_empty() {
                not_set
            } else {
                config.default_sender.clone()
            },
        },
        errors,
        warnings,
        source: "database".to_owned(),
    })
}

// ---------- Logo ----------

#[derive(Debug, Clone, Serialize, TS)]
pub struct LogoState {
    pub has_logo: bool,
    pub logo_url: Option<String>,
}

pub fn logo_path(r: &Reader) -> Result<String> {
    r.setting("company_logo_filename")
}

/// The public address of the logo, from its stored file path.
pub fn logo_url_of(path: &str) -> Option<String> {
    let name = path.rsplit('/').next().unwrap_or("");
    (!name.is_empty()).then(|| format!("/uploads/logos/{name}"))
}

pub fn logo_state(r: &Reader) -> Result<LogoState> {
    let path = logo_path(r)?;
    let url = logo_url_of(&path);
    Ok(LogoState {
        has_logo: url.is_some(),
        logo_url: url,
    })
}

// ---------- System ----------

#[derive(Debug, Clone, Serialize, TS)]
pub struct HealthChecks {
    pub status: String,
    pub database: String,
    pub disk: String,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct JobInfo {
    pub name: String,
    pub schedule: String,
    pub last_started_at: Option<Instant>,
    pub last_finished_at: Option<Instant>,
    pub ok: Option<bool>,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct SystemInfo {
    pub version: String,
    pub data_folder: String,
    pub database_size_bytes: i64,
    pub database_size_mb: twb_core::Dec4,
    pub total_users: i64,
    pub total_projects: i64,
    pub total_entries: i64,
    pub active_timers: i64,
    pub health: HealthChecks,
    pub jobs: Vec<JobInfo>,
}

pub fn job_runs(r: &Reader) -> Result<Vec<JobInfo>> {
    let mut jobs = Vec::new();
    let mut seen = Vec::new();
    let push = |name: String,
                schedule: String,
                jobs: &mut Vec<JobInfo>,
                seen: &mut Vec<String>|
     -> Result<()> {
        if seen.contains(&name) {
            return Ok(());
        }
        let run = r
            .query_row(
                "SELECT last_started_at, last_finished_at, ok, error FROM core_job_runs WHERE name = ?1",
                [&name],
                |x| {
                    Ok((
                        x.get::<_, Option<Instant>>(0)?,
                        x.get::<_, Option<Instant>>(1)?,
                        x.get::<_, Option<bool>>(2)?,
                        x.get::<_, Option<String>>(3)?,
                    ))
                },
            )
            .optional()?
            .unwrap_or((None, None, None, None));
        jobs.push(JobInfo {
            name: name.clone(),
            schedule,
            last_started_at: run.0,
            last_finished_at: run.1,
            ok: run.2,
            error: run.3,
        });
        seen.push(name);
        Ok(())
    };
    for job in r.registry().job_list() {
        push(job.name.to_owned(), job.schedule, &mut jobs, &mut seen)?;
    }
    let mut q = r.prepare("SELECT name FROM core_job_runs ORDER BY name")?;
    let names: Vec<String> = q
        .query_map([], |x| x.get(0))?
        .collect::<twb_core::rusqlite::Result<_>>()?;
    drop(q);
    for name in names {
        push(name, String::new(), &mut jobs, &mut seen)?;
    }
    Ok(jobs)
}

fn disk_check(folder: &std::path::Path) -> String {
    match std::fs::metadata(folder) {
        Ok(_) => "ok".to_owned(),
        Err(_) => "unavailable".to_owned(),
    }
}

pub fn system_info(r: &Reader, data_folder: &std::path::Path) -> Result<SystemInfo> {
    let database = match r.query_row("SELECT 1", [], |_| Ok(())) {
        Ok(()) => "healthy".to_owned(),
        Err(e) => format!("unhealthy: {e}"),
    };
    let pages: i64 = r
        .query_row("PRAGMA page_count", [], |x| x.get(0))
        .unwrap_or(0);
    let page_size: i64 = r
        .query_row("PRAGMA page_size", [], |x| x.get(0))
        .unwrap_or(0);
    let bytes = pages.saturating_mul(page_size);
    let count = |sql: &str| -> i64 { r.query_row(sql, [], |x| x.get(0)).unwrap_or(0) };
    let healthy = database == "healthy";
    Ok(SystemInfo {
        version: env!("CARGO_PKG_VERSION").to_owned(),
        data_folder: data_folder.display().to_string(),
        database_size_bytes: bytes,
        database_size_mb: twb_core::Dec4::from_raw(bytes.saturating_mul(100) / (1024 * 1024)),
        total_users: count("SELECT count(*) FROM users"),
        total_projects: count("SELECT count(*) FROM projects"),
        total_entries: count("SELECT count(*) FROM time_entries"),
        active_timers: count("SELECT count(*) FROM time_entries WHERE end_time IS NULL"),
        health: HealthChecks {
            status: if healthy {
                "healthy".to_owned()
            } else {
                "unhealthy".to_owned()
            },
            database,
            disk: disk_check(data_folder),
        },
        jobs: job_runs(r)?,
    })
}

/// The newest log file in `<data folder>/logs`, and its last `lines` lines.
pub fn read_logs(data_folder: &std::path::Path, lines: usize) -> (Option<String>, Vec<String>) {
    let dir = data_folder.join("logs");
    let Ok(entries) = std::fs::read_dir(&dir) else {
        return (None, Vec::new());
    };
    let mut best: Option<(std::time::SystemTime, String)> = None;
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if !name.ends_with(".log") || name.contains(['/', '\\']) {
            continue;
        }
        let Ok(meta) = entry.metadata() else { continue };
        let time = meta.modified().unwrap_or(std::time::UNIX_EPOCH);
        if best.as_ref().is_none_or(|(t, _)| time > *t) {
            best = Some((time, name));
        }
    }
    let Some((_, name)) = best else {
        return (None, Vec::new());
    };
    let Ok(text) = std::fs::read_to_string(dir.join(&name)) else {
        return (Some(name), Vec::new());
    };
    let all: Vec<&str> = text.lines().collect();
    let start = all.len().saturating_sub(lines);
    (
        Some(name),
        all[start..].iter().map(|l| (*l).to_owned()).collect(),
    )
}

// ---------- Reminder to log ----------

/// The old hourly `process_remind_to_log`: remind people who asked for it and logged less than half
/// an hour today. A row in `remind_to_log_runs` keeps one reminder per person, day and hour.
pub async fn process_remind_to_log(app: App) -> Result<()> {
    app.write(|tx| {
        let now = tx.now();
        let office = tx.office_zone()?;
        let base_url: String = tx.setting("app_base_url")?;
        let base = base_url.trim().trim_end_matches('/');
        type RemindUser = (i64, String, Option<String>, String, Option<String>, String);
        let users: Vec<RemindUser> = {
            let mut q = tx.prepare(
                "SELECT id, username, full_name, email, timezone, reminder_to_log_time FROM users
                 WHERE is_active = 1 AND email_notifications = 1 AND notification_remind_to_log = 1
                   AND reminder_to_log_time IS NOT NULL AND reminder_to_log_time <> ''
                   AND email IS NOT NULL AND email <> ''",
            )?;
            let rows = q.query_map([], |x| {
                Ok((x.get(0)?, x.get(1)?, x.get(2)?, x.get(3)?, x.get(4)?, x.get(5)?))
            })?;
            rows.collect::<twb_core::rusqlite::Result<_>>()?
        };
        let midnight = chrono::NaiveTime::from_hms_opt(0, 0, 0)
            .ok_or_else(|| Error::internal("midnight"))?;
        for (id, username, full_name, email, timezone, reminder_time) in users {
            let tz = timezone
                .as_deref()
                .and_then(|name| twb_core::time::zone(name).ok())
                .unwrap_or(office);
            let local = now.local(tz);
            let hour: u32 = local.format("%H").to_string().parse().unwrap_or(99);
            let Some((wanted_hour, _)) = rules::parse_time(&reminder_time) else {
                continue;
            };
            // The whole hour counts: the job may run at any minute of it.
            if hour != wanted_hour {
                continue;
            }
            let today: Date = now.date_in(tz);
            // One mail for a person on a day, also over a clock change or when the wanted time moved.
            let already: bool = tx.query_row(
                "SELECT EXISTS (SELECT 1 FROM remind_to_log_runs WHERE user_id = ?1 AND local_date = ?2)",
                params![id, today],
                |x| x.get(0),
            )?;
            if already {
                continue;
            }
            // The local day on a clock change is not 86,400 seconds long: the next local midnight
            // is the true end of the day.
            let start = Instant::from_local(today, midnight, tz)?;
            let end = Instant::from_local(today.add_days(1), midnight, tz)?;
            let seconds: i64 = tx.query_row(
                "SELECT coalesce(sum(duration_seconds), 0) FROM time_entries
                 WHERE user_id = ?1 AND end_time IS NOT NULL AND start_time >= ?2 AND start_time < ?3",
                params![id, start, end],
                |x| x.get(0),
            )?;
            if seconds >= 1800 {
                continue;
            }
            let added = tx.execute(
                "INSERT OR IGNORE INTO remind_to_log_runs (user_id, local_date, hour, sent_at)
                 VALUES (?1, ?2, ?3, ?4)",
                params![id, today, hour as i64, now],
            )?;
            if added == 0 {
                continue;
            }
            let name = full_name
                .as_deref()
                .map(str::trim)
                .filter(|n| !n.is_empty())
                .unwrap_or(&username);
            let dashboard_text = if base.is_empty() {
                "\n".to_owned()
            } else {
                format!("\nDashboard: {base}/\n")
            };
            let dashboard_html = if base.is_empty() {
                String::new()
            } else {
                format!("<p><a href=\"{base}/\">Open Dashboard</a></p>")
            };
            let text = format!(
                "Hello {name},\n\nYou haven't logged any time today yet. Don't forget to log your work in Time Will Bill.\n{dashboard_text}\n---\nTime Will Bill\n"
            );
            let html = format!(
                "<p>Hello {name},</p>\n<p>You haven't logged any time today yet. Don't forget to log your work in Time Will Bill.</p>\n{dashboard_html}\n<p style=\"color:#64748b;font-size:0.875rem;\">— Time Will Bill</p>"
            );
            let mut mail = Mail::to(email, "Reminder: log your time today", text);
            mail.html = Some(html);
            tx.mail(&mail)?;
        }
        Ok(())
    })
    .await
}

// ---------- Update check ----------

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Release {
    pub latest_version: String,
    pub release_notes: String,
    pub published_at: String,
    pub release_url: String,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct VersionCheck {
    pub update_available: bool,
    pub current_version: String,
    pub latest_version: Option<String>,
    pub release_notes: Option<String>,
    pub published_at: Option<String>,
    pub release_url: Option<String>,
}

const CACHE_TTL: i64 = 43_200;
const STALE_TTL: i64 = 604_800;

/// Parses the answer of the GitHub "latest release" call.
pub fn parse_release(value: &serde_json::Value) -> Option<Release> {
    let tag = value.get("tag_name")?.as_str()?;
    let version = rules::normalize_version(tag)?;
    Some(Release {
        latest_version: version,
        release_notes: value
            .get("body")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_owned(),
        published_at: value
            .get("published_at")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_owned(),
        release_url: value
            .get("html_url")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_owned(),
    })
}

fn cached_release(r: &Reader) -> Result<Option<(Release, i64)>> {
    let text: String = r.setting("version_check_cache")?;
    let at: i64 = r.setting("version_check_cache_at")?;
    if text.trim().is_empty() {
        return Ok(None);
    }
    Ok(serde_json::from_str::<Release>(&text)
        .ok()
        .map(|release| (release, at)))
}

/// Latest release from cache or GitHub. A fetch failure falls back to the old cached value.
pub async fn latest_release(app: &App) -> Result<Option<Release>> {
    let repo: String = app.read(|r| r.setting("version_check_github_repo")).await?;
    let repo = repo.trim().to_owned();
    let (cached, now) = app
        .read(|r| Ok((cached_release(r)?, r.now().unix())))
        .await?;
    if let Some((release, at)) = &cached
        && *at > 0
        && now - *at < CACHE_TTL
    {
        return Ok(Some(release.clone()));
    }
    if repo.is_empty() {
        return Ok(None);
    }
    let valid_repo = {
        let mut parts = repo.split('/');
        let (Some(owner), Some(name), None) = (parts.next(), parts.next(), parts.next()) else {
            return Ok(None);
        };
        !owner.is_empty()
            && !name.is_empty()
            && owner
                .bytes()
                .chain(name.bytes())
                .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
    };
    if !valid_repo {
        return Ok(None);
    }
    let request = twb_core::http::Request::get(format!(
        "https://api.github.com/repos/{repo}/releases/latest"
    ))
    .header("Accept", "application/vnd.github+json")
    .header("User-Agent", "TimeWillBill");
    let fetched = match app.send(request).await {
        Ok(reply) if reply.ok() => reply
            .json::<serde_json::Value>()
            .ok()
            .and_then(|v| parse_release(&v)),
        Ok(_) => None,
        Err(e) => {
            tracing::info!("update check: {e}");
            None
        }
    };
    if let Some(release) = fetched {
        let json = serde_json::to_string(&release)?;
        let at = now.to_string();
        app.write(move |tx| {
            tx.set_setting("version_check_cache", &json)?;
            tx.set_setting("version_check_cache_at", &at)
        })
        .await?;
        return Ok(Some(release));
    }
    Ok(cached
        .filter(|(_, at)| *at > 0 && now - *at < STALE_TTL)
        .map(|(release, _)| release))
}

pub fn version_reply(release: Option<Release>, dismissed: Option<&str>) -> VersionCheck {
    let current = env!("CARGO_PKG_VERSION").to_owned();
    let latest = release.as_ref().map(|r| r.latest_version.clone());
    let mut update_available = match (&latest, rules::normalize_version(&current)) {
        (Some(l), Some(c)) => rules::is_upgrade(&c, l),
        _ => false,
    };
    if update_available
        && let (Some(l), Some(d)) = (&latest, dismissed.and_then(rules::normalize_version))
        && &d == l
    {
        update_available = false;
    }
    VersionCheck {
        update_available,
        current_version: current,
        latest_version: latest,
        release_notes: release.as_ref().map(|r| r.release_notes.clone()),
        published_at: release
            .as_ref()
            .map(|r| r.published_at.clone())
            .filter(|p| !p.is_empty()),
        release_url: release
            .as_ref()
            .map(|r| r.release_url.clone())
            .filter(|u| !u.is_empty()),
    }
}

pub fn dismiss_version(tx: &Tx, user: &User, latest: &str) -> Result<String> {
    let raw = latest.trim();
    if raw.is_empty() {
        return Err(twb_core::Error::field(
            "latest_version",
            "latest_version is required",
        ));
    }
    let Some(norm) = rules::normalize_version(raw) else {
        return Err(twb_core::Error::field(
            "latest_version",
            "invalid latest_version",
        ));
    };
    tx.set_person_setting(user.id, "dismissed_release_version", &norm)?;
    Ok(norm)
}

/// The ids of modules that are on for the office, as the old `/api/v1/info` listed them.
pub fn office_enabled_modules(r: &Reader) -> Result<Vec<&'static str>> {
    let text: String = r.setting("disabled_module_ids")?;
    let disabled: BTreeSet<String> = serde_json::from_str(&text).unwrap_or_default();
    let who = modules::Who {
        is_admin: false,
        is_super_admin: false,
        hidden_by_role: &[],
    };
    Ok(rules::enabled_modules(&disabled, &who))
}

/// True when a setup is still needed: there is no person yet.
pub fn setup_required(r: &Reader) -> Result<bool> {
    let count: i64 = r.query_row("SELECT count(*) FROM users", [], |x| x.get(0))?;
    Ok(count == 0)
}

// ---------------------------------------------------------------------------- e-mail threads

/// One thread for the CRM e-mail sync. The settings area owns the `email_threads` table.
#[derive(Debug, Clone)]
pub struct EmailThreadInput {
    pub provider: String,
    pub external_thread_id: String,
    pub subject: Option<String>,
    pub snippet: Option<String>,
    pub participants: Vec<String>,
    pub client_id: Option<i64>,
    pub lead_id: Option<i64>,
    pub deal_id: Option<i64>,
}

/// Finds a thread by its external id or makes one. Returns `(thread_id, created)`.
pub fn upsert_email_thread(tx: &Tx, input: EmailThreadInput) -> Result<(i64, bool)> {
    let existing: Option<i64> = tx
        .query_row(
            "SELECT id FROM email_threads WHERE provider = ?1 AND external_thread_id = ?2 LIMIT 1",
            params![input.provider, input.external_thread_id],
            |x| x.get(0),
        )
        .optional()?;
    let now = tx.now();
    let participants = serde_json::json!(input.participants).to_string();
    let (thread_id, created) = match existing {
        Some(id) => {
            tx.execute(
                "UPDATE email_threads SET subject = coalesce(?2, subject), snippet = coalesce(?3, snippet),
                     participants = ?4, client_id = coalesce(?5, client_id), lead_id = coalesce(?6, lead_id),
                     deal_id = coalesce(?7, deal_id), updated_at = ?8 WHERE id = ?1",
                params![
                    id,
                    input.subject,
                    input.snippet,
                    participants,
                    input.client_id,
                    input.lead_id,
                    input.deal_id,
                    now
                ],
            )?;
            (id, false)
        }
        None => {
            tx.execute(
                "INSERT INTO email_threads (provider, external_thread_id, subject, snippet, participants,
                     client_id, lead_id, deal_id, last_message_at, created_at, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, NULL, ?9, ?9)",
                params![
                    input.provider,
                    input.external_thread_id,
                    input.subject,
                    input.snippet,
                    participants,
                    input.client_id,
                    input.lead_id,
                    input.deal_id,
                    now
                ],
            )?;
            (tx.last_insert_rowid(), true)
        }
    };
    Ok((thread_id, created))
}

/// Moves `last_message_at` forward to the newest message time, or to now when it was never set.
pub fn set_email_thread_last_message(
    tx: &Tx,
    thread_id: i64,
    sent_at: Option<Instant>,
    now: Instant,
) -> Result<()> {
    match sent_at {
        Some(at) => {
            tx.execute(
                "UPDATE email_threads SET last_message_at = ?2 WHERE id = ?1 AND (last_message_at IS NULL OR last_message_at < ?2)",
                params![thread_id, at],
            )?;
        }
        None => {
            tx.execute(
                "UPDATE email_threads SET last_message_at = ?2 WHERE id = ?1 AND last_message_at IS NULL",
                params![thread_id, now],
            )?;
        }
    }
    Ok(())
}
