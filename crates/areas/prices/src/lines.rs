//! Dated price lines: of a person or of all on a project (`rate_overrides`), of a person for all
//! projects (`person_rates`) and of a client's price list (`client_rates`).
//! The areas that own the screens of a project call these for the project's lines.

use serde::{Deserialize, Serialize};
use ts_rs::TS;
use twb_core::rusqlite::{OptionalExtension, Row, params};
use twb_core::{Audience, Change, Date, Dec4, Error, Instant, Reader, Result, Tx};

/// Which list a line is on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum List {
    Project,
    Person,
    Client,
}

impl List {
    fn table(self) -> &'static str {
        match self {
            List::Project => "rate_overrides",
            List::Person => "person_rates",
            List::Client => "client_rates",
        }
    }

    /// The column of the project or client that owns the line; `None` for the person list.
    fn owner(self) -> Option<&'static str> {
        match self {
            List::Project => Some("project_id"),
            List::Person => None,
            List::Client => Some("client_id"),
        }
    }

    fn entity(self) -> &'static str {
        match self {
            List::Project => "rate_override",
            List::Person => "person_rate",
            List::Client => "client_rate",
        }
    }
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct Line {
    pub id: i64,
    pub project_id: Option<i64>,
    pub client_id: Option<i64>,
    /// None = for everybody.
    pub user_id: Option<i64>,
    pub username: Option<String>,
    pub user_display_name: Option<String>,
    pub hourly_rate: Dec4,
    pub effective_from: Option<Date>,
    pub effective_to: Option<Date>,
    pub created_at: Instant,
    pub updated_at: Instant,
}

/// What a new or changed line says. Numbers come as a number or text.
#[derive(Debug, Clone, Default, Deserialize, TS)]
pub struct LineInput {
    #[serde(default)]
    #[ts(optional, type = "number | null")]
    pub user_id: Option<Option<i64>>,
    #[serde(default)]
    #[ts(optional, type = "string")]
    pub hourly_rate: Option<serde_json::Value>,
    /// `YYYY-MM-DD` or empty.
    #[serde(default)]
    #[ts(optional)]
    pub effective_from: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub effective_to: Option<String>,
}

/// A project's price line as the old `/api/v1/rate-overrides` doors send it.
#[derive(Debug, Clone, Serialize, TS)]
pub struct RateOverride {
    pub id: i64,
    pub project_id: i64,
    pub user_id: Option<i64>,
    pub username: Option<String>,
    pub user_display_name: Option<String>,
    pub hourly_rate: Dec4,
    pub effective_from: Option<Date>,
    pub effective_to: Option<Date>,
    pub created_at: Instant,
    pub updated_at: Instant,
}

impl RateOverride {
    pub fn of(line: Line) -> Self {
        Self {
            id: line.id,
            project_id: line.project_id.unwrap_or_default(),
            user_id: line.user_id,
            username: line.username,
            user_display_name: line.user_display_name,
            hourly_rate: line.hourly_rate,
            effective_from: line.effective_from,
            effective_to: line.effective_to,
            created_at: line.created_at,
            updated_at: line.updated_at,
        }
    }
}

/// An optional `YYYY-MM-DD`.
pub fn parse_optional_date(value: Option<&str>, field: &str) -> Result<Option<Date>> {
    match value.map(str::trim) {
        None | Some("") => Ok(None),
        Some(text) => Date::parse(text)
            .map(Some)
            .map_err(|_| Error::field(field, format!("{field} must be a valid date (YYYY-MM-DD)"))),
    }
}

/// A price per hour: required, a number, not negative.
pub fn parse_hourly_rate(value: Option<&serde_json::Value>) -> Result<Dec4> {
    let wrong = |text: &str| Error::field("hourly_rate", text);
    let text = match value {
        None | Some(serde_json::Value::Null) => return Err(wrong("hourly_rate is required")),
        Some(serde_json::Value::String(s)) => s.trim().to_owned(),
        Some(serde_json::Value::Number(n)) => n.to_string(),
        Some(_) => return Err(wrong("hourly_rate must be a number")),
    };
    if text.is_empty() {
        return Err(wrong("hourly_rate is required"));
    }
    let rate = Dec4::parse(&text).map_err(|_| wrong("hourly_rate must be a number"))?;
    if rate.is_negative() {
        return Err(wrong("hourly_rate must not be negative"));
    }
    Ok(rate)
}

const FAR_PAST: &str = "0000-01-01";
const FAR_FUTURE: &str = "9999-12-31";

fn overlaps(
    r: &Reader,
    list: List,
    owner: Option<i64>,
    user_id: Option<i64>,
    from: Option<Date>,
    to: Option<Date>,
    except: Option<i64>,
) -> Result<bool> {
    let owner_sql = list
        .owner()
        .map_or("?1 IS NULL".to_owned(), |c| format!("{c} = ?1"));
    let sql = format!(
        "SELECT EXISTS (SELECT 1 FROM {} WHERE {owner_sql} AND user_id IS ?2 AND id IS NOT ?3
           AND coalesce(?4, '{FAR_PAST}') <= coalesce(effective_to, '{FAR_FUTURE}')
           AND coalesce(effective_from, '{FAR_PAST}') <= coalesce(?5, '{FAR_FUTURE}'))",
        list.table()
    );
    Ok(
        r.query_row(&sql, params![owner, user_id, except, from, to], |x| {
            x.get(0)
        })?,
    )
}

struct Checked {
    user_id: Option<i64>,
    rate: Dec4,
    from: Option<Date>,
    to: Option<Date>,
}

fn check(list: List, input: &LineInput) -> Result<Checked> {
    let rate = parse_hourly_rate(input.hourly_rate.as_ref())?.round_to(2)?;
    let from = parse_optional_date(input.effective_from.as_deref(), "effective_from")?;
    let to = parse_optional_date(input.effective_to.as_deref(), "effective_to")?;
    if let (Some(f), Some(t)) = (from, to)
        && t < f
    {
        return Err(Error::field(
            "effective_to",
            "effective_to must not be before effective_from",
        ));
    }
    let user_id = input.user_id.flatten();
    if list == List::Person && user_id.is_none() {
        return Err(Error::field("user_id", "Choose a person."));
    }
    Ok(Checked {
        user_id,
        rate,
        from,
        to,
    })
}

fn refuse_overlap(
    r: &Reader,
    list: List,
    owner: Option<i64>,
    new: &Checked,
    except: Option<i64>,
) -> Result<()> {
    if overlaps(r, list, owner, new.user_id, new.from, new.to, except)? {
        return Err(Error::field(
            "effective_from",
            "An override for this project and person already overlaps this date range",
        ));
    }
    Ok(())
}

fn must_exist(r: &Reader, table: &'static str, id: i64, message: &str) -> Result<()> {
    let found: bool = r.query_row(
        &format!("SELECT EXISTS (SELECT 1 FROM {table} WHERE id = ?1)"),
        [id],
        |x| x.get(0),
    )?;
    if found {
        Ok(())
    } else {
        Err(Error::not_found(message))
    }
}

fn select(list: List) -> String {
    let project = if list == List::Project {
        "l.project_id"
    } else {
        "NULL"
    };
    let client = if list == List::Client {
        "l.client_id"
    } else {
        "NULL"
    };
    format!(
        "SELECT l.id, {project}, {client}, l.user_id, u.username, coalesce(nullif(u.full_name, ''), u.username),
            l.hourly_rate, l.effective_from, l.effective_to, l.created_at, l.updated_at
         FROM {} l LEFT JOIN users u ON u.id = l.user_id",
        list.table()
    )
}

fn read(row: &Row) -> twb_core::rusqlite::Result<Line> {
    Ok(Line {
        id: row.get(0)?,
        project_id: row.get(1)?,
        client_id: row.get(2)?,
        user_id: row.get(3)?,
        username: row.get(4)?,
        user_display_name: row.get(5)?,
        hourly_rate: row.get(6)?,
        effective_from: row.get(7)?,
        effective_to: row.get(8)?,
        created_at: row.get(9)?,
        updated_at: row.get(10)?,
    })
}

/// The lines of one project or client, or of all people (`owner` `None` for [`List::Person`]).
pub fn lines(r: &Reader, list: List, owner: Option<i64>) -> Result<Vec<Line>> {
    let filter = list
        .owner()
        .map_or("?1 IS NULL".to_owned(), |c| format!("l.{c} = ?1"));
    let mut q = r.prepare(&format!(
        "{} WHERE {filter} ORDER BY l.user_id IS NOT NULL, u.username, l.effective_from, l.id",
        select(list)
    ))?;
    let rows = q.query_map([owner], read)?;
    Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
}

pub fn line(r: &Reader, list: List, id: i64) -> Result<Line> {
    r.query_row(&format!("{} WHERE l.id = ?1", select(list)), [id], read)
        .optional()?
        .ok_or_else(|| Error::not_found("Price line not found"))
}

/// Adds a line. On the person and client lists, a line without an end that began earlier ends the
/// day before the new one begins ("this price from then on"). On a project's list the lines may
/// overlap: the line that starts latest wins on a day (as the old program resolved them).
pub fn add(tx: &Tx, list: List, owner: Option<i64>, input: &LineInput) -> Result<Line> {
    let new = check(list, input)?;
    match (list, owner) {
        (List::Project, Some(id)) => must_exist(tx, "projects", id, "Project not found")?,
        (List::Client, Some(id)) => must_exist(tx, "clients", id, "Client not found")?,
        (List::Person, None) => {}
        _ => return Err(Error::invalid("Wrong price list.")),
    }
    if let Some(id) = new.user_id {
        must_exist(tx, "users", id, "Person not found")?;
    }
    if list != List::Project
        && let Some(from) = new.from
    {
        let owner_sql = list
            .owner()
            .map_or("?1 IS NULL".to_owned(), |c| format!("{c} = ?1"));
        tx.execute(
            &format!(
                "UPDATE {} SET effective_to = ?3, updated_at = ?5 WHERE {owner_sql} AND user_id IS ?2
                   AND effective_to IS NULL AND (effective_from IS NULL OR effective_from < ?4)",
                list.table()
            ),
            params![owner, new.user_id, from.add_days(-1), from, tx.now()],
        )?;
    }
    if list != List::Project {
        refuse_overlap(tx, list, owner, &new, None)?;
    }
    match list.owner() {
        None => tx.execute(
            "INSERT INTO person_rates (user_id, hourly_rate, effective_from, effective_to, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?5)",
            params![new.user_id, new.rate, new.from, new.to, tx.now()],
        )?,
        Some(column) => tx.execute(
            &format!(
                "INSERT INTO {} ({column}, user_id, hourly_rate, effective_from, effective_to, created_at, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?6)",
                list.table()
            ),
            params![owner, new.user_id, new.rate, new.from, new.to, tx.now()],
        )?,
    };
    created(tx, list, tx.last_insert_rowid())
}

/// Who is told on the live screens about a change of this price line.
fn line_audience(line: &Line) -> Audience {
    if let Some(id) = line.project_id {
        Audience::new().project(id)
    } else if let Some(id) = line.client_id {
        Audience::new().client(id)
    } else if let Some(id) = line.user_id {
        Audience::new().user(id).or_can("see_prices")
    } else {
        Audience::new()
    }
}

fn created(tx: &Tx, list: List, id: i64) -> Result<Line> {
    let line = line(tx, list, id)?;
    tx.log(Change::created(list.entity(), id, "price").after(&line))?;
    tx.event_for(
        "price.changed",
        serde_json::json!({"id": id}),
        &line_audience(&line),
    )?;
    Ok(line)
}

/// Changes a line. A field that is not sent stays; an empty date means "no limit".
pub fn update(tx: &Tx, list: List, id: i64, input: &LineInput) -> Result<Line> {
    let old = line(tx, list, id)?;
    let text = |d: Option<Date>| d.map(|d| d.to_string());
    let old_rate = || Some(serde_json::Value::String(old.hourly_rate.to_string()));
    let rate = match &input.hourly_rate {
        None | Some(serde_json::Value::Null) => old_rate(),
        Some(serde_json::Value::String(s)) if s.trim().is_empty() => old_rate(),
        Some(value) => Some(value.clone()),
    };
    let merged = LineInput {
        user_id: Some(match input.user_id {
            Some(value) => value,
            None => old.user_id,
        }),
        hourly_rate: rate,
        effective_from: input
            .effective_from
            .clone()
            .or_else(|| text(old.effective_from)),
        effective_to: input
            .effective_to
            .clone()
            .or_else(|| text(old.effective_to)),
    };
    let new = check(list, &merged)?;
    let owner = match list {
        List::Project => old.project_id,
        List::Client => old.client_id,
        List::Person => None,
    };
    if list != List::Project {
        refuse_overlap(tx, list, owner, &new, Some(id))?;
    }
    tx.execute(
        &format!(
            "UPDATE {} SET user_id = ?1, hourly_rate = ?2, effective_from = ?3, effective_to = ?4, updated_at = ?5
             WHERE id = ?6",
            list.table()
        ),
        params![new.user_id, new.rate, new.from, new.to, tx.now(), id],
    )?;
    let line = line(tx, list, id)?;
    tx.log(
        Change::updated(list.entity(), id, "price")
            .before(&old)
            .after(&line),
    )?;
    tx.event_for(
        "price.changed",
        serde_json::json!({"id": id}),
        &line_audience(&line),
    )?;
    Ok(line)
}

pub fn remove(tx: &Tx, list: List, id: i64) -> Result<Line> {
    let old = line(tx, list, id)?;
    tx.execute(&format!("DELETE FROM {} WHERE id = ?1", list.table()), [id])?;
    tx.log(Change::deleted(list.entity(), id, "price").before(&old))?;
    tx.event_for(
        "price.changed",
        serde_json::json!({"id": id}),
        &line_audience(&old),
    )?;
    Ok(old)
}

/// For "copy a project": its price lines and currency go to the copy.
pub fn copy_project_prices(tx: &Tx, from: i64, to: i64) -> Result<()> {
    tx.execute(
        "INSERT INTO rate_overrides (project_id, user_id, hourly_rate, effective_from, effective_to, created_at, updated_at)
         SELECT ?2, user_id, hourly_rate, effective_from, effective_to, ?3, ?3 FROM rate_overrides WHERE project_id = ?1",
        params![from, to, tx.now()],
    )?;
    tx.execute(
        "INSERT INTO price_currencies (project_id, currency_code)
         SELECT ?2, currency_code FROM price_currencies WHERE project_id = ?1",
        params![from, to],
    )?;
    Ok(())
}

/// Removes the price lines of a project that is deleted.
pub fn delete_project_lines(tx: &Tx, project_id: i64) -> Result<usize> {
    Ok(tx.execute(
        "DELETE FROM rate_overrides WHERE project_id = ?1",
        [project_id],
    )?)
}
