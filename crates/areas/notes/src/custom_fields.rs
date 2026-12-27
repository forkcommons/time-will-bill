//! Custom field definitions and the values kept on clients, projects, tasks and time entries.

use std::collections::BTreeMap;

use serde::Serialize;
use ts_rs::TS;
use twb_core::rusqlite::{OptionalExtension, Row, params};
use twb_core::serde_json::{Map, Value, json};
use twb_core::{Change, Error, Instant, ListQuery, Page, Reader, Result, Tx, User};

use crate::rules;

#[derive(Debug, Clone, Serialize, TS)]
pub struct Definition {
    pub id: i64,
    pub field_key: String,
    pub entity_type: String,
    pub label: String,
    pub description: Option<String>,
    pub is_mandatory: bool,
    pub is_active: bool,
    pub order: i64,
    pub created_by: i64,
    pub created_at: Instant,
    pub updated_at: Instant,
    /// How many clients have a value for this field.
    pub client_count: i64,
}

const COLUMNS: &str = "id, field_key, entity_type, label, description, is_mandatory, is_active, \"order\", created_by, created_at, updated_at";

/// Whether a stored custom field value counts as filled, as Python truthiness did.
fn has_value(value: &Value) -> bool {
    match value {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => {
            n.as_i64().is_some_and(|i| i != 0) || n.as_f64().is_some_and(|f| f != 0.0)
        }
        Value::String(s) => !s.trim().is_empty(),
        Value::Array(a) => !a.is_empty(),
        Value::Object(o) => !o.is_empty(),
    }
}

fn parse_fields(text: &str) -> Option<Map<String, Value>> {
    match serde_json::from_str::<Value>(text) {
        Ok(Value::Object(map)) => Some(map),
        _ => None,
    }
}

/// How many clients have a non-empty value for this field key.
pub fn client_count(r: &Reader, field_key: &str) -> Result<i64> {
    let mut q = r.prepare("SELECT custom_fields FROM clients WHERE custom_fields IS NOT NULL")?;
    let texts = q
        .query_map([], |row| row.get::<_, String>(0))?
        .collect::<twb_core::rusqlite::Result<Vec<_>>>()?;
    Ok(texts
        .iter()
        .filter_map(|t| parse_fields(t))
        .filter(|map| map.get(field_key).is_some_and(has_value))
        .count() as i64)
}

fn read_definition(r: &Reader, row: &Row) -> twb_core::rusqlite::Result<Definition> {
    let field_key: String = row.get(1)?;
    let count = client_count(r, &field_key)
        .map_err(|e| twb_core::rusqlite::Error::ToSqlConversionFailure(Box::new(e)))?;
    Ok(Definition {
        id: row.get(0)?,
        field_key,
        entity_type: row.get(2)?,
        label: row.get(3)?,
        description: row.get(4)?,
        is_mandatory: row.get(5)?,
        is_active: row.get(6)?,
        order: row.get(7)?,
        created_by: row.get(8)?,
        created_at: row.get(9)?,
        updated_at: row.get(10)?,
        client_count: count,
    })
}

pub fn get(r: &Reader, id: i64) -> Result<Definition> {
    r.query_row(
        &format!("SELECT {COLUMNS} FROM custom_field_definitions WHERE id = ?1"),
        [id],
        |row| read_definition(r, row),
    )
    .optional()?
    .ok_or_else(|| Error::not_found("Custom field definition not found"))
}

/// Active definitions, ordered by order and label. `entity_type` empty/None means every kind.
pub fn active(r: &Reader, entity_type: Option<&str>) -> Result<Vec<Definition>> {
    let wanted = entity_type
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_ascii_lowercase);
    let sql = match wanted {
        Some(_) => format!(
            "SELECT {COLUMNS} FROM custom_field_definitions WHERE is_active = 1 AND entity_type = ?1 ORDER BY \"order\", label"
        ),
        None => format!(
            "SELECT {COLUMNS} FROM custom_field_definitions WHERE is_active = 1 ORDER BY \"order\", label"
        ),
    };
    let mut q = r.prepare(&sql)?;
    let rows: Vec<Definition> = match wanted {
        Some(kind) => q
            .query_map([kind], |row| read_definition(r, row))?
            .collect::<twb_core::rusqlite::Result<_>>()?,
        None => q
            .query_map([], |row| read_definition(r, row))?
            .collect::<twb_core::rusqlite::Result<_>>()?,
    };
    Ok(rows)
}

/// Active definitions for one entity type, with the old default of "client".
pub fn for_entity(r: &Reader, entity_type: &str) -> Result<Vec<Definition>> {
    let kind = entity_type.trim();
    let kind = if kind.is_empty() { "client" } else { kind };
    active(r, Some(kind))
}

/// Active definitions that must be filled in.
pub fn mandatory(r: &Reader) -> Result<Vec<Definition>> {
    let mut q = r.prepare(&format!(
        "SELECT {COLUMNS} FROM custom_field_definitions WHERE is_active = 1 AND is_mandatory = 1 ORDER BY \"order\", label"
    ))?;
    let rows = q.query_map([], |row| read_definition(r, row))?;
    Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
}

/// An active definition by its key.
pub fn by_key(r: &Reader, field_key: &str) -> Result<Option<Definition>> {
    Ok(r.query_row(
        &format!(
            "SELECT {COLUMNS} FROM custom_field_definitions WHERE field_key = ?1 AND is_active = 1"
        ),
        [field_key],
        |row| read_definition(r, row),
    )
    .optional()?)
}

/// One page of all definitions for the admin list.
pub fn page(
    r: &Reader,
    query: &ListQuery,
    entity_type: Option<&str>,
    is_active: Option<bool>,
) -> Result<Page<Definition>> {
    let page = query.page.unwrap_or(1).max(1);
    let per_page = query.per_page.unwrap_or(25).clamp(1, 100);
    let mut clauses: Vec<String> = Vec::new();
    let mut values: Vec<String> = Vec::new();
    if let Some(kind) = entity_type.map(str::trim).filter(|s| !s.is_empty()) {
        clauses.push("entity_type = ?".to_owned());
        values.push(kind.to_ascii_lowercase());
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
            "(twb_lower(field_key) LIKE twb_lower(?) ESCAPE '\\' OR twb_lower(label) LIKE twb_lower(?) ESCAPE '\\' OR twb_lower(coalesce(description, '')) LIKE twb_lower(?) ESCAPE '\\')"
                .to_owned(),
        );
        values.push(like.clone());
        values.push(like.clone());
        values.push(like);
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
        "field_key" => format!("field_key {direction}"),
        "label" => format!("label {direction}"),
        "entity_type" => format!("entity_type {direction}"),
        "order" => format!("\"order\" {direction}, label {direction}"),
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
        &format!("SELECT count(*) FROM custom_field_definitions WHERE {condition}"),
        twb_core::rusqlite::params_from_iter(&values),
        |row| row.get(0),
    )?;
    let mut q = r.prepare(&format!(
        "SELECT {COLUMNS} FROM custom_field_definitions WHERE {condition} ORDER BY {order_by}, id ASC LIMIT {per_page} OFFSET {}",
        (page as u64 - 1) * per_page as u64
    ))?;
    let rows = q.query_map(twb_core::rusqlite::params_from_iter(&values), |row| {
        read_definition(r, row)
    })?;
    let items = rows.collect::<twb_core::rusqlite::Result<Vec<_>>>()?;
    Ok(Page {
        items,
        total,
        page,
        per_page,
    })
}

fn duplicate(r: &Reader, field_key: &str, except: Option<i64>) -> Result<bool> {
    let found: Option<i64> = r
        .query_row(
            "SELECT id FROM custom_field_definitions WHERE field_key = ?1 AND id <> ?2 LIMIT 1",
            params![field_key, except.unwrap_or(-1)],
            |row| row.get(0),
        )
        .optional()?;
    Ok(found.is_some())
}

pub struct NewDefinition {
    pub field_key: String,
    pub entity_type: Option<String>,
    pub label: String,
    pub description: Option<String>,
    pub is_mandatory: Option<bool>,
    pub is_active: Option<bool>,
    pub order: Option<i64>,
}

fn validate_key(key: &str) -> Result<String> {
    let key = key.trim();
    if key.is_empty() {
        return Err(Error::field("field_key", "Field key is required"));
    }
    if !rules::valid_field_key(key) {
        return Err(Error::field(
            "field_key",
            "Field key must contain only letters, numbers, and underscores",
        ));
    }
    Ok(key.to_owned())
}

fn validate_label(label: &str) -> Result<String> {
    let label = label.trim();
    if label.is_empty() {
        return Err(Error::field("label", "Label is required"));
    }
    Ok(label.to_owned())
}

fn validate_entity_type(kind: Option<&str>, fallback: &str) -> Result<String> {
    let kind = kind
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(fallback)
        .to_ascii_lowercase();
    if !rules::valid_entity_type(&kind) {
        return Err(Error::field("entity_type", "Invalid entity type"));
    }
    Ok(kind)
}

fn conflict() -> Error {
    Error::conflict("A custom field definition with this key already exists").and_field(
        "field_key",
        "A custom field definition with this key already exists",
    )
}

pub fn create(tx: &Tx, user: &User, new: NewDefinition) -> Result<Definition> {
    let field_key = validate_key(&new.field_key)?;
    let label = validate_label(&new.label)?;
    let entity_type = validate_entity_type(new.entity_type.as_deref(), "client")?;
    if duplicate(tx, &field_key, None)? {
        return Err(conflict());
    }
    let now = tx.now();
    tx.execute(
        "INSERT INTO custom_field_definitions (field_key, entity_type, label, description, is_mandatory,
             is_active, \"order\", created_by, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?9)",
        params![
            field_key,
            entity_type,
            label,
            new.description.unwrap_or_default().trim().to_owned(),
            new.is_mandatory.unwrap_or(false),
            new.is_active.unwrap_or(true),
            new.order.unwrap_or(0),
            user.id,
            now
        ],
    )?;
    let definition = get(tx, tx.last_insert_rowid())?;
    tx.log(
        Change::created("custom_field_definition", definition.id, &definition.label)
            .after(&definition),
    )?;
    Ok(definition)
}

#[derive(Default)]
pub struct EditDefinition {
    pub field_key: Option<String>,
    pub entity_type: Option<String>,
    pub label: Option<String>,
    pub description: Option<String>,
    pub is_mandatory: Option<bool>,
    pub is_active: Option<bool>,
    pub order: Option<i64>,
}

pub fn update(tx: &Tx, id: i64, edit: EditDefinition) -> Result<Definition> {
    let old = get(tx, id)?;
    let field_key = match edit.field_key {
        Some(k) => validate_key(&k)?,
        None => old.field_key.clone(),
    };
    let label = match edit.label {
        Some(l) => validate_label(&l)?,
        None => old.label.clone(),
    };
    let entity_type = match edit.entity_type {
        Some(k) => validate_entity_type(Some(&k), &old.entity_type)?,
        None => old.entity_type.clone(),
    };
    if duplicate(tx, &field_key, Some(id))? {
        return Err(conflict());
    }
    let description = match edit.description {
        Some(d) => Some(d.trim().to_owned()),
        None => old.description.clone(),
    };
    tx.execute(
        "UPDATE custom_field_definitions SET field_key = ?1, entity_type = ?2, label = ?3, description = ?4,
             is_mandatory = ?5, is_active = ?6, \"order\" = ?7, updated_at = ?8 WHERE id = ?9",
        params![
            field_key,
            entity_type,
            label,
            description,
            edit.is_mandatory.unwrap_or(old.is_mandatory),
            edit.is_active.unwrap_or(old.is_active),
            edit.order.unwrap_or(old.order),
            tx.now(),
            id
        ],
    )?;
    let definition = get(tx, id)?;
    tx.log(
        Change::updated("custom_field_definition", id, &definition.label)
            .before(&old)
            .after(&definition),
    )?;
    Ok(definition)
}

/// Remove the definition and its value from every client that has one. Returns how many clients lost it.
pub fn delete(tx: &Tx, id: i64) -> Result<i64> {
    let old = get(tx, id)?;
    let mut clients: Vec<(i64, Map<String, Value>)> = Vec::new();
    {
        let mut q =
            tx.prepare("SELECT id, custom_fields FROM clients WHERE custom_fields IS NOT NULL")?;
        let rows = q.query_map([], |row| {
            Ok((row.get::<_, i64>(0)?, row.get::<_, String>(1)?))
        })?;
        for row in rows {
            let (client_id, text) = row?;
            if let Some(map) = parse_fields(&text)
                && map.get(&old.field_key).is_some_and(has_value)
            {
                clients.push((client_id, map));
            }
        }
    }
    let removed = clients.len() as i64;
    tx.execute("DELETE FROM custom_field_definitions WHERE id = ?1", [id])?;
    // The clients area owns the clients table: it hears this and removes the value there.
    tx.event_for(
        "custom_field_definition.deleted",
        json!({"id": id, "field_key": old.field_key}),
        &twb_core::Audience::new().permission("manage_settings"),
    )?;
    tx.log(
        Change::deleted("custom_field_definition", id, &old.label)
            .before(&old)
            .after(&Value::Object({
                let mut m = Map::new();
                m.insert("removed_from_clients".to_owned(), Value::from(removed));
                m
            })),
    )?;
    Ok(removed)
}

// ---- Values on clients, projects, tasks and time entries ----

/// Read `custom_field_<key>` from form data, trimmed.
pub fn form_value<'a>(form: &'a BTreeMap<String, String>, field_key: &str) -> &'a str {
    form.get(&format!("custom_field_{field_key}"))
        .map(String::as_str)
        .unwrap_or("")
        .trim()
}

/// Read `custom_field_<key>` values into the entity's custom fields, as old `apply_from_form`.
/// Returns the label of the first missing mandatory field.
pub fn apply_from_form(
    entity: &mut Map<String, Value>,
    definitions: &[Definition],
    form: &BTreeMap<String, String>,
    validate_mandatory: bool,
) -> Option<String> {
    if definitions.is_empty() {
        return None;
    }
    let mut collected: BTreeMap<String, String> = BTreeMap::new();
    for definition in definitions {
        let value = form_value(form, &definition.field_key);
        if !value.is_empty() {
            collected.insert(definition.field_key.clone(), value.to_owned());
        } else if validate_mandatory && definition.is_mandatory {
            return Some(definition.label.clone());
        }
    }
    for definition in definitions {
        let key = &definition.field_key;
        if let Some(value) = collected.get(key) {
            entity.insert(key.clone(), Value::String(value.clone()));
        } else {
            entity.remove(key);
        }
    }
    None
}

/// Apply a `custom_fields` dict from an API payload.
pub fn apply_from_dict(entity: &mut Map<String, Value>, payload: Option<&Value>, merge: bool) {
    let Some(Value::Object(incoming)) = payload else {
        return;
    };
    if merge {
        for (key, value) in incoming {
            entity.insert(key.clone(), value.clone());
        }
    } else {
        *entity = incoming.clone();
    }
}

/// Custom fields for API replies.
pub fn serialize_for_api(entity: &Map<String, Value>) -> Map<String, Value> {
    entity.clone()
}

/// Definitions by field key, as old `definitions_by_key`.
pub fn definitions_by_key(definitions: &[Definition]) -> BTreeMap<String, Definition> {
    definitions
        .iter()
        .map(|d| (d.field_key.clone(), d.clone()))
        .collect()
}

/// Whether a client's stored custom fields match every pair of the filter.
pub fn client_matches(
    r: &Reader,
    client_id: i64,
    filter: &BTreeMap<String, Value>,
) -> Result<bool> {
    let text: Option<String> = r
        .query_row(
            "SELECT custom_fields FROM clients WHERE id = ?1",
            [client_id],
            |row| row.get(0),
        )
        .optional()?
        .flatten();
    let parsed = text.and_then(|t| serde_json::from_str::<Value>(&t).ok());
    Ok(rules::matches_custom_fields(parsed.as_ref(), filter))
}

/// The clients whose custom fields match every pair of the filter (old `_filter_by_custom_fields`).
pub fn matching_clients(r: &Reader, filter: &BTreeMap<String, Value>) -> Result<Vec<i64>> {
    if filter.is_empty() {
        let mut q = r.prepare("SELECT id FROM clients ORDER BY id")?;
        let rows = q.query_map([], |row| row.get(0))?;
        return Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?);
    }
    let mut q = r.prepare(
        "SELECT id, custom_fields FROM clients WHERE custom_fields IS NOT NULL ORDER BY id",
    )?;
    let rows = q.query_map([], |row| {
        Ok((row.get::<_, i64>(0)?, row.get::<_, String>(1)?))
    })?;
    let mut out = Vec::new();
    for row in rows {
        let (id, text) = row?;
        let parsed = serde_json::from_str::<Value>(&text).ok();
        if rules::matches_custom_fields(parsed.as_ref(), filter) {
            out.push(id);
        }
    }
    Ok(out)
}

/// Filter entries (as client id + value) by client custom fields, as the old unpaid hours helper.
pub fn filter_by_custom_fields<T>(
    entries: Vec<(Option<i64>, T)>,
    client_fields: &BTreeMap<i64, Value>,
    filter: &BTreeMap<String, Value>,
) -> Vec<T> {
    if filter.is_empty() {
        return entries.into_iter().map(|(_, entry)| entry).collect();
    }
    entries
        .into_iter()
        .filter(|(client_id, _)| {
            client_id
                .and_then(|id| client_fields.get(&id))
                .is_some_and(|fields| rules::matches_custom_fields(Some(fields), filter))
        })
        .map(|(_, entry)| entry)
        .collect()
}
