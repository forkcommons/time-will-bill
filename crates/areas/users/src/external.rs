//! Public functions for sign-in from outside services (OIDC, SAML, LDAP) and SCIM 2.0.
//! The area `sso` calls these; it keeps its own tables and never writes `users` or `user_roles`.

use rusqlite::{OptionalExtension, params};
use serde_json::{Value, json};
use twb_core::{Audience, Change, Error, Instant, Reader, Result, Tx};

const ADMIN_ROLES: [&str; 2] = ["admin", "super_admin"];

fn is_event_declared(r: &Reader, name: &str) -> bool {
    r.registry().events.contains(name)
}

fn emit_user_event(tx: &Tx, name: &str, payload: Value, user_id: i64) -> Result<()> {
    if is_event_declared(tx, name) {
        tx.event_for(
            name,
            payload,
            &Audience::new().user(user_id).or_can("view_users"),
        )?;
    }
    Ok(())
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

// ---------------------------------------------------------------- outside sign-in provisioning

pub struct ExternalProvision {
    pub provider: String,
    pub subject: String,
    pub issuer: String,
    pub email: Option<String>,
    pub full_name: Option<String>,
    pub groups: Vec<String>,
    pub admin_emails: Vec<String>,
    pub admin_groups: Vec<String>,
    pub username: Option<String>,
}

type IdentityRow = (
    String,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
);

pub struct Provisioned {
    pub user_id: Option<i64>,
    pub created: bool,
    pub error: Option<&'static str>,
}

fn normalize_provisioned_username(
    username: Option<&str>,
    email: Option<&str>,
    subject: &str,
) -> String {
    if let Some(name) = username.map(str::trim).filter(|s| !s.is_empty()) {
        return name.to_owned();
    }
    if let Some(mail) = email.filter(|m| m.contains('@'))
        && let Some((local, _)) = mail.split_once('@')
        && !local.is_empty()
    {
        return local.to_owned();
    }
    let tail: String = subject
        .chars()
        .rev()
        .take(8)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect();
    format!(
        "user-{}",
        if tail.is_empty() {
            "unknown".into()
        } else {
            tail
        }
    )
}

/// True when the name belongs to a deleted account and may not be taken again.
pub fn username_reserved(r: &Reader, username: &str) -> Result<bool> {
    Ok(r.query_row(
        "SELECT EXISTS (SELECT 1 FROM deleted_usernames WHERE username = ?1)",
        [username.trim().to_lowercase()],
        |x| x.get(0),
    )?)
}

/// True when another account already uses this name. `except` leaves one account out.
pub fn is_username_taken(r: &Reader, username: &str, except: Option<i64>) -> Result<bool> {
    Ok(r.query_row(
        "SELECT EXISTS (SELECT 1 FROM users WHERE username = ?1 AND id <> ?2)",
        params![username.trim().to_lowercase(), except.unwrap_or(-1)],
        |x| x.get(0),
    )?)
}

/// Find or create the local account of a person who signed in through an outside service.
pub fn provision_external(tx: &Tx, input: &ExternalProvision) -> Result<Provisioned> {
    let provider = input.provider.trim().to_lowercase();
    let subject = input.subject.trim().to_owned();
    let issuer = input.issuer.trim().to_owned();
    let email = input
        .email
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned);
    let full_name = input
        .full_name
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned);
    if subject.is_empty() || issuer.is_empty() {
        return Ok(Provisioned {
            user_id: None,
            created: false,
            error: Some("invalid_identity"),
        });
    }
    let username =
        normalize_provisioned_username(input.username.as_deref(), email.as_deref(), &subject);

    let find = |sql: &str, a: &str, b: &str| -> Result<Option<i64>> {
        Ok(tx.query_row(sql, params![a, b], |r| r.get(0)).optional()?)
    };
    let mut user_id: Option<i64> = find(
        "SELECT id FROM users WHERE external_issuer = ?1 AND external_subject = ?2",
        &issuer,
        &subject,
    )?;
    if user_id.is_none() && provider == "oidc" {
        user_id = find(
            "SELECT id FROM users WHERE oidc_issuer = ?1 AND oidc_sub = ?2",
            &issuer,
            &subject,
        )?;
    }
    if user_id.is_none()
        && let Some(mail) = email.as_deref()
    {
        user_id = tx
            .query_row("SELECT id FROM users WHERE email = ?1", [mail], |r| {
                r.get(0)
            })
            .optional()?;
    }
    if user_id.is_none() {
        user_id = tx
            .query_row(
                "SELECT id FROM users WHERE username = ?1",
                [&username],
                |r| r.get(0),
            )
            .optional()?;
    }

    let now = tx.now();
    let mut created = false;
    let user_id = match user_id {
        Some(id) => {
            let (provider_now, ext_issuer, ext_subject, oidc_issuer, oidc_sub, email_now, full_now): IdentityRow =
                tx.query_row(
                "SELECT auth_provider, external_issuer, external_subject, oidc_issuer, oidc_sub, email, full_name
                 FROM users WHERE id = ?1",
                [id],
                |r| {
                    Ok((
                        r.get(0)?,
                        r.get(1)?,
                        r.get(2)?,
                        r.get(3)?,
                        r.get(4)?,
                        r.get(5)?,
                        r.get(6)?,
                    ))
                },
            )?;
            let mut changed = false;
            let mut next_provider = provider_now.clone();
            let mut next_ext_issuer = ext_issuer.clone();
            let mut next_ext_subject = ext_subject.clone();
            let mut next_oidc_issuer = oidc_issuer.clone();
            let mut next_oidc_sub = oidc_sub.clone();
            let mut next_email = email_now.clone();
            let mut next_full = full_now.clone();
            if provider_now != provider {
                next_provider = provider.clone();
                changed = true;
            }
            if ext_issuer.is_none() || ext_subject.is_none() {
                next_ext_issuer = Some(issuer.clone());
                next_ext_subject = Some(subject.clone());
                changed = true;
            }
            if provider == "oidc" && (oidc_issuer.is_none() || oidc_sub.is_none()) {
                next_oidc_issuer = Some(issuer.clone());
                next_oidc_sub = Some(subject.clone());
                changed = true;
            }
            if let Some(mail) = &email
                && email_now.as_deref() != Some(mail.as_str())
            {
                next_email = Some(mail.clone());
                changed = true;
            }
            if let Some(name) = &full_name
                && full_now.as_deref() != Some(name.as_str())
            {
                next_full = Some(name.clone());
                changed = true;
            }
            if changed {
                tx.execute(
                    "UPDATE users SET auth_provider = ?1, external_issuer = ?2, external_subject = ?3,
                         oidc_issuer = ?4, oidc_sub = ?5, email = ?6, full_name = ?7 WHERE id = ?8",
                    params![
                        next_provider,
                        next_ext_issuer,
                        next_ext_subject,
                        next_oidc_issuer,
                        next_oidc_sub,
                        next_email,
                        next_full,
                        id
                    ],
                )?;
                tx.log(
                    Change::updated("user", id, &username)
                        .describe(format!("{provider} sign-in updated the linked account")),
                )?;
            }
            id
        }
        None => {
            let allow = if tx.registry().settings.contains_key("allow_self_register") {
                tx.setting::<bool>("allow_self_register").unwrap_or(false)
            } else {
                false
            };
            if !allow {
                return Ok(Provisioned {
                    user_id: None,
                    created: false,
                    error: Some("self_registration_disabled"),
                });
            }
            if username_reserved(tx, &username)? {
                return Ok(Provisioned {
                    user_id: None,
                    created: false,
                    error: Some("deleted_username_reserved"),
                });
            }
            let hours = default_hours(tx);
            let oidc_issuer = (provider == "oidc").then_some(issuer.clone());
            let oidc_sub = (provider == "oidc").then_some(subject.clone());
            tx.execute(
                "INSERT INTO users (username, email, full_name, role, created_at, is_active, auth_provider,
                     external_issuer, external_subject, oidc_issuer, oidc_sub, standard_hours_per_day)
                 VALUES (?1, ?2, ?3, 'user', ?4, 1, ?5, ?6, ?7, ?8, ?9, ?10)",
                params![
                    username,
                    email,
                    full_name,
                    now,
                    provider,
                    issuer,
                    subject,
                    oidc_issuer,
                    oidc_sub,
                    hours
                ],
            )?;
            let id = tx.last_insert_rowid();
            tx.execute(
                "INSERT OR IGNORE INTO user_roles (user_id, role_id, assigned_at)
                 SELECT ?1, id, ?2 FROM roles WHERE name = 'user'",
                params![id, now],
            )?;
            created = true;
            tx.log(
                Change::created("user", id, &username)
                    .describe(format!("{provider} sign-in created the account")),
            )?;
            emit_user_event(
                tx,
                "user.created",
                json!({"id": id, "username": username, "role": "user"}),
                id,
            )?;
            id
        }
    };

    // Admin mapping: an admin group or an admin e-mail promotes the role.
    let promote = input
        .admin_groups
        .iter()
        .any(|group| !group.is_empty() && input.groups.iter().any(|g| g == group))
        || email.as_ref().is_some_and(|mail| {
            input
                .admin_emails
                .iter()
                .any(|a| a.eq_ignore_ascii_case(mail))
        });
    if promote {
        let role = legacy_role(tx, user_id)?;
        if role != "admin" {
            tx.execute("UPDATE users SET role = 'admin' WHERE id = ?1", [user_id])?;
            tx.log(
                Change::updated("user", user_id, &username)
                    .describe(format!("{provider} sign-in granted administrator")),
            )?;
            emit_user_event(
                tx,
                "user.updated",
                json!({"id": user_id, "username": username, "role": "admin"}),
                user_id,
            )?;
        }
    }

    Ok(Provisioned {
        user_id: Some(user_id),
        created,
        error: None,
    })
}

// ---------------------------------------------------------------- administrators and roles

/// The number of active administrators, optionally not counting one person.
pub fn active_admin_count(r: &Reader, exclude: Option<i64>) -> Result<i64> {
    Ok(r.query_row(
        "SELECT count(*) FROM users u WHERE u.is_active = 1 AND u.id <> ?1 AND (u.role = 'admin' OR EXISTS (
             SELECT 1 FROM user_roles ur JOIN roles roles ON roles.id = ur.role_id
             WHERE ur.user_id = u.id AND roles.name IN ('admin', 'super_admin')))",
        [exclude.unwrap_or(-1)],
        |x| x.get(0),
    )?)
}

pub fn user_is_effective_admin(r: &Reader, user_id: i64) -> Result<bool> {
    Ok(r.query_row(
        "SELECT EXISTS (SELECT 1 FROM users u WHERE u.id = ?1 AND (u.role = 'admin' OR EXISTS (
             SELECT 1 FROM user_roles ur JOIN roles roles ON roles.id = ur.role_id
             WHERE ur.user_id = u.id AND roles.name IN ('admin', 'super_admin'))))",
        [user_id],
        |x| x.get(0),
    )?)
}

/// True when taking admin or activity from this person leaves the program without an active admin.
pub fn would_lock_out_last_admin(
    r: &Reader,
    user_id: i64,
    remain_active: bool,
    remain_admin: bool,
) -> Result<bool> {
    let is_active_admin: bool = r.query_row(
        "SELECT is_active = 1 AND (role = 'admin' OR EXISTS (
             SELECT 1 FROM user_roles ur JOIN roles roles ON roles.id = ur.role_id
             WHERE ur.user_id = users.id AND roles.name IN ('admin', 'super_admin'))) FROM users WHERE id = ?1",
        [user_id],
        |x| x.get(0),
    )?;
    if !is_active_admin || (remain_active && remain_admin) {
        return Ok(false);
    }
    Ok(active_admin_count(r, Some(user_id))? == 0)
}

/// The old `role` column of one account.
pub fn legacy_role(r: &Reader, user_id: i64) -> Result<String> {
    Ok(
        r.query_row("SELECT role FROM users WHERE id = ?1", [user_id], |x| {
            x.get(0)
        })?,
    )
}

pub fn set_legacy_role(tx: &Tx, user_id: i64, role: &str) -> Result<()> {
    tx.execute(
        "UPDATE users SET role = ?1 WHERE id = ?2",
        params![role, user_id],
    )?;
    Ok(())
}

/// Role names of one account from `user_roles` (roles with names, not ids).
pub fn user_role_names(r: &Reader, user_id: i64) -> Result<Vec<String>> {
    let mut q = r.prepare(
        "SELECT roles.name FROM user_roles ur JOIN roles roles ON roles.id = ur.role_id WHERE ur.user_id = ?1",
    )?;
    let rows = q.query_map([user_id], |x| x.get(0))?;
    Ok(rows.collect::<rusqlite::Result<Vec<String>>>()?)
}

/// Adds a named role to an account; true when it was not assigned before.
pub fn add_role_named(tx: &Tx, user_id: i64, role: &str) -> Result<bool> {
    let added = tx.execute(
        "INSERT OR IGNORE INTO user_roles (user_id, role_id, assigned_at)
         SELECT ?1, id, ?3 FROM roles WHERE name = ?2",
        params![user_id, role, tx.now()],
    )?;
    Ok(added > 0)
}

/// Removes a named role from an account; true when it was assigned before.
pub fn remove_role_named(tx: &Tx, user_id: i64, role: &str) -> Result<bool> {
    let removed = tx.execute(
        "DELETE FROM user_roles WHERE user_id = ?1 AND role_id = (SELECT id FROM roles WHERE name = ?2)",
        params![user_id, role],
    )?;
    Ok(removed > 0)
}

/// Group-to-role sync of an outside sign-in. `target_names`: roles the groups ask for now;
/// `mapped_names`: every role that the map could give (only these are taken away in sync mode).
pub fn sync_group_roles(
    tx: &Tx,
    user_id: i64,
    target_names: &[String],
    mapped_names: &[String],
    sync_mode: bool,
    never_revoke: bool,
    description: &str,
) -> Result<bool> {
    let mut changed = false;
    for name in target_names {
        if add_role_named(tx, user_id, name)? {
            changed = true;
        }
    }
    let current = user_role_names(tx, user_id)?;
    let current_set: std::collections::BTreeSet<&str> =
        current.iter().map(String::as_str).collect();
    let target_set: std::collections::BTreeSet<&str> =
        target_names.iter().map(String::as_str).collect();
    let mapped_set: std::collections::BTreeSet<&str> =
        mapped_names.iter().map(String::as_str).collect();
    if sync_mode && !never_revoke {
        let removing_admin = current_set.contains("admin") || current_set.contains("super_admin");
        let keeps_admin = target_set.contains("admin") || target_set.contains("super_admin");
        let stays_admin = keeps_admin || legacy_role(tx, user_id)? == "admin";
        let blocked =
            removing_admin && !stays_admin && would_lock_out_last_admin(tx, user_id, true, false)?;
        for name in current_set.difference(&target_set) {
            if !mapped_set.contains(*name) {
                continue;
            }
            if blocked && ADMIN_ROLES.contains(name) {
                continue;
            }
            if remove_role_named(tx, user_id, name)? {
                changed = true;
            }
        }
    }
    if changed {
        let username = username_of(tx, user_id)?;
        tx.log(Change::updated("user", user_id, &username).describe(description))?;
        emit_user_event(
            tx,
            "user.updated",
            json!({"id": user_id, "username": username}),
            user_id,
        )?;
    }
    Ok(changed)
}

// ---------------------------------------------------------------- simple reads of an account

pub fn is_user_active(r: &Reader, id: i64) -> Result<bool> {
    Ok(
        r.query_row("SELECT is_active FROM users WHERE id = ?1", [id], |x| {
            x.get(0)
        })?,
    )
}

/// Is the account active, and does it need the second step?
pub fn login_state(r: &Reader, id: i64) -> Result<(bool, bool)> {
    Ok(r.query_row(
        "SELECT is_active, two_factor_enabled FROM users WHERE id = ?1",
        [id],
        |x| Ok((x.get(0)?, x.get(1)?)),
    )?)
}

pub fn username_of(r: &Reader, id: i64) -> Result<String> {
    Ok(
        r.query_row("SELECT username FROM users WHERE id = ?1", [id], |x| {
            x.get(0)
        })?,
    )
}

pub fn first_active_admin_id(r: &Reader) -> Result<Option<i64>> {
    Ok(r.query_row(
        "SELECT id FROM users WHERE is_active = 1 AND role = 'admin' ORDER BY id ASC LIMIT 1",
        [],
        |x| x.get(0),
    )
    .optional()?)
}

pub fn first_active_user_id(r: &Reader) -> Result<Option<i64>> {
    Ok(r.query_row(
        "SELECT id FROM users WHERE is_active = 1 ORDER BY id ASC LIMIT 1",
        [],
        |x| x.get(0),
    )
    .optional()?)
}

// ---------------------------------------------------------------- LDAP sign-in

pub struct LdapAccount {
    pub username: String,
    pub email: Option<String>,
    pub full_name: Option<String>,
    pub is_admin: bool,
}

/// Create or update the local account of a person who signed in through LDAP.
pub fn sync_ldap_user(tx: &Tx, auth: &LdapAccount) -> Result<Option<i64>> {
    let email = auth.email.as_deref().unwrap_or("").trim().to_lowercase();
    let username = auth.username.trim().to_lowercase();
    let mut user_id: Option<i64> = tx
        .query_row("SELECT id FROM users WHERE email = ?1", [&email], |r| {
            r.get(0)
        })
        .optional()?;
    let now = tx.now();
    let mut changed = false;
    if user_id.is_none() {
        if username_reserved(tx, &username)? {
            return Ok(None);
        }
        let role = if auth.is_admin { "admin" } else { "user" };
        let hours = default_hours(tx);
        tx.execute(
            "INSERT INTO users (username, email, full_name, role, created_at, is_active, auth_provider,
                 standard_hours_per_day)
             VALUES (?1, ?2, ?3, ?4, ?5, 1, 'ldap', ?6)",
            params![
                &username,
                &email,
                auth.full_name.as_deref(),
                role,
                now,
                hours
            ],
        )?;
        let id = tx.last_insert_rowid();
        tx.execute(
            "INSERT OR IGNORE INTO user_roles (user_id, role_id, assigned_at)
             SELECT ?1, id, ?2 FROM roles WHERE name = ?3",
            params![id, now, role],
        )?;
        tx.log(
            Change::created("user", id, &username).describe("LDAP sign-in created the account"),
        )?;
        if is_event_declared(tx, "user.created") {
            tx.event_for(
                "user.created",
                json!({"id": id, "username": username, "role": role}),
                &Audience::new().user(id).or_can("view_users"),
            )?;
        }
        user_id = Some(id);
    } else if let Some(id) = user_id {
        let (provider, current_username, current_full, current_email, current_role): (
            String,
            String,
            Option<String>,
            Option<String>,
            String,
        ) = tx.query_row(
            "SELECT auth_provider, username, full_name, email, role FROM users WHERE id = ?1",
            [id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
        )?;
        let mut next_username = current_username.clone();
        let mut next_full = current_full.clone();
        let mut next_email = current_email.clone();
        let mut next_role = current_role.clone();
        if provider != "ldap" {
            changed = true;
        }
        if !username.is_empty() && current_username != username {
            next_username = username.clone();
            changed = true;
        }
        if auth.full_name.is_some() && current_full != auth.full_name {
            next_full = auth.full_name.clone();
            changed = true;
        }
        if current_email.as_deref() != Some(email.as_str()) {
            next_email = Some(email.clone());
            changed = true;
        }
        if auth.is_admin {
            if current_role != "admin" {
                next_role = "admin".to_owned();
                changed = true;
            }
        } else if current_role == "admin" {
            let lock_out = would_lock_out_last_admin(tx, id, true, false)?;
            if !lock_out {
                next_role = "user".to_owned();
                changed = true;
            }
        }
        if changed {
            tx.execute(
                "UPDATE users SET auth_provider = 'ldap', username = ?1, full_name = ?2, email = ?3, role = ?4
                 WHERE id = ?5",
                params![next_username, next_full, next_email, next_role, id],
            )?;
            if auth.is_admin {
                tx.execute(
                    "INSERT OR IGNORE INTO user_roles (user_id, role_id, assigned_at)
                     SELECT ?1, id, ?2 FROM roles WHERE name = 'admin'",
                    params![id, now],
                )?;
            } else if next_role == "user" && current_role == "admin" {
                tx.execute(
                    "DELETE FROM user_roles WHERE user_id = ?1
                       AND role_id = (SELECT id FROM roles WHERE name = 'admin')",
                    [id],
                )?;
                tx.execute(
                    "INSERT OR IGNORE INTO user_roles (user_id, role_id, assigned_at)
                     SELECT ?1, id, ?2 FROM roles WHERE name = 'user'",
                    params![id, now],
                )?;
            }
            tx.log(
                Change::updated("user", id, &username).describe("LDAP sign-in updated the account"),
            )?;
            if is_event_declared(tx, "user.updated") {
                tx.event_for(
                    "user.updated",
                    json!({"id": id, "username": username, "role": next_role}),
                    &Audience::new().user(id).or_can("view_users"),
                )?;
            }
        }
    }
    Ok(user_id)
}

// ---------------------------------------------------------------- SCIM 2.0 users

#[derive(Debug, Clone)]
pub struct ScimUser {
    pub id: i64,
    pub username: String,
    pub email: Option<String>,
    pub full_name: Option<String>,
    pub is_active: bool,
    pub scim_external_id: Option<String>,
    pub created_at: Instant,
    pub last_login: Option<Instant>,
}

const SCIM_COLUMNS: &str =
    "id, username, email, full_name, is_active, scim_external_id, created_at, last_login";

fn read_scim(row: &rusqlite::Row) -> rusqlite::Result<ScimUser> {
    Ok(ScimUser {
        id: row.get(0)?,
        username: row.get(1)?,
        email: row.get(2)?,
        full_name: row.get(3)?,
        is_active: row.get(4)?,
        scim_external_id: row.get(5)?,
        created_at: row.get(6)?,
        last_login: row.get(7)?,
    })
}

pub fn load_scim_user(r: &Reader, id: i64) -> Result<Option<ScimUser>> {
    Ok(r.query_row(
        &format!("SELECT {SCIM_COLUMNS} FROM users WHERE id = ?1"),
        [id],
        read_scim,
    )
    .optional()?)
}

/// SCIM `GET /Users`: filter by user name and/or external id, with startIndex and count.
pub fn list_scim_users(
    r: &Reader,
    username_filter: Option<&str>,
    external_filter: Option<&str>,
    start_index: i64,
    count: i64,
) -> Result<(i64, Vec<ScimUser>)> {
    let mut sql = format!("SELECT {SCIM_COLUMNS} FROM users WHERE 1=1");
    let mut params_vec: Vec<rusqlite::types::Value> = Vec::new();
    if let Some(username) = username_filter {
        sql.push_str(" AND username = ?");
        params_vec.push(rusqlite::types::Value::Text(username.to_owned()));
    }
    if let Some(external) = external_filter {
        sql.push_str(&format!(
            " AND scim_external_id = ?{}",
            if username_filter.is_some() { 2 } else { 1 }
        ));
        params_vec.push(rusqlite::types::Value::Text(external.to_owned()));
    }
    let total: i64 = r.query_row(
        &format!("SELECT count(*) FROM ({sql})"),
        rusqlite::params_from_iter(params_vec.iter()),
        |x| x.get(0),
    )?;
    let mut rows = Vec::new();
    if count > 0 {
        sql.push_str(&format!(
            " ORDER BY id ASC LIMIT {count} OFFSET {}",
            start_index - 1
        ));
        let mut q = r.prepare(&sql)?;
        let mapped = q.query_map(rusqlite::params_from_iter(params_vec.iter()), read_scim)?;
        rows = mapped.collect::<rusqlite::Result<Vec<_>>>()?;
    }
    Ok((total, rows))
}

pub struct NewScimUser {
    pub username: String,
    pub email: Option<String>,
    pub full_name: Option<String>,
    pub external_id: Option<String>,
    pub is_active: bool,
}

pub fn create_scim_user(tx: &Tx, new: &NewScimUser) -> Result<ScimUser> {
    let now = tx.now();
    let hours = default_hours(tx);
    tx.execute(
        "INSERT INTO users (username, email, full_name, role, created_at, is_active,
             auth_provider, scim_external_id, standard_hours_per_day)
         VALUES (?1, ?2, ?3, 'user', ?4, ?5, 'scim', ?6, ?7)",
        params![
            &new.username,
            &new.email,
            &new.full_name,
            now,
            new.is_active,
            &new.external_id,
            hours
        ],
    )?;
    let id = tx.last_insert_rowid();
    tx.execute(
        "INSERT OR IGNORE INTO user_roles (user_id, role_id, assigned_at)
         SELECT ?1, id, ?2 FROM roles WHERE name = 'user'",
        params![id, now],
    )?;
    let user =
        load_scim_user(tx, id)?.ok_or_else(|| Error::internal("new SCIM user is missing"))?;
    log_scim_change(tx, true, &user, "SCIM user created")?;
    Ok(user)
}

pub struct ScimFields {
    pub username: String,
    pub email: Option<String>,
    pub full_name: Option<String>,
    pub external_id: Option<String>,
    pub is_active: bool,
}

pub fn save_scim_user(
    tx: &Tx,
    user_id: i64,
    fields: &ScimFields,
    description: &str,
) -> Result<ScimUser> {
    tx.execute(
        "UPDATE users SET username = ?1, email = ?2, full_name = ?3, scim_external_id = ?4, is_active = ?5
         WHERE id = ?6",
        params![
            &fields.username,
            &fields.email,
            &fields.full_name,
            &fields.external_id,
            fields.is_active,
            user_id
        ],
    )?;
    if !fields.is_active {
        tx.execute("DELETE FROM core_sessions WHERE user_id = ?1", [user_id])?;
    }
    let user = load_scim_user(tx, user_id)?.ok_or_else(|| Error::not_found("User not found"))?;
    log_scim_change(tx, false, &user, description)?;
    Ok(user)
}

fn log_scim_change(tx: &Tx, created: bool, user: &ScimUser, description: &str) -> Result<()> {
    if created {
        tx.log(
            Change::created("user", user.id, &user.username)
                .describe(description)
                .after(&json!({"username": user.username, "is_active": user.is_active})),
        )?;
        emit_user_event(
            tx,
            "user.created",
            json!({"id": user.id, "username": user.username, "role": "user"}),
            user.id,
        )?;
    } else {
        tx.log(
            Change::updated("user", user.id, &user.username)
                .describe(description)
                .after(&json!({"username": user.username, "is_active": user.is_active})),
        )?;
        emit_user_event(
            tx,
            "user.updated",
            json!({"id": user.id, "username": user.username}),
            user.id,
        )?;
    }
    Ok(())
}

// ---------------------------------------------------------------- OIDC admin screens

/// One account linked through OIDC, as the SSO overview lists them.
#[derive(Debug, Clone)]
pub struct OidcLinkedUser {
    pub id: i64,
    pub username: String,
    pub email: Option<String>,
    pub full_name: Option<String>,
    pub role: String,
    pub is_active: bool,
    pub last_login: Option<Instant>,
    pub oidc_sub: Option<String>,
}

pub fn oidc_linked_users(r: &Reader) -> Result<Vec<OidcLinkedUser>> {
    let mut q = r.prepare(
        "SELECT id, username, email, full_name, role, is_active, last_login, oidc_sub
         FROM users WHERE oidc_issuer IS NOT NULL AND oidc_sub IS NOT NULL
         ORDER BY last_login DESC",
    )?;
    let rows = q.query_map([], |row| {
        Ok(OidcLinkedUser {
            id: row.get(0)?,
            username: row.get(1)?,
            email: row.get(2)?,
            full_name: row.get(3)?,
            role: row.get(4)?,
            is_active: row.get(5)?,
            last_login: row.get(6)?,
            oidc_sub: row.get(7)?,
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
}

/// The SSO debug view of one account.
pub struct OidcDebugAccount {
    pub id: i64,
    pub username: String,
    pub email: Option<String>,
    pub full_name: Option<String>,
    pub role: String,
    pub is_active: bool,
    pub preferred_language: Option<String>,
    pub theme_preference: Option<String>,
    pub created_at: Instant,
    pub last_login: Option<Instant>,
    pub oidc_issuer: Option<String>,
    pub oidc_sub: Option<String>,
    pub auth_provider: String,
}

pub fn oidc_debug_account(r: &Reader, id: i64) -> Result<Option<OidcDebugAccount>> {
    Ok(r.query_row(
        "SELECT id, username, email, full_name, role, is_active, preferred_language, theme_preference,
                created_at, last_login, oidc_issuer, oidc_sub, auth_provider
         FROM users WHERE id = ?1",
        [id],
        |row| {
            Ok(OidcDebugAccount {
                id: row.get(0)?,
                username: row.get(1)?,
                email: row.get(2)?,
                full_name: row.get(3)?,
                role: row.get(4)?,
                is_active: row.get(5)?,
                preferred_language: row.get(6)?,
                theme_preference: row.get(7)?,
                created_at: row.get(8)?,
                last_login: row.get(9)?,
                oidc_issuer: row.get(10)?,
                oidc_sub: row.get(11)?,
                auth_provider: row.get(12)?,
            })
        },
    )
    .optional()?)
}
