//! Lists: page, sort, search. Sort and search only work on the columns named in the code, and never on a
//! price or cost the person may not see.
//!
//! ```ignore
//! let spec = ListSpec {
//!     select: "p.id, p.name, p.hourly_rate",
//!     from: "projects p",
//!     sort: &[("name", "p.name")],
//!     price_sort: &[("hourly_rate", "p.hourly_rate")],
//!     default_sort: "name",
//!     search: &["p.name", "p.description"],
//!     ..ListSpec::DEFAULT
//! };
//! let mut filter = Filter::new();
//! filter.and(scope.projects("p.id"));
//! filter.bind("p.status = ?", status);
//! list(r, &user, &spec, &query, filter, |row| Ok(..))
//! ```

use rusqlite::Row;
use rusqlite::types::Value;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::db::Reader;
use crate::error::{Error, Result};
use crate::user::User;

pub const MAX_PER_PAGE: u32 = 100;
const DEFAULT_PER_PAGE: u32 = 25;

/// `?page=2&per_page=50&sort=-name&q=text`. Take other filters with a second `Query<..>`.
#[derive(Debug, Clone, Default, Deserialize, TS)]
pub struct ListQuery {
    pub page: Option<u32>,
    pub per_page: Option<u32>,
    /// A sort name, with `-` in front for the other way.
    pub sort: Option<String>,
    pub q: Option<String>,
}

#[derive(Debug, Clone, Copy)]
pub struct ListSpec {
    pub select: &'static str,
    pub from: &'static str,
    /// (name in `?sort=`, SQL)
    pub sort: &'static [(&'static str, &'static str)],
    pub price_sort: &'static [(&'static str, &'static str)],
    pub cost_sort: &'static [(&'static str, &'static str)],
    pub default_sort: &'static str,
    pub search: &'static [&'static str],
}

impl ListSpec {
    pub const DEFAULT: ListSpec = ListSpec {
        select: "*",
        from: "",
        sort: &[],
        price_sort: &[],
        cost_sort: &[],
        default_sort: "",
        search: &[],
    };
}

/// The `WHERE` part. The SQL texts are yours; values from outside go in with `bind`.
#[derive(Debug, Default)]
pub struct Filter {
    clauses: Vec<String>,
    values: Vec<Value>,
}

impl Filter {
    pub fn new() -> Filter {
        Filter::default()
    }

    /// A condition without a value, such as `scope.projects("p.id")`.
    pub fn and(&mut self, condition: impl Into<String>) -> &mut Filter {
        self.clauses.push(condition.into());
        self
    }

    /// A condition with one `?`.
    pub fn bind(&mut self, condition: &'static str, value: impl Into<Value>) -> &mut Filter {
        self.clauses.push(condition.to_owned());
        self.values.push(value.into());
        self
    }

    fn sql(&self) -> String {
        if self.clauses.is_empty() {
            "1=1".to_owned()
        } else {
            self.clauses
                .iter()
                .map(|c| format!("({c})"))
                .collect::<Vec<_>>()
                .join(" AND ")
        }
    }
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct Page<T> {
    pub items: Vec<T>,
    #[ts(type = "number")]
    pub total: i64,
    pub page: u32,
    pub per_page: u32,
}

impl<T: Serialize> Page<T> {
    /// The reply with the items also under the key of the old door.
    pub fn also_as(&self, key: &str) -> Result<serde_json::Value> {
        let mut v = serde_json::to_value(self)?;
        v[key] = v["items"].clone();
        Ok(v)
    }
}

/// The last words of every order, so that rows that sort the same keep one order from page to page:
/// the row of the first table (when it has one) and then the first column.
fn tie_break(r: &Reader, spec: &ListSpec) -> String {
    let mut words = spec.from.split_whitespace();
    let table = words.next().unwrap_or("").trim_end_matches(',');
    let alias = match words.next() {
        Some(w) if w.eq_ignore_ascii_case("as") => words.next(),
        Some(w)
            if [
                "join", "left", "inner", "cross", "natural", "right", "full", "indexed", "not",
            ]
            .iter()
            .any(|k| w.eq_ignore_ascii_case(k)) =>
        {
            None
        }
        other => other,
    };
    let name = alias.map_or(table, |a| a.trim_end_matches(','));
    let row = format!("{name}.rowid");
    // A view or a part in brackets has no rowid.
    if r.prepare(&format!("SELECT {row} FROM {} LIMIT 0", spec.from))
        .is_ok()
    {
        format!("{row}, 1")
    } else {
        "1".to_owned()
    }
}

fn order(spec: &ListSpec, user: &User, sort: Option<&str>, last: &str) -> Result<String> {
    let wanted = sort.filter(|s| !s.is_empty()).unwrap_or(spec.default_sort);
    if wanted.is_empty() {
        return Ok(format!(" ORDER BY {last}"));
    }
    let (name, direction) = match wanted.strip_prefix('-') {
        Some(n) => (n, "DESC"),
        None => (wanted, "ASC"),
    };
    let find =
        |list: &[(&str, &'static str)]| list.iter().find(|(n, _)| *n == name).map(|(_, sql)| *sql);
    let column = find(spec.sort)
        .or_else(|| find(spec.price_sort).filter(|_| user.see_prices()))
        .or_else(|| find(spec.cost_sort).filter(|_| user.see_costs()))
        .ok_or_else(|| Error::field("sort", "This list cannot be sorted like that."))?;
    Ok(format!(" ORDER BY {column} {direction}, {last}"))
}

/// One page of rows and the number of all rows that fit.
pub fn list<T>(
    r: &Reader,
    user: &User,
    spec: &ListSpec,
    query: &ListQuery,
    mut filter: Filter,
    map: impl FnMut(&Row) -> rusqlite::Result<T>,
) -> Result<Page<T>> {
    if let Some(q) = query
        .q
        .as_deref()
        .map(str::trim)
        .filter(|q| !q.is_empty() && !spec.search.is_empty())
    {
        let like = format!(
            "%{}%",
            q.replace('\\', "\\\\")
                .replace('%', "\\%")
                .replace('_', "\\_")
        );
        let any: Vec<String> = spec
            .search
            .iter()
            .map(|c| format!("twb_lower({c}) LIKE twb_lower(?) ESCAPE '\\'"))
            .collect();
        filter.clauses.push(any.join(" OR "));
        filter
            .values
            .extend(spec.search.iter().map(|_| Value::Text(like.clone())));
    }
    let page = query.page.unwrap_or(1).max(1);
    let per_page = query
        .per_page
        .unwrap_or(DEFAULT_PER_PAGE)
        .clamp(1, MAX_PER_PAGE);
    let condition = filter.sql();
    let total: i64 = r.query_row(
        &format!("SELECT count(*) FROM {} WHERE {condition}", spec.from),
        rusqlite::params_from_iter(&filter.values),
        |row| row.get(0),
    )?;
    let sql = format!(
        "SELECT {} FROM {} WHERE {condition}{} LIMIT {per_page} OFFSET {}",
        spec.select,
        spec.from,
        order(spec, user, query.sort.as_deref(), &tie_break(r, spec))?,
        (page as u64 - 1) * per_page as u64
    );
    let mut statement = r.prepare(&sql)?;
    let items = statement
        .query_map(rusqlite::params_from_iter(&filter.values), map)?
        .collect::<rusqlite::Result<_>>()?;
    Ok(Page {
        items,
        total,
        page,
        per_page,
    })
}
