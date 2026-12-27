//! Reading and writing `api_tokens`, the table of this area.

use serde::Serialize;
use ts_rs::TS;
use twb_core::rusqlite::types::Value as Sql;
use twb_core::rusqlite::{OptionalExtension, Row, params, params_from_iter};
use twb_core::{Audience, Change, Error, Instant, ListQuery, Page, Reader, Result, Tx, User, auth};

use crate::rules;

/// One API key, as the screens and the old model show it.
#[derive(Debug, Clone, Serialize, TS)]
pub struct ApiTokenRow {
    pub id: i64,
    pub name: String,
    pub description: Option<String>,
    pub token_prefix: String,
    pub scopes: Vec<String>,
    pub created_at: Instant,
    pub expires_at: Option<Instant>,
    pub last_used_at: Option<Instant>,
    pub is_active: bool,
    pub usage_count: i64,
    pub user_id: i64,
    /// The user name of the owner; the old screen showed the related user.
    pub username: String,
    /// `active`, `expired` or `inactive`, as the old screen showed it.
    pub status: String,
}

const SELECT: &str = "SELECT t.id, t.name, t.description, t.token_prefix, t.scopes, t.created_at,
    t.expires_at, t.last_used_at, t.is_active, t.usage_count, t.user_id, u.username
    FROM api_tokens t JOIN users u ON u.id = t.user_id";

fn read_row(row: &Row, now: Instant) -> twb_core::rusqlite::Result<ApiTokenRow> {
    let scopes: String = row.get(4)?;
    let is_active: bool = row.get(8)?;
    let expires_at: Option<Instant> = row.get(6)?;
    Ok(ApiTokenRow {
        id: row.get(0)?,
        name: row.get(1)?,
        description: row.get(2)?,
        token_prefix: row.get(3)?,
        scopes: rules::split_scopes(&scopes),
        created_at: row.get(5)?,
        expires_at,
        last_used_at: row.get(7)?,
        is_active,
        usage_count: row.get(9)?,
        user_id: row.get(10)?,
        username: row.get(11)?,
        status: rules::token_status(is_active, expires_at, now).to_owned(),
    })
}

pub fn find(r: &Reader, id: i64) -> Result<Option<ApiTokenRow>> {
    let now = r.now();
    Ok(
        r.query_row(&format!("{SELECT} WHERE t.id = ?1"), [id], |row| {
            read_row(row, now)
        })
        .optional()?,
    )
}

pub fn get(r: &Reader, id: i64) -> Result<ApiTokenRow> {
    find(r, id)?.ok_or_else(|| Error::not_found("Token not found"))
}

fn order_by(sort: Option<&str>) -> Result<String> {
    let wanted = sort
        .filter(|s| !s.trim().is_empty())
        .unwrap_or("-created_at");
    let (name, direction) = match wanted.strip_prefix('-') {
        Some(name) => (name, "DESC"),
        None => (wanted, "ASC"),
    };
    let column = match name {
        "name" => "t.name",
        "username" => "u.username",
        "created_at" => "t.created_at",
        "last_used_at" => "t.last_used_at",
        "usage_count" => "t.usage_count",
        "token_prefix" => "t.token_prefix",
        "is_active" => "t.is_active",
        _ => {
            return Err(Error::field(
                "sort",
                "This list cannot be sorted like that.",
            ));
        }
    };
    Ok(format!(" ORDER BY {column} {direction}, t.id DESC"))
}

/// One page of keys, newest first unless `?sort=` says else. `hide_admin_owners` hides the keys
/// of administrators from a person who is not an administrator.
pub fn page(r: &Reader, query: &ListQuery, hide_admin_owners: bool) -> Result<Page<ApiTokenRow>> {
    let page = query.page.unwrap_or(1).max(1);
    let per_page = query
        .per_page
        .unwrap_or(25)
        .clamp(1, twb_core::list::MAX_PER_PAGE);
    let mut where_sql = String::from("1=1");
    let mut values: Vec<Sql> = Vec::new();
    if hide_admin_owners {
        where_sql.push_str(
            " AND NOT EXISTS (SELECT 1 FROM users ou WHERE ou.id = t.user_id AND (ou.role = 'admin' OR EXISTS (
                 SELECT 1 FROM user_roles ur JOIN roles ro ON ro.id = ur.role_id
                 WHERE ur.user_id = ou.id AND ro.name IN ('admin', 'super_admin'))))",
        );
    }
    if let Some(q) = query.q.as_deref().map(str::trim).filter(|q| !q.is_empty()) {
        let like = format!(
            "%{}%",
            q.replace('\\', "\\\\")
                .replace('%', "\\%")
                .replace('_', "\\_")
        );
        where_sql.push_str(
            " AND (twb_lower(t.name) LIKE twb_lower(?) ESCAPE '\\' \
              OR twb_lower(coalesce(t.description, '')) LIKE twb_lower(?) ESCAPE '\\' \
              OR twb_lower(u.username) LIKE twb_lower(?) ESCAPE '\\' \
              OR twb_lower(t.token_prefix) LIKE twb_lower(?) ESCAPE '\\')",
        );
        for _ in 0..4 {
            values.push(Sql::Text(like.clone()));
        }
    }
    let total: i64 = r.query_row(
        &format!(
            "SELECT count(*) FROM api_tokens t JOIN users u ON u.id = t.user_id WHERE {where_sql}"
        ),
        params_from_iter(values.iter()),
        |row| row.get(0),
    )?;
    let now = r.now();
    let sql = format!(
        "{SELECT} WHERE {where_sql}{} LIMIT {per_page} OFFSET {}",
        order_by(query.sort.as_deref())?,
        (i64::from(page) - 1) * i64::from(per_page)
    );
    let mut q = r.prepare(&sql)?;
    let items = q
        .query_map(params_from_iter(values.iter()), |row| read_row(row, now))?
        .collect::<twb_core::rusqlite::Result<_>>()?;
    Ok(Page {
        items,
        total,
        page,
        per_page,
    })
}

pub struct NewToken {
    pub user_id: i64,
    pub name: String,
    pub description: Option<String>,
    pub scopes: String,
    pub expires_at: Option<Instant>,
}

fn audience(user_id: i64) -> Audience {
    Audience::new().user(user_id).or_can("manage_api_tokens")
}

/// Makes a key and returns it with its plain text. The plain text is shown once.
pub fn create(tx: &Tx, actor: &User, new: NewToken) -> Result<(ApiTokenRow, String)> {
    let list: Vec<&str> = new
        .scopes
        .split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect();
    let (id, plain) = auth::create_api_token(tx, new.user_id, &new.name, &list, new.expires_at)?;
    tx.execute(
        "UPDATE api_tokens SET description = ?1 WHERE id = ?2",
        params![new.description, id],
    )?;
    let row = get(tx, id)?;
    tx.log(
        Change::created("api_token", id, &row.name)
            .describe(format!("Made by {}", actor.username))
            .after(&row),
    )?;
    tx.event_for(
        "api_token.created",
        twb_core::serde_json::json!({"id": id, "token_id": id, "user_id": new.user_id}),
        &audience(new.user_id),
    )?;
    Ok((row, plain))
}

pub fn toggle(tx: &Tx, actor: &User, id: i64) -> Result<ApiTokenRow> {
    let old = get(tx, id)?;
    if !actor.is_admin && User::load(tx, old.user_id)?.is_some_and(|owner| owner.is_admin) {
        return Err(Error::forbidden());
    }
    let active = !old.is_active;
    tx.execute(
        "UPDATE api_tokens SET is_active = ?1 WHERE id = ?2",
        params![active, id],
    )?;
    let row = get(tx, id)?;
    tx.log(
        Change::updated("api_token", id, &row.name)
            .describe(format!("Changed by {}", actor.username))
            .before(&old)
            .after(&row),
    )?;
    Ok(row)
}

pub fn delete(tx: &Tx, actor: &User, id: i64) -> Result<()> {
    let old = get(tx, id)?;
    if !actor.is_admin && User::load(tx, old.user_id)?.is_some_and(|owner| owner.is_admin) {
        return Err(Error::forbidden());
    }
    tx.execute("DELETE FROM api_tokens WHERE id = ?1", [id])?;
    tx.log(
        Change::deleted("api_token", id, &old.name)
            .describe(format!("Deleted by {}", actor.username))
            .before(&old),
    )
}

struct RawToken {
    name: String,
    description: Option<String>,
    token_prefix: String,
    user_id: i64,
    scopes: String,
    is_active: bool,
    ip_whitelist: Option<String>,
}

fn raw(tx: &Tx, id: i64) -> Result<RawToken> {
    tx.query_row(
        "SELECT id, name, description, token_prefix, user_id, scopes, is_active, ip_whitelist
         FROM api_tokens WHERE id = ?1",
        [id],
        |row| {
            Ok(RawToken {
                name: row.get(1)?,
                description: row.get(2)?,
                token_prefix: row.get(3)?,
                user_id: row.get(4)?,
                scopes: row.get(5)?,
                is_active: row.get(6)?,
                ip_whitelist: row.get(7)?,
            })
        },
    )
    .optional()?
    .ok_or_else(|| Error::not_found("Token not found"))
}

/// Revokes a key: the owner or an administrator may do it.
pub fn revoke(tx: &Tx, actor: &User, id: i64) -> Result<ApiTokenRow> {
    let old = raw(tx, id)?;
    if actor.id != old.user_id && !actor.is_admin {
        return Err(Error::not_found("Token not found"));
    }
    let before = get(tx, id)?;
    if old.is_active {
        tx.execute("UPDATE api_tokens SET is_active = 0 WHERE id = ?1", [id])?;
        tx.log(
            Change::updated("api_token", id, &old.name)
                .describe(format!("Revoked by {}", actor.username))
                .before(&before)
                .after(&get(tx, id)?),
        )?;
    }
    let row = get(tx, id)?;
    tx.event_for(
        "api_token.revoked",
        twb_core::serde_json::json!({"id": id, "token_id": id, "user_id": old.user_id}),
        &audience(old.user_id),
    )?;
    Ok(row)
}

pub struct Rotated {
    pub new_row: ApiTokenRow,
    pub old_row: ApiTokenRow,
    pub plain: String,
    pub old_token_id: i64,
    pub new_token_id: i64,
    pub user_id: i64,
}

/// Replaces a key with a new one of the same scopes; the old one stops working.
/// As the old service, only the owner may rotate the key.
pub fn rotate(tx: &Tx, actor: &User, id: i64) -> Result<Rotated> {
    let old = raw(tx, id)?;
    if actor.id != old.user_id {
        return Err(Error::not_found("Token not found"));
    }
    let before = get(tx, id)?;
    let list: Vec<&str> = old
        .scopes
        .split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect();
    let name = format!("{} (rotated)", old.name);
    let description = Some(format!("Rotated from token {}...", old.token_prefix));
    // The new key ends when the old one ends.
    let (new_id, plain) = auth::create_api_token(tx, old.user_id, &name, &list, before.expires_at)?;
    tx.execute(
        "UPDATE api_tokens SET description = ?1, ip_whitelist = ?2 WHERE id = ?3",
        params![description, old.ip_whitelist, new_id],
    )?;
    let new_prefix: String = tx.query_row(
        "SELECT token_prefix FROM api_tokens WHERE id = ?1",
        [new_id],
        |row| row.get(0),
    )?;
    let old_description = format!(
        "{} (Rotated and replaced by {new_prefix}...)",
        old.description.unwrap_or_default()
    )
    .trim()
    .to_owned();
    tx.execute(
        "UPDATE api_tokens SET is_active = 0, description = ?1 WHERE id = ?2",
        params![old_description, id],
    )?;
    let new_row = get(tx, new_id)?;
    let old_row = get(tx, id)?;
    tx.log(
        Change::updated("api_token", id, &old_row.name)
            .describe(format!(
                "Rotated by {}; replaced by token {new_id}",
                actor.username
            ))
            .before(&before)
            .after(&old_row),
    )?;
    tx.log(
        Change::created("api_token", new_id, &new_row.name)
            .describe(format!("Rotated from token {id} by {}", actor.username))
            .after(&new_row),
    )?;
    tx.event_for(
        "api_token.rotated",
        twb_core::serde_json::json!({
            "id": new_id, "old_token_id": id, "new_token_id": new_id, "user_id": old.user_id
        }),
        &audience(old.user_id),
    )?;
    Ok(Rotated {
        new_row,
        old_row,
        plain,
        old_token_id: id,
        new_token_id: new_id,
        user_id: old.user_id,
    })
}

/// Active keys that end in the next `days` days, nearest end first. `hide_admin_owners` hides
/// the keys of administrators from a person who is not an administrator.
pub fn expiring(r: &Reader, days: i64, hide_admin_owners: bool) -> Result<Vec<ApiTokenRow>> {
    let now = r.now();
    let until = now.add_seconds(days.max(0).saturating_mul(86_400));
    let hidden = if hide_admin_owners {
        "AND NOT EXISTS (SELECT 1 FROM users ou WHERE ou.id = t.user_id AND (ou.role = 'admin' OR EXISTS (
            SELECT 1 FROM user_roles ur JOIN roles ro ON ro.id = ur.role_id
            WHERE ur.user_id = ou.id AND ro.name IN ('admin', 'super_admin'))))"
    } else {
        ""
    };
    let mut q = r.prepare(&format!(
        "{SELECT} WHERE t.is_active = 1 AND t.expires_at IS NOT NULL
         AND t.expires_at > ?1 AND t.expires_at <= ?2 {hidden} ORDER BY t.expires_at, t.id"
    ))?;
    let rows = q.query_map(params![now, until], |row| read_row(row, now))?;
    Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
}

/// Listener for `user.purging` (users area): removes the API keys of a deleted or erased person.
pub fn on_user_purging(
    tx: &Tx,
    payload: &twb_core::serde_json::Value,
) -> Result<twb_core::serde_json::Value> {
    let user_id = payload
        .get("id")
        .and_then(twb_core::serde_json::Value::as_i64)
        .ok_or_else(|| Error::internal("user.purging needs id"))?;
    tx.execute("DELETE FROM api_tokens WHERE user_id = ?1", [user_id])?;
    Ok(twb_core::serde_json::Value::Null)
}
