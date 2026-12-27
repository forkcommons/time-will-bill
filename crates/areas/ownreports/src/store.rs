//! Reading and writing the tables of this area: `saved_report_views`, `shared_report_links`,
//! `shared_report_access` and `custom_report_configs`, and the data of the custom reports.
//! Other areas (reports) call the public functions here; only this area writes these tables.

use std::collections::BTreeMap;

use serde::Serialize;
use sha2::{Digest, Sha256};
use ts_rs::TS;
use twb_core::rusqlite::types::Value as Sql;
use twb_core::rusqlite::{OptionalExtension, params, params_from_iter};
use twb_core::{Change, Date, Dec4, Error, Instant, Reader, Result, Tx, User, auth};

use crate::rules::{self, SharedLink};

pub fn hours(seconds: i64) -> Result<Dec4> {
    Dec4::hours_from_seconds(seconds.max(0))?.round_to(2)
}

// ---------------------------------------------------------------------------------------------
// Saved report views
// ---------------------------------------------------------------------------------------------

/// One stored row of `saved_report_views` (old `SavedReportView`).
#[derive(Debug, Clone)]
pub struct SavedViewRow {
    pub id: i64,
    pub name: String,
    pub owner_id: i64,
    pub scope: String,
    pub config_json: String,
    pub iterative_report_generation: bool,
    pub iterative_custom_field_name: Option<String>,
    pub created_at: Instant,
    pub updated_at: Instant,
}

/// A saved view as the screens see it.
#[derive(Debug, Clone, Serialize, TS)]
pub struct SavedView {
    pub id: i64,
    pub name: String,
    pub owner_id: i64,
    pub scope: String,
    pub config: serde_json::Value,
    pub iterative_report_generation: bool,
    pub iterative_custom_field_name: Option<String>,
    pub created_at: Instant,
    pub updated_at: Instant,
}

impl SavedViewRow {
    pub fn to_view(&self) -> SavedView {
        SavedView {
            id: self.id,
            name: self.name.clone(),
            owner_id: self.owner_id,
            scope: self.scope.clone(),
            config: serde_json::from_str(&self.config_json)
                .unwrap_or_else(|_| serde_json::json!({})),
            iterative_report_generation: self.iterative_report_generation,
            iterative_custom_field_name: self.iterative_custom_field_name.clone(),
            created_at: self.created_at,
            updated_at: self.updated_at,
        }
    }
}

const VIEW_COLUMNS: &str = "id, name, owner_id, scope, config_json, iterative_report_generation,
    iterative_custom_field_name, created_at, updated_at";

/// The column list of this area, for the reports area that reads the same table.
pub const SAVED_VIEW_COLUMNS: &str = VIEW_COLUMNS;

fn parse_view(row: &twb_core::rusqlite::Row<'_>) -> twb_core::rusqlite::Result<SavedViewRow> {
    Ok(SavedViewRow {
        id: row.get(0)?,
        name: row.get(1)?,
        owner_id: row.get(2)?,
        scope: row.get(3)?,
        config_json: row.get(4)?,
        iterative_report_generation: row.get(5)?,
        iterative_custom_field_name: row.get(6)?,
        created_at: row.get(7)?,
        updated_at: row.get(8)?,
    })
}

pub fn saved_view_find(r: &Reader, id: i64) -> Result<Option<SavedViewRow>> {
    Ok(r.query_row(
        &format!("SELECT {VIEW_COLUMNS} FROM saved_report_views WHERE id = ?1"),
        [id],
        parse_view,
    )
    .optional()?)
}

/// A view the person may read: own, or a team/public one. A private view of another is not found.
pub fn saved_view_for_read(r: &Reader, user: &User, id: i64) -> Result<SavedViewRow> {
    let view = saved_view_find(r, id)?.ok_or_else(|| Error::not_found("Report not found"))?;
    if view.owner_id != user.id && view.scope == "private" && !user.is_admin {
        return Err(Error::not_found("Report not found"));
    }
    Ok(view)
}

/// A view the person may change (owner or admin). Private of another: not found; team/public of
/// another: forbidden.
pub fn saved_view_for_change(r: &Reader, user: &User, id: i64) -> Result<SavedViewRow> {
    let view = saved_view_find(r, id)?.ok_or_else(|| Error::not_found("Report not found"))?;
    if view.owner_id != user.id && !user.is_admin {
        if view.scope == "private" {
            return Err(Error::not_found("Report not found"));
        }
        return Err(Error::forbidden());
    }
    Ok(view)
}

/// The views of one person, newest first (old `list_saved_views` ordered by created_at desc).
pub fn saved_views_of_owner(r: &Reader, owner_id: i64) -> Result<Vec<SavedViewRow>> {
    let mut q = r.prepare(&format!(
        "SELECT {VIEW_COLUMNS} FROM saved_report_views WHERE owner_id = ?1 ORDER BY created_at DESC, id DESC"
    ))?;
    let rows = q
        .query_map([owner_id], parse_view)?
        .collect::<twb_core::rusqlite::Result<Vec<_>>>()?;
    Ok(rows)
}

/// The views the person may see, newest change first (old reports `list_views`).
pub fn saved_views_visible(r: &Reader, user: &User) -> Result<Vec<SavedViewRow>> {
    let mut q = r.prepare(&format!(
        "SELECT {VIEW_COLUMNS} FROM saved_report_views
         WHERE owner_id = ?1 OR scope IN ('team', 'public') ORDER BY updated_at DESC, id DESC"
    ))?;
    let rows = q
        .query_map([user.id], parse_view)?
        .collect::<twb_core::rusqlite::Result<Vec<_>>>()?;
    Ok(rows)
}

/// What saving a view changes.
pub struct SaveView<'a> {
    /// `Some`: change this view. `None`: a new view, or the person's view of the same name.
    pub id: Option<i64>,
    pub name: &'a str,
    pub scope: Option<&'a str>,
    pub config: &'a serde_json::Value,
    pub iterative_report_generation: bool,
    pub iterative_custom_field_name: Option<&'a str>,
}

/// Save a view (old `save_report_view`). Returns the saved view and whether it was created or updated.
pub fn save_view(tx: &Tx, user: &User, input: SaveView<'_>) -> Result<(SavedViewRow, bool)> {
    let name = rules::view_name(input.name)?;
    let scope = rules::scope_arg(input.scope)?;
    rules::config_object(input.config)?;
    let config_json = serde_json::to_string(input.config)?;
    let iterative_name = input
        .iterative_custom_field_name
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned);
    let now = tx.now();
    let existing = match input.id {
        Some(id) => Some(saved_view_for_change(tx, user, id)?),
        None => tx
            .query_row(
                &format!(
                    "SELECT {VIEW_COLUMNS} FROM saved_report_views WHERE name = ?1 AND owner_id = ?2 ORDER BY id LIMIT 1"
                ),
                params![name, user.id],
                parse_view,
            )
            .optional()?,
    };
    let (id, created) = match existing {
        Some(old) if input.id.is_some() => {
            tx.execute(
                "UPDATE saved_report_views SET name = ?1, scope = ?2, config_json = ?3,
                     iterative_report_generation = ?4, iterative_custom_field_name = ?5, updated_at = ?6
                 WHERE id = ?7",
                params![
                    name,
                    scope,
                    config_json,
                    input.iterative_report_generation,
                    iterative_name,
                    now,
                    old.id
                ],
            )?;
            tx.log(
                Change::updated("saved_report_view", old.id, &name)
                    .before(&old.to_view())
                    .after(
                        &serde_json::json!({"name": name, "scope": scope, "config": input.config}),
                    ),
            )?;
            (old.id, false)
        }
        Some(old) => {
            // Old behaviour: a new report with the name of an old one takes its place.
            tx.execute(
                "UPDATE saved_report_views SET scope = ?1, config_json = ?2, updated_at = ?3 WHERE id = ?4",
                params![scope, config_json, now, old.id],
            )?;
            tx.log(
                Change::updated("saved_report_view", old.id, &name)
                    .before(&old.to_view())
                    .after(
                        &serde_json::json!({"name": name, "scope": scope, "config": input.config}),
                    ),
            )?;
            (old.id, false)
        }
        None => {
            tx.execute(
                "INSERT INTO saved_report_views (name, owner_id, scope, config_json,
                     iterative_report_generation, iterative_custom_field_name, created_at, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?7)",
                params![
                    name,
                    user.id,
                    scope,
                    config_json,
                    input.iterative_report_generation,
                    iterative_name,
                    now
                ],
            )?;
            let id = tx.last_insert_rowid();
            let row =
                saved_view_find(tx, id)?.ok_or_else(|| Error::internal("saved view missing"))?;
            tx.log(Change::created("saved_report_view", id, &name).after(&row.to_view()))?;
            (id, true)
        }
    };
    let row = saved_view_find(tx, id)?.ok_or_else(|| Error::not_found("Report not found"))?;
    Ok((row, created))
}

/// Delete a view: owner or admin; refuses when a scheduled report uses it (old `delete_saved_view`).
pub fn delete_view(tx: &Tx, user: &User, id: i64) -> Result<()> {
    let view = saved_view_for_change(tx, user, id)?;
    let used: i64 = tx.query_row(
        "SELECT count(*) FROM report_email_schedules WHERE saved_view_id = ?1",
        [id],
        |x| x.get(0),
    )?;
    if used > 0 {
        return Err(Error::conflict(format!(
            "Cannot delete report view: it is used in {used} scheduled report(s)."
        )));
    }
    tx.execute(
        "DELETE FROM shared_report_links WHERE saved_view_id = ?1",
        [id],
    )?;
    tx.execute("DELETE FROM saved_report_views WHERE id = ?1", [id])?;
    tx.log(Change::deleted("saved_report_view", id, &view.name).before(&view.to_view()))?;
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// Share links
// ---------------------------------------------------------------------------------------------

const LINK_COLUMNS: &str =
    "id, token, saved_view_id, report_name, report_config_snapshot, created_by_id,
    expires_at, password_hash, view_count, last_accessed_at, is_active, created_at";

fn parse_link(row: &twb_core::rusqlite::Row<'_>) -> twb_core::rusqlite::Result<SharedLink> {
    Ok(SharedLink {
        id: row.get(0)?,
        token: row.get(1)?,
        saved_view_id: row.get(2)?,
        report_name: row.get(3)?,
        report_config_snapshot: row.get(4)?,
        created_by_id: row.get(5)?,
        expires_at: row.get(6)?,
        password_hash: row.get(7)?,
        view_count: row.get(8)?,
        last_accessed_at: row.get(9)?,
        is_active: row.get(10)?,
        created_at: row.get(11)?,
    })
}

/// A share link as the old `to_dict` gives it, with its public address.
#[derive(Debug, Clone, Serialize, TS)]
pub struct ShareLinkView {
    pub token: String,
    pub saved_view_id: i64,
    pub report_name: Option<String>,
    pub created_by_id: i64,
    pub expires_at: Option<Instant>,
    pub requires_password: bool,
    pub view_count: i64,
    pub last_accessed_at: Option<Instant>,
    pub is_active: bool,
    pub created_at: Instant,
    pub url: String,
}

/// The public address of a shared report (old `get_public_url`).
pub fn public_url(base_url: Option<&str>, token: &str) -> String {
    let base = base_url.unwrap_or("").trim().trim_end_matches('/');
    if base.is_empty() {
        format!("/reports/shared/{token}")
    } else {
        format!("{base}/reports/shared/{token}")
    }
}

pub fn link_view(link: &SharedLink, base_url: Option<&str>) -> ShareLinkView {
    ShareLinkView {
        token: link.token.clone(),
        saved_view_id: link.saved_view_id,
        report_name: link.report_name.clone(),
        created_by_id: link.created_by_id,
        expires_at: link.expires_at,
        requires_password: link.requires_password(),
        view_count: link.view_count,
        last_accessed_at: link.last_accessed_at,
        is_active: link.is_active,
        created_at: link.created_at,
        url: public_url(base_url, &link.token),
    }
}

pub fn link_by_token(r: &Reader, token: &str) -> Result<Option<SharedLink>> {
    Ok(r.query_row(
        &format!("SELECT {LINK_COLUMNS} FROM shared_report_links WHERE token = ?1"),
        [token],
        parse_link,
    )
    .optional()?)
}

pub fn link_by_id(r: &Reader, id: i64) -> Result<Option<SharedLink>> {
    Ok(r.query_row(
        &format!("SELECT {LINK_COLUMNS} FROM shared_report_links WHERE id = ?1"),
        [id],
        parse_link,
    )
    .optional()?)
}

/// The active links of a view, newest first (old `list_active_links_for_view`).
pub fn active_links(r: &Reader, view_id: i64) -> Result<Vec<SharedLink>> {
    let mut q = r.prepare(&format!(
        "SELECT {LINK_COLUMNS} FROM shared_report_links WHERE saved_view_id = ?1 AND is_active = 1 ORDER BY created_at DESC, id DESC"
    ))?;
    let rows = q
        .query_map([view_id], parse_link)?
        .collect::<twb_core::rusqlite::Result<Vec<_>>>()?;
    Ok(rows)
}

/// Create a public link for a view (old `create_shared_report_link` and `SharedReportService.create_link`).
pub fn create_link(
    tx: &Tx,
    user: &User,
    view_id: i64,
    expiry: Option<&str>,
    password: Option<&str>,
    base_url: Option<&str>,
) -> Result<ShareLinkView> {
    let view = saved_view_for_change(tx, user, view_id)?;
    let days = rules::expiry_days(expiry)?;
    let now = tx.now();
    let expires_at = days.map(|d| now.add_seconds(d * 86_400));
    let password_hash = rules::password_hash(password)?;
    let mut token = String::new();
    for _ in 0..5 {
        let candidate: String = auth::random_token().chars().take(32).collect();
        let exists: i64 = tx.query_row(
            "SELECT count(*) FROM shared_report_links WHERE token = ?1",
            [&candidate],
            |x| x.get(0),
        )?;
        if exists == 0 {
            token = candidate;
            break;
        }
    }
    if token.is_empty() {
        return Err(Error::internal("could not make a share token"));
    }
    tx.execute(
        "INSERT INTO shared_report_links (token, saved_view_id, report_name, report_config_snapshot,
             created_by_id, expires_at, password_hash, view_count, is_active, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 0, 1, ?8, ?8)",
        params![
            token,
            view_id,
            view.name,
            view.config_json,
            user.id,
            expires_at,
            password_hash,
            now
        ],
    )?;
    let id = tx.last_insert_rowid();
    let link = link_by_id(tx, id)?.ok_or_else(|| Error::internal("share link missing"))?;
    tx.log(
        Change::created("shared_report_link", id, &link.token).after(&link_view(&link, base_url)),
    )?;
    Ok(link_view(&link, base_url))
}

/// Take a link back: owner or admin. A link of another view or unknown is not found.
pub fn revoke_link(tx: &Tx, user: &User, view_id: i64, token: &str) -> Result<()> {
    saved_view_for_change(tx, user, view_id)?;
    let link = tx
        .query_row(
            &format!(
                "SELECT {LINK_COLUMNS} FROM shared_report_links WHERE saved_view_id = ?1 AND token = ?2"
            ),
            params![view_id, token],
            parse_link,
        )
        .optional()?
        .ok_or_else(|| Error::not_found("Share link not found"))?;
    let now = tx.now();
    tx.execute(
        "UPDATE shared_report_links SET is_active = 0, updated_at = ?1 WHERE id = ?2",
        params![now, link.id],
    )?;
    tx.log(
        Change::updated("shared_report_link", link.id, &link.token)
            .before(&link_view(&link, None))
            .after(&serde_json::json!({"is_active": false})),
    )?;
    Ok(())
}

/// Resolve a token for the public view (old `resolve_token`). Gives the link or the reason.
pub fn resolve_token(r: &Reader, token: &str) -> Result<std::result::Result<SharedLink, String>> {
    let link = link_by_token(r, token)?;
    match rules::resolve_error(link.as_ref(), r.now()) {
        Some(reason) => Ok(Err(reason.to_owned())),
        None => Ok(Ok(link.expect("checked above"))),
    }
}

/// Count one look at a link (old `record_access`).
pub fn record_access(tx: &Tx, link: &mut SharedLink) -> Result<()> {
    link.record_access(tx.now());
    tx.execute(
        "UPDATE shared_report_links SET view_count = ?1, last_accessed_at = ?2, updated_at = ?2 WHERE id = ?3",
        params![link.view_count, link.last_accessed_at, link.id],
    )?;
    Ok(())
}

fn hash_secret(secret: &str) -> String {
    let digest = Sha256::digest(secret.as_bytes());
    digest.iter().map(|b| format!("{b:02x}")).collect()
}

/// After a correct password: open a link for this browser for a day (the old Flask session flag).
pub fn grant_access(tx: &Tx, link_id: i64, ttl_seconds: i64) -> Result<String> {
    let secret = auth::random_token();
    let now = tx.now();
    let expires = now.add_seconds(ttl_seconds.max(60));
    tx.execute(
        "DELETE FROM shared_report_access WHERE expires_at <= ?1",
        [now],
    )?;
    tx.execute(
        "INSERT INTO shared_report_access (access_hash, link_id, created_at, expires_at) VALUES (?1, ?2, ?3, ?4)",
        params![hash_secret(&secret), link_id, now, expires],
    )?;
    Ok(secret)
}

/// True when this browser has opened the link with its password and the grant has not run out.
pub fn has_access(r: &Reader, link_id: i64, secret: &str) -> Result<bool> {
    if secret.is_empty() {
        return Ok(false);
    }
    let count: i64 = r.query_row(
        "SELECT count(*) FROM shared_report_access WHERE access_hash = ?1 AND link_id = ?2 AND expires_at > ?3",
        params![hash_secret(secret), link_id, r.now()],
        |x| x.get(0),
    )?;
    Ok(count > 0)
}

// ---------------------------------------------------------------------------------------------
// Report data (old `generate_report_data`)
// ---------------------------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, TS)]
pub struct ReportData {
    pub data: Vec<serde_json::Value>,
    pub summary: serde_json::Value,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub truncated: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub limit: Option<i64>,
}

/// One client's custom fields, parsed from `clients.custom_fields`.
fn parse_fields(raw: Option<String>) -> Option<serde_json::Value> {
    raw.and_then(|text| serde_json::from_str::<serde_json::Value>(&text).ok())
        .filter(|v| v.is_object())
}

/// A client custom field value as the old code compares it.
fn field_text(fields: Option<&serde_json::Value>, name: &str) -> String {
    match fields.and_then(|f| f.get(name)) {
        Some(serde_json::Value::String(s)) => s.trim().to_owned(),
        Some(serde_json::Value::Null) | None => String::new(),
        Some(other) => other.to_string(),
    }
}

/// The active clients with their custom fields: (id, fields).
fn active_client_fields(r: &Reader) -> Result<Vec<(i64, Option<serde_json::Value>)>> {
    let mut q =
        r.prepare("SELECT id, custom_fields FROM clients WHERE status = 'active' ORDER BY id")?;
    let rows = q.query_map([], |x| {
        Ok((
            x.get::<_, i64>(0)?,
            parse_fields(x.get::<_, Option<String>>(1)?),
        ))
    })?;
    Ok(rows.collect::<twb_core::rusqlite::Result<Vec<_>>>()?)
}

/// The custom field keys of active clients (old builder page).
pub fn custom_field_keys(r: &Reader) -> Result<Vec<String>> {
    let fields: Vec<serde_json::Value> = active_client_fields(r)?
        .into_iter()
        .filter_map(|(_, f)| f)
        .collect();
    Ok(rules::custom_field_keys(&fields))
}

/// The unique values of one custom field across active clients (old `get_custom_field_values`).
pub fn custom_field_values(r: &Reader, field_name: &str) -> Result<Vec<String>> {
    let fields: Vec<serde_json::Value> = active_client_fields(r)?
        .into_iter()
        .filter_map(|(_, f)| f)
        .collect();
    Ok(rules::unique_custom_values(&fields, field_name))
}

/// The time entries of an unpaid query: billable, finished, not paid and not on an invoice, not on
/// a fixed-fee project.
const UNPAID_SQL: &str = "te.billable = 1 AND te.end_time IS NOT NULL AND te.paid = 0
    AND NOT EXISTS (SELECT 1 FROM invoice_time_links itl WHERE itl.time_entry_id = te.id AND itl.released_at IS NULL)
    AND (te.project_id IS NULL OR NOT EXISTS (SELECT 1 FROM projects pf WHERE pf.id = te.project_id AND pf.is_fixed_fee = 1))";

const ENTRY_SELECT: &str = "SELECT te.id, te.project_id, p.name, c.name, c.custom_fields,
    coalesce(nullif(trim(u.full_name), ''), u.username), te.work_date, te.start_time,
    coalesce(te.duration_seconds, 0), te.notes, te.billable, te.paid
    FROM time_entries te
    LEFT JOIN projects p ON p.id = te.project_id
    LEFT JOIN clients c ON c.id = coalesce(p.client_id, te.client_id)
    LEFT JOIN users u ON u.id = te.user_id";

struct EntryOut {
    duration_hours: Dec4,
    client_name: String,
    entry_value: serde_json::Value,
}

fn time_entries_report(
    r: &Reader,
    user: &User,
    filters: &serde_json::Value,
    start: Date,
    end: Date,
) -> Result<ReportData> {
    let unpaid_only = rules::flag(filters.get("unpaid_only"));
    let custom = rules::custom_field_filter(filters);
    let project_id = rules::id_filter(filters.get("project_id"));
    let client_id = rules::id_filter(filters.get("client_id"));
    let filter_user = rules::id_filter(filters.get("user_id"));

    let mut where_parts: Vec<String> = Vec::new();
    let mut values: Vec<Sql> = Vec::new();
    macro_rules! push {
        ($part:expr, $value:expr) => {{
            where_parts.push($part.to_owned());
            if let Some(v) = $value {
                values.push(v);
            }
        }};
    }
    push!("te.end_time IS NOT NULL", None);
    push!("te.work_date >= ?", Some(Sql::Text(start.to_string())));
    push!("te.work_date <= ?", Some(Sql::Text(end.to_string())));
    if unpaid_only {
        where_parts.push(UNPAID_SQL.to_owned());
        let can_view_all = user.is_admin || user.can("view_all_time_entries");
        let effective_user = if can_view_all {
            filter_user
        } else {
            Some(user.id)
        };
        if let Some(uid) = effective_user {
            push!("te.user_id = ?", Some(Sql::Integer(uid)));
        }
        if let Some(pid) = project_id {
            push!("te.project_id = ?", Some(Sql::Integer(pid)));
        }
        if let Some(cid) = client_id {
            push!(
                "(te.client_id = ? OR te.project_id IN (SELECT id FROM projects WHERE client_id = ?))",
                Some(Sql::Integer(cid))
            );
            values.push(Sql::Integer(cid));
        }
        if !can_view_all {
            let allowed = user.project_ids(r)?;
            if let Some(ids) = allowed {
                if ids.is_empty() {
                    where_parts.push("0=1".into());
                } else {
                    let list = ids
                        .iter()
                        .map(|id| id.to_string())
                        .collect::<Vec<_>>()
                        .join(",");
                    where_parts.push(format!("te.project_id IN ({list})"));
                }
            }
        }
    } else {
        if !user.is_admin {
            push!("te.user_id = ?", Some(Sql::Integer(user.id)));
        }
        if restricted(user) {
            where_parts.push(user.scope(r)?.projects("te.project_id"));
        }
        if let Some(pid) = project_id {
            push!("te.project_id = ?", Some(Sql::Integer(pid)));
        }
        if let Some(uid) = filter_user {
            push!("te.user_id = ?", Some(Sql::Integer(uid)));
        }
    }
    let sql = format!(
        "{ENTRY_SELECT} WHERE {} ORDER BY te.start_time DESC, te.id DESC",
        where_parts.join(" AND ")
    );
    let limit = rules::REPORT_DATA_LIMIT;
    let mut q = r.prepare(&sql)?;
    let fetch_limit = if custom.is_empty() && !unpaid_only {
        limit
    } else {
        -1
    };
    let mapped = q.query_map(params_from_iter(values.iter()), |x| {
        let id: i64 = x.get(0)?;
        let project_id: Option<i64> = x.get(1)?;
        let project_name: Option<String> = x.get(2)?;
        let client_name: Option<String> = x.get(3)?;
        let fields = parse_fields(x.get(4)?);
        let username: String = x.get(5)?;
        let work_date: Date = x.get(6)?;
        let _start_time: Instant = x.get(7)?;
        let seconds: i64 = x.get(8)?;
        let notes: Option<String> = x.get(9)?;
        let billable: bool = x.get(10)?;
        let paid: bool = x.get(11)?;
        let date = work_date.to_string();
        Ok((
            id,
            project_id,
            project_name,
            client_name,
            fields,
            username,
            date,
            seconds,
            notes,
            billable,
            paid,
        ))
    })?;
    let mut raw = Vec::new();
    for row in mapped {
        raw.push(row?);
        // The old code stopped after the limit before custom-field filtering unless it had to.
        if fetch_limit > 0 && raw.len() as i64 >= fetch_limit {
            break;
        }
    }
    let all_entries = raw;
    let mut entries: Vec<EntryOut> = Vec::new();
    let mut summary_count = 0i64;
    let mut summary_seconds = 0i64;
    for (
        id,
        _project_id,
        project_name,
        client_name,
        fields,
        username,
        date,
        seconds,
        notes,
        billable,
        paid,
    ) in all_entries
    {
        let client_name = client_name.unwrap_or_else(|| "Unknown".to_owned());
        if !custom.is_empty() {
            let ok = custom.iter().all(|(name, wanted)| {
                let have = field_text(fields.as_ref(), name);
                !have.is_empty() && rules::same_text(&have, wanted)
            });
            if !ok {
                continue;
            }
        }
        if entries.len() as i64 >= limit {
            break;
        }
        let duration = hours(seconds)?;
        let salesman = field_text(fields.as_ref(), "salesman");
        let value = serde_json::json!({
            "id": id,
            "date": date,
            "project": project_name.unwrap_or_else(|| "No project".to_owned()),
            "client": client_name,
            "salesman": salesman,
            "user": username,
            "duration": duration,
            "notes": notes.clone().unwrap_or_default(),
            "billable": billable,
            "paid": paid,
        });
        summary_count += 1;
        summary_seconds += seconds;
        entries.push(EntryOut {
            entry_value: value,
            duration_hours: duration,
            client_name,
        });
    }
    // Old summary of the plain path came from SQL over the filtered rows before custom filtering.
    if custom.is_empty() && !unpaid_only {
        let summary_sql = format!(
            "SELECT count(te.id), coalesce(sum(te.duration_seconds), 0) FROM time_entries te
             LEFT JOIN projects p ON p.id = te.project_id
             WHERE {}",
            where_parts_plain(filters, user, start, end)
        );
        let mut summary_values: Vec<Sql> =
            vec![Sql::Text(start.to_string()), Sql::Text(end.to_string())];
        if !user.is_admin {
            summary_values.push(Sql::Integer(user.id));
        }
        if let Some(pid) = rules::id_filter(filters.get("project_id")) {
            summary_values.push(Sql::Integer(pid));
        }
        if let Some(uid) = rules::id_filter(filters.get("user_id")) {
            summary_values.push(Sql::Integer(uid));
        }
        let (count, seconds): (i64, i64) =
            r.query_row(&summary_sql, params_from_iter(summary_values.iter()), |x| {
                Ok((x.get(0)?, x.get(1)?))
            })?;
        summary_count = count;
        summary_seconds = seconds;
    }
    let total_hours = hours(summary_seconds)?;
    let mut by_client: BTreeMap<String, (Dec4, Vec<serde_json::Value>)> = BTreeMap::new();
    for entry in &entries {
        let slot = by_client
            .entry(entry.client_name.clone())
            .or_insert((Dec4::ZERO, Vec::new()));
        slot.0 = slot.0.add(entry.duration_hours)?;
        slot.1.push(entry.entry_value.clone());
    }
    let by_client_json: serde_json::Map<String, serde_json::Value> = by_client
        .into_iter()
        .map(|(name, (hrs, rows))| {
            (
                name,
                serde_json::json!({"hours": hrs.round_to(2).unwrap_or(hrs), "entries": rows}),
            )
        })
        .collect();
    Ok(ReportData {
        data: entries.into_iter().map(|e| e.entry_value).collect(),
        summary: serde_json::json!({
            "total_entries": summary_count,
            "total_hours": total_hours,
            "unpaid_only": unpaid_only,
            "by_client": by_client_json,
        }),
        truncated: Some(summary_count >= rules::REPORT_DATA_LIMIT),
        limit: Some(rules::REPORT_DATA_LIMIT),
    })
}

fn where_parts_plain(filters: &serde_json::Value, user: &User, _start: Date, _end: Date) -> String {
    let mut parts = vec![
        "te.end_time IS NOT NULL".to_owned(),
        "te.work_date >= ?".to_owned(),
        "te.work_date <= ?".to_owned(),
    ];
    if !user.is_admin {
        parts.push("te.user_id = ?".to_owned());
    }
    if rules::id_filter(filters.get("project_id")).is_some() {
        parts.push("te.project_id = ?".to_owned());
    }
    if rules::id_filter(filters.get("user_id")).is_some() {
        parts.push("te.user_id = ?".to_owned());
    }
    parts.join(" AND ")
}

fn can_view_all_time(user: &User) -> bool {
    user.is_admin || user.can("view_all_time_entries") || user.can("view_all_reports")
}

fn restricted(user: &User) -> bool {
    user.roles.iter().any(|r| r == "subcontractor")
        || (user.client_portal_enabled && user.client_id.is_some())
}

fn projects_report(r: &Reader, user: &User, filters: &serde_json::Value) -> Result<ReportData> {
    let scope = user.scope(r)?;
    let mut where_parts = vec![scope.projects("p.id")];
    let mut values: Vec<Sql> = Vec::new();
    if let Some(status) = filters
        .get("status")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        where_parts.push("p.status = ?".to_owned());
        values.push(Sql::Text(status.to_owned()));
    }
    let sql = format!(
        "SELECT p.id, p.name, c.name, p.status
         FROM projects p LEFT JOIN clients c ON c.id = p.client_id
         WHERE {} ORDER BY p.name LIMIT ?",
        where_parts.join(" AND ")
    );
    values.push(Sql::Integer(rules::REPORT_DATA_LIMIT));
    let mut q = r.prepare(&sql)?;
    let rows = q
        .query_map(params_from_iter(values.iter()), |x| {
            Ok((
                x.get::<_, i64>(0)?,
                x.get::<_, String>(1)?,
                x.get::<_, Option<String>>(2)?,
                x.get::<_, String>(3)?,
            ))
        })?
        .collect::<twb_core::rusqlite::Result<Vec<_>>>()?;
    let mut data = Vec::new();
    let mut hours_by_project: BTreeMap<i64, Dec4> = BTreeMap::new();
    {
        let mut cond = vec![
            "end_time IS NOT NULL".to_owned(),
            "project_id IS NOT NULL".to_owned(),
        ];
        if !can_view_all_time(user) {
            cond.push(format!("user_id = {}", user.id));
        }
        if restricted(user) {
            cond.push(scope.projects("project_id"));
        }
        let sql = format!(
            "SELECT project_id, duration_seconds FROM time_entries WHERE {}",
            cond.join(" AND ")
        );
        let mut e = r.prepare(&sql)?;
        for row in e.query_map([], |x| Ok((x.get::<_, i64>(0)?, x.get::<_, i64>(1)?)))? {
            let (pid, seconds) = row?;
            let add = hours(seconds)?;
            let slot = hours_by_project.entry(pid).or_insert(Dec4::ZERO);
            *slot = slot.add(add)?;
        }
    }
    for (id, name, client, status) in rows {
        let total = hours_by_project.get(&id).copied().unwrap_or(Dec4::ZERO);
        data.push(serde_json::json!({
            "id": id,
            "name": name,
            "client": client.unwrap_or_default(),
            "status": status,
            "total_hours": total.round_to(2)?,
        }));
    }
    let count = data.len();
    Ok(ReportData {
        data,
        summary: serde_json::json!({"total_projects": count}),
        truncated: None,
        limit: None,
    })
}

fn expenses_report(
    r: &Reader,
    user: &User,
    filters: &serde_json::Value,
    start: Date,
    end: Date,
) -> Result<ReportData> {
    let mut where_parts = vec![
        "e.expense_date >= ?".to_owned(),
        "e.expense_date <= ?".to_owned(),
    ];
    let mut values: Vec<Sql> = vec![Sql::Text(start.to_string()), Sql::Text(end.to_string())];
    if !user.is_admin {
        where_parts.push("e.user_id = ?".to_owned());
        values.push(Sql::Integer(user.id));
    }
    if restricted(user) {
        where_parts.push(user.scope(r)?.projects("e.project_id"));
    }
    if let Some(pid) = rules::id_filter(filters.get("project_id")) {
        where_parts.push("e.project_id = ?".to_owned());
        values.push(Sql::Integer(pid));
    }
    let sql = format!(
        "SELECT e.id, e.expense_date, e.title, e.category, e.amount, e.tax_amount, e.currency_code,
                e.status, p.name, c.name, coalesce(nullif(trim(u.full_name), ''), u.username),
                e.billable, e.vendor, e.notes
         FROM expenses e
         LEFT JOIN projects p ON p.id = e.project_id
         LEFT JOIN clients c ON c.id = e.client_id
         LEFT JOIN users u ON u.id = e.user_id
         WHERE {} ORDER BY e.expense_date DESC, e.id DESC LIMIT ?",
        where_parts.join(" AND ")
    );
    values.push(Sql::Integer(rules::REPORT_DATA_LIMIT));
    let mut q = r.prepare(&sql)?;
    let rows = q
        .query_map(params_from_iter(values.iter()), |x| {
            let amount: Dec4 = x.get(4)?;
            let tax: Option<Dec4> = x.get(5)?;
            let total = {
                let tax = tax.unwrap_or(Dec4::ZERO);
                amount.add(tax).unwrap_or(amount)
            };
            Ok(serde_json::json!({
                "id": x.get::<_, i64>(0)?,
                "date": x.get::<_, String>(1)?,
                "title": x.get::<_, String>(2)?,
                "category": x.get::<_, String>(3)?,
                "amount": amount,
                "total_amount": total,
                "currency_code": x.get::<_, String>(6)?,
                "status": x.get::<_, String>(7)?,
                "project": x.get::<_, Option<String>>(8)?.unwrap_or_default(),
                "client": x.get::<_, Option<String>>(9)?.unwrap_or_default(),
                "user": x.get::<_, Option<String>>(10)?.unwrap_or_default(),
                "billable": x.get::<_, bool>(11)?,
                "vendor": x.get::<_, Option<String>>(12)?.unwrap_or_default(),
                "notes": x.get::<_, Option<String>>(13)?.unwrap_or_default(),
                "_total": total,
            }))
        })?
        .collect::<twb_core::rusqlite::Result<Vec<_>>>()?;
    let mut total = Dec4::ZERO;
    let mut data = Vec::with_capacity(rows.len());
    for mut row in rows {
        if let Some(t) = row
            .get("_total")
            .and_then(|v| serde_json::from_value::<Dec4>(v.clone()).ok())
        {
            total = total.add(t)?;
        }
        if let Some(obj) = row.as_object_mut() {
            obj.remove("_total");
        }
        data.push(row);
    }
    let count = data.len();
    Ok(ReportData {
        data,
        summary: serde_json::json!({
            "total_expenses": count,
            "total_amount": total.round_to(2)?,
        }),
        truncated: None,
        limit: None,
    })
}

fn invoices_report(
    r: &Reader,
    user: &User,
    filters: &serde_json::Value,
    start: Date,
    end: Date,
) -> Result<ReportData> {
    let mut where_parts = vec![
        "i.issue_date >= ?".to_owned(),
        "i.issue_date <= ?".to_owned(),
    ];
    let mut values: Vec<Sql> = vec![Sql::Text(start.to_string()), Sql::Text(end.to_string())];
    if !user.is_admin {
        where_parts.push("i.created_by = ?".to_owned());
        values.push(Sql::Integer(user.id));
    }
    if restricted(user) {
        where_parts.push(user.scope(r)?.projects("i.project_id"));
    }
    if let Some(pid) = rules::id_filter(filters.get("project_id")) {
        where_parts.push("i.project_id = ?".to_owned());
        values.push(Sql::Integer(pid));
    }
    if let Some(cid) = rules::id_filter(filters.get("client_id")) {
        where_parts.push("i.client_id = ?".to_owned());
        values.push(Sql::Integer(cid));
    }
    let sql = format!(
        "SELECT i.id, i.invoice_number, i.issue_date, i.due_date,
                coalesce(c.name, i.client_name), i.status, i.total_amount, i.currency_code,
                p.name, i.payment_status
         FROM invoices i
         LEFT JOIN clients c ON c.id = i.client_id
         LEFT JOIN projects p ON p.id = i.project_id
         WHERE {} ORDER BY i.issue_date DESC, i.id DESC LIMIT ?",
        where_parts.join(" AND ")
    );
    values.push(Sql::Integer(rules::REPORT_DATA_LIMIT));
    let mut q = r.prepare(&sql)?;
    let rows = q
        .query_map(params_from_iter(values.iter()), |x| {
            let payment_status: String = x.get(9)?;
            Ok(serde_json::json!({
                "id": x.get::<_, i64>(0)?,
                "invoice_number": x.get::<_, String>(1)?,
                "issue_date": x.get::<_, String>(2)?,
                "due_date": x.get::<_, String>(3)?,
                "client_name": x.get::<_, String>(4)?,
                "status": x.get::<_, String>(5)?,
                "total_amount": x.get::<_, Dec4>(6)?,
                "currency_code": x.get::<_, String>(7)?,
                "project": x.get::<_, Option<String>>(8)?.unwrap_or_default(),
                "is_paid": payment_status == "fully_paid",
            }))
        })?
        .collect::<twb_core::rusqlite::Result<Vec<_>>>()?;
    let mut total = Dec4::ZERO;
    for row in &rows {
        if let Some(v) = row.get("total_amount")
            && let Ok(amount) = serde_json::from_value::<Dec4>(v.clone())
        {
            total = total.add(amount)?;
        }
    }
    let count = rows.len();
    Ok(ReportData {
        data: rows,
        summary: serde_json::json!({
            "total_invoices": count,
            "total_amount": total.round_to(2)?,
        }),
        truncated: None,
        limit: None,
    })
}

/// Generate the data of a custom report for this person (old `generate_report_data`).
pub fn report_data(r: &Reader, user: &User, config: &serde_json::Value) -> Result<ReportData> {
    let data_source = config
        .get("data_source")
        .and_then(|v| v.as_str())
        .unwrap_or("time_entries");
    let filters = config
        .get("filters")
        .cloned()
        .unwrap_or_else(|| serde_json::json!({}));
    let today = r.today_for(user)?;
    let (start, end) = rules::report_range(&filters, today);
    match data_source {
        "time_entries" => time_entries_report(r, user, &filters, start, end),
        "projects" => projects_report(r, user, &filters),
        "expenses" => expenses_report(r, user, &filters, start, end),
        "invoices" => invoices_report(r, user, &filters, start, end),
        "receivables" | "profit" | "uninvoiced" => {
            if !(user.is_admin || user.can("view_all_reports")) {
                return Err(Error::forbidden());
            }
            Ok(ReportData {
                data: Vec::new(),
                summary: serde_json::json!({}),
                truncated: None,
                limit: None,
            })
        }
        _ => Ok(ReportData {
            data: Vec::new(),
            summary: serde_json::json!({}),
            truncated: None,
            limit: None,
        }),
    }
}

/// One value of an iterative report with its data.
#[derive(Debug, Clone, Serialize, TS)]
pub struct IterativeReports {
    pub custom_field_name: String,
    pub reports: BTreeMap<String, ReportData>,
}

/// The values of the iteration field across active clients and the entries in the range.
fn iterative_values(r: &Reader, field_name: &str, start: Date, end: Date) -> Result<Vec<String>> {
    let mut values: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
    for (_, fields) in active_client_fields(r)? {
        if let Some(fields) = fields {
            let value = field_text(Some(&fields), field_name);
            if !value.is_empty() {
                values.insert(value);
            }
        }
    }
    let mut q = r.prepare(
        "SELECT p.client_id, te.client_id FROM time_entries te
         LEFT JOIN projects p ON p.id = te.project_id
         LEFT JOIN clients c ON c.id = coalesce(p.client_id, te.client_id)
         WHERE te.end_time IS NOT NULL AND te.work_date >= ?1 AND te.work_date <= ?2
               AND c.custom_fields IS NOT NULL",
    )?;
    let rows = q
        .query_map(params![start, end], |x| {
            Ok((x.get::<_, Option<i64>>(0)?, x.get::<_, Option<i64>>(1)?))
        })?
        .collect::<twb_core::rusqlite::Result<Vec<_>>>()?;
    for (project_client, entry_client) in rows {
        let client = project_client.or(entry_client);
        if let Some(cid) = client {
            let fields: Option<String> = r
                .query_row(
                    "SELECT custom_fields FROM clients WHERE id = ?1",
                    [cid],
                    |x| x.get(0),
                )
                .optional()?
                .flatten();
            if let Some(fields) = parse_fields(fields) {
                let value = field_text(Some(&fields), field_name);
                if !value.is_empty() {
                    values.insert(value);
                }
            }
        }
    }
    Ok(values.into_iter().collect())
}

/// Generate one report per value of a custom field (old `_generate_iterative_reports`).
pub fn iterative_report_data(
    r: &Reader,
    user: &User,
    view: &SavedViewRow,
) -> Result<IterativeReports> {
    let field_name = view.iterative_custom_field_name.clone().unwrap_or_default();
    let config: serde_json::Value =
        serde_json::from_str(&view.config_json).unwrap_or_else(|_| serde_json::json!({}));
    let filters = config
        .get("filters")
        .cloned()
        .unwrap_or_else(|| serde_json::json!({}));
    let today = r.today_for(user)?;
    let (start, end) = rules::report_range(&filters, today);
    let mut reports = BTreeMap::new();
    for value in iterative_values(r, &field_name, start, end)? {
        let mut modified = config.clone();
        if !modified.get("filters").is_some_and(|f| f.is_object())
            && let Some(map) = modified.as_object_mut()
        {
            map.insert("filters".to_owned(), serde_json::json!({}));
        }
        if let Some(fmap) = modified.get_mut("filters").and_then(|f| f.as_object_mut()) {
            let mut pair = serde_json::Map::new();
            pair.insert(field_name.clone(), serde_json::Value::String(value.clone()));
            fmap.insert(
                "custom_field_filter".to_owned(),
                serde_json::Value::Object(pair),
            );
        }
        reports.insert(value, report_data(r, user, &modified)?);
    }
    Ok(IterativeReports {
        custom_field_name: field_name,
        reports,
    })
}

// ---------------------------------------------------------------------------------------------
// The older configuration service (custom_report_configs, custom_report_service.py)
// ---------------------------------------------------------------------------------------------

/// One row of `custom_report_configs`.
#[derive(Debug, Clone, Serialize, TS)]
pub struct CustomReportConfig {
    pub id: i64,
    pub name: String,
    pub owner_id: i64,
    pub report_type: String,
    pub builder_config: serde_json::Value,
    pub layout_config: Option<serde_json::Value>,
    pub scope: String,
    pub shared_with: Vec<serde_json::Value>,
    pub is_active: bool,
    pub created_at: Instant,
    pub updated_at: Instant,
}

pub fn custom_config_find(r: &Reader, id: i64) -> Result<Option<CustomReportConfig>> {
    let row = r
        .query_row(
            "SELECT id, name, owner_id, report_type, builder_config, layout_config, scope, shared_with,
                    is_active, created_at, updated_at
             FROM custom_report_configs WHERE id = ?1",
            [id],
            |x| {
                Ok((
                    x.get::<_, i64>(0)?,
                    x.get::<_, String>(1)?,
                    x.get::<_, i64>(2)?,
                    x.get::<_, String>(3)?,
                    x.get::<_, String>(4)?,
                    x.get::<_, Option<String>>(5)?,
                    x.get::<_, String>(6)?,
                    x.get::<_, Option<String>>(7)?,
                    x.get::<_, bool>(8)?,
                    x.get::<_, Instant>(9)?,
                    x.get::<_, Instant>(10)?,
                ))
            },
        )
        .optional()?;
    Ok(row.map(
        |(
            id,
            name,
            owner_id,
            report_type,
            builder,
            layout,
            scope,
            shared,
            is_active,
            created_at,
            updated_at,
        )| CustomReportConfig {
            id,
            name,
            owner_id,
            report_type,
            builder_config: serde_json::from_str(&builder)
                .unwrap_or_else(|_| serde_json::json!({})),
            layout_config: layout.and_then(|l| serde_json::from_str(&l).ok()),
            scope,
            shared_with: shared
                .and_then(|s| serde_json::from_str::<Vec<serde_json::Value>>(&s).ok())
                .unwrap_or_default(),
            is_active,
            created_at,
            updated_at,
        },
    ))
}

/// Old `CustomReportService.build_report`: run one stored configuration with filters.
pub fn build_report(
    r: &Reader,
    config_id: i64,
    filters: &serde_json::Value,
) -> Result<serde_json::Value> {
    let config = custom_config_find(r, config_id)?
        .ok_or_else(|| Error::not_found("Report configuration not found"))?;
    if !config.is_active {
        return Ok(serde_json::json!({"error": "Report configuration is inactive"}));
    }
    match config.report_type.as_str() {
        "time" => build_time_report(r, &config, filters),
        "project" => build_project_report(r, &config, filters),
        "invoice" => build_invoice_report(r, &config, filters),
        "expense" => build_expense_report(r, &config, filters),
        "combined" => Ok(serde_json::json!({
            "time": build_time_report(r, &config, filters)?,
            "invoices": build_invoice_report(r, &config, filters)?,
            "expenses": build_expense_report(r, &config, filters)?,
        })),
        other => Ok(serde_json::json!({"error": format!("Unknown report type: {other}")})),
    }
}

fn build_time_report(
    r: &Reader,
    config: &CustomReportConfig,
    filters: &serde_json::Value,
) -> Result<serde_json::Value> {
    let columns = rules::string_list(config.builder_config.get("columns"));
    let groupings = rules::string_list(config.builder_config.get("groupings"));
    let mut where_parts = vec!["te.end_time IS NOT NULL".to_owned()];
    let mut values: Vec<Sql> = Vec::new();
    if let Some(start) = filters.get("start_date").and_then(|v| v.as_str()) {
        if start.len() == 10 {
            where_parts.push("te.work_date >= ?".to_owned());
        } else {
            where_parts.push("te.start_time >= ?".to_owned());
        }
        values.push(Sql::Text(start.to_owned()));
    }
    if let Some(end) = filters.get("end_date").and_then(|v| v.as_str()) {
        if end.len() == 10 {
            where_parts.push("te.work_date <= ?".to_owned());
        } else {
            where_parts.push("te.start_time <= ?".to_owned());
        }
        values.push(Sql::Text(end.to_owned()));
    }
    if let Some(uid) = rules::id_filter(filters.get("user_id")) {
        where_parts.push("te.user_id = ?".to_owned());
        values.push(Sql::Integer(uid));
    }
    if let Some(pid) = rules::id_filter(filters.get("project_id")) {
        where_parts.push("te.project_id = ?".to_owned());
        values.push(Sql::Integer(pid));
    }
    let sql = format!(
        "SELECT te.id, te.user_id, te.project_id, te.task_id, te.work_date, te.start_time, te.end_time,
                coalesce(te.duration_seconds, 0), te.notes, te.tags, te.billable, te.paid,
                p.name, coalesce(nullif(trim(u.full_name), ''), u.username)
         FROM time_entries te
         LEFT JOIN projects p ON p.id = te.project_id
         LEFT JOIN users u ON u.id = te.user_id
         WHERE {} ORDER BY te.start_time DESC, te.id DESC LIMIT ?",
        where_parts.join(" AND ")
    );
    values.push(Sql::Integer(rules::REPORT_QUERY_LIMIT));
    let mut q = r.prepare(&sql)?;
    let entries: Vec<rules::TimeRow> = q
        .query_map(params_from_iter(values.iter()), |x| {
            Ok(rules::TimeRow {
                id: x.get(0)?,
                user_id: x.get(1)?,
                project_id: x.get(2)?,
                task_id: x.get(3)?,
                work_date: x.get(4)?,
                start_time: x.get(5)?,
                end_time: x.get(6)?,
                duration_seconds: x.get(7)?,
                notes: x.get(8)?,
                tags: x.get(9)?,
                billable: x.get(10)?,
                paid: x.get(11)?,
                project_name: x.get(12)?,
                user_name: x.get(13)?,
            })
        })?
        .collect::<twb_core::rusqlite::Result<Vec<_>>>()?;
    let grouped = rules::apply_groupings(&entries, &groupings);
    let formatted = rules::format_columns(&grouped, &columns);
    let summary = rules::calculate_summary(&entries)?;
    Ok(serde_json::json!({
        "data": formatted,
        "summary": summary,
        "columns": columns,
        "groupings": groupings,
    }))
}

fn build_project_report(
    r: &Reader,
    _config: &CustomReportConfig,
    filters: &serde_json::Value,
) -> Result<serde_json::Value> {
    let mut where_parts = vec!["p.status = 'active'".to_owned()];
    let mut values: Vec<Sql> = Vec::new();
    if let Some(cid) = rules::id_filter(filters.get("client_id")) {
        where_parts.push("p.client_id = ?".to_owned());
        values.push(Sql::Integer(cid));
    }
    let sql = format!(
        "SELECT p.id, p.name, p.code, p.client_id, p.description, p.billable, p.is_fixed_fee,
                p.hourly_rate, p.billing_ref, p.status, p.estimated_hours, p.budget_amount,
                p.budget_threshold_percent, p.created_at, p.updated_at, p.last_used_at,
                c.name, p.custom_fields, p.archived_at, p.archived_reason, p.color
         FROM projects p LEFT JOIN clients c ON c.id = p.client_id
         WHERE {} ORDER BY p.name LIMIT ?",
        where_parts.join(" AND ")
    );
    values.push(Sql::Integer(rules::REPORT_QUERY_LIMIT));
    let mut q = r.prepare(&sql)?;
    let rows = q
        .query_map(params_from_iter(values.iter()), |x| {
            let id: i64 = x.get(0)?;
            let name: String = x.get(1)?;
            let code: Option<String> = x.get(2)?;
            let billable: bool = x.get(5)?;
            let is_fixed_fee: bool = x.get(6)?;
            let status: String = x.get(9)?;
            let fields = parse_fields(x.get(17)?);
            Ok(serde_json::json!({
                "id": id,
                "name": name,
                "code": code,
                "code_display": code.clone().unwrap_or_else(|| name.clone()),
                "client_id": x.get::<_, i64>(3)?,
                "client": x.get::<_, Option<String>>(16)?,
                "description": x.get::<_, Option<String>>(4)?,
                "billable": billable,
                "is_fixed_fee": is_fixed_fee,
                "hourly_rate": x.get::<_, Option<Dec4>>(7)?,
                "billing_ref": x.get::<_, Option<String>>(8)?,
                "status": status,
                "estimated_hours": x.get::<_, Option<Dec4>>(10)?,
                "budget_amount": x.get::<_, Option<Dec4>>(11)?,
                "budget_threshold_percent": x.get::<_, i64>(12)?,
                "created_at": x.get::<_, Instant>(13)?,
                "updated_at": x.get::<_, Instant>(14)?,
                "last_used_at": x.get::<_, Option<Instant>>(15)?,
                "custom_fields": fields.unwrap_or_else(|| serde_json::json!({})),
                "is_archived": status == "archived",
                "archived_at": x.get::<_, Option<Instant>>(18)?,
                "archived_reason": x.get::<_, Option<String>>(19)?,
                "color": x.get::<_, Option<String>>(20)?,
                "_billable_flag": billable,
            }))
        })?
        .collect::<twb_core::rusqlite::Result<Vec<_>>>()?;
    let count = rows.len();
    let mut data = Vec::with_capacity(count);
    for mut row in rows {
        if let Some(obj) = row.as_object_mut() {
            obj.remove("_billable_flag");
        }
        data.push(row);
    }
    Ok(serde_json::json!({"data": data, "summary": {"total_projects": count}}))
}

fn build_invoice_report(
    r: &Reader,
    _config: &CustomReportConfig,
    filters: &serde_json::Value,
) -> Result<serde_json::Value> {
    let mut where_parts = vec!["1=1".to_owned()];
    let mut values: Vec<Sql> = Vec::new();
    if let Some(start) = filters.get("start_date").and_then(|v| v.as_str()) {
        where_parts.push("i.issue_date >= ?".to_owned());
        values.push(Sql::Text(start.to_owned()));
    }
    if let Some(end) = filters.get("end_date").and_then(|v| v.as_str()) {
        where_parts.push("i.issue_date <= ?".to_owned());
        values.push(Sql::Text(end.to_owned()));
    }
    let sql = format!(
        "SELECT i.id, i.invoice_number, i.project_id, i.client_name, i.client_id, i.issue_date,
                i.due_date, i.status, i.subtotal, i.tax_rate, i.tax_amount, i.total_amount,
                i.currency_code, i.notes, i.terms, i.created_by, i.created_at, i.updated_at,
                i.amount_paid, i.payment_status, c.name
         FROM invoices i LEFT JOIN clients c ON c.id = i.client_id
         WHERE {} ORDER BY i.issue_date DESC, i.id DESC LIMIT ?",
        where_parts.join(" AND ")
    );
    values.push(Sql::Integer(rules::REPORT_QUERY_LIMIT));
    let mut q = r.prepare(&sql)?;
    let rows = q
        .query_map(params_from_iter(values.iter()), |x| {
            let total: Dec4 = x.get(11)?;
            let payment_status: String = x.get(19)?;
            let client_name: Option<String> = x.get(20)?;
            Ok(serde_json::json!({
                "id": x.get::<_, i64>(0)?,
                "invoice_number": x.get::<_, String>(1)?,
                "project_id": x.get::<_, Option<i64>>(2)?,
                "client_name": client_name.unwrap_or(x.get::<_, String>(3)?),
                "client_id": x.get::<_, i64>(4)?,
                "issue_date": x.get::<_, Option<String>>(5)?,
                "due_date": x.get::<_, Option<String>>(6)?,
                "status": x.get::<_, String>(7)?,
                "subtotal": x.get::<_, Dec4>(8)?,
                "tax_rate": x.get::<_, Dec4>(9)?,
                "tax_amount": x.get::<_, Dec4>(10)?,
                "total_amount": total,
                "currency_code": x.get::<_, String>(12)?,
                "notes": x.get::<_, Option<String>>(13)?,
                "terms": x.get::<_, Option<String>>(14)?,
                "created_by": x.get::<_, i64>(15)?,
                "created_at": x.get::<_, Instant>(16)?,
                "updated_at": x.get::<_, Instant>(17)?,
                "amount_paid": x.get::<_, Option<Dec4>>(18)?,
                "payment_status": payment_status,
                "is_paid": payment_status == "fully_paid",
            }))
        })?
        .collect::<twb_core::rusqlite::Result<Vec<_>>>()?;
    let mut total = Dec4::ZERO;
    for row in &rows {
        if let Some(v) = row.get("total_amount")
            && let Ok(amount) = serde_json::from_value::<Dec4>(v.clone())
        {
            total = total.add(amount)?;
        }
    }
    let count = rows.len();
    Ok(serde_json::json!({
        "data": rows,
        "summary": {"total_invoices": count, "total_amount": total},
    }))
}

fn build_expense_report(
    r: &Reader,
    _config: &CustomReportConfig,
    filters: &serde_json::Value,
) -> Result<serde_json::Value> {
    let mut where_parts = vec!["1=1".to_owned()];
    let mut values: Vec<Sql> = Vec::new();
    if let Some(start) = filters.get("start_date").and_then(|v| v.as_str()) {
        where_parts.push("e.expense_date >= ?".to_owned());
        values.push(Sql::Text(start.to_owned()));
    }
    if let Some(end) = filters.get("end_date").and_then(|v| v.as_str()) {
        where_parts.push("e.expense_date <= ?".to_owned());
        values.push(Sql::Text(end.to_owned()));
    }
    // The old expense row carried the fields of Expense.to_dict.
    let sql = format!(
        "SELECT e.id, e.user_id, e.project_id, e.client_id, e.title, e.description, e.category,
                e.amount, e.currency_code, e.tax_amount, e.tax_rate, e.payment_method, e.payment_date,
                e.status, e.approved_by, e.approved_at, e.rejection_reason, e.billable, e.reimbursable,
                e.invoiced, e.invoice_id, e.reimbursed, e.reimbursed_at, e.expense_date, e.receipt_path,
                e.receipt_number, e.vendor, e.notes, e.tags, e.created_at, e.updated_at,
                coalesce(nullif(trim(u.full_name), ''), u.username)
         FROM expenses e LEFT JOIN users u ON u.id = e.user_id
         WHERE {} ORDER BY e.expense_date DESC, e.id DESC LIMIT ?",
        where_parts.join(" AND ")
    );
    values.push(Sql::Integer(rules::REPORT_QUERY_LIMIT));
    let mut q = r.prepare(&sql)?;
    let rows = q
        .query_map(params_from_iter(values.iter()), |x| {
            let amount: Dec4 = x.get(7)?;
            let tax: Option<Dec4> = x.get(9)?;
            let total = amount.add(tax.unwrap_or(Dec4::ZERO)).unwrap_or(amount);
            let tags: Option<String> = x.get(28)?;
            Ok(serde_json::json!({
                "id": x.get::<_, i64>(0)?,
                "user_id": x.get::<_, i64>(1)?,
                "project_id": x.get::<_, Option<i64>>(2)?,
                "client_id": x.get::<_, Option<i64>>(3)?,
                "title": x.get::<_, String>(4)?,
                "description": x.get::<_, Option<String>>(5)?,
                "category": x.get::<_, String>(6)?,
                "amount": amount,
                "currency_code": x.get::<_, String>(8)?,
                "tax_amount": tax.unwrap_or(Dec4::ZERO),
                "tax_rate": x.get::<_, Option<Dec4>>(10)?.unwrap_or(Dec4::ZERO),
                "total_amount": total,
                "payment_method": x.get::<_, Option<String>>(11)?,
                "payment_date": x.get::<_, Option<String>>(12)?,
                "status": x.get::<_, String>(13)?,
                "approved_by": x.get::<_, Option<i64>>(14)?,
                "approved_at": x.get::<_, Option<String>>(15)?,
                "rejection_reason": x.get::<_, Option<String>>(16)?,
                "billable": x.get::<_, bool>(17)?,
                "reimbursable": x.get::<_, bool>(18)?,
                "invoiced": x.get::<_, bool>(19)?,
                "invoice_id": x.get::<_, Option<i64>>(20)?,
                "reimbursed": x.get::<_, bool>(21)?,
                "reimbursed_at": x.get::<_, Option<String>>(22)?,
                "expense_date": x.get::<_, Option<String>>(23)?,
                "receipt_path": x.get::<_, Option<String>>(24)?,
                "receipt_number": x.get::<_, Option<String>>(25)?,
                "vendor": x.get::<_, Option<String>>(26)?,
                "notes": x.get::<_, Option<String>>(27)?,
                "tags": tags.map(|t| t.split(',').map(|s| s.trim().to_owned()).filter(|s| !s.is_empty()).collect::<Vec<_>>()).unwrap_or_default(),
                "created_at": x.get::<_, Instant>(29)?,
                "updated_at": x.get::<_, Instant>(30)?,
                "user": x.get::<_, Option<String>>(31)?,
            }))
        })?
        .collect::<twb_core::rusqlite::Result<Vec<_>>>()?;
    let mut total = Dec4::ZERO;
    for row in &rows {
        if let Some(v) = row.get("total_amount")
            && let Ok(amount) = serde_json::from_value::<Dec4>(v.clone())
        {
            total = total.add(amount)?;
        }
    }
    let count = rows.len();
    Ok(serde_json::json!({
        "data": rows,
        "summary": {"total_expenses": count, "total_amount": total},
    }))
}

/// The saved view behind a share link and the person who made the link, loaded fresh for this
/// look so that the report obeys that person's rights now.
pub fn link_viewer(r: &Reader, link: &SharedLink) -> Result<User> {
    let user =
        User::load(r, link.created_by_id)?.ok_or_else(|| Error::not_found("Link not found"))?;
    Ok(user)
}

/// Run a link's snapshot with the rights of the person who made it (old `execute_report_with_snapshot`).
pub fn execute_link_report(r: &Reader, link: &SharedLink) -> Result<ReportData> {
    let config = link.get_config();
    let user = link_viewer(r, link)?;
    report_data(r, &user, &config)
}
