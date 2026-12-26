//! A table of rows and columns that becomes CSV, Excel or JSON. A column can be marked as price or cost:
//! it is left out for a person who may not see it, so every export takes the user.

use axum::response::Response;
use rust_xlsxwriter::{Format, Workbook};
use serde_json::{Map, Value};

use crate::dec::Dec4;
use crate::error::{Error, Result};
use crate::time::{Date, Instant};
use crate::user::User;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Mark {
    Price,
    Cost,
}

#[derive(Debug, Clone)]
pub struct Column {
    pub key: &'static str,
    pub label: String,
    pub mark: Option<Mark>,
    /// Decimals shown in Excel for numbers; `None` as written.
    pub decimals: Option<u8>,
}

impl Column {
    pub fn new(key: &'static str, label: impl Into<String>) -> Column {
        Column {
            key,
            label: label.into(),
            mark: None,
            decimals: None,
        }
    }

    pub fn price(mut self) -> Column {
        self.mark = Some(Mark::Price);
        self
    }

    pub fn cost(mut self) -> Column {
        self.mark = Some(Mark::Cost);
        self
    }

    pub fn decimals(mut self, d: u8) -> Column {
        self.decimals = Some(d);
        self
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Cell {
    Empty,
    Text(String),
    Number(Dec4),
    Int(i64),
    Bool(bool),
}

impl From<&str> for Cell {
    fn from(v: &str) -> Cell {
        Cell::Text(v.to_owned())
    }
}
impl From<String> for Cell {
    fn from(v: String) -> Cell {
        Cell::Text(v)
    }
}
impl From<Dec4> for Cell {
    fn from(v: Dec4) -> Cell {
        Cell::Number(v)
    }
}
impl From<i64> for Cell {
    fn from(v: i64) -> Cell {
        Cell::Int(v)
    }
}
impl From<bool> for Cell {
    fn from(v: bool) -> Cell {
        Cell::Bool(v)
    }
}
impl From<Date> for Cell {
    fn from(v: Date) -> Cell {
        Cell::Text(v.to_string())
    }
}
impl From<Instant> for Cell {
    fn from(v: Instant) -> Cell {
        Cell::Text(v.to_string())
    }
}
impl<T: Into<Cell>> From<Option<T>> for Cell {
    fn from(v: Option<T>) -> Cell {
        v.map_or(Cell::Empty, Into::into)
    }
}

/// A spreadsheet runs a cell that starts like a formula. A quote in front makes it text.
fn harmless(text: &str) -> String {
    if text.starts_with(['=', '+', '-', '@', '\t', '\r', '\n', '|', '%'])
        || text.starts_with(['＝', '＋', '－', '＠'])
    {
        format!("'{text}")
    } else {
        text.to_owned()
    }
}

fn quoted(text: &str, delimiter: char) -> String {
    if text.contains([delimiter, '"', '\n', '\r']) {
        format!("\"{}\"", text.replace('"', "\"\""))
    } else {
        text.to_owned()
    }
}

#[derive(Debug, Clone)]
pub struct Table {
    pub title: String,
    pub columns: Vec<Column>,
    /// Each row has one cell for each column.
    pub rows: Vec<Vec<Cell>>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ExportFormat {
    Csv,
    Xlsx,
    Json,
}

impl Table {
    pub fn new(title: impl Into<String>, columns: Vec<Column>) -> Table {
        Table {
            title: title.into(),
            columns,
            rows: Vec::new(),
        }
    }

    pub fn row(&mut self, cells: Vec<Cell>) -> &mut Table {
        self.rows.push(cells);
        self
    }

    /// The columns this person may see. `shows` are the price keys that this door keeps visible for
    /// a person without `see_prices` (own rows or rows to approve).
    fn visible(&self, user: &User, shows: &[&'static str]) -> Vec<usize> {
        (0..self.columns.len())
            .filter(|i| match self.columns[*i].mark {
                None => true,
                Some(Mark::Price) => user.see_prices() || shows.contains(&self.columns[*i].key),
                Some(Mark::Cost) => user.see_costs(),
            })
            .collect()
    }

    pub fn csv(&self, user: &User, delimiter: char) -> String {
        self.csv_shows(user, &[], delimiter)
    }

    /// CSV with the price keys of `shows` kept for a person without `see_prices`.
    pub fn csv_shows(&self, user: &User, shows: &[&'static str], delimiter: char) -> String {
        let show = self.visible(user, shows);
        let sep = delimiter.to_string();
        let mut out = show
            .iter()
            .map(|i| quoted(&harmless(&self.columns[*i].label), delimiter))
            .collect::<Vec<_>>()
            .join(&sep);
        out.push_str("\r\n");
        for row in &self.rows {
            let line: Vec<String> = show
                .iter()
                .map(|i| match row.get(*i).unwrap_or(&Cell::Empty) {
                    Cell::Empty => String::new(),
                    Cell::Text(t) => quoted(&harmless(t), delimiter),
                    Cell::Number(n) => quoted(&n.to_string(), delimiter),
                    Cell::Int(n) => n.to_string(),
                    Cell::Bool(b) => b.to_string(),
                })
                .collect();
            out.push_str(&line.join(&sep));
            out.push_str("\r\n");
        }
        out
    }

    pub fn xlsx(&self, user: &User) -> Result<Vec<u8>> {
        self.xlsx_shows(user, &[])
    }

    /// Excel with the price keys of `shows` kept for a person without `see_prices`.
    pub fn xlsx_shows(&self, user: &User, shows: &[&'static str]) -> Result<Vec<u8>> {
        let show = self.visible(user, shows);
        let bold = Format::new().set_bold();
        let mut book = Workbook::new();
        let sheet = book.add_worksheet();
        let name: String = self
            .title
            .chars()
            .filter(|c| !"[]:*?/\\'".contains(*c))
            .take(31)
            .collect();
        if !name.trim().is_empty() {
            sheet.set_name(name).map_err(Error::internal)?;
        }
        for (column, i) in show.iter().enumerate() {
            let column = column as u16;
            sheet
                .write_string_with_format(0, column, &self.columns[*i].label, &bold)
                .map_err(Error::internal)?;
            let number = self.columns[*i].decimals.map(|d| {
                let zeros = "0".repeat(d as usize);
                Format::new().set_num_format(if d == 0 {
                    "#,##0".to_owned()
                } else {
                    format!("#,##0.{zeros}")
                })
            });
            let plain = Format::new();
            for (line, row) in self.rows.iter().enumerate() {
                let line = line as u32 + 1;
                let format = number.as_ref().unwrap_or(&plain);
                // Text is written as text, never as a formula. Excel itself keeps numbers as doubles.
                match row.get(*i).unwrap_or(&Cell::Empty) {
                    Cell::Empty => continue,
                    Cell::Text(t) => sheet.write_string(line, column, fit_cell(t)),
                    Cell::Number(n) => sheet.write_number_with_format(
                        line,
                        column,
                        n.raw() as f64 / Dec4::SCALE as f64,
                        format,
                    ),
                    Cell::Int(n) => sheet.write_number(line, column, *n as f64),
                    Cell::Bool(b) => sheet.write_boolean(line, column, *b),
                }
                .map_err(Error::internal)?;
            }
        }
        sheet.autofit();
        book.save_to_buffer().map_err(Error::internal)
    }

    /// An array of objects with the column keys.
    pub fn json(&self, user: &User) -> Result<Value> {
        self.json_shows(user, &[])
    }

    /// JSON with the price keys of `shows` kept for a person without `see_prices`.
    pub fn json_shows(&self, user: &User, shows: &[&'static str]) -> Result<Value> {
        let show = self.visible(user, shows);
        let mut out = Vec::with_capacity(self.rows.len());
        for row in &self.rows {
            let mut object = Map::new();
            for i in &show {
                let value = match row.get(*i).unwrap_or(&Cell::Empty) {
                    Cell::Empty => Value::Null,
                    Cell::Text(t) => Value::String(t.clone()),
                    Cell::Number(n) => serde_json::to_value(n)?,
                    Cell::Int(n) => Value::from(*n),
                    Cell::Bool(b) => Value::Bool(*b),
                };
                object.insert(self.columns[*i].key.to_owned(), value);
            }
            out.push(Value::Object(object));
        }
        Ok(Value::Array(out))
    }

    /// The download reply: `name` without ending.
    pub fn download(
        &self,
        user: &User,
        format: ExportFormat,
        name: &str,
        delimiter: char,
    ) -> Result<Response> {
        self.download_shows(user, &[], format, name, delimiter)
    }

    /// [`Table::download`] with the price keys of `shows` kept for a person without `see_prices`.
    pub fn download_shows(
        &self,
        user: &User,
        shows: &[&'static str],
        format: ExportFormat,
        name: &str,
        delimiter: char,
    ) -> Result<Response> {
        match format {
            // The mark at the start tells Excel that the file is UTF-8.
            ExportFormat::Csv => crate::files::download(
                format!("\u{feff}{}", self.csv_shows(user, shows, delimiter)).into_bytes(),
                &format!("{name}.csv"),
            ),
            ExportFormat::Xlsx => {
                crate::files::download(self.xlsx_shows(user, shows)?, &format!("{name}.xlsx"))
            }
            ExportFormat::Json => crate::files::download(
                serde_json::to_vec(&self.json_shows(user, shows)?)?,
                &format!("{name}.json"),
            ),
        }
    }
}

/// Excel takes no more than 32,767 characters in a cell (counted as UTF-16, as Excel does).
fn fit_cell(text: &str) -> std::borrow::Cow<'_, str> {
    const MAX: usize = 32_767;
    if text.encode_utf16().count() <= MAX {
        return text.into();
    }
    let mut left = MAX - 1;
    let mut cut: String = text
        .chars()
        .take_while(|c| {
            let fits = c.len_utf16() <= left;
            left = left.saturating_sub(c.len_utf16());
            fits
        })
        .collect();
    cut.push('…');
    cut.into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    fn person(permissions: &[&str]) -> User {
        User {
            id: 1,
            username: "a".into(),
            full_name: None,
            email: None,
            role: "user".into(),
            is_admin: false,
            is_super_admin: false,
            roles: vec![],
            permissions: permissions
                .iter()
                .map(|p| p.to_string())
                .collect::<BTreeSet<_>>(),
            hidden_modules_by_role: vec![],
            client_id: None,
            client_portal_enabled: false,
            portal_only: false,
            timezone: None,
            week_start_day: 1,
            language: None,
            theme: None,
        }
    }

    fn table() -> Table {
        let mut t = Table::new(
            "Hours",
            vec![
                Column::new("name", "Name"),
                Column::new("rate", "Rate").price(),
                Column::new("cost", "Cost").cost(),
            ],
        );
        t.row(vec![
            "=SUM(A1)".into(),
            Dec4::parse("-12.5").unwrap().into(),
            Dec4::parse("3").unwrap().into(),
        ]);
        t.row(vec!["a,\"b\"".into(), Cell::Empty, Cell::Empty]);
        t
    }

    #[test]
    fn formulas_become_text_and_numbers_stay_numbers() {
        let all = person(&["see_prices", "see_costs"]);
        assert_eq!(
            table().csv(&all, ','),
            "Name,Rate,Cost\r\n'=SUM(A1),-12.5,3\r\n\"a,\"\"b\"\"\",,\r\n"
        );
        assert!(table().csv(&all, ';').contains("\r\n'=SUM(A1);-12.5;3\r\n"));
        assert!(table().xlsx(&all).unwrap().starts_with(b"PK"));
    }

    #[test]
    fn hidden_columns_are_not_in_any_export() {
        let none = person(&[]);
        assert_eq!(
            table().csv(&none, ','),
            "Name\r\n'=SUM(A1)\r\n\"a,\"\"b\"\"\"\r\n"
        );
        let json = table().json(&none).unwrap().to_string();
        assert!(!json.contains("rate") && !json.contains("cost") && !json.contains("12.5"));
    }

    #[test]
    fn a_door_may_keep_the_price_column_it_names_in_csv_excel_and_json() {
        let none = person(&[]);
        let csv = table().csv_shows(&none, &["rate"], ',');
        assert!(csv.starts_with("Name,Rate\r\n"), "{csv}");
        assert!(!csv.contains("Cost"), "{csv}");
        assert!(csv.contains("-12.5"), "{csv}");
        let json = table().json_shows(&none, &["rate"]).unwrap().to_string();
        assert!(json.contains("\"rate\":-12.5"), "{json}");
        assert!(!json.contains("cost"), "{json}");
        assert!(
            table()
                .xlsx_shows(&none, &["rate"])
                .unwrap()
                .starts_with(b"PK")
        );
        // The cost column stays hidden even when a price column is shown.
        assert!(!table().csv_shows(&none, &["rate"], ',').contains("Cost"));
    }
}
