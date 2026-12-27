//! Reading and writing `saved_filters`, and the rules that narrow time entries by tag and saved filter.

use serde::Serialize;
use ts_rs::TS;
use twb_core::rusqlite::types::Value as Sql;
use twb_core::rusqlite::{OptionalExtension, Row, params};
use twb_core::serde_json::{Value, json};
use twb_core::{
    Audience, Change, Error, Filter, Instant, ListQuery, ListSpec, Page, Reader, Result, Tx, User,
    list,
};

#[derive(Debug, Clone, Serialize, TS)]
pub struct SavedFilter {
    pub id: i64,
    pub user_id: i64,
    pub name: String,
    pub scope: String,
    #[ts(type = "Record<string, unknown>")]
    pub payload: Value,
    pub is_shared: bool,
    pub created_at: Instant,
    pub updated_at: Instant,
}

const COLUMNS: &str = "id, user_id, name, scope, payload, is_shared, created_at, updated_at";

fn payload_from_text(text: &str) -> Value {
    serde_json::from_str(text).unwrap_or_else(|_| json!({}))
}

fn payload_object(value: Option<&Value>) -> Result<Value> {
    match value {
        None | Some(Value::Null) => Ok(json!({})),
        Some(Value::Object(map)) => Ok(Value::Object(map.clone())),
        Some(_) => Err(Error::field(
            "payload",
            "Filter values must be a list of names and values.",
        )),
    }
}

fn read(row: &Row) -> twb_core::rusqlite::Result<SavedFilter> {
    let text: String = row.get(4)?;
    Ok(SavedFilter {
        id: row.get(0)?,
        user_id: row.get(1)?,
        name: row.get(2)?,
        scope: row.get(3)?,
        payload: payload_from_text(&text),
        is_shared: row.get(5)?,
        created_at: row.get(6)?,
        updated_at: row.get(7)?,
    })
}

pub fn find(r: &Reader, id: i64) -> Result<Option<SavedFilter>> {
    Ok(r.query_row(
        &format!("SELECT {COLUMNS} FROM saved_filters WHERE id = ?1"),
        [id],
        read,
    )
    .optional()?)
}

/// A filter this person may read: own, shared, or any for an admin.
pub fn get_visible(r: &Reader, user: &User, id: i64) -> Result<SavedFilter> {
    let sf = find(r, id)?.ok_or_else(|| Error::not_found("Saved filter not found"))?;
    if sf.user_id == user.id || sf.is_shared || user.is_admin {
        Ok(sf)
    } else {
        Err(Error::not_found("Saved filter not found"))
    }
}

/// A filter this person may change: own or any for an admin. A shared filter of another is forbidden.
pub fn get_for_change(r: &Reader, user: &User, id: i64) -> Result<SavedFilter> {
    let sf = find(r, id)?.ok_or_else(|| Error::not_found("Saved filter not found"))?;
    if sf.user_id == user.id || user.is_admin {
        Ok(sf)
    } else if sf.is_shared {
        Err(Error::forbidden())
    } else {
        Err(Error::not_found("Saved filter not found"))
    }
}

pub fn page(
    r: &Reader,
    user: &User,
    scope: Option<&str>,
    query: &ListQuery,
) -> Result<Page<SavedFilter>> {
    const SPEC: ListSpec = ListSpec {
        select: COLUMNS,
        from: "saved_filters",
        sort: &[
            ("name", "name"),
            ("scope", "scope"),
            ("created_at", "created_at"),
            ("updated_at", "updated_at"),
        ],
        default_sort: "-created_at",
        search: &["name", "scope"],
        ..ListSpec::DEFAULT
    };
    let mut filter = Filter::new();
    filter.bind("user_id = ?", user.id);
    if let Some(scope) = scope.map(str::trim).filter(|s| !s.is_empty()) {
        filter.bind("scope = ?", scope.to_owned());
    }
    list(r, user, &SPEC, query, filter, read)
}

fn duplicate(
    r: &Reader,
    user_id: i64,
    name: &str,
    scope: &str,
    except: Option<i64>,
) -> Result<bool> {
    let found: Option<i64> = r
        .query_row(
            "SELECT id FROM saved_filters WHERE user_id = ?1 AND name = ?2 AND scope = ?3 AND id <> ?4 LIMIT 1",
            params![user_id, name, scope, except.unwrap_or(-1)],
            |row| row.get(0),
        )
        .optional()?;
    Ok(found.is_some())
}

fn conflict(name: &str, scope: &str) -> Error {
    let message = format!("Filter \"{name}\" already exists for {scope}");
    Error::conflict(message.clone()).and_field("name", message)
}

fn clean_name(name: Option<&str>, current: Option<&str>) -> Result<String> {
    let name = match name {
        Some(n) => n.trim().to_owned(),
        None => current.unwrap_or("").to_owned(),
    };
    if name.is_empty() {
        return Err(Error::field("name", "Filter name is required"));
    }
    Ok(name)
}

fn clean_scope(scope: Option<&str>, current: Option<&str>) -> Result<String> {
    let scope = match scope {
        Some(s) => s.trim().to_owned(),
        None => current.unwrap_or("").to_owned(),
    };
    if scope.is_empty() {
        return Err(Error::field("scope", "Filter scope is required"));
    }
    Ok(scope)
}

pub struct NewFilter {
    pub name: Option<String>,
    pub scope: Option<String>,
    pub payload: Option<Value>,
    pub is_shared: Option<bool>,
}

pub fn create(tx: &Tx, user: &User, new: NewFilter) -> Result<SavedFilter> {
    let name = clean_name(new.name.as_deref(), None)?;
    let scope = clean_scope(new.scope.as_deref(), None)?;
    if duplicate(tx, user.id, &name, &scope, None)? {
        return Err(conflict(&name, &scope));
    }
    let payload = payload_object(new.payload.as_ref())?;
    let now = tx.now();
    tx.execute(
        "INSERT INTO saved_filters (user_id, name, scope, payload, is_shared, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?6)",
        params![
            user.id,
            name,
            scope,
            payload.to_string(),
            new.is_shared.unwrap_or(false),
            now
        ],
    )?;
    let id = tx.last_insert_rowid();
    let filter = find(tx, id)?.ok_or_else(|| Error::internal("the new saved filter is missing"))?;
    tx.log(
        Change::created("saved_filter", id, &filter.name)
            .describe(format!(
                "Created saved filter \"{}\" for {}",
                filter.name, filter.scope
            ))
            .after(&filter),
    )?;
    tx.event_for(
        "saved_filter.created",
        json!({
            "id": id,
            "user_id": user.id,
            "name": filter.name,
            "scope": filter.scope,
        }),
        &filter_audience(&filter),
    )?;
    Ok(filter)
}

#[derive(Default)]
pub struct EditFilter {
    pub name: Option<String>,
    pub scope: Option<String>,
    pub payload: Option<Value>,
    pub is_shared: Option<bool>,
}

pub fn update(tx: &Tx, user: &User, id: i64, edit: EditFilter) -> Result<SavedFilter> {
    let old = get_for_change(tx, user, id)?;
    let name = clean_name(edit.name.as_deref(), Some(&old.name))?;
    let scope = clean_scope(edit.scope.as_deref(), Some(&old.scope))?;
    if duplicate(tx, old.user_id, &name, &scope, Some(id))? {
        return Err(conflict(&name, &scope));
    }
    let payload = match edit.payload.as_ref() {
        Some(Value::Null) | None => old.payload.clone(),
        Some(v) => payload_object(Some(v))?,
    };
    tx.execute(
        "UPDATE saved_filters SET name = ?1, scope = ?2, payload = ?3, is_shared = ?4, updated_at = ?5
         WHERE id = ?6",
        params![
            name,
            scope,
            payload.to_string(),
            edit.is_shared.unwrap_or(old.is_shared),
            tx.now(),
            id
        ],
    )?;
    let filter = find(tx, id)?.ok_or_else(|| Error::internal("the saved filter is missing"))?;
    tx.log(
        Change::updated("saved_filter", id, &filter.name)
            .describe(format!("Updated saved filter \"{}\"", filter.name))
            .before(&old)
            .after(&filter),
    )?;
    tx.event_for(
        "saved_filter.updated",
        json!({
            "id": id,
            "user_id": user.id,
            "name": filter.name,
            "scope": filter.scope,
        }),
        &filter_audience(&filter),
    )?;
    Ok(filter)
}

pub fn delete(tx: &Tx, user: &User, id: i64) -> Result<()> {
    let old = get_for_change(tx, user, id)?;
    tx.execute("DELETE FROM saved_filters WHERE id = ?1", [id])?;
    tx.log(
        Change::deleted("saved_filter", id, &old.name)
            .describe(format!("Deleted saved filter \"{}\"", old.name))
            .before(&old),
    )?;
    tx.event_for(
        "saved_filter.deleted",
        json!({
            "id": id,
            "user_id": user.id,
            "name": old.name,
            "scope": old.scope,
        }),
        &filter_audience(&old),
    )
}

/// A private filter is heard only by its owner; a shared one by everyone who may use the area.
fn filter_audience(filter: &SavedFilter) -> Audience {
    if filter.is_shared {
        Audience::new()
    } else {
        Audience::new().user(filter.user_id)
    }
}

/// One saved filter in the "all my data" export, for the export area.
#[derive(Debug, Clone, Serialize)]
pub struct ExportedFilter {
    pub id: i64,
    pub user_id: i64,
    pub name: String,
    pub scope: String,
    pub payload: Value,
    pub is_shared: bool,
    pub created_at: Instant,
}

pub fn export_of_user(r: &Reader, user_id: i64) -> Result<Vec<ExportedFilter>> {
    let mut q = r.prepare(
        "SELECT id, user_id, name, scope, payload, is_shared, created_at FROM saved_filters WHERE user_id = ?1 ORDER BY id",
    )?;
    let rows = q.query_map([user_id], |row| {
        let text: String = row.get(4)?;
        Ok(ExportedFilter {
            id: row.get(0)?,
            user_id: row.get(1)?,
            name: row.get(2)?,
            scope: row.get(3)?,
            payload: payload_from_text(&text),
            is_shared: row.get(5)?,
            created_at: row.get(6)?,
        })
    })?;
    Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
}

// ---------------- Filtering time entries (old `get_entries` and `applyFilter`) ----------------

/// A saved filter a person may use on the time entries list, as old `get_entries` allowed.
pub fn accessible_for_entries(
    r: &Reader,
    user_id: i64,
    filter_id: i64,
    can_view_all: bool,
) -> Result<Option<SavedFilter>> {
    Ok(find(r, filter_id)?.filter(|sf| sf.user_id == user_id || (sf.is_shared && can_view_all)))
}

fn as_int(value: &Value) -> Option<i64> {
    match value {
        Value::Number(n) => n.as_i64(),
        Value::String(s) => s.trim().parse().ok(),
        Value::Bool(b) => Some(i64::from(*b)),
        _ => None,
    }
}

/// Python truthiness of a JSON value (`bool(payload["billable"])` in the old program).
fn truthy(value: &Value) -> bool {
    match value {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => {
            n.as_i64().is_some_and(|i| i != 0) || n.as_f64().is_some_and(|f| f != 0.0)
        }
        Value::String(s) => !s.is_empty(),
        Value::Array(a) => !a.is_empty(),
        Value::Object(o) => !o.is_empty(),
    }
}

/// The escaped `%tag%` text for the case-insensitive tag search (`twb_lower(...)`).
pub fn tag_like(tag: &str) -> String {
    format!(
        "%{}%",
        tag.trim()
            .replace('\\', "\\\\")
            .replace('%', "\\%")
            .replace('_', "\\_")
    )
}

/// The choices of the old time entries door that saved filters and tags add.
pub struct EntryQuery<'a> {
    pub user_id: Option<i64>,
    pub project_id: Option<i64>,
    pub saved_filter_id: Option<i64>,
    pub tag: Option<&'a str>,
}

/// SQL conditions and their values to add to the time entries list.
#[derive(Debug, Default)]
pub struct EntryFilter {
    pub clauses: Vec<String>,
    pub values: Vec<Sql>,
}

impl EntryFilter {
    fn bind(&mut self, clause: &str, value: Sql) {
        self.clauses.push(clause.to_owned());
        self.values.push(value);
    }

    /// The WHERE text for these conditions (empty text when there are none).
    pub fn sql(&self) -> String {
        self.clauses
            .iter()
            .map(|c| format!("({c})"))
            .collect::<Vec<_>>()
            .join(" AND ")
    }
}

/// Narrow time entries by an explicit user, project and tag, and by the payload of a saved filter.
/// As old `get_entries`: a saved filter only applies to its owner, or when shared and the person may
/// see all time entries.
pub fn entry_filter(
    r: &Reader,
    user: &User,
    can_view_all: bool,
    q: &EntryQuery,
) -> Result<EntryFilter> {
    let mut out = EntryFilter::default();
    if let Some(id) = q.saved_filter_id
        && let Some(sf) = accessible_for_entries(r, user.id, id, can_view_all)?
        && let Value::Object(payload) = &sf.payload
    {
        if let Some(project) = payload.get("project_id").and_then(as_int) {
            out.bind("project_id = ?", Sql::Integer(project));
        }
        if can_view_all && let Some(person) = payload.get("user_id").and_then(as_int) {
            out.bind("user_id = ?", Sql::Integer(person));
        }
        if let Some(billable) = payload.get("billable") {
            out.bind("billable = ?", Sql::Integer(i64::from(truthy(billable))));
        }
        if let Some(Value::String(tag)) = payload.get("tag")
            && !tag.trim().is_empty()
        {
            out.bind(
                "twb_lower(coalesce(tags, '')) LIKE twb_lower(?) ESCAPE '\\'",
                Sql::Text(tag_like(tag)),
            );
        }
    }
    if can_view_all {
        if let Some(person) = q.user_id {
            out.bind("user_id = ?", Sql::Integer(person));
        }
    } else {
        out.bind("user_id = ?", Sql::Integer(user.id));
    }
    if let Some(project) = q.project_id {
        out.bind("project_id = ?", Sql::Integer(project));
    }
    if let Some(tag) = q.tag.map(str::trim).filter(|t| !t.is_empty()) {
        out.bind(
            "twb_lower(coalesce(tags, '')) LIKE twb_lower(?) ESCAPE '\\'",
            Sql::Text(tag_like(tag)),
        );
    }
    Ok(out)
}
