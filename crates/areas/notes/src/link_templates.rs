//! Link templates: URL patterns built from client custom field values.

use serde::Serialize;
use ts_rs::TS;
use twb_core::rusqlite::{OptionalExtension, Row, params};
use twb_core::{Change, Error, Instant, ListQuery, Page, Reader, Result, Tx, User};

use crate::rules;

pub const DEFAULT_ICON: &str = "fas fa-external-link-alt";

#[derive(Debug, Clone, Serialize, TS)]
pub struct LinkTemplate {
    pub id: i64,
    pub name: String,
    pub description: Option<String>,
    pub url_template: String,
    pub icon: Option<String>,
    pub field_key: String,
    pub is_active: bool,
    pub order: i64,
    pub created_by: i64,
    pub created_at: Instant,
    pub updated_at: Instant,
}

const COLUMNS: &str = "id, name, description, url_template, icon, field_key, is_active, \"order\", created_by, created_at, updated_at";

fn read(row: &Row) -> twb_core::rusqlite::Result<LinkTemplate> {
    Ok(LinkTemplate {
        id: row.get(0)?,
        name: row.get(1)?,
        description: row.get(2)?,
        url_template: row.get(3)?,
        icon: row.get(4)?,
        field_key: row.get(5)?,
        is_active: row.get(6)?,
        order: row.get(7)?,
        created_by: row.get(8)?,
        created_at: row.get(9)?,
        updated_at: row.get(10)?,
    })
}

pub fn get(r: &Reader, id: i64) -> Result<LinkTemplate> {
    r.query_row(
        &format!("SELECT {COLUMNS} FROM link_templates WHERE id = ?1"),
        [id],
        read,
    )
    .optional()?
    .ok_or_else(|| Error::not_found("Link template not found"))
}

/// Active templates, ordered by order and name, optionally only for one field key.
pub fn active(r: &Reader, field_key: Option<&str>) -> Result<Vec<LinkTemplate>> {
    let wanted = field_key.map(str::trim).filter(|s| !s.is_empty());
    let mut q = match wanted {
        Some(_) => r.prepare(&format!(
            "SELECT {COLUMNS} FROM link_templates WHERE is_active = 1 AND field_key = ?1 ORDER BY \"order\", name"
        ))?,
        None => r.prepare(&format!(
            "SELECT {COLUMNS} FROM link_templates WHERE is_active = 1 ORDER BY \"order\", name"
        ))?,
    };
    let rows: Vec<LinkTemplate> = match wanted {
        Some(key) => q
            .query_map([key], read)?
            .collect::<twb_core::rusqlite::Result<_>>()?,
        None => q
            .query_map([], read)?
            .collect::<twb_core::rusqlite::Result<_>>()?,
    };
    Ok(rows)
}

/// Render the URL of a template with a field value.
pub fn render_url(template: &LinkTemplate, field_value: Option<&str>) -> Option<String> {
    rules::render_url(&template.url_template, field_value)
}

/// One page for the admin list. `active` and `field_key` narrow it.
pub fn page(
    r: &Reader,
    query: &ListQuery,
    field_key: Option<&str>,
    is_active: Option<bool>,
) -> Result<Page<LinkTemplate>> {
    let page = query.page.unwrap_or(1).max(1);
    let per_page = query.per_page.unwrap_or(25).clamp(1, 100);
    let mut clauses: Vec<String> = Vec::new();
    let mut values: Vec<String> = Vec::new();
    if let Some(key) = field_key.map(str::trim).filter(|s| !s.is_empty()) {
        clauses.push("field_key = ?".to_owned());
        values.push(key.to_owned());
    }
    if let Some(on) = is_active {
        clauses.push("is_active = ?".to_owned());
        values.push(if on { "1" } else { "0" }.to_owned());
    }
    if let Some(text) = query.q.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        let like = format!(
            "%{}%",
            text.replace('\\', "\\\\")
                .replace('%', "\\%")
                .replace('_', "\\_")
        );
        clauses.push(
            "(twb_lower(name) LIKE twb_lower(?) ESCAPE '\\' OR twb_lower(coalesce(description, '')) LIKE twb_lower(?) ESCAPE '\\' OR twb_lower(coalesce(url_template, '')) LIKE twb_lower(?) ESCAPE '\\' OR twb_lower(field_key) LIKE twb_lower(?) ESCAPE '\\')"
                .to_owned(),
        );
        for _ in 0..4 {
            values.push(like.clone());
        }
    }
    let condition = if clauses.is_empty() {
        "1=1".to_owned()
    } else {
        clauses
            .iter()
            .map(|c| format!("({c})"))
            .collect::<Vec<_>>()
            .join(" AND ")
    };
    let wanted = query
        .sort
        .as_deref()
        .filter(|s| !s.is_empty())
        .unwrap_or("order");
    let (name, desc) = match wanted.strip_prefix('-') {
        Some(n) => (n, true),
        None => (wanted, false),
    };
    let direction = if desc { "DESC" } else { "ASC" };
    let order_by = match name {
        "name" => format!("name {direction}"),
        "field_key" => format!("field_key {direction}"),
        "order" => format!("\"order\" {direction}, name {direction}"),
        "is_active" => format!("is_active {direction}"),
        "created_at" => format!("created_at {direction}"),
        "updated_at" => format!("updated_at {direction}"),
        _ => {
            return Err(Error::field(
                "sort",
                "This list cannot be sorted like that.",
            ));
        }
    };
    let total: i64 = r.query_row(
        &format!("SELECT count(*) FROM link_templates WHERE {condition}"),
        twb_core::rusqlite::params_from_iter(&values),
        |row| row.get(0),
    )?;
    let mut q = r.prepare(&format!(
        "SELECT {COLUMNS} FROM link_templates WHERE {condition} ORDER BY {order_by}, id ASC LIMIT {per_page} OFFSET {}",
        (page as u64 - 1) * per_page as u64
    ))?;
    let rows = q.query_map(twb_core::rusqlite::params_from_iter(&values), read)?;
    let items = rows.collect::<twb_core::rusqlite::Result<Vec<_>>>()?;
    Ok(Page {
        items,
        total,
        page,
        per_page,
    })
}

fn validate(url_template: &str, name: &str, field_key: &str) -> Result<()> {
    if name.trim().is_empty() {
        return Err(Error::field("name", "Template name is required"));
    }
    let url = url_template.trim();
    if url.is_empty() {
        return Err(Error::field("url_template", "URL template is required"));
    }
    if !url.contains("{value}") && !url.contains("%value%") {
        return Err(Error::field(
            "url_template",
            "URL template must contain {value} or %value% placeholder",
        ));
    }
    if field_key.trim().is_empty() {
        return Err(Error::field("field_key", "Field key is required"));
    }
    Ok(())
}

pub struct NewTemplate {
    pub name: String,
    pub description: Option<String>,
    pub url_template: String,
    pub icon: Option<String>,
    pub field_key: String,
    pub is_active: Option<bool>,
    pub order: Option<i64>,
}

fn icon_or_default(icon: Option<&str>) -> String {
    icon.map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(DEFAULT_ICON)
        .to_owned()
}

pub fn create(tx: &Tx, user: &User, new: NewTemplate) -> Result<LinkTemplate> {
    validate(&new.url_template, &new.name, &new.field_key)?;
    let now = tx.now();
    tx.execute(
        "INSERT INTO link_templates (name, description, url_template, icon, field_key, is_active, \"order\",
             created_by, created_at, updated_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?9)",
        params![
            new.name.trim(),
            new.description.unwrap_or_default().trim().to_owned(),
            new.url_template.trim(),
            icon_or_default(new.icon.as_deref()),
            new.field_key.trim(),
            new.is_active.unwrap_or(true),
            new.order.unwrap_or(0),
            user.id,
            now
        ],
    )?;
    let template = get(tx, tx.last_insert_rowid())?;
    tx.log(Change::created("link_template", template.id, &template.name).after(&template))?;
    Ok(template)
}

#[derive(Default)]
pub struct EditTemplate {
    pub name: Option<String>,
    pub description: Option<String>,
    pub url_template: Option<String>,
    pub icon: Option<String>,
    pub field_key: Option<String>,
    pub is_active: Option<bool>,
    pub order: Option<i64>,
}

pub fn update(tx: &Tx, id: i64, edit: EditTemplate) -> Result<LinkTemplate> {
    let old = get(tx, id)?;
    let name = edit.name.unwrap_or_else(|| old.name.clone());
    let url_template = edit
        .url_template
        .unwrap_or_else(|| old.url_template.clone());
    let field_key = edit.field_key.unwrap_or_else(|| old.field_key.clone());
    validate(&url_template, &name, &field_key)?;
    let description = match edit.description {
        Some(d) => Some(d.trim().to_owned()),
        None => old.description.clone(),
    };
    let icon = edit
        .icon
        .map(|i| icon_or_default(Some(&i)))
        .unwrap_or_else(|| old.icon.clone().unwrap_or_else(|| DEFAULT_ICON.to_owned()));
    tx.execute(
        "UPDATE link_templates SET name = ?1, description = ?2, url_template = ?3, icon = ?4, field_key = ?5,
             is_active = ?6, \"order\" = ?7, updated_at = ?8 WHERE id = ?9",
        params![
            name.trim(),
            description,
            url_template.trim(),
            icon,
            field_key.trim(),
            edit.is_active.unwrap_or(old.is_active),
            edit.order.unwrap_or(old.order),
            tx.now(),
            id
        ],
    )?;
    let template = get(tx, id)?;
    tx.log(
        Change::updated("link_template", id, &template.name)
            .before(&old)
            .after(&template),
    )?;
    Ok(template)
}

pub fn delete(tx: &Tx, id: i64) -> Result<()> {
    let old = get(tx, id)?;
    tx.execute("DELETE FROM link_templates WHERE id = ?1", [id])?;
    tx.log(Change::deleted("link_template", id, &old.name).before(&old))
}
