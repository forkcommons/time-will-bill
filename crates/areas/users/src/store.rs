//! Reading and writing the tables of people: `users`, `roles`, `permissions`, `role_permissions`,
//! `user_roles`, `deleted_usernames`, `user_recovery_codes`, `oauth_applications`,
//! `oauth_access_tokens`, `user_smart_notification_dismissals`.

use std::collections::BTreeSet;

use serde::Serialize;
use serde_json::{Value, json};
use ts_rs::TS;
use twb_core::rusqlite::{OptionalExtension, Row, params};
use twb_core::table::{Column, ExportFormat, Table};
use twb_core::{
    Audience, Change, Date, Dec4, Error, Filter, Instant, ListQuery, ListSpec, Page, Reader,
    Result, Tx, User, auth, list, modules,
};

use crate::rules;
use crate::totp;

pub fn sql_err(e: Error) -> twb_core::rusqlite::Error {
    twb_core::rusqlite::Error::ToSqlConversionFailure(Box::new(e))
}

// ---------------------------------------------------------------- rows as the screens get them

#[derive(Debug, Clone, Serialize, TS)]
pub struct PermissionRow {
    pub id: i64,
    pub name: String,
    pub description: Option<String>,
    pub category: String,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct RoleBrief {
    pub id: i64,
    pub name: String,
    pub is_system_role: bool,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct RoleRow {
    pub id: i64,
    pub name: String,
    pub description: Option<String>,
    pub is_system_role: bool,
    pub hidden_module_ids: Vec<String>,
    pub permission_count: i64,
    pub user_count: i64,
    pub permissions: Vec<PermissionRow>,
    pub created_at: Instant,
    pub updated_at: Instant,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct UserRow {
    pub id: i64,
    pub username: String,
    pub full_name: Option<String>,
    pub email: Option<String>,
    /// The old role column ("admin" or "user" or the primary role name).
    pub role: String,
    pub roles: Vec<RoleBrief>,
    pub is_admin: bool,
    pub is_super_admin: bool,
    pub is_active: bool,
    pub anonymized_at: Option<Instant>,
    pub client_portal_enabled: bool,
    pub client_id: Option<i64>,
    pub portal_only: bool,
    pub created_at: Instant,
    pub last_login: Option<Instant>,
    pub last_seen_at: Option<Instant>,
    pub total_hours: Dec4,
    pub status: String,
    pub avatar_url: Option<String>,
    /// The current cost per hour. Hidden without `see_costs`.
    pub cost_rate: Option<Dec4>,
    pub password_change_required: bool,
    pub two_factor_enabled: bool,
    pub auth_provider: String,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct UserStats {
    pub total_users: i64,
    pub active_users: i64,
    pub admin_users: i64,
    pub total_hours: Dec4,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct CostRateRow {
    pub id: i64,
    pub cost_rate: Dec4,
    pub start_date: Option<Date>,
    pub created_at: Instant,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct UserDetail {
    pub user: UserRow,
    pub assigned_client_ids: Vec<i64>,
    pub cost_rates: Vec<CostRateRow>,
    pub has_password: bool,
    pub slack_user_id: Option<String>,
    pub notification_remind_to_log: bool,
    pub reminder_to_log_time: Option<String>,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct ClientOption {
    pub id: i64,
    pub name: String,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct UserChoice {
    pub id: i64,
    pub username: String,
    pub name: String,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct ProfileView {
    pub id: i64,
    pub username: String,
    pub full_name: Option<String>,
    pub email: Option<String>,
    pub role: String,
    pub roles: Vec<RoleBrief>,
    pub primary_role_name: String,
    pub is_admin: bool,
    pub is_super_admin: bool,
    pub created_at: Instant,
    pub last_login: Option<Instant>,
    pub last_seen_at: Option<Instant>,
    pub avatar_url: Option<String>,
    pub status: String,
    pub total_hours: Dec4,
    pub has_password: bool,
    pub auth_provider: String,
    pub password_change_required: bool,
    pub two_factor_enabled: bool,
    pub standard_hours_per_day: Dec4,
    pub overtime_include_weekends: bool,
    pub timezone: Option<String>,
    pub resolved_timezone: String,
    pub date_format: Option<String>,
    pub time_format: Option<String>,
    pub week_start_day: i64,
    pub preferred_language: Option<String>,
    pub theme_preference: Option<String>,
    pub slack_user_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct ProfileSettings {
    pub username: String,
    pub full_name: Option<String>,
    pub email: Option<String>,
    pub slack_user_id: Option<String>,
    pub preferred_language: Option<String>,
    pub theme_preference: Option<String>,
    pub expand_time_entry_details: bool,
    pub email_notifications: bool,
    pub notification_overdue_invoices: bool,
    pub notification_task_assigned: bool,
    pub notification_task_comments: bool,
    pub notification_weekly_summary: bool,
    pub notification_remind_to_log: bool,
    pub reminder_to_log_time: Option<String>,
    pub notification_missed_clock_in: bool,
    pub smart_notifications_enabled: bool,
    pub smart_notify_no_tracking: bool,
    pub smart_notify_long_timer: bool,
    pub smart_notify_daily_summary: bool,
    pub smart_notify_browser: bool,
    pub smart_notify_break_reminder: bool,
    pub smart_notify_break_interval_minutes: i64,
    pub smart_notify_end_of_day: bool,
    pub smart_notify_end_of_day_time: Option<String>,
    pub smart_notify_missed_clock_in: bool,
    pub smart_notify_missed_clock_in_at: Option<String>,
    pub smart_notify_no_tracking_after: Option<String>,
    pub smart_notify_summary_at: Option<String>,
    pub timezone: Option<String>,
    pub timezone_source: String,
    pub date_format: Option<String>,
    pub time_format: Option<String>,
    pub week_start_day: i64,
    pub calendar_default_view: Option<String>,
    pub time_rounding_enabled: bool,
    pub time_rounding_minutes: i64,
    pub time_rounding_method: String,
    pub time_rounding_minimum_minutes: i64,
    pub pomodoro_length: i64,
    pub pomodoro_short_break: i64,
    pub pomodoro_long_break: i64,
    pub pomodoro_long_break_interval: i64,
    pub standard_hours_per_day: Dec4,
    pub standard_hours_per_week: Option<Dec4>,
    pub overtime_calculation_mode: String,
    pub overtime_include_weekends: bool,
    pub daily_hour_limit_override: Option<Dec4>,
    pub weekly_hour_limit_override: Option<Dec4>,
    pub has_other_employers: bool,
    pub other_employers_note: Option<String>,
    pub other_employers_declared_at: Option<Instant>,
    /// Personal attendance compliance overrides (empty: the office setting).
    pub compliance_jurisdiction_preset: Option<String>,
    pub compliance_standard_daily_hours: Option<Dec4>,
    pub compliance_standard_weekly_hours: Option<Dec4>,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct TwoFactorStatus {
    pub enabled: bool,
    pub confirmed_at: Option<Instant>,
    /// Shown only while the second step is not enabled yet.
    pub secret: Option<String>,
    pub provisioning_uri: Option<String>,
    pub recovery_codes_remaining: i64,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct SeeAs {
    pub user_id: i64,
    pub username: String,
    pub full_name: Option<String>,
    pub role: String,
    pub roles: Vec<RoleBrief>,
    pub permissions: Vec<String>,
    pub modules: Vec<String>,
    pub module_names: Vec<String>,
    pub see_prices: bool,
    pub see_costs: bool,
    pub is_admin: bool,
    pub is_super_admin: bool,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct UserPermissionsView {
    pub user_id: i64,
    pub username: String,
    pub roles: Vec<RoleBrief>,
    pub permissions: Vec<PermissionRow>,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct RolePermissionsView {
    pub role_id: i64,
    pub name: String,
    pub description: Option<String>,
    pub is_system_role: bool,
    pub permissions: Vec<PermissionRow>,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct RoleDetailView {
    #[serde(flatten)]
    pub role: RoleRow,
    pub users: Vec<RoleUser>,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct RoleUser {
    pub id: i64,
    pub username: String,
    pub full_name: Option<String>,
    pub is_active: bool,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct RoleStats {
    pub total_roles: i64,
    pub system_roles: i64,
    pub custom_roles: i64,
    pub assigned_users: i64,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct RoleOption {
    pub id: i64,
    pub name: String,
    pub description: Option<String>,
    pub is_system_role: bool,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct ModuleOption {
    pub id: String,
    pub name: String,
    pub description: String,
    pub category: String,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct ManageRolesView {
    pub user_id: i64,
    pub username: String,
    pub roles: Vec<RoleRow>,
    pub assigned: Vec<i64>,
    pub permissions: Vec<PermissionRow>,
}

// ---------------------------------------------------------------- permissions and roles

pub fn permission_rows(r: &Reader) -> Result<Vec<PermissionRow>> {
    let mut q = r.prepare(
        "SELECT id, name, description, category FROM permissions ORDER BY category, name",
    )?;
    let rows = q.query_map([], |x| {
        Ok(PermissionRow {
            id: x.get(0)?,
            name: x.get(1)?,
            description: x.get(2)?,
            category: x.get(3)?,
        })
    })?;
    Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
}

fn role_permissions(r: &Reader, role_id: i64) -> Result<Vec<PermissionRow>> {
    let mut q = r.prepare(
        "SELECT p.id, p.name, p.description, p.category FROM role_permissions rp
         JOIN permissions p ON p.id = rp.permission_id WHERE rp.role_id = ?1 ORDER BY p.category, p.name",
    )?;
    let rows = q.query_map([role_id], |x| {
        Ok(PermissionRow {
            id: x.get(0)?,
            name: x.get(1)?,
            description: x.get(2)?,
            category: x.get(3)?,
        })
    })?;
    Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
}

fn hidden_of(text: Option<String>) -> Vec<String> {
    text.and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default()
}

pub fn role_rows(r: &Reader) -> Result<Vec<RoleRow>> {
    let mut q = r.prepare(
        "SELECT id, name, description, is_system_role, hidden_module_ids, created_at, updated_at FROM roles ORDER BY name",
    )?;
    let base = q
        .query_map([], |x| {
            Ok((
                x.get::<_, i64>(0)?,
                x.get::<_, String>(1)?,
                x.get::<_, Option<String>>(2)?,
                x.get::<_, bool>(3)?,
                x.get::<_, Option<String>>(4)?,
                x.get::<_, Instant>(5)?,
                x.get::<_, Instant>(6)?,
            ))
        })?
        .collect::<twb_core::rusqlite::Result<Vec<_>>>()?;
    drop(q);
    let mut out = Vec::with_capacity(base.len());
    for (id, name, description, is_system_role, hidden, created_at, updated_at) in base {
        let permissions = role_permissions(r, id)?;
        let user_count: i64 = r.query_row(
            "SELECT count(*) FROM user_roles WHERE role_id = ?1",
            [id],
            |x| x.get(0),
        )?;
        out.push(RoleRow {
            id,
            name,
            description,
            is_system_role,
            hidden_module_ids: hidden_of(hidden),
            permission_count: permissions.len() as i64,
            user_count,
            permissions,
            created_at,
            updated_at,
        });
    }
    Ok(out)
}

pub fn find_role(r: &Reader, id: i64) -> Result<Option<RoleRow>> {
    Ok(role_rows(r)?.into_iter().find(|x| x.id == id))
}

pub fn get_role(r: &Reader, id: i64) -> Result<RoleRow> {
    find_role(r, id)?.ok_or_else(|| Error::not_found("Role not found"))
}

pub fn page_roles(r: &Reader, user: &User, query: &ListQuery) -> Result<Page<RoleRow>> {
    const SPEC: ListSpec = ListSpec {
        select: "r.id, r.name, r.description, r.is_system_role, r.hidden_module_ids, r.created_at, r.updated_at",
        from: "roles r",
        sort: &[
            ("name", "r.name"),
            ("description", "r.description"),
            ("is_system_role", "r.is_system_role"),
            ("created_at", "r.created_at"),
        ],
        default_sort: "name",
        search: &["r.name", "r.description"],
        ..ListSpec::DEFAULT
    };
    list(r, user, &SPEC, query, Filter::new(), |row| {
        let id: i64 = row.get(0)?;
        let name: String = row.get(1)?;
        let description: Option<String> = row.get(2)?;
        let is_system_role: bool = row.get(3)?;
        let hidden: Option<String> = row.get(4)?;
        let created_at: Instant = row.get(5)?;
        let updated_at: Instant = row.get(6)?;
        let permissions = role_permissions(r, id).map_err(sql_err)?;
        let user_count: i64 = r.query_row(
            "SELECT count(*) FROM user_roles WHERE role_id = ?1",
            [id],
            |x| x.get(0),
        )?;
        Ok(RoleRow {
            id,
            name,
            description,
            is_system_role,
            hidden_module_ids: hidden_of(hidden),
            permission_count: permissions.len() as i64,
            user_count,
            permissions,
            created_at,
            updated_at,
        })
    })
}

pub fn role_stats(r: &Reader) -> Result<RoleStats> {
    let (total, system): (i64, i64) = r.query_row(
        "SELECT count(*), coalesce(sum(is_system_role), 0) FROM roles",
        [],
        |x| Ok((x.get(0)?, x.get(1)?)),
    )?;
    let assigned_users: i64 = r.query_row("SELECT count(*) FROM user_roles", [], |x| x.get(0))?;
    Ok(RoleStats {
        total_roles: total,
        system_roles: system,
        custom_roles: total - system,
        assigned_users,
    })
}

/// The roles that the actor may give to somebody, for the pickers of the user screens.
pub fn role_options(r: &Reader, actor: &User) -> Result<Vec<RoleOption>> {
    let assignable = rules::assignable_role_names(
        actor,
        &role_rows(r)?
            .into_iter()
            .map(|x| x.name)
            .collect::<Vec<_>>(),
    );
    let mut q =
        r.prepare("SELECT id, name, description, is_system_role FROM roles ORDER BY name")?;
    let rows = q.query_map([], |x| {
        Ok((
            x.get::<_, i64>(0)?,
            x.get::<_, String>(1)?,
            x.get::<_, Option<String>>(2)?,
            x.get::<_, bool>(3)?,
        ))
    })?;
    let mut out = Vec::new();
    for row in rows {
        let (id, name, description, is_system_role) = row?;
        if assignable.contains(&name) {
            out.push(RoleOption {
                id,
                name,
                description,
                is_system_role,
            });
        }
    }
    Ok(out)
}

pub fn module_options() -> Vec<ModuleOption> {
    modules::MODULES
        .iter()
        .filter(|m| m.category != "core")
        .map(|m| ModuleOption {
            id: m.id.to_owned(),
            name: m.name.to_owned(),
            description: m.description.to_owned(),
            category: m.category.to_owned(),
        })
        .collect()
}

pub fn role_detail(r: &Reader, id: i64) -> Result<RoleDetailView> {
    let role = get_role(r, id)?;
    let mut q = r.prepare(
        "SELECT u.id, u.username, u.full_name, u.is_active FROM user_roles ur
         JOIN users u ON u.id = ur.user_id WHERE ur.role_id = ?1 ORDER BY u.username",
    )?;
    let users = q
        .query_map([id], |x| {
            Ok(RoleUser {
                id: x.get(0)?,
                username: x.get(1)?,
                full_name: x.get(2)?,
                is_active: x.get(3)?,
            })
        })?
        .collect::<twb_core::rusqlite::Result<_>>()?;
    Ok(RoleDetailView { role, users })
}

pub fn role_permissions_view(r: &Reader, id: i64) -> Result<RolePermissionsView> {
    let role = get_role(r, id)?;
    Ok(RolePermissionsView {
        role_id: role.id,
        name: role.name,
        description: role.description,
        is_system_role: role.is_system_role,
        permissions: role.permissions,
    })
}

/// Resolves permission names or ids from a form; unknown ones are an error on the field.
fn resolve_permission_ids(r: &Reader, values: &[Value]) -> Result<Vec<i64>> {
    let all = permission_rows(r)?;
    let mut out: Vec<i64> = Vec::new();
    for value in values {
        let id = match value {
            Value::Number(n) => n
                .as_i64()
                .filter(|id| all.iter().any(|p| p.id == *id))
                .ok_or_else(|| Error::field("permissions", "There is no such permission."))?,
            Value::String(s) => {
                let text = s.trim();
                if let Some(p) = all.iter().find(|p| p.name == text) {
                    p.id
                } else if let Ok(id) = text.parse::<i64>() {
                    all.iter()
                        .find(|p| p.id == id)
                        .map(|p| p.id)
                        .ok_or_else(|| {
                            Error::field("permissions", "There is no such permission.")
                        })?
                } else {
                    return Err(Error::field(
                        "permissions",
                        format!("There is no permission {text}."),
                    ));
                }
            }
            _ => return Err(Error::field("permissions", "This is not a permission.")),
        };
        if !out.contains(&id) {
            out.push(id);
        }
    }
    Ok(out)
}

fn module_list(values: &[String]) -> Vec<String> {
    rules::sanitize_hidden_modules(values)
}

fn hidden_json(ids: &[String]) -> String {
    serde_json::to_string(ids).unwrap_or_else(|_| "[]".to_owned())
}

pub struct RoleChange {
    pub name: Option<String>,
    pub description: Option<Option<String>>,
    pub permissions: Option<Vec<Value>>,
    pub hidden_modules: Option<Vec<String>>,
}

pub fn create_role(tx: &Tx, input: RoleChange) -> Result<RoleRow> {
    let name = input.name.unwrap_or_default().trim().to_owned();
    if name.is_empty() {
        return Err(Error::field("name", "Role name is required"));
    }
    let taken: bool = tx.query_row(
        "SELECT EXISTS (SELECT 1 FROM roles WHERE name = ?1)",
        [&name],
        |x| x.get(0),
    )?;
    if taken {
        return Err(Error::field("name", "A role with this name already exists"));
    }
    let description = input
        .description
        .flatten()
        .and_then(|t| rules::clean_option(&t));
    let hidden = module_list(&input.hidden_modules.unwrap_or_default());
    let now = tx.now();
    tx.execute(
        "INSERT INTO roles (name, description, is_system_role, hidden_module_ids, created_at, updated_at)
         VALUES (?1, ?2, 0, ?3, ?4, ?4)",
        params![&name, description, hidden_json(&hidden), now],
    )?;
    let id = tx.last_insert_rowid();
    for perm_id in resolve_permission_ids(tx, &input.permissions.unwrap_or_default())? {
        tx.execute(
            "INSERT OR IGNORE INTO role_permissions (role_id, permission_id, created_at) VALUES (?1, ?2, ?3)",
            params![id, perm_id, now],
        )?;
    }
    let role = get_role(tx, id)?;
    tx.log(Change::created("role", id, &role.name).after(&role))?;
    Ok(role)
}

pub fn update_role(tx: &Tx, id: i64, input: RoleChange) -> Result<RoleRow> {
    let old = get_role(tx, id)?;
    let name = match input.name {
        Some(n) => n.trim().to_owned(),
        None => old.name.clone(),
    };
    if name.is_empty() {
        return Err(Error::field("name", "Role name is required"));
    }
    if old.is_system_role && name != old.name {
        return Err(Error::field("name", "System role names cannot be changed"));
    }
    let taken: Option<i64> = tx
        .query_row("SELECT id FROM roles WHERE name = ?1", [&name], |x| {
            x.get(0)
        })
        .optional()?;
    if taken.is_some_and(|other| other != id) {
        return Err(Error::field("name", "A role with this name already exists"));
    }
    let description = match input.description {
        Some(d) => d.and_then(|t| rules::clean_option(&t)),
        None => old.description.clone(),
    };
    let hidden = match input.hidden_modules {
        Some(m) => module_list(&m),
        None => old.hidden_module_ids.clone(),
    };
    tx.execute(
        "UPDATE roles SET name = ?1, description = ?2, hidden_module_ids = ?3, updated_at = ?4 WHERE id = ?5",
        params![&name, description, hidden_json(&hidden), tx.now(), id],
    )?;
    if let Some(perms) = input.permissions {
        tx.execute("DELETE FROM role_permissions WHERE role_id = ?1", [id])?;
        let now = tx.now();
        for perm_id in resolve_permission_ids(tx, &perms)? {
            tx.execute(
                "INSERT OR IGNORE INTO role_permissions (role_id, permission_id, created_at) VALUES (?1, ?2, ?3)",
                params![id, perm_id, now],
            )?;
        }
    }
    let role = get_role(tx, id)?;
    tx.log(
        Change::updated("role", id, &role.name)
            .before(&old)
            .after(&role),
    )?;
    Ok(role)
}

pub fn delete_role(tx: &Tx, id: i64) -> Result<()> {
    let old = get_role(tx, id)?;
    if old.is_system_role {
        return Err(Error::conflict("System roles cannot be deleted"));
    }
    let users: i64 = tx.query_row(
        "SELECT count(*) FROM user_roles WHERE role_id = ?1",
        [id],
        |x| x.get(0),
    )?;
    if users > 0 {
        return Err(Error::conflict(
            "Cannot delete role that is assigned to users. Please reassign users first.",
        ));
    }
    tx.execute("DELETE FROM role_permissions WHERE role_id = ?1", [id])?;
    tx.execute("DELETE FROM roles WHERE id = ?1", [id])?;
    tx.log(Change::deleted("role", id, &old.name).before(&old))
}

/// The effective permissions of a person through their roles (or the legacy role column).
pub fn effective_permissions(r: &Reader, user_id: i64) -> Result<Vec<PermissionRow>> {
    let Some(user) = User::load(r, user_id)? else {
        return Err(Error::not_found("User not found"));
    };
    let all = permission_rows(r)?;
    Ok(all
        .into_iter()
        .filter(|p| user.permissions.contains(&p.name))
        .collect())
}

fn role_briefs(r: &Reader, user_id: i64) -> Result<Vec<RoleBrief>> {
    let mut q = r.prepare(
        "SELECT r.id, r.name, r.is_system_role FROM user_roles ur JOIN roles r ON r.id = ur.role_id
         WHERE ur.user_id = ?1 ORDER BY ur.assigned_at, r.id",
    )?;
    let rows = q.query_map([user_id], |x| {
        Ok(RoleBrief {
            id: x.get(0)?,
            name: x.get(1)?,
            is_system_role: x.get(2)?,
        })
    })?;
    Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
}

pub fn user_permissions_view(r: &Reader, user_id: i64) -> Result<UserPermissionsView> {
    let Some(user) = User::load(r, user_id)? else {
        return Err(Error::not_found("User not found"));
    };
    Ok(UserPermissionsView {
        user_id: user.id,
        username: user.username.clone(),
        roles: role_briefs(r, user_id)?,
        permissions: effective_permissions(r, user_id)?,
    })
}

// ---------------------------------------------------------------- people

const USER_SELECT: &str = "u.id, u.username, u.full_name, u.email, u.role, u.is_active, u.anonymized_at, \
    u.client_portal_enabled, u.client_id, u.portal_only, u.created_at, u.last_login, u.last_seen_at, \
    u.avatar_filename, u.password_change_required, u.two_factor_enabled, u.auth_provider, \
    (SELECT coalesce(sum(t.duration_seconds), 0) FROM time_entries t WHERE t.user_id = u.id AND t.end_time IS NOT NULL), \
    (SELECT ur.cost_rate FROM user_cost_rates ur WHERE ur.user_id = u.id ORDER BY ur.start_date IS NULL, ur.start_date DESC LIMIT 1)";

const COST_SQL: &str = "(SELECT ur.cost_rate FROM user_cost_rates ur WHERE ur.user_id = u.id ORDER BY ur.start_date IS NULL, ur.start_date DESC LIMIT 1)";
const HOURS_SQL: &str = "(SELECT coalesce(sum(t.duration_seconds), 0) FROM time_entries t WHERE t.user_id = u.id AND t.end_time IS NOT NULL)";

fn avatar_url(stored: Option<&str>) -> Option<String> {
    stored
        .filter(|s| !s.is_empty())
        .map(|s| format!("/api/v1/avatars/{}", s.rsplit('/').next().unwrap_or(s)))
}

fn row_to_user(r: &Reader, row: &Row, now: Instant) -> twb_core::rusqlite::Result<UserRow> {
    let id: i64 = row.get(0)?;
    let username: String = row.get(1)?;
    let full_name: Option<String> = row.get(2)?;
    let email: Option<String> = row.get(3)?;
    let role: String = row.get(4)?;
    let is_active: bool = row.get(5)?;
    let anonymized_at: Option<Instant> = row.get(6)?;
    let client_portal_enabled: bool = row.get(7)?;
    let client_id: Option<i64> = row.get(8)?;
    let portal_only: bool = row.get(9)?;
    let created_at: Instant = row.get(10)?;
    let last_login: Option<Instant> = row.get(11)?;
    let last_seen_at: Option<Instant> = row.get(12)?;
    let avatar_filename: Option<String> = row.get(13)?;
    let password_change_required: bool = row.get(14)?;
    let two_factor_enabled: bool = row.get(15)?;
    let auth_provider: String = row.get(16)?;
    let seconds: i64 = row.get(17)?;
    let cost_rate: Option<i64> = row.get(18)?;
    let roles = role_briefs(r, id).map_err(sql_err)?;
    let is_admin = role == "admin"
        || roles
            .iter()
            .any(|x| x.name == "admin" || x.name == "super_admin");
    let is_super_admin = roles.iter().any(|x| x.name == "super_admin");
    let total_hours = Dec4::hours_from_seconds(seconds)
        .and_then(|h| h.round_to(2))
        .map_err(sql_err)?;
    let status = rules::status_of(now, last_seen_at, last_login).to_owned();
    Ok(UserRow {
        id,
        username,
        full_name,
        email,
        role,
        roles,
        is_admin,
        is_super_admin,
        is_active,
        anonymized_at,
        client_portal_enabled,
        client_id,
        portal_only,
        created_at,
        last_login,
        last_seen_at,
        total_hours,
        status,
        avatar_url: avatar_url(avatar_filename.as_deref()),
        cost_rate: cost_rate.map(Dec4::from_raw),
        password_change_required,
        two_factor_enabled,
        auth_provider,
    })
}

pub fn find_user(r: &Reader, id: i64) -> Result<Option<UserRow>> {
    let now = r.now();
    Ok(r.query_row(
        &format!("SELECT {USER_SELECT} FROM users u WHERE u.id = ?1"),
        [id],
        |row| row_to_user(r, row, now),
    )
    .optional()?)
}

pub fn get_user(r: &Reader, id: i64) -> Result<UserRow> {
    find_user(r, id)?.ok_or_else(|| Error::not_found("User not found"))
}

pub struct UserFilter {
    pub active: Option<bool>,
    pub role: Option<String>,
}

pub fn page_users(
    r: &Reader,
    user: &User,
    filter: &UserFilter,
    query: &ListQuery,
) -> Result<Page<UserRow>> {
    const SPEC: ListSpec = ListSpec {
        select: USER_SELECT,
        from: "users u",
        sort: &[
            ("username", "u.username"),
            ("full_name", "u.full_name"),
            ("email", "u.email"),
            ("role", "u.role"),
            ("created_at", "u.created_at"),
            ("last_login", "u.last_login"),
            ("is_active", "u.is_active"),
            ("total_hours", HOURS_SQL),
        ],
        cost_sort: &[("cost_rate", COST_SQL)],
        default_sort: "username",
        search: &["u.username", "u.full_name", "u.email"],
        ..ListSpec::DEFAULT
    };
    let mut f = Filter::new();
    if let Some(active) = filter.active {
        f.bind("u.is_active = ?", if active { 1 } else { 0 });
    }
    if let Some(role) = &filter.role {
        f.bind("u.role = ?", role.clone());
    }
    let now = r.now();
    list(r, user, &SPEC, query, f, |row| row_to_user(r, row, now))
}

pub fn user_stats(r: &Reader) -> Result<UserStats> {
    let (total, active): (i64, i64) = r.query_row(
        "SELECT count(*), coalesce(sum(is_active), 0) FROM users",
        [],
        |x| Ok((x.get(0)?, x.get(1)?)),
    )?;
    let admin_users: i64 = r.query_row(
        "SELECT count(*) FROM users u WHERE u.role = 'admin' OR EXISTS (
             SELECT 1 FROM user_roles ur JOIN roles r ON r.id = ur.role_id
             WHERE ur.user_id = u.id AND r.name IN ('admin', 'super_admin'))",
        [],
        |x| x.get(0),
    )?;
    let seconds: i64 = r.query_row(
        "SELECT coalesce(sum(duration_seconds), 0) FROM time_entries WHERE end_time IS NOT NULL",
        [],
        |x| x.get(0),
    )?;
    Ok(UserStats {
        total_users: total,
        active_users: active,
        admin_users,
        total_hours: Dec4::hours_from_seconds(seconds)?.round_to(2)?,
    })
}

pub fn user_choices(r: &Reader, q: Option<&str>) -> Result<Vec<UserChoice>> {
    let like = format!("%{}%", q.unwrap_or("").trim().to_lowercase());
    let mut stmt = r.prepare(
        "SELECT id, username, coalesce(nullif(trim(full_name), ''), username) FROM users
         WHERE is_active = 1 AND (twb_lower(username) LIKE ?1 OR twb_lower(coalesce(full_name, '')) LIKE ?1)
         ORDER BY username LIMIT 200",
    )?;
    let rows = stmt.query_map([like], |x| {
        Ok(UserChoice {
            id: x.get(0)?,
            username: x.get(1)?,
            name: x.get(2)?,
        })
    })?;
    Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
}

pub fn user_detail(r: &Reader, id: i64) -> Result<UserDetail> {
    let user = get_user(r, id)?;
    let mut q =
        r.prepare("SELECT client_id FROM user_clients WHERE user_id = ?1 ORDER BY client_id")?;
    let assigned_client_ids = q
        .query_map([id], |x| x.get(0))?
        .collect::<twb_core::rusqlite::Result<Vec<i64>>>()?;
    drop(q);
    let mut q = r.prepare(
        "SELECT id, cost_rate, start_date, created_at FROM user_cost_rates WHERE user_id = ?1
         ORDER BY start_date IS NOT NULL, start_date",
    )?;
    let cost_rates = q
        .query_map([id], |x| {
            Ok(CostRateRow {
                id: x.get(0)?,
                cost_rate: Dec4::from_raw(x.get(1)?),
                start_date: x.get(2)?,
                created_at: x.get(3)?,
            })
        })?
        .collect::<twb_core::rusqlite::Result<Vec<_>>>()?;
    drop(q);
    let (hash, slack, remind, remind_time): (Option<String>, Option<String>, bool, Option<String>) =
        r.query_row(
            "SELECT password_hash, slack_user_id, notification_remind_to_log, reminder_to_log_time
         FROM users WHERE id = ?1",
            [id],
            |x| Ok((x.get(0)?, x.get(1)?, x.get(2)?, x.get(3)?)),
        )?;
    Ok(UserDetail {
        user,
        assigned_client_ids,
        cost_rates,
        has_password: hash.is_some_and(|h| !h.is_empty()),
        slack_user_id: slack,
        notification_remind_to_log: remind,
        reminder_to_log_time: remind_time,
    })
}

pub fn client_options(r: &Reader) -> Result<Vec<ClientOption>> {
    let mut q = r.prepare("SELECT id, name FROM clients WHERE status = 'active' ORDER BY name")?;
    let rows = q.query_map([], |x| {
        Ok(ClientOption {
            id: x.get(0)?,
            name: x.get(1)?,
        })
    })?;
    Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
}

fn reserve_deleted_username(tx: &Tx, username: &str, by: i64) -> Result<()> {
    let name = rules::clean_username(username);
    if name.is_empty() {
        return Ok(());
    }
    tx.execute(
        "INSERT INTO deleted_usernames (username, deleted_at, deleted_by_user_id) VALUES (?1, ?2, ?3)
         ON CONFLICT (username) DO UPDATE SET deleted_at = excluded.deleted_at, deleted_by_user_id = excluded.deleted_by_user_id",
        params![name, tx.now(), by],
    )?;
    Ok(())
}

fn role_ids_for_names(r: &Reader, names: &[String]) -> Result<Vec<(i64, String)>> {
    let mut out = Vec::new();
    for name in names {
        let text = name.trim();
        if text.is_empty() {
            continue;
        }
        let found: Option<(i64, String)> = if let Ok(id) = text.parse::<i64>() {
            r.query_row("SELECT id, name FROM roles WHERE id = ?1", [id], |x| {
                Ok((x.get(0)?, x.get(1)?))
            })
            .optional()?
        } else {
            r.query_row("SELECT id, name FROM roles WHERE name = ?1", [text], |x| {
                Ok((x.get(0)?, x.get(1)?))
            })
            .optional()?
        };
        let Some(row) = found else {
            return Err(Error::field("roles", format!("There is no role {text}.")));
        };
        if !out.iter().any(|(id, _)| *id == row.0) {
            out.push(row);
        }
    }
    Ok(out)
}

pub struct NewUser {
    pub username: String,
    pub full_name: Option<String>,
    pub email: Option<String>,
    pub role: Option<String>,
    pub roles: Option<Vec<String>>,
    pub password_hash: Option<String>,
    pub force_password_change: bool,
    pub is_active: bool,
    pub invite: bool,
}

fn default_hours(tx: &Tx) -> i64 {
    tx.query_row(
        "SELECT default_daily_working_hours FROM settings ORDER BY id LIMIT 1",
        [],
        |x| x.get::<_, i64>(0),
    )
    .optional()
    .ok()
    .flatten()
    .unwrap_or(80_000)
}

pub fn create_user(tx: &Tx, actor: &User, new: NewUser) -> Result<UserRow> {
    let username = rules::clean_username(&new.username);
    rules::check_username(&username)?;
    let taken: bool = tx.query_row(
        "SELECT EXISTS (SELECT 1 FROM users WHERE username = ?1)",
        [&username],
        |x| x.get(0),
    )?;
    if taken {
        return Err(Error::field("username", "User already exists"));
    }
    let primary = new.role.clone().unwrap_or_else(|| "user".to_owned());
    rules::user_can_assign_role(actor, &primary)?;
    if rules::is_configured_admin_username(tx, &username)
        && !rules::ADMIN_ROLES.contains(&primary.as_str())
    {
        return Err(Error::field(
            "username",
            "That username is reserved for administrator accounts.",
        ));
    }
    let mut names = vec![primary.clone()];
    for name in new.roles.clone().unwrap_or_default() {
        if !names.contains(&name) {
            names.push(name);
        }
    }
    for name in &names {
        rules::user_can_assign_role(actor, name)?;
    }
    let roles = role_ids_for_names(tx, &names)?;
    if roles.is_empty() {
        return Err(Error::field("role", "A role is required"));
    }
    let legacy_role = roles[0].1.clone();
    let full_name = new.full_name.as_deref().and_then(rules::clean_option);
    let email = match new.email.as_deref().and_then(rules::clean_option) {
        Some(e) => {
            rules::check_email(&e)?;
            Some(e)
        }
        None => None,
    };
    let now = tx.now();
    tx.execute(
        "INSERT INTO users (username, email, full_name, role, created_at, is_active, password_hash,
             password_change_required, standard_hours_per_day, auth_provider)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, 'local')",
        params![
            &username,
            email,
            full_name,
            &legacy_role,
            now,
            new.is_active,
            new.password_hash,
            new.force_password_change,
            default_hours(tx)
        ],
    )?;
    let id = tx.last_insert_rowid();
    for (role_id, _) in &roles {
        tx.execute(
            "INSERT OR IGNORE INTO user_roles (user_id, role_id, assigned_at) VALUES (?1, ?2, ?3)",
            params![id, role_id, now],
        )?;
    }
    let row = get_user(tx, id)?;
    tx.log(Change::created("user", id, &row.username).after(&row))?;
    tx.event_for(
        "user.created",
        json!({"id": id, "username": row.username, "role": legacy_role}),
        &Audience::new().user(id).or_can("view_users"),
    )?;
    if new.invite {
        send_invite(tx, id)?;
    }
    Ok(row)
}

pub struct UserEdit {
    pub username: Option<String>,
    pub full_name: Option<Option<String>>,
    pub email: Option<Option<String>>,
    pub role: Option<String>,
    pub roles: Option<Vec<String>>,
    pub is_active: Option<bool>,
    pub client_portal_enabled: Option<bool>,
    pub client_id: Option<Option<i64>>,
    pub portal_only: Option<bool>,
    pub assigned_client_ids: Option<Vec<i64>>,
    pub password_hash: Option<String>,
    pub force_password_change: Option<bool>,
    pub password_changed: bool,
    pub notification_remind_to_log: Option<bool>,
    pub reminder_to_log_time: Option<Option<String>>,
}

pub fn update_user(tx: &Tx, actor: &User, id: i64, edit: UserEdit) -> Result<UserRow> {
    let target = User::load(tx, id)?.ok_or_else(|| Error::not_found("User not found"))?;
    let old = get_user(tx, id)?;
    let provider: String =
        tx.query_row("SELECT auth_provider FROM users WHERE id = ?1", [id], |x| {
            x.get(0)
        })?;
    // A password reset of a higher account keeps its own rule first (409).
    if edit.password_hash.is_some() {
        rules::user_can_reset_password_for(actor, &target)?;
        if provider != "local" {
            return Err(Error::conflict(
                "This account signs in from outside. It cannot get a local password.",
            ));
        }
    }
    // A person who is not an administrator never changes an administrator.
    if target.is_admin && !actor.is_admin {
        return Err(Error::forbidden());
    }
    let username = match edit.username {
        Some(u) => {
            let name = rules::clean_username(&u);
            rules::check_username(&name)?;
            if rules::claims_admin_username(tx, &name, &target.username) {
                return Err(Error::field(
                    "username",
                    "That username is reserved for administrator accounts.",
                ));
            }
            let other: Option<i64> = tx
                .query_row(
                    "SELECT id FROM users WHERE username = ?1 AND id <> ?2",
                    params![&name, id],
                    |x| x.get(0),
                )
                .optional()?;
            if other.is_some() {
                return Err(Error::field("username", "Username already exists"));
            }
            name
        }
        None => target.username.clone(),
    };
    let changing_roles = edit.role.is_some() || edit.roles.is_some();
    let primary = edit.role.clone().unwrap_or_else(|| target.role.clone());
    let mut names = vec![primary.clone()];
    if let Some(list) = &edit.roles {
        names = list.clone();
        if names.is_empty() {
            names.push(primary.clone());
        }
    }
    let roles = if changing_roles {
        // Every role that is set is checked, not only the new ones.
        for name in &names {
            rules::user_can_assign_role(actor, name)?;
        }
        let roles = role_ids_for_names(tx, &names)?;
        if roles.is_empty() {
            return Err(Error::field("role", "A role is required"));
        }
        roles
    } else {
        Vec::new()
    };
    let legacy_role = if changing_roles {
        roles[0].1.clone()
    } else {
        target.role.clone()
    };
    let full_name = match edit.full_name {
        Some(v) => v.and_then(|t| rules::clean_option(&t)),
        None => old.full_name.clone(),
    };
    let email = match edit.email {
        Some(v) => match v.and_then(|t| rules::clean_option(&t)) {
            Some(e) => {
                rules::check_email(&e)?;
                Some(e)
            }
            None => None,
        },
        None => old.email.clone(),
    };
    let portal_enabled = edit
        .client_portal_enabled
        .unwrap_or(old.client_portal_enabled);
    let client_id = match edit.client_id {
        Some(v) => v,
        None => old.client_id,
    };
    if portal_enabled && client_id.is_none() {
        return Err(Error::field(
            "client_id",
            "Please select a client when enabling client portal access.",
        ));
    }
    let portal_only = if !portal_enabled {
        false
    } else {
        match edit.portal_only {
            Some(v) => v,
            None => !old.client_portal_enabled,
        }
    };
    let is_active = edit.is_active.unwrap_or(old.is_active);
    let new_admin = if changing_roles {
        roles
            .iter()
            .any(|(_, name)| rules::ADMIN_ROLES.contains(&name.as_str()))
            || legacy_role == "admin"
    } else {
        target.is_admin
    };
    if target.is_admin && !new_admin && !actor.is_super_admin {
        let message = if target.id == actor.id {
            "Only Super Admins can remove the admin role from themselves"
        } else {
            "Only Super Admins can remove the admin role from other users"
        };
        return Err(Error::conflict(message));
    }
    if crate::external::would_lock_out_last_admin(tx, id, is_active, new_admin)? {
        let message = if !is_active {
            "Cannot archive the last administrator"
        } else {
            "Cannot remove the last administrator"
        };
        return Err(Error::conflict(message));
    }
    if let Some(time) = &edit.reminder_to_log_time
        && let Some(text) = time
        && !rules::check_time_of_day(text)
    {
        return Err(Error::field(
            "reminder_to_log_time",
            "Enter a time, like 17:00.",
        ));
    }
    let now = tx.now();
    if let Some(hash) = &edit.password_hash {
        let force = edit.force_password_change.unwrap_or(false);
        tx.execute(
            "UPDATE users SET password_hash = ?1, password_change_required = ?2 WHERE id = ?3",
            params![hash, force, id],
        )?;
        twb_core::auth::end_sessions(tx, id, None)?;
    } else if let Some(force) = edit.force_password_change {
        tx.execute(
            "UPDATE users SET password_change_required = ?1 WHERE id = ?2",
            params![force, id],
        )?;
    }
    tx.execute(
        "UPDATE users SET username = ?1, full_name = ?2, email = ?3, role = ?4, is_active = ?5,
             client_portal_enabled = ?6, client_id = ?7, portal_only = ?8 WHERE id = ?9",
        params![
            &username,
            full_name,
            email,
            &legacy_role,
            is_active,
            portal_enabled,
            client_id,
            portal_only,
            id
        ],
    )?;
    if let Some(remind) = edit.notification_remind_to_log {
        tx.execute(
            "UPDATE users SET notification_remind_to_log = ?1 WHERE id = ?2",
            params![remind, id],
        )?;
    }
    if let Some(time) = &edit.reminder_to_log_time {
        tx.execute(
            "UPDATE users SET reminder_to_log_time = ?1 WHERE id = ?2",
            params![time, id],
        )?;
    }
    if changing_roles {
        tx.execute("DELETE FROM user_roles WHERE user_id = ?1", [id])?;
        for (role_id, _) in &roles {
            tx.execute(
                "INSERT OR IGNORE INTO user_roles (user_id, role_id, assigned_at) VALUES (?1, ?2, ?3)",
                params![id, role_id, now],
            )?;
        }
    }
    if let Some(clients) = &edit.assigned_client_ids {
        // The link table `user_clients` is made by the clients area; it is written here until the
        // clients crate has a function for it.
        tx.execute("DELETE FROM user_clients WHERE user_id = ?1", [id])?;
        if legacy_role == "subcontractor" {
            for client in clients {
                let exists: bool = tx.query_row(
                    "SELECT EXISTS (SELECT 1 FROM clients WHERE id = ?1)",
                    [client],
                    |x| x.get(0),
                )?;
                if exists {
                    tx.execute(
                        "INSERT OR IGNORE INTO user_clients (user_id, client_id, created_at) VALUES (?1, ?2, ?3)",
                        params![id, client, now],
                    )?;
                }
            }
        }
    }
    if !is_active && old.is_active {
        twb_core::auth::end_sessions(tx, id, None)?;
    }
    let row = get_user(tx, id)?;
    tx.log(
        Change::updated("user", id, &row.username)
            .before(&old)
            .after(&row),
    )?;
    tx.event_for(
        "user.updated",
        json!({"id": id, "username": row.username, "role": row.role}),
        &Audience::new().user(id).or_can("view_users"),
    )?;
    Ok(row)
}

pub fn set_active(tx: &Tx, actor: &User, id: i64, active: bool) -> Result<UserRow> {
    let old = get_user(tx, id)?;
    let target = User::load(tx, id)?.ok_or_else(|| Error::not_found("User not found"))?;
    if target.is_admin && !actor.is_admin {
        return Err(Error::forbidden());
    }
    if !active && crate::external::would_lock_out_last_admin(tx, id, false, false)? {
        return Err(Error::conflict("Cannot archive the last administrator"));
    }
    tx.execute(
        "UPDATE users SET is_active = ?1 WHERE id = ?2",
        params![active, id],
    )?;
    if !active {
        twb_core::auth::end_sessions(tx, id, None)?;
    }
    let row = get_user(tx, id)?;
    tx.log(
        Change::updated("user", id, &row.username)
            .before(&old)
            .after(&row),
    )?;
    tx.event_for(
        "user.updated",
        json!({"id": id, "username": row.username, "role": row.role, "is_active": active}),
        &Audience::new().user(id).or_can("view_users"),
    )?;
    Ok(row)
}

pub fn set_user_roles(tx: &Tx, actor: &User, target_id: i64, names: &[String]) -> Result<UserRow> {
    let target = User::load(tx, target_id)?.ok_or_else(|| Error::not_found("User not found"))?;
    if target.is_admin && !actor.is_admin {
        return Err(Error::forbidden());
    }
    let old = get_user(tx, target_id)?;
    let roles = role_ids_for_names(tx, names)?;
    for (_, name) in &roles {
        rules::user_can_assign_role(actor, name)?;
    }
    let new_has_admin = if roles.is_empty() {
        target.role == "admin"
    } else {
        roles
            .iter()
            .any(|(_, name)| rules::ADMIN_ROLES.contains(&name.as_str()))
    };
    if target.is_admin && !new_has_admin && !actor.is_super_admin {
        let message = if target.id == actor.id {
            "Only Super Admins can remove the admin role from themselves"
        } else {
            "Only Super Admins can remove the admin role from other users"
        };
        return Err(Error::conflict(message));
    }
    if crate::external::would_lock_out_last_admin(tx, target_id, true, new_has_admin)? {
        return Err(Error::conflict("Cannot remove the last administrator"));
    }
    let now = tx.now();
    tx.execute("DELETE FROM user_roles WHERE user_id = ?1", [target_id])?;
    for (role_id, _) in &roles {
        tx.execute(
            "INSERT OR IGNORE INTO user_roles (user_id, role_id, assigned_at) VALUES (?1, ?2, ?3)",
            params![target_id, role_id, now],
        )?;
    }
    if let Some((_, primary)) = roles.first() {
        tx.execute(
            "UPDATE users SET role = ?1 WHERE id = ?2",
            params![primary, target_id],
        )?;
    }
    let row = get_user(tx, target_id)?;
    tx.log(
        Change::updated("user", target_id, &row.username)
            .before(&old)
            .after(&row),
    )?;
    tx.event_for(
        "user.updated",
        json!({"id": target_id, "username": row.username, "role": row.role}),
        &Audience::new().user(target_id).or_can("view_users"),
    )?;
    Ok(row)
}

pub fn manage_roles_view(r: &Reader, actor: &User, target_id: i64) -> Result<ManageRolesView> {
    let target = User::load(r, target_id)?.ok_or_else(|| Error::not_found("User not found"))?;
    if target.is_admin && !actor.is_admin {
        return Err(Error::forbidden());
    }
    let all = role_rows(r)?;
    let assignable = rules::assignable_role_names(
        actor,
        &all.iter().map(|x| x.name.clone()).collect::<Vec<_>>(),
    );
    let roles: Vec<RoleRow> = all
        .into_iter()
        .filter(|x| assignable.contains(&x.name))
        .collect();
    let assigned = rule_assigned_ids(r, target_id)?;
    Ok(ManageRolesView {
        user_id: target.id,
        username: target.username.clone(),
        roles,
        assigned,
        permissions: effective_permissions(r, target_id)?,
    })
}

fn rule_assigned_ids(r: &Reader, user_id: i64) -> Result<Vec<i64>> {
    let mut q = r.prepare("SELECT role_id FROM user_roles WHERE user_id = ?1")?;
    let rows = q.query_map([user_id], |x| x.get(0))?;
    Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
}

pub fn delete_user(tx: &Tx, actor: &User, id: i64) -> Result<()> {
    let target = User::load(tx, id)?.ok_or_else(|| Error::not_found("User not found"))?;
    if target.is_admin && !actor.is_admin {
        return Err(Error::forbidden());
    }
    if crate::external::would_lock_out_last_admin(tx, id, false, false)? {
        return Err(Error::conflict("Cannot delete the last administrator"));
    }
    let entries: i64 = tx.query_row(
        "SELECT count(*) FROM time_entries WHERE user_id = ?1",
        [id],
        |x| x.get(0),
    )?;
    if entries > 0 {
        return Err(Error::conflict(
            "Cannot delete user with existing time entries",
        ));
    }
    let row = get_user(tx, id)?;
    reserve_deleted_username(tx, &target.username, actor.id)?;
    // Rows of upper areas that keep the user's id (API keys, cost rates) go through their listeners.
    tx.in_tx("user.purging", json!({"id": id}))?;
    tx.execute("DELETE FROM users WHERE id = ?1", [id])?;
    tx.log(Change::deleted("user", id, &row.username).before(&row))?;
    tx.event_for(
        "user.deleted",
        json!({"id": id, "username": row.username}),
        &Audience::new().user(id).or_can("view_users"),
    )
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct AnonymizeResult {
    pub success: bool,
    pub message: String,
    pub user_id: i64,
    pub username: String,
}

pub fn anonymize_user(
    tx: &Tx,
    actor_id: i64,
    user_id: i64,
    reason: Option<&str>,
) -> Result<AnonymizeResult> {
    let old = get_user(tx, user_id)?;
    let anonymized: Option<Option<Instant>> = tx
        .query_row(
            "SELECT anonymized_at FROM users WHERE id = ?1",
            [user_id],
            |x| x.get(0),
        )
        .optional()?;
    if anonymized.flatten().is_some() {
        return Ok(AnonymizeResult {
            success: false,
            message: "User is already anonymized".to_owned(),
            user_id,
            username: old.username.clone(),
        });
    }
    let actor = User::load(tx, actor_id)?.ok_or_else(|| Error::not_found("User not found"))?;
    if old.is_admin && old.id != actor_id && !actor.is_admin {
        return Err(Error::forbidden());
    }
    if crate::external::would_lock_out_last_admin(tx, user_id, false, false)? {
        return Ok(AnonymizeResult {
            success: false,
            message: "Cannot anonymize the last active administrator".to_owned(),
            user_id,
            username: old.username.clone(),
        });
    }
    let original = old.username.clone();
    reserve_deleted_username(tx, &original, actor_id)?;
    let mut new_username = format!("deleted_user_{user_id}");
    let taken: bool = tx.query_row(
        "SELECT EXISTS (SELECT 1 FROM users WHERE username = ?1 AND id <> ?2)",
        params![&new_username, user_id],
        |x| x.get(0),
    )?;
    if taken {
        new_username = format!("deleted_user_{user_id}_{user_id}");
    }
    let now = tx.now();
    tx.execute(
        "UPDATE users SET username = ?1, email = NULL, full_name = ?2, password_hash = NULL,
             password_change_required = 0, oidc_sub = NULL, oidc_issuer = NULL, auth_provider = 'local',
             avatar_filename = NULL, two_factor_enabled = 0, two_factor_secret = NULL,
             two_factor_confirmed_at = NULL, github_username = NULL, slack_user_id = NULL,
             other_employers_note = NULL, client_portal_enabled = 0, client_id = NULL, portal_only = 0,
             is_active = 0, anonymized_at = ?3
         WHERE id = ?4",
        params![&new_username, format!("Anonymized User #{user_id}"), now, user_id],
    )?;
    // Rows of upper areas that keep the user's id (API keys, cost rates) go through their listeners.
    tx.in_tx("user.purging", json!({"id": user_id}))?;
    tx.execute(
        "DELETE FROM user_recovery_codes WHERE user_id = ?1",
        [user_id],
    )?;
    twb_core::auth::end_sessions(tx, user_id, None)?;
    let row = get_user(tx, user_id)?;
    let text = match reason {
        Some(r) if !r.trim().is_empty() => format!(
            "GDPR erasure: personal data cleared; historical time entries kept ({})",
            r.trim()
        ),
        _ => "GDPR erasure: personal data cleared; historical time entries kept".to_owned(),
    };
    tx.log(
        Change::new("anonymized", "user", user_id, &original)
            .describe(text)
            .before(&old)
            .after(&row),
    )?;
    Ok(AnonymizeResult {
        success: true,
        message: "User anonymized successfully".to_owned(),
        user_id,
        username: new_username,
    })
}

// ---------------------------------------------------------------- password reset and invitation

fn hex_of(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn from_hex(text: &str) -> Option<Vec<u8>> {
    if !text.len().is_multiple_of(2) || !text.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let mut out = Vec::with_capacity(text.len() / 2);
    for pair in text.as_bytes().chunks(2) {
        let s = std::str::from_utf8(pair).ok()?;
        out.push(u8::from_str_radix(s, 16).ok()?);
    }
    Some(out)
}

fn make_token(r: &Reader, payload: &str) -> Result<String> {
    let sealed = r.seal(payload)?;
    Ok(hex_of(sealed.as_bytes()))
}

fn open_token(r: &Reader, token: &str) -> Option<String> {
    let token = token.trim();
    // Our own links carry the sealed text as hex; a token of core (the app sign-in) is the sealed text.
    let sealed = match from_hex(token) {
        Some(bytes) => String::from_utf8(bytes).ok()?,
        None => token.to_owned(),
    };
    r.unseal(&sealed).ok()
}

fn password_mark(hash: Option<&str>) -> String {
    hash.unwrap_or("").to_owned()
}

fn reset_payload(uid: i64, ph: &str, until: i64) -> String {
    // The argon2 hash contains no colon.
    format!("reset:{uid}:{until}:{ph}")
}

fn open_reset(r: &Reader, token: &str, now: Instant) -> Result<Option<UserRow>> {
    let Some(text) = open_token(r, token) else {
        return Ok(None);
    };
    let mut parts = text.splitn(4, ':');
    if parts.next() != Some("reset") {
        return Ok(None);
    }
    let Some(uid) = parts.next().and_then(|x| x.parse::<i64>().ok()) else {
        return Ok(None);
    };
    let Some(until) = parts.next().and_then(|x| x.parse::<i64>().ok()) else {
        return Ok(None);
    };
    let ph = parts.next().unwrap_or("");
    if until < now.unix() {
        return Ok(None);
    }
    let row: Option<(Option<String>, bool, String)> = r
        .query_row(
            "SELECT password_hash, is_active, auth_provider FROM users WHERE id = ?1",
            [uid],
            |x| Ok((x.get(0)?, x.get(1)?, x.get(2)?)),
        )
        .optional()?;
    let Some((hash, active, provider)) = row else {
        return Ok(None);
    };
    if !active || provider != "local" || password_mark(hash.as_deref()) != ph {
        return Ok(None);
    }
    find_user(r, uid)
}

pub fn check_reset_token(r: &Reader, token: &str) -> Result<(i64, String)> {
    let now = r.now();
    match open_reset(r, token, now)? {
        Some(user) => Ok((user.id, user.username)),
        None => Err(Error::new(
            twb_core::axum::http::StatusCode::BAD_REQUEST,
            "invalid_token",
            "This reset link is invalid or has expired. Please request a new one.",
        )),
    }
}

pub struct ForgotOutcome {
    pub emailed: bool,
}

type ResetLookup = (i64, String, Option<String>, Option<String>, bool, String);

/// Sends a reset link when a local account matches. Never says whether one matched.
pub fn forgot_password(tx: &Tx, identifier: &str) -> Result<ForgotOutcome> {
    let name = identifier.trim().to_lowercase();
    if name.is_empty() {
        return Ok(ForgotOutcome { emailed: false });
    }
    let found: Option<ResetLookup> = tx
        .query_row(
            "SELECT id, username, email, password_hash, is_active, auth_provider FROM users
             WHERE lower(username) = ?1 OR lower(coalesce(email, '')) = ?1 LIMIT 1",
            [&name],
            |x| {
                Ok((
                    x.get(0)?,
                    x.get(1)?,
                    x.get(2)?,
                    x.get(3)?,
                    x.get(4)?,
                    x.get(5)?,
                ))
            },
        )
        .optional()?;
    let Some((id, username, email, hash, active, provider)) = found else {
        return Ok(ForgotOutcome { emailed: false });
    };
    let Some(email) = email.filter(|e| !e.trim().is_empty()) else {
        return Ok(ForgotOutcome { emailed: false });
    };
    if !active || provider != "local" {
        return Ok(ForgotOutcome { emailed: false });
    }
    let base: String = tx.setting("app_base_url")?;
    let base = base.trim().trim_end_matches('/').to_owned();
    if base.is_empty() {
        return Ok(ForgotOutcome { emailed: false });
    }
    let max_age: i64 = if tx
        .registry()
        .settings
        .contains_key("password_reset_token_max_age_seconds")
    {
        tx.setting::<i64>("password_reset_token_max_age_seconds")
            .unwrap_or(3600)
            .max(300)
    } else {
        3600
    };
    let token = make_token(
        tx,
        &reset_payload(
            id,
            &password_mark(hash.as_deref()),
            tx.now().unix() + max_age,
        ),
    )?;
    let url = format!("{base}/reset-password/{token}");
    let mail = twb_core::Mail::to(
        &email,
        "Reset your Time Will Bill password",
        format!(
            "A password reset was requested for your account.\n\nUse this link to set a new password:\n{url}\n\nIf you did not request this, you can ignore this email."
        ),
    );
    tx.mail(&mail)?;
    tx.log(Change::new(
        "password_reset_requested",
        "user",
        id,
        &username,
    ))?;
    Ok(ForgotOutcome { emailed: true })
}

pub fn reset_password(tx: &Tx, token: &str, password_hash: &str) -> Result<()> {
    let now = tx.now();
    let Some(user) = open_reset(tx, token, now)? else {
        return Err(Error::new(
            twb_core::axum::http::StatusCode::BAD_REQUEST,
            "invalid_token",
            "This reset link is invalid or has expired. Please request a new one.",
        ));
    };
    tx.execute(
        "UPDATE users SET password_hash = ?1, password_change_required = 0 WHERE id = ?2",
        params![password_hash, user.id],
    )?;
    twb_core::auth::end_sessions(tx, user.id, None)?;
    tx.log(Change::new(
        "password_reset_completed",
        "user",
        user.id,
        &user.username,
    ))?;
    Ok(())
}

pub fn change_password_with_sign_in(
    tx: &Tx,
    user: &User,
    password_hash: &str,
    remember: bool,
) -> Result<String> {
    tx.execute(
        "UPDATE users SET password_hash = ?1, password_change_required = 0 WHERE id = ?2",
        params![password_hash, user.id],
    )?;
    // The old sessions had the old password mark (core checks it).
    twb_core::auth::end_sessions(tx, user.id, None)?;
    let token = auth::create_session(tx, user.id, remember)?;
    tx.log(Change::new(
        "password_changed",
        "user",
        user.id,
        &user.username,
    ))?;
    Ok(token)
}

/// Sends a link to set or reset the password; used for an invitation and for "send again".
type InviteLookup = (String, Option<String>, bool, String, Option<String>);

pub fn send_invite(tx: &Tx, user_id: i64) -> Result<()> {
    let row: Option<InviteLookup> = tx
        .query_row(
            "SELECT username, email, is_active, auth_provider, password_hash FROM users WHERE id = ?1",
            [user_id],
            |x| Ok((x.get(0)?, x.get(1)?, x.get(2)?, x.get(3)?, x.get(4)?)),
        )
        .optional()?;
    let Some((username, email, active, provider, hash)) = row else {
        return Err(Error::not_found("User not found"));
    };
    let Some(email) = email.filter(|e| !e.trim().is_empty()) else {
        return Err(Error::field(
            "email",
            "Add an e-mail address for this person first.",
        ));
    };
    if !active || provider != "local" {
        return Err(Error::conflict(
            "This person cannot get an invitation. Only an active local account can.",
        ));
    }
    let base: String = tx.setting("app_base_url")?;
    let base = base.trim().trim_end_matches('/').to_owned();
    if base.is_empty() {
        return Err(Error::conflict(
            "Set the web address of the program (app_base_url) in the office settings first.",
        ));
    }
    let until = tx.now().unix() + 7 * 86_400;
    let token = make_token(
        tx,
        &reset_payload(user_id, &password_mark(hash.as_deref()), until),
    )?;
    let url = format!("{base}/reset-password/{token}");
    let mail = twb_core::Mail::to(
        &email,
        "You are invited to Time Will Bill",
        format!(
            "Hello {username},\n\nAn account was made for you in Time Will Bill. Use this link to choose your password:\n{url}\n\nThe link is good for seven days."
        ),
    );
    tx.mail(&mail)?;
    tx.log(Change::new("invited", "user", user_id, &username))?;
    Ok(())
}

// ---------------------------------------------------------------- own profile and settings

type ProfileColumns = (
    Option<String>,
    Option<String>,
    i64,
    bool,
    Option<String>,
    String,
    Option<String>,
    Option<String>,
    i64,
    Option<String>,
    Option<String>,
);

pub fn profile_view(r: &Reader, user_id: i64) -> Result<ProfileView> {
    let user = User::load(r, user_id)?.ok_or_else(|| Error::not_found("User not found"))?;
    let row: ProfileColumns = r.query_row(
        "SELECT password_hash, slack_user_id, standard_hours_per_day, overtime_include_weekends, timezone,
                timezone_source, date_format, time_format, week_start_day, preferred_language, theme_preference
         FROM users WHERE id = ?1",
        [user_id],
        |x| {
            Ok((x.get(0)?, x.get(1)?, x.get(2)?, x.get(3)?, x.get(4)?, x.get(5)?, x.get(6)?, x.get(7)?, x.get(8)?, x.get(9)?, x.get(10)?))
        },
    )?;
    let row_user = get_user(r, user_id)?;
    let (
        hash,
        slack,
        hours_raw,
        weekends,
        tz,
        _source,
        date_format,
        time_format,
        week_start,
        lang,
        theme,
    ) = row;
    let resolved_timezone = r.zone_of(&user)?.name().to_owned();
    let roles = row_user.roles.clone();
    let primary_role_name = roles
        .first()
        .map(|x| x.name.clone())
        .unwrap_or_else(|| user.role.clone());
    Ok(ProfileView {
        id: row_user.id,
        username: row_user.username.clone(),
        full_name: row_user.full_name.clone(),
        email: row_user.email.clone(),
        role: row_user.role.clone(),
        roles,
        primary_role_name,
        is_admin: row_user.is_admin,
        is_super_admin: row_user.is_super_admin,
        created_at: row_user.created_at,
        last_login: row_user.last_login,
        last_seen_at: row_user.last_seen_at,
        avatar_url: row_user.avatar_url.clone(),
        status: row_user.status.clone(),
        total_hours: row_user.total_hours,
        has_password: hash.is_some_and(|h| !h.is_empty()),
        auth_provider: row_user.auth_provider.clone(),
        password_change_required: row_user.password_change_required,
        two_factor_enabled: row_user.two_factor_enabled,
        standard_hours_per_day: Dec4::from_raw(hours_raw),
        overtime_include_weekends: weekends,
        timezone: tz,
        resolved_timezone,
        date_format,
        time_format,
        week_start_day: week_start,
        preferred_language: lang,
        theme_preference: theme,
        slack_user_id: slack,
    })
}

pub fn profile_settings(r: &Reader, user_id: i64) -> Result<ProfileSettings> {
    let s = r.query_row(
        "SELECT username, full_name, email, slack_user_id, preferred_language, theme_preference,
                expand_time_entry_details, email_notifications, notification_overdue_invoices,
                notification_task_assigned, notification_task_comments, notification_weekly_summary,
                notification_remind_to_log, reminder_to_log_time, notification_missed_clock_in,
                smart_notifications_enabled, smart_notify_no_tracking, smart_notify_long_timer,
                smart_notify_daily_summary, smart_notify_browser, smart_notify_break_reminder,
                smart_notify_break_interval_minutes, smart_notify_end_of_day, smart_notify_end_of_day_time,
                smart_notify_missed_clock_in, smart_notify_missed_clock_in_at, smart_notify_no_tracking_after,
                smart_notify_summary_at, timezone, timezone_source, date_format, time_format, week_start_day,
                calendar_default_view, time_rounding_enabled, time_rounding_minutes, time_rounding_method,
                time_rounding_minimum_minutes, pomodoro_length, pomodoro_short_break, pomodoro_long_break,
                pomodoro_long_break_interval, standard_hours_per_day, standard_hours_per_week,
                overtime_calculation_mode, overtime_include_weekends, daily_hour_limit_override,
                weekly_hour_limit_override, has_other_employers, other_employers_note, other_employers_declared_at,
                compliance_jurisdiction_preset, compliance_standard_daily_hours, compliance_standard_weekly_hours
         FROM users WHERE id = ?1",
        [user_id],
        |x| {
            Ok(ProfileSettings {
                username: x.get(0)?,
                full_name: x.get(1)?,
                email: x.get(2)?,
                slack_user_id: x.get(3)?,
                preferred_language: x.get(4)?,
                theme_preference: x.get(5)?,
                expand_time_entry_details: x.get(6)?,
                email_notifications: x.get(7)?,
                notification_overdue_invoices: x.get(8)?,
                notification_task_assigned: x.get(9)?,
                notification_task_comments: x.get(10)?,
                notification_weekly_summary: x.get(11)?,
                notification_remind_to_log: x.get(12)?,
                reminder_to_log_time: x.get(13)?,
                notification_missed_clock_in: x.get(14)?,
                smart_notifications_enabled: x.get(15)?,
                smart_notify_no_tracking: x.get(16)?,
                smart_notify_long_timer: x.get(17)?,
                smart_notify_daily_summary: x.get(18)?,
                smart_notify_browser: x.get(19)?,
                smart_notify_break_reminder: x.get(20)?,
                smart_notify_break_interval_minutes: x.get(21)?,
                smart_notify_end_of_day: x.get(22)?,
                smart_notify_end_of_day_time: x.get(23)?,
                smart_notify_missed_clock_in: x.get(24)?,
                smart_notify_missed_clock_in_at: x.get(25)?,
                smart_notify_no_tracking_after: x.get(26)?,
                smart_notify_summary_at: x.get(27)?,
                timezone: x.get(28)?,
                timezone_source: x.get(29)?,
                date_format: x.get(30)?,
                time_format: x.get(31)?,
                week_start_day: x.get(32)?,
                calendar_default_view: x.get(33)?,
                time_rounding_enabled: x.get(34)?,
                time_rounding_minutes: x.get(35)?,
                time_rounding_method: x.get(36)?,
                time_rounding_minimum_minutes: x.get(37)?,
                pomodoro_length: x.get(38)?,
                pomodoro_short_break: x.get(39)?,
                pomodoro_long_break: x.get(40)?,
                pomodoro_long_break_interval: x.get(41)?,
                standard_hours_per_day: Dec4::from_raw(x.get(42)?),
                standard_hours_per_week: x.get::<_, Option<i64>>(43)?.map(Dec4::from_raw),
                overtime_calculation_mode: x.get(44)?,
                overtime_include_weekends: x.get(45)?,
                daily_hour_limit_override: x.get::<_, Option<i64>>(46)?.map(Dec4::from_raw),
                weekly_hour_limit_override: x.get::<_, Option<i64>>(47)?.map(Dec4::from_raw),
                has_other_employers: x.get(48)?,
                other_employers_note: x.get(49)?,
                other_employers_declared_at: x.get(50)?,
                compliance_jurisdiction_preset: x.get(51)?,
                compliance_standard_daily_hours: x.get::<_, Option<i64>>(52)?.map(Dec4::from_raw),
                compliance_standard_weekly_hours: x.get::<_, Option<i64>>(53)?.map(Dec4::from_raw),
            })
        },
    )?;
    Ok(s)
}

fn write_profile_settings(tx: &Tx, id: i64, s: &ProfileSettings) -> Result<()> {
    tx.execute(
        "UPDATE users SET full_name = ?1, email = ?2, slack_user_id = ?3, preferred_language = ?4,
             theme_preference = ?5, expand_time_entry_details = ?6, email_notifications = ?7,
             notification_overdue_invoices = ?8, notification_task_assigned = ?9,
             notification_task_comments = ?10, notification_weekly_summary = ?11,
             notification_remind_to_log = ?12, reminder_to_log_time = ?13,
             notification_missed_clock_in = ?14, smart_notifications_enabled = ?15,
             smart_notify_no_tracking = ?16, smart_notify_long_timer = ?17,
             smart_notify_daily_summary = ?18, smart_notify_browser = ?19,
             smart_notify_break_reminder = ?20, smart_notify_break_interval_minutes = ?21,
             smart_notify_end_of_day = ?22, smart_notify_end_of_day_time = ?23,
             smart_notify_missed_clock_in = ?24, smart_notify_missed_clock_in_at = ?25,
             smart_notify_no_tracking_after = ?26, smart_notify_summary_at = ?27, timezone = ?28,
             timezone_source = ?29, date_format = ?30, time_format = ?31, week_start_day = ?32,
             calendar_default_view = ?33, time_rounding_enabled = ?34, time_rounding_minutes = ?35,
             time_rounding_method = ?36, time_rounding_minimum_minutes = ?37, pomodoro_length = ?38,
             pomodoro_short_break = ?39, pomodoro_long_break = ?40,
             pomodoro_long_break_interval = ?41, standard_hours_per_day = ?42,
             standard_hours_per_week = ?43, overtime_calculation_mode = ?44,
             overtime_include_weekends = ?45, daily_hour_limit_override = ?46,
             weekly_hour_limit_override = ?47, has_other_employers = ?48, other_employers_note = ?49,
             other_employers_declared_at = ?50, compliance_jurisdiction_preset = ?51,
             compliance_standard_daily_hours = ?52, compliance_standard_weekly_hours = ?53
         WHERE id = ?54",
        params![
            s.full_name,
            s.email,
            s.slack_user_id,
            s.preferred_language,
            s.theme_preference,
            s.expand_time_entry_details,
            s.email_notifications,
            s.notification_overdue_invoices,
            s.notification_task_assigned,
            s.notification_task_comments,
            s.notification_weekly_summary,
            s.notification_remind_to_log,
            s.reminder_to_log_time,
            s.notification_missed_clock_in,
            s.smart_notifications_enabled,
            s.smart_notify_no_tracking,
            s.smart_notify_long_timer,
            s.smart_notify_daily_summary,
            s.smart_notify_browser,
            s.smart_notify_break_reminder,
            s.smart_notify_break_interval_minutes,
            s.smart_notify_end_of_day,
            s.smart_notify_end_of_day_time,
            s.smart_notify_missed_clock_in,
            s.smart_notify_missed_clock_in_at,
            s.smart_notify_no_tracking_after,
            s.smart_notify_summary_at,
            s.timezone,
            s.timezone_source,
            s.date_format,
            s.time_format,
            s.week_start_day,
            s.calendar_default_view,
            s.time_rounding_enabled,
            s.time_rounding_minutes,
            s.time_rounding_method,
            s.time_rounding_minimum_minutes,
            s.pomodoro_length,
            s.pomodoro_short_break,
            s.pomodoro_long_break,
            s.pomodoro_long_break_interval,
            s.standard_hours_per_day.raw(),
            s.standard_hours_per_week.map(Dec4::raw),
            s.overtime_calculation_mode,
            s.overtime_include_weekends,
            s.daily_hour_limit_override.map(Dec4::raw),
            s.weekly_hour_limit_override.map(Dec4::raw),
            s.has_other_employers,
            s.other_employers_note,
            s.other_employers_declared_at,
            s.compliance_jurisdiction_preset,
            s.compliance_standard_daily_hours.map(Dec4::raw),
            s.compliance_standard_weekly_hours.map(Dec4::raw),
            id
        ],
    )?;
    Ok(())
}

fn as_bool(key: &str, value: &Value) -> Result<bool> {
    match value {
        Value::Bool(b) => Ok(*b),
        Value::Number(n) if n.as_i64() == Some(0) || n.as_i64() == Some(1) => {
            Ok(n.as_i64() == Some(1))
        }
        _ => Err(Error::field(key, "Choose yes or no.")),
    }
}

fn as_int(key: &str, value: &Value) -> Result<i64> {
    match value {
        Value::Number(n) => n
            .as_i64()
            .ok_or_else(|| Error::field(key, "Enter a whole number.")),
        Value::String(s) => s
            .trim()
            .parse()
            .map_err(|_| Error::field(key, "Enter a whole number.")),
        _ => Err(Error::field(key, "Enter a whole number.")),
    }
}

fn as_dec(key: &str, value: &Value) -> Result<Dec4> {
    serde_json::from_value::<Dec4>(value.clone()).map_err(|_| Error::field(key, "Enter a number."))
}

fn as_opt_dec(key: &str, value: &Value) -> Result<Option<Dec4>> {
    match value {
        Value::Null => Ok(None),
        Value::String(s) if s.trim().is_empty() => Ok(None),
        _ => as_dec(key, value).map(Some),
    }
}

fn as_opt_text(value: &Value) -> Option<String> {
    match value {
        Value::Null => None,
        Value::String(s) => rules::clean_option(s),
        _ => None,
    }
}

fn as_text(key: &str, value: &Value) -> Result<String> {
    match value {
        Value::String(s) => Ok(s.clone()),
        Value::Null => Ok(String::new()),
        _ => Err(Error::field(key, "This is not a text.")),
    }
}

fn as_opt_time(value: &Value) -> Option<String> {
    let text = match value {
        Value::String(s) => s.trim().to_owned(),
        _ => return None,
    };
    if rules::check_time_of_day(&text) {
        Some(text)
    } else {
        None
    }
}

/// Saves the settings of the person's own page; fields that are not sent stay as they are.
pub fn update_profile_settings(
    tx: &Tx,
    user: &User,
    input: &serde_json::Map<String, Value>,
) -> Result<ProfileSettings> {
    let mut s = profile_settings(tx, user.id)?;
    let before = s.clone();
    for (key, value) in input {
        match key.as_str() {
            "full_name" => {
                if let Some(text) = as_opt_text(value) {
                    s.full_name = Some(text);
                }
            }
            "email" => {
                if let Some(text) = as_opt_text(value) {
                    rules::check_email(&text)?;
                    s.email = Some(text);
                }
            }
            "slack_user_id" => {
                s.slack_user_id = as_opt_text(value);
                if let Some(slack) = &s.slack_user_id {
                    let other: Option<i64> = tx
                        .query_row(
                            "SELECT id FROM users WHERE slack_user_id = ?1 AND id <> ?2",
                            params![slack, user.id],
                            |x| x.get(0),
                        )
                        .optional()?;
                    if other.is_some() {
                        return Err(Error::field(
                            "slack_user_id",
                            "That Slack user ID is already linked to another account.",
                        ));
                    }
                }
            }
            "preferred_language" => {
                s.preferred_language = as_opt_text(value)
                    .filter(|l| rules::LANGUAGES.contains(&l.to_lowercase().as_str()))
                    .map(|l| l.to_lowercase());
            }
            "theme_preference" => {
                s.theme_preference = as_opt_text(value).filter(|t| t == "light" || t == "dark");
            }
            "expand_time_entry_details" => s.expand_time_entry_details = as_bool(key, value)?,
            "email_notifications" => s.email_notifications = as_bool(key, value)?,
            "notification_overdue_invoices" => {
                s.notification_overdue_invoices = as_bool(key, value)?
            }
            "notification_task_assigned" => s.notification_task_assigned = as_bool(key, value)?,
            "notification_task_comments" => s.notification_task_comments = as_bool(key, value)?,
            "notification_weekly_summary" => s.notification_weekly_summary = as_bool(key, value)?,
            "notification_remind_to_log" => s.notification_remind_to_log = as_bool(key, value)?,
            "reminder_to_log_time" => s.reminder_to_log_time = as_opt_time(value),
            "notification_missed_clock_in" => s.notification_missed_clock_in = as_bool(key, value)?,
            "smart_notifications_enabled" => s.smart_notifications_enabled = as_bool(key, value)?,
            "smart_notify_no_tracking" => s.smart_notify_no_tracking = as_bool(key, value)?,
            "smart_notify_long_timer" => s.smart_notify_long_timer = as_bool(key, value)?,
            "smart_notify_daily_summary" => s.smart_notify_daily_summary = as_bool(key, value)?,
            "smart_notify_browser" => s.smart_notify_browser = as_bool(key, value)?,
            "smart_notify_break_reminder" => s.smart_notify_break_reminder = as_bool(key, value)?,
            "smart_notify_break_interval_minutes" => {
                let n = as_int(key, value)?;
                s.smart_notify_break_interval_minutes = n.clamp(15, 240);
            }
            "smart_notify_end_of_day" => s.smart_notify_end_of_day = as_bool(key, value)?,
            "smart_notify_end_of_day_time" => s.smart_notify_end_of_day_time = as_opt_time(value),
            "smart_notify_missed_clock_in" => s.smart_notify_missed_clock_in = as_bool(key, value)?,
            "smart_notify_missed_clock_in_at" => {
                s.smart_notify_missed_clock_in_at = as_opt_time(value)
            }
            "smart_notify_no_tracking_after" => {
                s.smart_notify_no_tracking_after = as_opt_time(value)
            }
            "smart_notify_summary_at" => s.smart_notify_summary_at = as_opt_time(value),
            "timezone" => {
                let text = as_text(key, value)?;
                let text = text.trim();
                if text == "auto" {
                    s.timezone_source = "auto".to_owned();
                } else if text.is_empty() {
                    s.timezone = None;
                    s.timezone_source = "auto".to_owned();
                } else {
                    rules::check_timezone(text)?;
                    s.timezone = Some(text.to_owned());
                    s.timezone_source = "manual".to_owned();
                }
            }
            "timezone_source" => {
                let text = as_text(key, value)?;
                if text == "auto" || text == "manual" {
                    s.timezone_source = text;
                }
            }
            "date_format" => {
                s.date_format =
                    as_opt_text(value).filter(|d| rules::DATE_FORMATS.contains(&d.as_str()));
            }
            "time_format" => {
                s.time_format = as_opt_text(value).filter(|d| d == "12h" || d == "24h");
            }
            "week_start_day" => {
                let n = as_int(key, value)?;
                if (0..=6).contains(&n) {
                    s.week_start_day = n;
                }
            }
            "calendar_default_view" => {
                s.calendar_default_view =
                    as_opt_text(value).filter(|v| v == "day" || v == "week" || v == "month");
            }
            "time_rounding_enabled" => s.time_rounding_enabled = as_bool(key, value)?,
            "time_rounding_minutes" => {
                let n = as_int(key, value)?;
                if rules::ROUNDING_MINUTES.contains(&n) {
                    s.time_rounding_minutes = n;
                }
            }
            "time_rounding_method" => {
                let text = as_text(key, value)?;
                if rules::ROUNDING_METHODS.contains(&text.as_str()) {
                    s.time_rounding_method = text;
                }
            }
            "time_rounding_minimum_minutes" => {
                let n = as_int(key, value)?;
                if rules::ROUNDING_MINIMUM.contains(&n) {
                    s.time_rounding_minimum_minutes = n;
                }
            }
            "pomodoro_length" => {
                let n = as_int(key, value)?;
                if (5..=120).contains(&n) {
                    s.pomodoro_length = n;
                }
            }
            "pomodoro_short_break" => {
                let n = as_int(key, value)?;
                if (1..=60).contains(&n) {
                    s.pomodoro_short_break = n;
                }
            }
            "pomodoro_long_break" => {
                let n = as_int(key, value)?;
                if (5..=60).contains(&n) {
                    s.pomodoro_long_break = n;
                }
            }
            "pomodoro_long_break_interval" => {
                let n = as_int(key, value)?;
                if (2..=10).contains(&n) {
                    s.pomodoro_long_break_interval = n;
                }
            }
            "standard_hours_per_day" => {
                let v = as_dec(key, value)?;
                if v < Dec4::parse("0.5")? || v > Dec4::parse("24")? {
                    return Err(Error::field(
                        "standard_hours_per_day",
                        "Standard hours per day must be between 0.5 and 24",
                    ));
                }
                s.standard_hours_per_day = v;
            }
            "standard_hours_per_week" => match as_opt_dec(key, value)? {
                Some(v) => {
                    if v < Dec4::parse("1")? || v > Dec4::parse("168")? {
                        return Err(Error::field(
                            "standard_hours_per_week",
                            "Standard hours per week must be between 1 and 168",
                        ));
                    }
                    s.standard_hours_per_week = Some(v);
                }
                None => s.standard_hours_per_week = None,
            },
            "overtime_calculation_mode" => {
                let text = as_text(key, value)?;
                if text == "daily" || text == "weekly" {
                    s.overtime_calculation_mode = text;
                }
            }
            "overtime_include_weekends" => s.overtime_include_weekends = as_bool(key, value)?,
            "daily_hour_limit_override" => match as_opt_dec(key, value)? {
                Some(v) => {
                    if v < Dec4::parse("1")? || v > Dec4::parse("24")? {
                        return Err(Error::field(
                            "daily_hour_limit_override",
                            "Daily hour limit must be between 1 and 24",
                        ));
                    }
                    s.daily_hour_limit_override = Some(v);
                }
                None => s.daily_hour_limit_override = None,
            },
            "weekly_hour_limit_override" => match as_opt_dec(key, value)? {
                Some(v) => {
                    if v < Dec4::parse("1")? || v > Dec4::parse("168")? {
                        return Err(Error::field(
                            "weekly_hour_limit_override",
                            "Weekly hour limit must be between 1 and 168",
                        ));
                    }
                    s.weekly_hour_limit_override = Some(v);
                }
                None => s.weekly_hour_limit_override = None,
            },
            "has_other_employers" => {
                s.has_other_employers = as_bool(key, value)?;
                if s.has_other_employers && s.other_employers_declared_at.is_none() {
                    s.other_employers_declared_at = Some(tx.now());
                }
            }
            "other_employers_note" => s.other_employers_note = as_opt_text(value),
            "compliance_jurisdiction_preset" => {
                s.compliance_jurisdiction_preset = as_opt_text(value)
                    .filter(|v| matches!(v.as_str(), "custom" | "belgium" | "eu_generic"));
            }
            "compliance_standard_daily_hours" => match as_opt_dec(key, value)? {
                Some(v) => {
                    if v < Dec4::parse("1")? || v > Dec4::parse("12")? {
                        return Err(Error::field(
                            "compliance_standard_daily_hours",
                            "Standard daily hours must be between 1 and 12",
                        ));
                    }
                    s.compliance_standard_daily_hours = Some(v);
                }
                None => s.compliance_standard_daily_hours = None,
            },
            "compliance_standard_weekly_hours" => match as_opt_dec(key, value)? {
                Some(v) => {
                    if v < Dec4::parse("1")? || v > Dec4::parse("60")? {
                        return Err(Error::field(
                            "compliance_standard_weekly_hours",
                            "Standard weekly hours must be between 1 and 60",
                        ));
                    }
                    s.compliance_standard_weekly_hours = Some(v);
                }
                None => s.compliance_standard_weekly_hours = None,
            },
            _ => {}
        }
    }
    write_profile_settings(tx, user.id, &s)?;
    let username = s.username.clone();
    tx.log(
        Change::updated("user", user.id, &username)
            .describe("Updated user settings")
            .before(&before)
            .after(&s),
    )?;
    Ok(s)
}

/// Saves the edit profile form (name, language, e-mail, password). `password_hash` is already made.
pub fn update_profile(
    tx: &Tx,
    user: &User,
    input: &serde_json::Map<String, Value>,
    password_hash: Option<String>,
) -> Result<(ProfileView, bool)> {
    let old = profile_view(tx, user.id)?;
    let mut full_name = old.full_name.clone();
    let mut email = old.email.clone();
    let mut language = old.preferred_language.clone();
    let mut slack = old.slack_user_id.clone();
    for (key, value) in input {
        match key.as_str() {
            "full_name" => full_name = as_opt_text(value).map(|t| t.chars().take(200).collect()),
            "email" => {
                email = as_opt_text(value);
                if let Some(e) = &email {
                    rules::check_email(e)?;
                }
            }
            "preferred_language" => {
                language = as_opt_text(value)
                    .filter(|l| rules::LANGUAGES.contains(&l.to_lowercase().as_str()))
                    .map(|l| l.to_lowercase());
            }
            "slack_user_id" => {
                slack = as_opt_text(value);
                if let Some(text) = &slack {
                    let other: Option<i64> = tx
                        .query_row(
                            "SELECT id FROM users WHERE slack_user_id = ?1 AND id <> ?2",
                            params![text, user.id],
                            |x| x.get(0),
                        )
                        .optional()?;
                    if other.is_some() {
                        return Err(Error::field(
                            "slack_user_id",
                            "That Slack user ID is already linked to another account.",
                        ));
                    }
                }
            }
            _ => {}
        }
    }
    tx.execute(
        "UPDATE users SET full_name = ?1, email = ?2, preferred_language = ?3, slack_user_id = ?4 WHERE id = ?5",
        params![full_name, email, language, slack, user.id],
    )?;
    let changed_password = password_hash.is_some();
    if let Some(hash) = password_hash {
        tx.execute(
            "UPDATE users SET password_hash = ?1 WHERE id = ?2",
            params![hash, user.id],
        )?;
        twb_core::auth::end_sessions(tx, user.id, None)?;
    }
    let new = profile_view(tx, user.id)?;
    tx.log(
        Change::updated("user", user.id, &new.username)
            .describe("Profile updated")
            .before(&old)
            .after(&new),
    )?;
    Ok((new, changed_password))
}

/// `PATCH /api/preferences` of the old API.
pub fn update_preferences(
    tx: &Tx,
    user: &User,
    input: &serde_json::Map<String, Value>,
) -> Result<()> {
    let mut theme: Option<Option<String>> = None;
    let mut email_notifications: Option<bool> = None;
    let mut timezone: Option<Option<String>> = None;
    let mut source: Option<String> = None;
    let mut view: Option<Option<String>> = None;
    let mut colors: Vec<(&str, Option<Option<String>>)> = Vec::new();
    for (key, value) in input {
        match key.as_str() {
            "theme_preference" => {
                let text = as_opt_text(value);
                match text.as_deref() {
                    None | Some("system") => theme = Some(None),
                    Some("light") | Some("dark") => theme = Some(text),
                    Some(_) => {}
                }
            }
            "email_notifications" => email_notifications = Some(as_bool(key, value)?),
            "timezone" => {
                let text = as_text(key, value)?;
                let text = text.trim();
                if text.is_empty() || text == "system" {
                    timezone = Some(None);
                } else {
                    rules::check_timezone(text)?;
                    timezone = Some(Some(text.to_owned()));
                }
            }
            "timezone_source" => {
                let text = as_opt_text(value).unwrap_or_else(|| "auto".to_owned());
                if text != "auto" && text != "manual" {
                    return Err(Error::field(
                        "timezone_source",
                        "Invalid timezone_source: must be auto or manual",
                    ));
                }
                source = Some(text);
            }
            "calendar_color_events" => colors.push((key.as_str(), color_value(key, value)?)),
            "calendar_color_tasks" => colors.push((key.as_str(), color_value(key, value)?)),
            "calendar_color_time_entries" => colors.push((key.as_str(), color_value(key, value)?)),
            "calendar_default_view" => {
                let text = as_opt_text(value);
                match text.as_deref() {
                    None => view = Some(None),
                    Some(v) if v == "day" || v == "week" || v == "month" => view = Some(text),
                    Some(_) => {
                        return Err(Error::field(
                            "calendar_default_view",
                            "Invalid calendar_default_view: must be day, week, month, or null",
                        ));
                    }
                }
            }
            _ => {}
        }
    }
    if let Some(t) = theme {
        tx.execute(
            "UPDATE users SET theme_preference = ?1 WHERE id = ?2",
            params![t, user.id],
        )?;
    }
    if let Some(e) = email_notifications {
        tx.execute(
            "UPDATE users SET email_notifications = ?1 WHERE id = ?2",
            params![e, user.id],
        )?;
    }
    if let Some(tz) = timezone {
        tx.execute(
            "UPDATE users SET timezone = ?1 WHERE id = ?2",
            params![tz, user.id],
        )?;
    }
    if let Some(s) = source {
        tx.execute(
            "UPDATE users SET timezone_source = ?1 WHERE id = ?2",
            params![s, user.id],
        )?;
    }
    if let Some(v) = view {
        tx.execute(
            "UPDATE users SET calendar_default_view = ?1 WHERE id = ?2",
            params![v, user.id],
        )?;
    }
    for (column, value) in colors {
        let column = match column {
            "calendar_color_events" => "calendar_color_events",
            "calendar_color_tasks" => "calendar_color_tasks",
            _ => "calendar_color_time_entries",
        };
        tx.execute(
            &format!("UPDATE users SET {column} = ?1 WHERE id = ?2"),
            params![value, user.id],
        )?;
    }
    Ok(())
}

fn color_value(key: &str, value: &Value) -> Result<Option<Option<String>>> {
    match value {
        Value::Null => Ok(Some(None)),
        Value::String(s) if s.is_empty() => Ok(Some(None)),
        Value::String(s) if rules::check_hex_color(s) => Ok(Some(Some(s.clone()))),
        _ => Err(Error::field(
            key,
            format!("Invalid {key}: must be null or hex color (#RRGGBB)"),
        )),
    }
}

// ---------------------------------------------------------------- theme

const THEMES: &[(&str, &str, &str)] = &[
    (
        "default",
        "Default",
        "Steel blue primary with slate neutrals.",
    ),
    ("ocean", "Ocean", "Cool blues inspired by deep water."),
    (
        "forest",
        "Forest",
        "Calm greens for focused, grounded sessions.",
    ),
    (
        "sunset",
        "Sunset",
        "Warm oranges and reds for the end of the day.",
    ),
    (
        "lavender",
        "Lavender",
        "Soft purples for a relaxed, creative mood.",
    ),
    (
        "rose",
        "Rose",
        "Bold roses and pinks for a vibrant workspace.",
    ),
    (
        "slate",
        "Slate",
        "Neutral, professional greys that fade into the background.",
    ),
    (
        "high_contrast",
        "High contrast",
        "Strong contrast for easier reading.",
    ),
];

const ACCENTS: &[&str] = &[
    "#1b4d89", "#3b82f6", "#0ea5e9", "#06b6d4", "#10b981", "#16a34a", "#eab308", "#f59e0b",
    "#c2410c", "#e11d48", "#7c3aed",
];

#[derive(Debug, Clone, Serialize, TS)]
pub struct ThemeView {
    pub ok: bool,
    pub current: CurrentTheme,
    pub themes: Vec<ThemeInfo>,
    pub accent_presets: Vec<String>,
    pub css: String,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct CurrentTheme {
    pub theme_name: String,
    pub accent_color: Option<String>,
    pub sidebar_style: String,
    pub font_size: String,
    pub border_radius: String,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct ThemeInfo {
    pub name: String,
    pub label: String,
    pub description: String,
}

type ThemeColumns = (
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
);

fn current_theme(r: &Reader, user_id: i64) -> Result<CurrentTheme> {
    let (name, accent, sidebar, font, radius): ThemeColumns = r.query_row(
        "SELECT theme_name, theme_accent_color, theme_sidebar_style, theme_font_size, theme_border_radius
         FROM users WHERE id = ?1",
        [user_id],
        |x| Ok((x.get(0)?, x.get(1)?, x.get(2)?, x.get(3)?, x.get(4)?)),
    )?;
    Ok(CurrentTheme {
        theme_name: name.unwrap_or_else(|| "default".to_owned()),
        accent_color: accent,
        sidebar_style: sidebar.unwrap_or_else(|| "default".to_owned()),
        font_size: font.unwrap_or_else(|| "base".to_owned()),
        border_radius: radius.unwrap_or_else(|| "default".to_owned()),
    })
}

fn theme_css(current: &CurrentTheme) -> String {
    let accent = current.accent_color.clone().unwrap_or_else(|| {
        match current.theme_name.as_str() {
            "ocean" => "#0ea5e9",
            "forest" => "#16a34a",
            "sunset" => "#ea580c",
            "lavender" => "#7c3aed",
            "rose" => "#e11d48",
            "slate" => "#475569",
            _ => "#1b4d89",
        }
        .to_owned()
    });
    format!(
        "<style id=\"tt-theme-vars\">\n  --color-accent: {accent};\n  --font-size-base: {};\n</style>",
        match current.font_size.as_str() {
            "sm" => "14px",
            "lg" => "18px",
            _ => "16px",
        }
    )
}

pub fn theme_view(r: &Reader, user_id: i64) -> Result<ThemeView> {
    let current = current_theme(r, user_id)?;
    Ok(ThemeView {
        ok: true,
        css: theme_css(&current),
        current,
        themes: THEMES
            .iter()
            .map(|(name, label, description)| ThemeInfo {
                name: (*name).to_owned(),
                label: (*label).to_owned(),
                description: (*description).to_owned(),
            })
            .collect(),
        accent_presets: ACCENTS.iter().map(|s| (*s).to_owned()).collect(),
    })
}

pub fn save_theme(
    tx: &Tx,
    user: &User,
    input: &serde_json::Map<String, Value>,
) -> Result<ThemeView> {
    let current = current_theme(tx, user.id)?;
    let theme_name = match input.get("theme_name") {
        Some(v) => {
            let text = as_text("theme_name", v)?.trim().to_lowercase();
            let text = if text.is_empty() {
                "default".to_owned()
            } else {
                text
            };
            if !THEMES.iter().any(|t| t.0 == text) {
                return Err(Error::field("theme_name", "There is no such theme."));
            }
            text
        }
        None => current.theme_name.clone(),
    };
    let accent = match input.get("accent_color") {
        Some(Value::Null) => None,
        Some(v) => match as_opt_text(v) {
            None => None,
            Some(text) => {
                if !rules::check_hex_color(&text) {
                    return Err(Error::field("accent_color", "Enter a colour like #1b4d89."));
                }
                Some(text.to_lowercase())
            }
        },
        None => current.accent_color.clone(),
    };
    let sidebar = match input.get("sidebar_style") {
        Some(v) => {
            let text = as_text("sidebar_style", v)?;
            if !["default", "compact", "minimal"].contains(&text.as_str()) {
                return Err(Error::field(
                    "sidebar_style",
                    "Choose default, compact or minimal.",
                ));
            }
            text
        }
        None => current.sidebar_style.clone(),
    };
    let font = match input.get("font_size") {
        Some(v) => {
            let text = as_text("font_size", v)?;
            if !["sm", "base", "lg"].contains(&text.as_str()) {
                return Err(Error::field("font_size", "Choose sm, base or lg."));
            }
            text
        }
        None => current.font_size.clone(),
    };
    let radius = match input.get("border_radius") {
        Some(v) => {
            let text = as_text("border_radius", v)?;
            if !["none", "default", "full"].contains(&text.as_str()) {
                return Err(Error::field(
                    "border_radius",
                    "Choose none, default or full.",
                ));
            }
            text
        }
        None => current.border_radius.clone(),
    };
    tx.execute(
        "UPDATE users SET theme_name = ?1, theme_accent_color = ?2, theme_sidebar_style = ?3,
             theme_font_size = ?4, theme_border_radius = ?5 WHERE id = ?6",
        params![theme_name, accent, sidebar, font, radius, user.id],
    )?;
    let after = theme_view(tx, user.id)?;
    tx.log(
        Change::updated("user", user.id, &user.username)
            .describe("Updated theme")
            .before(&current)
            .after(&after.current),
    )?;
    Ok(after)
}

/// Saves the keyboard shortcuts of one person (`users.keyboard_shortcuts_overrides`) with a check
/// and an activity log row. `None` puts the defaults back.
pub fn set_shortcut_overrides(tx: &Tx, user_id: i64, overrides: Option<&str>) -> Result<()> {
    let username: Option<String> = tx
        .query_row("SELECT username FROM users WHERE id = ?1", [user_id], |x| {
            x.get(0)
        })
        .optional()?;
    let Some(username) = username else {
        return Err(Error::not_found("User not found"));
    };
    if let Some(text) = overrides {
        let value: Value = serde_json::from_str(text)
            .map_err(|_| Error::field("overrides", "The shortcuts cannot be read."))?;
        let Some(object) = value.as_object() else {
            return Err(Error::field("overrides", "overrides must be an object"));
        };
        if object.values().any(|v| !v.is_string()) {
            return Err(Error::field(
                "overrides",
                "Every shortcut must be a key name.",
            ));
        }
    }
    let before: Option<String> = tx
        .query_row(
            "SELECT keyboard_shortcuts_overrides FROM users WHERE id = ?1",
            [user_id],
            |x| x.get(0),
        )
        .optional()?
        .flatten();
    tx.execute(
        "UPDATE users SET keyboard_shortcuts_overrides = ?1 WHERE id = ?2",
        params![overrides, user_id],
    )?;
    let describe = |value: &Option<String>| -> Value {
        match value {
            Some(text) => json!({"keyboard_shortcuts_overrides": text}),
            None => json!({"keyboard_shortcuts_overrides": null}),
        }
    };
    let after = overrides.map(str::to_owned);
    tx.log(
        Change::updated("user", user_id, &username)
            .describe("Updated keyboard shortcuts")
            .before(&describe(&before))
            .after(&describe(&after)),
    )?;
    Ok(())
}

/// Moves `users.last_seen_at` for a chat heartbeat. Presence is not an edit a person makes, so it
/// writes no activity log row (the same as the session touch in core).
/// Records that this person dismissed a smart notice of a kind on a local day.
/// True when the marker was new; safe to call twice.
pub fn record_smart_notification_dismissal(
    tx: &Tx,
    user_id: i64,
    kind: &str,
    local_date: &str,
) -> Result<bool> {
    let added = tx.execute(
        "INSERT OR IGNORE INTO user_smart_notification_dismissals (user_id, local_date, kind, dismissed_at)
         VALUES (?1, ?2, ?3, ?4)",
        params![user_id, local_date, kind, tx.now()],
    )?;
    Ok(added == 1)
}

/// Sets the Slack user id of a person (the Slack attendance connector of belgium calls this).
pub fn set_slack_user_id(tx: &Tx, user_id: i64, slack_user_id: &str) -> Result<()> {
    tx.execute(
        "UPDATE users SET slack_user_id = ?1 WHERE id = ?2",
        params![slack_user_id, user_id],
    )?;
    Ok(())
}

pub fn touch_last_seen(tx: &Tx, user_id: i64, now: Instant) -> Result<()> {
    let changed = tx.execute(
        "UPDATE users SET last_seen_at = ?1 WHERE id = ?2",
        params![now, user_id],
    )?;
    if changed == 0 {
        return Err(Error::not_found("User not found"));
    }
    Ok(())
}

// ---------------------------------------------------------------- second step of sign-in

fn sealing_secret(r: &Reader, stored: Option<String>) -> Result<Option<String>> {
    match stored {
        Some(s) if !s.is_empty() && s != twb_core::TWO_FACTOR_RESET_MARKER => match r.unseal(&s) {
            Ok(secret) => Ok(Some(secret)),
            // A key from another computer cannot open this secret. No code of the old app works.
            Err(_) => Ok(None),
        },
        _ => Ok(None),
    }
}

/// True when the person still has the second step switched on, but must set it up again: the
/// secret cannot be read (restored without the old key) or the setup was never finished.
pub fn two_factor_reset_needed(
    enabled: bool,
    stored: Option<&str>,
    confirmed: Option<Instant>,
) -> bool {
    enabled && (confirmed.is_none() || stored == Some(twb_core::TWO_FACTOR_RESET_MARKER))
}

pub fn two_factor_status(r: &Reader, user_id: i64) -> Result<TwoFactorStatus> {
    let (enabled, stored, confirmed): (bool, Option<String>, Option<Instant>) = r.query_row(
        "SELECT two_factor_enabled, two_factor_secret, two_factor_confirmed_at FROM users WHERE id = ?1",
        [user_id],
        |x| Ok((x.get(0)?, x.get(1)?, x.get(2)?)),
    )?;
    let remaining: i64 = r.query_row(
        "SELECT count(*) FROM user_recovery_codes WHERE user_id = ?1 AND used_at IS NULL",
        [user_id],
        |x| x.get(0),
    )?;
    let reset_needed = two_factor_reset_needed(enabled, stored.as_deref(), confirmed);
    let shown_enabled = enabled && !reset_needed;
    let secret = if shown_enabled {
        None
    } else {
        sealing_secret(r, stored)?
    };
    let username: String =
        r.query_row("SELECT username FROM users WHERE id = ?1", [user_id], |x| {
            x.get(0)
        })?;
    let uri = secret.as_deref().map(|s| provisioning_uri(&username, s));
    Ok(TwoFactorStatus {
        enabled: shown_enabled,
        confirmed_at: confirmed,
        secret,
        provisioning_uri: uri,
        recovery_codes_remaining: remaining,
    })
}

fn provisioning_uri(username: &str, secret: &str) -> String {
    let encode = |text: &str| -> String {
        text.chars()
            .map(|c| {
                if c.is_ascii_alphanumeric() || "-._~".contains(c) {
                    c.to_string()
                } else {
                    format!("%{:02X}", c as u32)
                }
            })
            .collect()
    };
    format!(
        "otpauth://totp/Time%20Will%20Bill:{}?secret={}&issuer=Time%20Will%20Bill",
        encode(username),
        secret
    )
}

/// Makes a secret when the person has none yet and gives it back (for the setup screen).
pub fn ensure_two_factor_secret(tx: &Tx, user_id: i64) -> Result<(String, String)> {
    let stored: Option<String> = tx.query_row(
        "SELECT two_factor_secret FROM users WHERE id = ?1",
        [user_id],
        |x| x.get(0),
    )?;
    let secret = match sealing_secret(tx, stored)? {
        Some(s) => s,
        None => {
            let secret = totp::new_secret(&auth::random_token());
            let sealed = tx.seal(&secret)?;
            tx.execute(
                "UPDATE users SET two_factor_secret = ?1 WHERE id = ?2",
                params![sealed, user_id],
            )?;
            secret
        }
    };
    let username: String =
        tx.query_row("SELECT username FROM users WHERE id = ?1", [user_id], |x| {
            x.get(0)
        })?;
    Ok((secret.clone(), provisioning_uri(&username, &secret)))
}

fn wrong_code() -> Error {
    Error::new(
        twb_core::axum::http::StatusCode::UNAUTHORIZED,
        "wrong_code",
        "Invalid authentication code.",
    )
    .and_field("code", "Invalid authentication code.")
}

fn normalize_recovery(code: &str) -> String {
    code.chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .map(|c| c.to_ascii_uppercase())
        .collect()
}

fn recovery_alphabet() -> &'static [u8] {
    b"ABCDEFGHJKLMNPQRSTUVWXYZ23456789"
}

fn new_recovery_codes() -> Vec<String> {
    let random = auth::random_token();
    let mut bytes = random.bytes().cycle();
    let mut out = Vec::with_capacity(10);
    for _ in 0..10 {
        let code: String = (0..8)
            .map(|_| {
                recovery_alphabet()
                    [(bytes.next().unwrap_or(0) as usize) % recovery_alphabet().len()]
                    as char
            })
            .collect();
        out.push(format!("{}-{}", &code[..4], &code[4..]));
    }
    out
}

fn use_recovery_code(tx: &Tx, user_id: i64, code: &str) -> Result<bool> {
    let normalized = normalize_recovery(code);
    if normalized.len() < 6 {
        return Ok(false);
    }
    let hash = auth::token_hash(tx, &normalized);
    let found: Option<i64> = tx
        .query_row(
            "SELECT id FROM user_recovery_codes WHERE user_id = ?1 AND code_hash = ?2 AND used_at IS NULL",
            params![user_id, &hash],
            |x| x.get(0),
        )
        .optional()?;
    if let Some(id) = found {
        tx.execute(
            "UPDATE user_recovery_codes SET used_at = ?1 WHERE id = ?2",
            params![tx.now(), id],
        )?;
        Ok(true)
    } else {
        Ok(false)
    }
}

fn verify_totp(secret: &str, code: &str, now: Instant) -> bool {
    totp::verify(secret, code, now.unix())
}

pub fn enable_two_factor(tx: &Tx, user: &User, code: &str) -> Result<Vec<String>> {
    let (secret, _) = ensure_two_factor_secret(tx, user.id)?;
    if !verify_totp(&secret, code, tx.now()) {
        return Err(wrong_code());
    }
    tx.execute(
        "UPDATE users SET two_factor_enabled = 1, two_factor_confirmed_at = ?1 WHERE id = ?2",
        params![tx.now(), user.id],
    )?;
    tx.execute(
        "DELETE FROM user_recovery_codes WHERE user_id = ?1",
        [user.id],
    )?;
    let now = tx.now();
    let codes = new_recovery_codes();
    for code in &codes {
        let hash = auth::token_hash(tx, &normalize_recovery(code));
        tx.execute(
            "INSERT INTO user_recovery_codes (user_id, code_hash, created_at) VALUES (?1, ?2, ?3)",
            params![user.id, hash, now],
        )?;
    }
    tx.log(Change::new("2fa_enabled", "user", user.id, &user.username))?;
    Ok(codes)
}

pub fn disable_two_factor(tx: &Tx, user: &User, code: &str) -> Result<()> {
    let (enabled, stored, confirmed): (bool, Option<String>, Option<Instant>) = tx.query_row(
        "SELECT two_factor_enabled, two_factor_secret, two_factor_confirmed_at FROM users WHERE id = ?1",
        [user.id],
        |x| Ok((x.get(0)?, x.get(1)?, x.get(2)?)),
    )?;
    if !enabled {
        return Ok(());
    }
    if two_factor_reset_needed(enabled, stored.as_deref(), confirmed) {
        return Err(Error::invalid(
            "Set up two-step sign-in again. It is still needed.",
        ));
    }
    let secret = sealing_secret(tx, stored)?.unwrap_or_default();
    let ok = verify_totp(&secret, code, tx.now()) || use_recovery_code(tx, user.id, code)?;
    if !ok {
        return Err(wrong_code());
    }
    tx.execute(
        "UPDATE users SET two_factor_enabled = 0, two_factor_confirmed_at = NULL, two_factor_secret = NULL WHERE id = ?1",
        [user.id],
    )?;
    tx.execute(
        "DELETE FROM user_recovery_codes WHERE user_id = ?1",
        [user.id],
    )?;
    tx.log(Change::new("2fa_disabled", "user", user.id, &user.username))?;
    Ok(())
}

/// The check core calls during sign-in. `Ok(false)`: wrong code.
pub fn check_second_step(tx: &Tx, user_id: i64, code: &str) -> Result<bool> {
    let (enabled, stored, username): (bool, Option<String>, String) = tx.query_row(
        "SELECT two_factor_enabled, two_factor_secret, username FROM users WHERE id = ?1",
        [user_id],
        |x| Ok((x.get(0)?, x.get(1)?, x.get(2)?)),
    )?;
    if !enabled {
        return Ok(false);
    }
    // When the secret cannot be opened (a key from another computer), recovery codes are still
    // tried: they may hold the one-time code of a restore.
    let secret = sealing_secret(tx, stored)?;
    if let Some(secret) = secret.as_deref()
        && verify_totp(secret, code, tx.now())
    {
        tx.log(Change::new("login_2fa", "user", user_id, &username))?;
        return Ok(true);
    }
    if use_recovery_code(tx, user_id, code)? {
        tx.log(Change::new(
            "login_2fa_recovery",
            "user",
            user_id,
            &username,
        ))?;
        return Ok(true);
    }
    Ok(false)
}

/// Checks the short-lived token that an app sign-in gets when the second step is needed.
pub fn temp_token_user(r: &Reader, token: &str) -> Option<i64> {
    let text = open_token(r, token)?;
    let mut parts = text.splitn(3, ':');
    if parts.next() != Some("api_2fa") {
        return None;
    }
    let uid = parts.next()?.parse::<i64>().ok()?;
    let until = parts.next()?.parse::<i64>().ok()?;
    if until < r.now().unix() {
        return None;
    }
    Some(uid)
}

pub fn app_login_scopes(user: &User) -> String {
    if user.is_admin {
        return "admin:all".to_owned();
    }
    if user.portal_only || (user.client_portal_enabled && user.client_id.is_some()) {
        return "read:invoices,read:payments,read:clients,read:projects".to_owned();
    }
    "read:projects,write:projects,read:time_entries,write:time_entries,read:invoices,write:invoices,\
     read:clients,write:clients,read:tasks,write:tasks,read:payments,write:payments,\
     read:contacts,write:contacts,read:expenses,write:expenses,read:reports"
        .to_owned()
}

pub fn mint_app_token(tx: &Tx, user: &User) -> Result<String> {
    let scopes = app_login_scopes(user);
    let list: Vec<&str> = scopes
        .split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect();
    let name = format!("App login - {}", user.username);
    let expires = auth::app_token_expiry(tx);
    let (_, plain) = auth::create_api_token(tx, user.id, &name, &list, expires)?;
    Ok(plain)
}

// ---------------------------------------------------------------- see as

pub fn see_as(r: &Reader, target_id: i64) -> Result<SeeAs> {
    let Some(user) = User::load(r, target_id)? else {
        return Err(Error::not_found("User not found"));
    };
    let disabled: String = r.setting("disabled_module_ids")?;
    let disabled: BTreeSet<String> = serde_json::from_str(&disabled).unwrap_or_default();
    let who = modules::Who {
        is_admin: user.is_admin,
        is_super_admin: user.is_super_admin,
        hidden_by_role: &user.hidden_modules_by_role,
    };
    let enabled: Vec<String> = modules::MODULES
        .iter()
        .map(|m| m.id)
        .filter(|id| modules::is_enabled(id, &disabled, &who))
        .map(str::to_owned)
        .collect();
    let module_names: Vec<String> = enabled
        .iter()
        .filter_map(|id| modules::module(id).map(|m| m.name.to_owned()))
        .collect();
    Ok(SeeAs {
        user_id: user.id,
        username: user.username.clone(),
        full_name: user.full_name.clone(),
        role: user.role.clone(),
        roles: role_briefs(r, target_id)?,
        permissions: user.permissions.iter().cloned().collect(),
        modules: enabled,
        module_names,
        see_prices: user.see_prices(),
        see_costs: user.see_costs(),
        is_admin: user.is_admin,
        is_super_admin: user.is_super_admin,
    })
}

// ---------------------------------------------------------------- export (CSV, Excel)

pub fn users_table(
    r: &Reader,
    user: &User,
    filter: &UserFilter,
    q: Option<&str>,
    sort: Option<&str>,
) -> Result<Table> {
    let mut conditions = vec!["1=1".to_owned()];
    let mut values: Vec<twb_core::rusqlite::types::Value> = Vec::new();
    if let Some(active) = filter.active {
        conditions.push(format!("u.is_active = {}", if active { 1 } else { 0 }));
    }
    if let Some(role) = &filter.role {
        conditions.push("u.role = ?".to_owned());
        values.push(twb_core::rusqlite::types::Value::Text(role.clone()));
    }
    let query = q.map(str::trim).filter(|s| !s.is_empty());
    if let Some(text) = query {
        let like = format!(
            "%{}%",
            text.replace('\\', "\\\\")
                .replace('%', "\\%")
                .replace('_', "\\_")
        );
        conditions.push(
            "(twb_lower(u.username) LIKE twb_lower(?) ESCAPE '\\' OR twb_lower(u.full_name) LIKE twb_lower(?) ESCAPE '\\' OR twb_lower(u.email) LIKE twb_lower(?) ESCAPE '\\')"
                .to_owned(),
        );
        for _ in 0..3 {
            values.push(twb_core::rusqlite::types::Value::Text(like.clone()));
        }
    }
    let (name, direction) = match sort.filter(|s| !s.is_empty()) {
        Some(s) => match s.strip_prefix('-') {
            Some(n) => (n, "DESC"),
            None => (s, "ASC"),
        },
        None => ("username", "ASC"),
    };
    let order = match name {
        "username" => "u.username",
        "full_name" => "u.full_name",
        "email" => "u.email",
        "role" => "u.role",
        "created_at" => "u.created_at",
        "last_login" => "u.last_login",
        "is_active" => "u.is_active",
        "total_hours" => HOURS_SQL,
        "cost_rate" if user.see_costs() => COST_SQL,
        _ => {
            return Err(Error::field(
                "sort",
                "This list cannot be sorted like that.",
            ));
        }
    };
    let sql = format!(
        "SELECT {USER_SELECT} FROM users u WHERE {} ORDER BY {order} {direction}",
        conditions.join(" AND ")
    );
    let now = r.now();
    let mut stmt = r.prepare(&sql)?;
    let rows = stmt
        .query_map(twb_core::rusqlite::params_from_iter(values), |row| {
            row_to_user(r, row, now)
        })?
        .collect::<twb_core::rusqlite::Result<Vec<_>>>()?;
    let mut table = Table::new(
        "Users",
        vec![
            Column::new("id", "ID"),
            Column::new("username", "Username"),
            Column::new("full_name", "Full name"),
            Column::new("email", "Email"),
            Column::new("role", "Role"),
            Column::new("roles", "Roles"),
            Column::new("is_active", "Active"),
            Column::new("created_at", "Created"),
            Column::new("last_login", "Last login"),
            Column::new("total_hours", "Total hours").decimals(2),
            Column::new("cost_rate", "Cost per hour").cost().decimals(4),
        ],
    );
    for row in rows {
        let roles = row
            .roles
            .iter()
            .map(|x| x.name.clone())
            .collect::<Vec<_>>()
            .join(", ");
        table.row(vec![
            row.id.into(),
            row.username.into(),
            row.full_name.into(),
            row.email.into(),
            row.role.into(),
            roles.into(),
            row.is_active.into(),
            row.created_at.into(),
            row.last_login.into(),
            row.total_hours.into(),
            row.cost_rate.into(),
        ]);
    }
    Ok(table)
}

pub fn export_format(what: Option<&str>) -> Result<ExportFormat> {
    match what.unwrap_or("csv").trim().to_ascii_lowercase().as_str() {
        "csv" => Ok(ExportFormat::Csv),
        "xlsx" | "excel" => Ok(ExportFormat::Xlsx),
        "json" => Ok(ExportFormat::Json),
        _ => Err(Error::field("format", "Choose csv, xlsx or json.")),
    }
}

/// Fields an import gives a person (the Harvest move). No invite mail, no notices.
pub struct ImportUser {
    pub username: String,
    pub email: Option<String>,
    pub full_name: Option<String>,
    pub is_active: bool,
    pub password_hash: String,
}

/// Import mode: makes a local person with the given fields and logs it (`Loaded from Harvest`).
/// No invite mail, no notices, no role change. Safe to call twice only when the caller checked.
pub fn import_user(tx: &Tx, new: ImportUser) -> Result<i64> {
    let now = tx.now();
    tx.execute(
        "INSERT INTO users (username, email, full_name, role, created_at, is_active, password_hash,
             email_notifications, auth_provider)
         VALUES (?1, ?2, ?3, 'user', ?4, ?5, ?6, 0, 'local')",
        params![
            new.username,
            new.email,
            new.full_name,
            now,
            new.is_active,
            new.password_hash
        ],
    )?;
    let id = tx.last_insert_rowid();
    tx.log(
        Change::created("user", id, &new.username)
            .describe("Loaded from Harvest")
            .after(&json!({"username": new.username, "email": new.email})),
    )?;
    Ok(id)
}
