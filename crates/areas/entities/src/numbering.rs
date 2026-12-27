//! The invoice-numbering engine of the Legal entities module: entity number formats, the series
//! of a legal entity, the printed number, duplicates and issue errors.
//!
//! The old program numbered invoices from SQLAlchemy `before_flush` / `after_flush_postexec`
//! listeners. In the new program the area that changes an invoice calls these functions in one
//! transaction (`allocate_for_invoice`, `name_new_draft`, ...), and writes its own `invoices` row.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use ts_rs::TS;
use twb_core::rusqlite::types::Value as Sql;
use twb_core::rusqlite::{OptionalExtension, params, params_from_iter};
use twb_core::{Audience, Date, Error, Reader, Result, Tx};

use crate::forms::{InvoiceRef, PrintedRef, printed_ref_of};
use crate::rules;
use crate::store::{self, BillingEntity, Series};

/// A {SEQ} number's holder that is in the way of another invoice.
#[derive(Debug, Clone, Serialize, TS, PartialEq, Eq)]
pub struct HeldBy {
    /// `None`: a number given in the same flush (old `(None, number, None)`).
    pub id: Option<i64>,
    pub number: String,
    pub status: Option<String>,
}

/// What issuing an invoice said about its number.
#[derive(Debug, Clone, Serialize, TS)]
pub struct NumberingResult {
    pub number: String,
    pub printed: String,
    pub held_by: Option<HeldBy>,
    pub draft_said: Option<String>,
    pub repeated: Option<PrintedRef>,
    /// The number the invoice had before (for the copies in time entries).
    #[serde(skip)]
    pub old_number: String,
}

/// Why a number could not be given when an invoice left draft.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum IssueNumberError {
    /// The module is off or the entity has no series: a DRAFT-… draft cannot be issued as it is.
    NumberNotAssigned,
    /// Another writer took the number, or the database was locked.
    NumberJustTaken,
    /// The printed number is already on another invoice of this client.
    DuplicatePrintedNumber {
        printed: String,
        number: String,
        other_id: i64,
        other_number: String,
        other_date: Option<Date>,
    },
}

impl IssueNumberError {
    pub fn code(&self) -> &'static str {
        match self {
            IssueNumberError::NumberNotAssigned => "number_not_assigned",
            IssueNumberError::NumberJustTaken => "number_just_taken",
            IssueNumberError::DuplicatePrintedNumber { .. } => "duplicate_printed_number",
        }
    }

    pub fn text(&self) -> &'static str {
        match self {
            IssueNumberError::NumberNotAssigned => {
                "The invoice has no number yet: issue it with Mark as issued first"
            }
            IssueNumberError::NumberJustTaken => "This number was just taken, try again",
            IssueNumberError::DuplicatePrintedNumber { .. } => {
                "This printed number is already used for this client"
            }
        }
    }

    pub fn payload(&self) -> serde_json::Value {
        match self {
            IssueNumberError::DuplicatePrintedNumber {
                printed,
                number,
                other_id,
                other_number,
                other_date,
            } => serde_json::json!({
                "error": self.code(),
                "message": self.text(),
                "printed_number": printed,
                "invoice_number": number,
                "duplicate_of": {
                    "id": other_id,
                    "invoice_number": other_number,
                    "issue_date": other_date.map(|d| d.to_string()),
                },
            }),
            _ => serde_json::json!({"error": self.code(), "message": self.text()}),
        }
    }
}

/// The fixed text of a numbering error on a path with no dialog.
pub fn issue_error_text(error: &IssueNumberError) -> String {
    match error {
        IssueNumberError::DuplicatePrintedNumber {
            printed,
            other_number,
            ..
        } => format!(
            "No. {printed} is already used for this client (invoice {other_number}): issue the invoice with Mark as issued first"
        ),
        _ => error.text().to_owned(),
    }
}

/// A number given by hand belongs to another invoice.
#[derive(Debug, Clone)]
pub struct NumberTaken {
    pub number: String,
    pub owner: InvoiceRef,
    pub next_free: String,
}

impl NumberTaken {
    /// The reply the invoice forms send (409, old NumberTaken fields).
    pub fn into_error(&self) -> Error {
        let mut message = format!("Number already taken by {}", self.owner.number);
        if !self.owner.client.is_empty() {
            message.push_str(" · ");
            message.push_str(&self.owner.client);
        }
        if !self.owner.date.is_empty() {
            message.push_str(" · ");
            message.push_str(&self.owner.date);
        }
        let mut error = Error::new(
            twb_core::axum::http::StatusCode::CONFLICT,
            "number_taken",
            message,
        );
        error
            .fields
            .insert("invoice_number".to_owned(), self.number.clone());
        let _ = error.extra.insert(
            "taken",
            serde_json::to_value(&self.owner).unwrap_or(serde_json::Value::Null),
        );
        let _ = error.extra.insert(
            "next_free",
            serde_json::Value::String(self.next_free.clone()),
        );
        error
    }
}

/// The number fields of an invoice this area needs (read from or given to the bills area).
#[derive(Debug, Clone, Default, Serialize, Deserialize, TS)]
pub struct InvoiceNumber {
    pub id: Option<i64>,
    #[serde(default)]
    pub invoice_number: String,
    #[serde(default)]
    pub printed_number: Option<String>,
    #[serde(default)]
    pub printed_number_edited: bool,
    #[serde(default)]
    pub billing_entity_id: Option<i64>,
    #[serde(default)]
    pub client_id: Option<i64>,
    #[serde(default)]
    pub client_entity_id: Option<i64>,
    #[serde(default)]
    pub number_series_id: Option<i64>,
    #[serde(default)]
    pub issue_date: Option<Date>,
    #[serde(default)]
    pub period_end: Option<Date>,
    #[serde(default = "draft_status")]
    pub status: String,
    /// The number the form showed when the draft was last worked on (`_numbering_expected`).
    #[serde(skip)]
    pub expected_number: Option<String>,
    /// The printed number the person agreed to repeat (`_confirm_duplicate_printed`).
    #[serde(skip)]
    pub confirm_duplicate_printed: Option<String>,
}

fn draft_status() -> String {
    "draft".to_owned()
}

impl InvoiceNumber {
    pub fn status_text(&self) -> &str {
        if self.status.is_empty() {
            "draft"
        } else {
            &self.status
        }
    }
}

/// A draft without a number of its own yet.
pub fn is_draft_placeholder(number: &str) -> bool {
    number.starts_with(rules::DRAFT_PREFIX)
}

/// The invoice's Bill to legal entity of the client, when the Client legal entities module is on.
pub fn bill_to_entity_id(client_entity_id: Option<i64>, bill_to_on: bool) -> Option<i64> {
    if bill_to_on { client_entity_id } else { None }
}

// --- formatting helpers ---------------------------------------------------------------------------

pub fn entity_format_number(
    entity: &BillingEntity,
    issue_date: Date,
    seq: Option<i64>,
    period: Option<Date>,
) -> Option<String> {
    rules::format_invoice_number(
        entity.number_format.as_deref().unwrap_or(""),
        entity.number_counter,
        issue_date,
        seq,
        period,
    )
}

pub fn format_series_number(
    series: &Series,
    seq: Option<i64>,
    issue_date: Date,
    period: Option<Date>,
) -> String {
    rules::format_series_number(
        &series.number_format,
        series.reset_yearly,
        seq,
        issue_date,
        period,
    )
}

pub fn series_seq_of(
    series: &Series,
    number: &str,
    issue_date: Date,
    period: Option<Date>,
) -> Option<i64> {
    rules::series_seq_of(
        &series.number_format,
        series.reset_yearly,
        number,
        issue_date,
        period,
    )
}

pub fn format_printed_number(
    series: &Series,
    number: &str,
    seq: Option<i64>,
    issue_date: Date,
    period: Option<Date>,
) -> String {
    rules::format_printed_number(
        &series.number_format,
        &series.printed_format,
        series.reset_yearly,
        number,
        seq,
        issue_date,
        period,
    )
}

// --- invoice lookups ------------------------------------------------------------------------------

/// The invoice that already has this number, or None.
pub fn number_owner(
    r: &Reader,
    number: &str,
    exclude_invoice_id: Option<i64>,
) -> Result<Option<InvoiceRef>> {
    if number.is_empty() {
        return Ok(None);
    }
    let row = match exclude_invoice_id {
        Some(exclude) => r
            .query_row(
                "SELECT invoice_number, client_name, issue_date FROM invoices
                 WHERE invoice_number = ?1 AND id <> ?2 ORDER BY id ASC LIMIT 1",
                params![number, exclude],
                invoice_ref_row,
            )
            .optional()?,
        None => r
            .query_row(
                "SELECT invoice_number, client_name, issue_date FROM invoices
                 WHERE invoice_number = ?1 ORDER BY id ASC LIMIT 1",
                [number],
                invoice_ref_row,
            )
            .optional()?,
    };
    Ok(row)
}

fn invoice_ref_row(row: &twb_core::rusqlite::Row) -> twb_core::rusqlite::Result<InvoiceRef> {
    Ok(InvoiceRef {
        number: row.get(0)?,
        client: row.get::<_, Option<String>>(1)?.unwrap_or_default(),
        date: row
            .get::<_, Option<Date>>(2)?
            .map(|d| d.to_string())
            .unwrap_or_default(),
    })
}

fn number_taken(r: &Reader, number: &str, exclude_invoice_id: Option<i64>) -> Result<bool> {
    Ok(number_owner(r, number, exclude_invoice_id)?.is_some())
}

/// number, or number-2, number-3, … whichever is free.
pub fn unique_number(r: &Reader, number: &str, exclude_invoice_id: Option<i64>) -> Result<String> {
    if !number_taken(r, number, exclude_invoice_id)? {
        return Ok(number.to_owned());
    }
    let mut n = 2u64;
    loop {
        let candidate = format!("{number}-{n}");
        if !number_taken(r, &candidate, exclude_invoice_id)? {
            return Ok(candidate);
        }
        n += 1;
    }
}

/// The number to offer when `number` (default: the entity's next number) is taken.
pub fn next_free_number(
    r: &Reader,
    entity: &BillingEntity,
    issue_date: Option<Date>,
    number: Option<&str>,
    period: Option<Date>,
) -> Result<Option<String>> {
    let issue = issue_date.unwrap_or(r.today()?);
    if rules::uses_seq(entity.number_format.as_deref().unwrap_or("")) {
        let mut seq = entity.number_counter + 1;
        loop {
            let Some(candidate) = entity_format_number(entity, issue, Some(seq), period) else {
                return Ok(None);
            };
            if !number_taken(r, &candidate, None)? {
                return Ok(Some(candidate));
            }
            seq += 1;
        }
    }
    let base = match number {
        Some(n) => Some(n.to_owned()),
        None => entity_format_number(entity, issue, None, period),
    };
    match base {
        Some(base) if !base.is_empty() => Ok(Some(unique_number(r, &base, None)?)),
        _ => Ok(None),
    }
}

/// Raise NumberTaken if `number` belongs to another invoice.
pub fn check_number(
    r: &Reader,
    entity: Option<&BillingEntity>,
    number: &str,
    issue_date: Option<Date>,
    exclude_invoice_id: Option<i64>,
    period: Option<Date>,
) -> Result<std::result::Result<(), NumberTaken>> {
    let Some(owner) = number_owner(r, number, exclude_invoice_id)? else {
        return Ok(Ok(()));
    };
    let issue = issue_date.unwrap_or(r.today()?);
    let offer = match entity {
        Some(entity) => {
            next_free_number(r, entity, Some(issue), Some(number), period)?.unwrap_or_default()
        }
        None => unique_number(r, number, exclude_invoice_id)?,
    };
    Ok(Err(NumberTaken {
        number: number.to_owned(),
        owner,
        next_free: offer,
    }))
}

/// Raise NumberTaken if a number set by hand belongs to another invoice (offer: the series, not "-2").
pub fn check_set_number(
    r: &Reader,
    number: &str,
    exclude_invoice_id: Option<i64>,
) -> Result<std::result::Result<(), NumberTaken>> {
    let Some(owner) = number_owner(r, number, exclude_invoice_id)? else {
        return Ok(Ok(()));
    };
    Ok(Err(NumberTaken {
        number: number.to_owned(),
        owner,
        next_free: String::new(),
    }))
}

/// Move the entity's {SEQ} counter up to `number` if it is the format's number past the counter.
/// Returns the entity's counter after the call.
pub fn claim_number(
    tx: &Tx,
    entity_id: i64,
    number: &str,
    issue_date: Option<Date>,
    period: Option<Date>,
) -> Result<i64> {
    let entity = store::get_entity(tx, entity_id)?;
    let issue = issue_date.unwrap_or(tx.today()?);
    let seq = rules::entity_seq_of(
        entity.number_format.as_deref().unwrap_or(""),
        number,
        issue,
        period,
    );
    if let Some(seq) = seq
        && seq > entity.number_counter
    {
        tx.execute(
            "UPDATE billing_entities SET number_counter = ?1, updated_at = ?2 WHERE id = ?3",
            params![seq, tx.now(), entity_id],
        )?;
        return Ok(seq);
    }
    Ok(entity.number_counter)
}

/// The entity's next number as the form shows it.
pub fn preview_invoice_number(
    entity: &BillingEntity,
    issue_date: Date,
    period: Option<Date>,
) -> Option<String> {
    entity_format_number(entity, issue_date, None, period)
}

/// The entity's next number for the form, with the invoice holding it and the next free one.
#[derive(Debug, Clone, Serialize, TS)]
pub struct NumberPreview {
    pub number: String,
    pub taken: Option<InvoiceRef>,
    pub next_free: String,
}

pub fn number_preview(
    r: &Reader,
    entity: &BillingEntity,
    issue_date: Option<Date>,
    period: Option<Date>,
) -> Result<NumberPreview> {
    let issue = issue_date.unwrap_or(r.today()?);
    let number = preview_invoice_number(entity, issue, period).unwrap_or_default();
    let owner = if number.is_empty() {
        None
    } else {
        number_owner(r, &number, None)?
    };
    let next_free = if owner.is_some() {
        next_free_number(r, entity, Some(issue), Some(&number), period)?.unwrap_or_default()
    } else {
        String::new()
    };
    Ok(NumberPreview {
        number,
        taken: owner,
        next_free,
    })
}

/// Next number for an invoice from `entity`, or None if the entity has no format.
/// Bumps the entity's counter when the format uses {SEQ}.
pub fn allocate_invoice_number(
    tx: &Tx,
    entity_id: i64,
    issue_date: Option<Date>,
    period: Option<Date>,
) -> Result<std::result::Result<Option<String>, NumberTaken>> {
    let entity = store::get_entity(tx, entity_id)?;
    let fmt = entity
        .number_format
        .as_deref()
        .unwrap_or("")
        .trim()
        .to_owned();
    if fmt.is_empty() {
        return Ok(Ok(None));
    }
    let issue = issue_date.unwrap_or(tx.today()?);
    let seq = if rules::uses_seq(&fmt) {
        Some(entity.number_counter + 1)
    } else {
        None
    };
    let Some(number) = entity_format_number(&entity, issue, seq, period) else {
        return Ok(Ok(None));
    };
    if let Err(taken) = check_number(tx, Some(&entity), &number, Some(issue), None, period)? {
        return Ok(Err(taken));
    }
    if let Some(seq) = seq {
        tx.execute(
            "UPDATE billing_entities SET number_counter = ?1, updated_at = ?2 WHERE id = ?3",
            params![seq, tx.now(), entity_id],
        )?;
    }
    Ok(Ok(Some(number)))
}

// --- series ---------------------------------------------------------------------------------------

/// True when the entity's invoices are numbered by its series (module on, the entity has series).
pub fn numbers_by_series(r: &Reader, billing_entity_id: Option<i64>) -> Result<bool> {
    let Some(entity_id) = billing_entity_id else {
        return Ok(false);
    };
    Ok(store::numbering_on(r)? && store::entity_has_series(r, entity_id)?)
}

/// The series an invoice takes now, or None (module off, no entity, or no series for it).
pub fn series_for_invoice(
    r: &Reader,
    billing_entity_id: Option<i64>,
    client_id: Option<i64>,
    client_entity_id: Option<i64>,
) -> Result<Option<Series>> {
    let Some(entity_id) = billing_entity_id else {
        return Ok(None);
    };
    if !store::numbering_on(r)? {
        return Ok(None);
    }
    let bill_to = bill_to_entity_id(client_entity_id, store::client_entities_on(r)?);
    store::resolve_series(r, Some(entity_id), client_id, bill_to)
}

/// True when the series has any issued invoice.
pub fn has_issued_invoices(r: &Reader, series_id: Option<i64>) -> Result<bool> {
    let Some(series_id) = series_id.filter(|id| *id != 0) else {
        return Ok(false);
    };
    Ok(r.query_row(
        "SELECT EXISTS (SELECT 1 FROM invoices WHERE number_series_id = ?1 AND status <> 'draft')",
        [series_id],
        |x| x.get(0),
    )?)
}

/// The last invoice of a series that is not a draft.
pub fn last_series_invoice(r: &Reader, series_id: i64) -> Result<Option<PrintedRef>> {
    Ok(r.query_row(
        "SELECT id, invoice_number, client_name, issue_date, printed_number FROM invoices
         WHERE number_series_id = ?1 AND status <> 'draft'
         ORDER BY issue_date DESC, id DESC LIMIT 1",
        [series_id],
        printed_ref_row,
    )
    .optional()?)
}

fn printed_ref_row(row: &twb_core::rusqlite::Row) -> twb_core::rusqlite::Result<PrintedRef> {
    Ok(printed_ref_of(
        row.get(0)?,
        &row.get::<_, String>(1)?,
        &row.get::<_, Option<String>>(2)?.unwrap_or_default(),
        row.get::<_, Option<Date>>(3)?,
        row.get::<_, Option<String>>(4)?.as_deref(),
    ))
}

/// Legal name of a client's legal entity, or "" when it is gone.
pub fn client_entity_name(r: &Reader, client_entity_id: Option<i64>) -> Result<String> {
    let Some(id) = client_entity_id else {
        return Ok(String::new());
    };
    Ok(r.query_row(
        "SELECT legal_name FROM client_entities WHERE id = ?1",
        [id],
        |x| x.get(0),
    )
    .optional()?
    .unwrap_or_default())
}

/// The client id a legal entity of a client belongs to, or None when there is no such entity.
pub fn client_entity_owner(r: &Reader, client_entity_id: i64) -> Result<Option<i64>> {
    Ok(r.query_row(
        "SELECT client_id FROM client_entities WHERE id = ?1",
        [client_entity_id],
        |x| x.get(0),
    )
    .optional()?)
}

/// {client_id: [(id, legal name)]} of the clients' active legal entities, when that module is on.
pub fn client_entity_choices(
    r: &Reader,
    client_ids: &[i64],
) -> Result<BTreeMap<i64, Vec<(i64, String)>>> {
    if client_ids.is_empty() || !store::client_entities_on(r)? {
        return Ok(BTreeMap::new());
    }
    let marks = (0..client_ids.len())
        .map(|_| "?")
        .collect::<Vec<_>>()
        .join(",");
    let sql = format!(
        "SELECT client_id, id, legal_name FROM client_entities
         WHERE client_id IN ({marks}) AND status = 'active' ORDER BY legal_name, id"
    );
    let mut q = r.prepare(&sql)?;
    let rows = q.query_map(params_from_iter(client_ids.iter()), |row| {
        Ok((
            row.get::<_, i64>(0)?,
            row.get::<_, i64>(1)?,
            row.get::<_, String>(2)?,
        ))
    })?;
    let mut out: BTreeMap<i64, Vec<(i64, String)>> = BTreeMap::new();
    for row in rows {
        let (client_id, id, name) = row?;
        out.entry(client_id).or_default().push((id, name));
    }
    Ok(out)
}

/// How a series is named on the forms: its Bill to or client, or the entity's default series.
pub fn series_label(r: &Reader, series: &Series) -> Result<String> {
    if series.client_id.is_none() {
        let name: Option<String> = r
            .query_row(
                "SELECT short_name FROM billing_entities WHERE id = ?1",
                [series.billing_entity_id],
                |x| x.get(0),
            )
            .optional()?;
        return Ok(format!("Default series of {}", name.unwrap_or_default()));
    }
    let client: String = match series.client_id {
        Some(id) => r
            .query_row("SELECT name FROM clients WHERE id = ?1", [id], |x| x.get(0))
            .optional()?
            .unwrap_or_default(),
        None => String::new(),
    };
    if series.client_entity_id.is_some() {
        let name = client_entity_name(r, series.client_entity_id)?;
        if !name.is_empty() {
            return Ok(name);
        }
    }
    Ok(client)
}

/// What a draft from an entity to this client and Bill to will be numbered.
#[derive(Debug, Clone, Serialize, TS)]
pub struct SeriesPreview {
    pub series_id: Option<i64>,
    pub series: String,
    pub number: String,
    pub printed: String,
    pub seq: i64,
    pub year: Option<i32>,
    pub year_starts: bool,
    pub previous: Option<PrintedRef>,
}

pub fn series_preview(
    r: &Reader,
    series: &Series,
    issue_date: Option<Date>,
    period: Option<Date>,
    exclude_invoice_id: Option<i64>,
) -> Result<SeriesPreview> {
    let issue = issue_date.unwrap_or(r.today()?);
    let year = series.counter_year(Some(issue));
    let mut seq = store::last_seq(r, series.id, year)? + 1;
    let mut number = format_series_number(series, Some(seq), issue, period);
    if series.number_format.contains("{SEQ}") {
        while number_owner(r, &number, exclude_invoice_id)?.is_some() {
            seq += 1;
            number = format_series_number(series, Some(seq), issue, period);
        }
    } else {
        number = unique_number(r, &number, exclude_invoice_id)?;
    }
    let previous = last_series_invoice(r, series.id)?;
    Ok(SeriesPreview {
        series_id: (series.id != 0).then_some(series.id),
        series: series_label(r, series)?,
        printed: format_printed_number(series, &number, Some(seq), issue, period),
        number,
        seq,
        year: series.reset_yearly.then_some(year),
        year_starts: series.reset_yearly && seq == 1,
        previous,
    })
}

/// What a draft from `entity_id` to this client and Bill to will be numbered, or None without a series.
pub fn number_preview_for(
    r: &Reader,
    entity_id: Option<i64>,
    client_id: Option<i64>,
    client_entity_id: Option<i64>,
    issue_date: Option<Date>,
    period: Option<Date>,
    exclude_invoice_id: Option<i64>,
) -> Result<Option<SeriesPreview>> {
    let bill_to = bill_to_entity_id(client_entity_id, store::client_entities_on(r)?);
    let Some(series) = store::resolve_series(r, entity_id, client_id, bill_to)? else {
        return Ok(None);
    };
    series_preview(r, &series, issue_date, period, exclude_invoice_id).map(Some)
}

/// For lists: the number a DRAFT-… draft will get, or "". Cheap per row.
#[derive(Debug, Default)]
pub struct WillBeCache {
    on: Option<bool>,
    bill_to_on: bool,
    series: BTreeMap<(i64, Option<i64>, Option<i64>), Series>,
    next: BTreeMap<(i64, i32), i64>,
}

pub fn will_be_number(
    r: &Reader,
    invoice: &InvoiceNumber,
    cache: &mut WillBeCache,
) -> Result<String> {
    if invoice.status_text() != "draft" || !is_draft_placeholder(&invoice.invoice_number) {
        return Ok(String::new());
    }
    let Some(entity_id) = invoice.billing_entity_id else {
        return Ok(String::new());
    };
    if cache.on.is_none() {
        let on = store::numbering_on(r)?;
        let bill_to_on = store::client_entities_on(r)?;
        cache.on = Some(on);
        cache.bill_to_on = bill_to_on;
        if on {
            let mut q = r.prepare(
                "SELECT id, billing_entity_id, client_id, client_entity_id, number_format, printed_format,
                        reset_yearly, status, created_at, updated_at
                 FROM billing_entity_number_series WHERE status = 'active'",
            )?;
            let rows = q.query_map([], |row| {
                Ok(Series {
                    id: row.get(0)?,
                    billing_entity_id: row.get(1)?,
                    client_id: row.get(2)?,
                    client_entity_id: row.get(3)?,
                    number_format: row.get(4)?,
                    printed_format: row.get(5)?,
                    reset_yearly: row.get(6)?,
                    status: row.get(7)?,
                    created_at: row.get(8)?,
                    updated_at: row.get(9)?,
                })
            })?;
            for row in rows {
                let s = row?;
                cache
                    .series
                    .insert((s.billing_entity_id, s.client_id, s.client_entity_id), s);
            }
        }
    }
    if !cache.on.unwrap_or(false) {
        return Ok(String::new());
    }
    let bill_to = if cache.bill_to_on {
        invoice.client_entity_id
    } else {
        None
    };
    let found = cache
        .series
        .get(&(entity_id, invoice.client_id, bill_to))
        .or_else(|| {
            invoice
                .client_id
                .and_then(|cid| cache.series.get(&(entity_id, Some(cid), None)))
        })
        .or_else(|| cache.series.get(&(entity_id, None, None)));
    let Some(series) = found else {
        return Ok(String::new());
    };
    let issue = invoice.issue_date.unwrap_or(r.today()?);
    let period = invoice.period_end;
    if !series.number_format.contains("{SEQ}") {
        return Ok(format_series_number(series, None, issue, period));
    }
    let key = (series.id, series.counter_year(Some(issue)));
    let seq = match cache.next.get(&key) {
        Some(seq) => *seq,
        None => {
            let mut seq = store::last_seq(r, series.id, key.1)? + 1;
            loop {
                let number = format_series_number(series, Some(seq), issue, period);
                if number_owner(r, &number, None)?.is_none() {
                    break;
                }
                seq += 1;
            }
            cache.next.insert(key, seq);
            seq
        }
    };
    Ok(format_series_number(series, Some(seq), issue, period))
}

// --- printed number repeated for the client --------------------------------------------------------

/// What `find_printed_duplicate` reads; the draft may not be saved yet.
#[derive(Debug, Clone, Default)]
pub struct PrintedProbe {
    pub id: Option<i64>,
    pub billing_entity_id: Option<i64>,
    pub client_id: Option<i64>,
    pub client_entity_id: Option<i64>,
    pub invoice_number: String,
    pub printed_number: Option<String>,
    pub issue_date: Option<Date>,
}

impl From<&InvoiceNumber> for PrintedProbe {
    fn from(inv: &InvoiceNumber) -> PrintedProbe {
        PrintedProbe {
            id: inv.id,
            billing_entity_id: inv.billing_entity_id,
            client_id: inv.client_id,
            client_entity_id: inv.client_entity_id,
            invoice_number: inv.invoice_number.clone(),
            printed_number: inv.printed_number.clone(),
            issue_date: inv.issue_date,
        }
    }
}

/// Another invoice of the same entity and client with this printed number, or None.
pub fn find_printed_duplicate(
    r: &Reader,
    probe: &PrintedProbe,
    printed: Option<&str>,
    issued_only: bool,
    series: Option<&Series>,
) -> Result<Option<PrintedRef>> {
    let printed = printed
        .filter(|p| !p.is_empty())
        .map(str::to_owned)
        .or_else(|| probe.printed_number.clone().filter(|p| !p.is_empty()))
        .unwrap_or_else(|| probe.invoice_number.clone());
    let (Some(billing_entity_id), Some(client_id)) = (probe.billing_entity_id, probe.client_id)
    else {
        return Ok(None);
    };
    if printed.is_empty() {
        return Ok(None);
    }
    let mut sql = String::from(
        "SELECT id, invoice_number, client_name, issue_date, printed_number FROM invoices
         WHERE billing_entity_id = ? AND client_id = ? AND status <> 'cancelled'
           AND coalesce(printed_number, invoice_number) = ?",
    );
    let mut values: Vec<Sql> = vec![billing_entity_id.into(), client_id.into(), printed.into()];
    if let Some(id) = probe.id {
        sql.push_str(" AND id <> ?");
        values.push(id.into());
    }
    if issued_only {
        sql.push_str(" AND status <> 'draft'");
    }
    let bill_to = if store::client_entities_on(r)? {
        probe.client_entity_id
    } else {
        None
    };
    if let Some(bill_to) = bill_to {
        sql.push_str(" AND (client_entity_id IS NULL OR client_entity_id = ?)");
        values.push(bill_to.into());
    }
    if let Some(series) = series
        && series.reset_yearly
    {
        let year = probe.issue_date.unwrap_or(r.today()?).year();
        sql.push_str(" AND issue_date >= ? AND issue_date <= ?");
        values.push(format!("{year:04}-01-01").into());
        values.push(format!("{year:04}-12-31").into());
    }
    sql.push_str(" ORDER BY issue_date ASC, id ASC LIMIT 1");
    Ok(r.query_row(&sql, params_from_iter(values), printed_ref_row)
        .optional()?)
}

/// The old `_repeat_for`: the printed number already used for this client, for a draft not saved yet.
pub fn repeat_for(
    r: &Reader,
    probe: &PrintedProbe,
    printed: &str,
    series: Option<&Series>,
) -> Result<Option<PrintedRef>> {
    find_printed_duplicate(r, probe, Some(printed), false, series)
}

// --- drafts and issuing ---------------------------------------------------------------------------

/// Give a draft the placeholder number DRAFT-<id> (DRAFT-<token> until its id is known).
pub fn set_draft_placeholder(inv: &mut InvoiceNumber, token: &str) {
    inv.invoice_number = match inv.id {
        Some(id) => format!("{}{id}", rules::DRAFT_PREFIX),
        None => format!("{}{token}", rules::DRAFT_PREFIX),
    };
    if !inv.printed_number_edited {
        inv.printed_number = None;
    }
    inv.number_series_id = None;
}

/// Give a draft the placeholder when a series will number it; false (changes nothing) otherwise.
pub fn assign_draft_placeholder(r: &Reader, inv: &mut InvoiceNumber, token: &str) -> Result<bool> {
    if series_for_invoice(
        r,
        inv.billing_entity_id,
        inv.client_id,
        inv.client_entity_id,
    )?
    .is_none()
    {
        return Ok(false);
    }
    set_draft_placeholder(inv, token);
    Ok(true)
}

/// A new draft is DRAFT-<id> once its id is known (old `numbering_after_flush`).
pub fn name_new_draft(id: i64, number: &str) -> String {
    if is_draft_placeholder(number) {
        format!("{}{id}", rules::DRAFT_PREFIX)
    } else {
        number.to_owned()
    }
}

/// The number typed with "Set number now" on the forms, or "" (the series assigns it).
pub fn set_now_number(number_set_now: bool, invoice_number: &str) -> String {
    if !number_set_now {
        return String::new();
    }
    invoice_number.trim().to_owned()
}

/// Printed as, typed for this invoice only: kept (`printed_number_edited`) when changed from what was shown.
pub fn apply_printed_from_form(inv: &mut InvoiceNumber, typed: Option<&str>, shown: Option<&str>) {
    let Some(typed) = typed else {
        return;
    };
    let typed = typed.trim();
    let shown = shown.unwrap_or("").trim();
    if typed == shown {
        return;
    }
    if typed.is_empty() {
        inv.printed_number = None;
        inv.printed_number_edited = false;
    } else {
        inv.printed_number = Some(typed.chars().take(50).collect());
        inv.printed_number_edited = true;
    }
}

/// The person agreed to issue with this printed number although the client already has it.
pub fn set_confirmed_repeat(inv: &mut InvoiceNumber, printed: Option<&str>) {
    let printed = printed.unwrap_or("").trim();
    inv.confirm_duplicate_printed = if printed.is_empty() {
        None
    } else {
        Some(printed.to_owned())
    };
}

/// What kind of number a new invoice gets (`number_new_draft`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NewDraftNumber {
    /// A number set by hand (the caller checked it is free).
    Set(String),
    /// A placeholder now; the series number comes when the invoice is issued.
    Series(String),
    /// The Settings number, as without the module.
    Settings,
}

/// Number a new invoice from an entity that numbers by series. Call once From and Bill to are set.
pub fn number_new_draft(
    r: &Reader,
    inv: &mut InvoiceNumber,
    typed_number: &str,
    token: &str,
) -> Result<NewDraftNumber> {
    let typed = typed_number.trim();
    if !typed.is_empty() {
        inv.invoice_number = typed.to_owned();
        return Ok(NewDraftNumber::Set(typed.to_owned()));
    }
    if assign_draft_placeholder(r, inv, token)? {
        return Ok(NewDraftNumber::Series(inv.invoice_number.clone()));
    }
    Ok(NewDraftNumber::Settings)
}

/// The number this draft holds would become a gap if the draft lost it: "ACME-25", else None.
pub fn gap_warning(r: &Reader, inv: &InvoiceNumber) -> Result<Option<String>> {
    if inv.status_text() != "draft" || is_draft_placeholder(&inv.invoice_number) {
        return Ok(None);
    }
    let Some(series) = series_for_invoice(
        r,
        inv.billing_entity_id,
        inv.client_id,
        inv.client_entity_id,
    )?
    else {
        return Ok(None);
    };
    let issue = inv.issue_date.unwrap_or(r.today()?);
    let Some(seq) = series_seq_of(&series, &inv.invoice_number, issue, inv.period_end) else {
        return Ok(None);
    };
    if seq > store::last_seq(r, series.id, series.counter_year(Some(issue)))? {
        return Ok(None);
    }
    Ok(Some(inv.invoice_number.clone()))
}

/// What a draft's header and step 1 say about its number.
#[derive(Debug, Clone, Serialize, TS)]
pub struct DraftNumberContext {
    pub placeholder: bool,
    pub series: Option<SeriesPreview>,
    pub series_label: String,
    pub printed: String,
    pub printed_edited: bool,
    pub repeat: Option<PrintedRef>,
    pub gap: Option<String>,
}

pub fn draft_number_context(r: &Reader, inv: &InvoiceNumber) -> Result<Option<DraftNumberContext>> {
    if inv.status_text() != "draft" || !numbers_by_series(r, inv.billing_entity_id)? {
        return Ok(None);
    }
    let series = series_for_invoice(
        r,
        inv.billing_entity_id,
        inv.client_id,
        inv.client_entity_id,
    )?;
    let placeholder = is_draft_placeholder(&inv.invoice_number);
    let preview = match &series {
        Some(series) => Some(series_preview(
            r,
            series,
            inv.issue_date,
            inv.period_end,
            inv.id,
        )?),
        None => None,
    };
    let issue = inv.issue_date.unwrap_or(r.today()?);
    let printed = if !placeholder && let Some(series) = &series {
        let seq = series_seq_of(series, &inv.invoice_number, issue, inv.period_end);
        inv.printed_number.clone().unwrap_or_else(|| {
            format_printed_number(series, &inv.invoice_number, seq, issue, inv.period_end)
        })
    } else if inv.printed_number_edited
        && let Some(printed) = &inv.printed_number
        && !printed.is_empty()
    {
        printed.clone()
    } else {
        preview
            .as_ref()
            .map(|p| p.printed.clone())
            .unwrap_or_default()
    };
    let repeat = if printed.is_empty() {
        None
    } else {
        let probe = PrintedProbe::from(inv);
        find_printed_duplicate(r, &probe, Some(&printed), false, series.as_ref())?
    };
    Ok(Some(DraftNumberContext {
        placeholder,
        series: preview,
        series_label: match &series {
            Some(s) => series_label(r, s)?,
            None => String::new(),
        },
        printed,
        printed_edited: inv.printed_number_edited,
        repeat,
        gap: gap_warning(r, inv)?,
    }))
}

/// True when a draft must be issued, its number committed, before its PDF or e-invoice is built.
pub fn number_before_sending(r: &Reader, inv: &InvoiceNumber) -> Result<bool> {
    if inv.status_text() != "draft" {
        return Ok(false);
    }
    if is_draft_placeholder(&inv.invoice_number) {
        return Ok(true);
    }
    let Some(entity_id) = inv.billing_entity_id else {
        return Ok(false);
    };
    Ok(store::numbering_on(r)? && store::entity_has_series(r, entity_id)?)
}

/// True when a draft must be issued before its PDF or e-invoice is built (old `number_before_sending`).
pub fn notify_on_issue(inv: &InvoiceNumber) -> bool {
    inv.status_text() == "draft"
        && (inv.billing_entity_id.is_some() || is_draft_placeholder(&inv.invoice_number))
}

// --- the number when an invoice leaves draft ------------------------------------------------------

/// Why an invoice leaving draft needs a number.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LeavingKind {
    /// It holds a DRAFT-… placeholder.
    Placeholder,
    /// It already has a number (set by hand, an older draft, a reissue).
    Given,
}

/// Why the hook numbers this invoice: placeholder, given or None (nothing to do).
pub fn leaving_draft(
    status: &str,
    number: &str,
    new_invoice: bool,
    was_draft: bool,
) -> Option<LeavingKind> {
    let status = if status.is_empty() { "draft" } else { status };
    if status == "draft" || status == "cancelled" {
        return None;
    }
    if is_draft_placeholder(number) {
        return Some(LeavingKind::Placeholder);
    }
    if new_invoice || was_draft {
        return Some(LeavingKind::Given);
    }
    None
}

/// Bookkeeping of one flush/transaction (old `_flush_state`).
#[derive(Debug, Default)]
pub struct FlushState {
    /// {(series_id, year): seq} given in this transaction.
    pub last_seq: BTreeMap<(i64, i32), i64>,
    /// Numbers given in this transaction.
    pub numbers: BTreeSet<String>,
}

/// (id, number, status) of the invoice holding `number`, or None; numbers given in this flush count.
pub fn number_holder(
    r: &Reader,
    number: &str,
    invoice_id: Option<i64>,
    state: &FlushState,
) -> Result<Option<HeldBy>> {
    if state.numbers.contains(number) {
        return Ok(Some(HeldBy {
            id: None,
            number: number.to_owned(),
            status: None,
        }));
    }
    let row = r
        .query_row(
            "SELECT id, status FROM invoices WHERE invoice_number = ?1 AND id <> ?2
             ORDER BY id ASC LIMIT 1",
            params![number, invoice_id.unwrap_or(0)],
            |row| {
                Ok(HeldBy {
                    id: Some(row.get(0)?),
                    number: number.to_owned(),
                    status: Some(row.get(1)?),
                })
            },
        )
        .optional()?;
    Ok(row)
}

fn check_repeat(
    r: &Reader,
    inv: &InvoiceNumber,
    printed: &str,
    series: &Series,
) -> Result<std::result::Result<Option<PrintedRef>, IssueNumberError>> {
    let probe = PrintedProbe::from(inv);
    let Some(other) = find_printed_duplicate(r, &probe, Some(printed), true, Some(series))? else {
        return Ok(Ok(None));
    };
    let confirmed = inv.confirm_duplicate_printed.as_deref().map(str::trim);
    if confirmed == Some(printed) {
        return Ok(Ok(Some(other)));
    }
    Ok(Err(IssueNumberError::DuplicatePrintedNumber {
        printed: printed.to_owned(),
        number: inv.invoice_number.clone(),
        other_id: other.id,
        other_number: other.number,
        other_date: Date::parse(&other.date).ok(),
    }))
}

/// Number an invoice that leaves draft. Checks first, writes the counters last.
///
/// The caller writes the invoice row from `inv` in the same transaction and rolls back on an IssueNumberError.
#[allow(clippy::type_complexity)]
pub fn allocate_for_invoice(
    tx: &Tx,
    inv: &mut InvoiceNumber,
    kind: LeavingKind,
) -> Result<std::result::Result<Option<NumberingResult>, IssueNumberError>> {
    let mut state = FlushState::default();
    allocate_for_invoice_with_state(tx, inv, kind, &mut state)
}

/// The same, with the flush bookkeeping shared by several invoices of one transaction.
#[allow(clippy::type_complexity)]
pub fn allocate_for_invoice_with_state(
    tx: &Tx,
    inv: &mut InvoiceNumber,
    kind: LeavingKind,
    state: &mut FlushState,
) -> Result<std::result::Result<Option<NumberingResult>, IssueNumberError>> {
    let Some(billing_entity_id) = inv.billing_entity_id else {
        return Ok(if kind == LeavingKind::Placeholder {
            Err(IssueNumberError::NumberNotAssigned)
        } else {
            Ok(None)
        });
    };
    if !store::numbering_on(tx)? || !store::entity_has_series(tx, billing_entity_id)? {
        return Ok(if kind == LeavingKind::Placeholder {
            Err(IssueNumberError::NumberNotAssigned)
        } else {
            Ok(None)
        });
    }
    let bill_to = bill_to_entity_id(inv.client_entity_id, store::client_entities_on(tx)?);
    let mut series = store::resolve_series(tx, Some(billing_entity_id), inv.client_id, bill_to)?;
    if series.is_none()
        && let Some(series_id) = inv.number_series_id
    {
        series = store::find_series_by_id(tx, series_id)?;
    }
    let Some(series) = series else {
        return Ok(if kind == LeavingKind::Placeholder {
            Err(IssueNumberError::NumberNotAssigned)
        } else {
            Ok(None)
        });
    };
    let issue = inv.issue_date.unwrap_or(tx.today()?);
    let period = inv.period_end;
    let year = series.counter_year(Some(issue));
    // Ensure the counter row exists (value 0: no number is taken), then read it.
    store::insert_counter(tx, series.id, year, 0)?;
    let base = store::last_seq(tx, series.id, year)?
        .max(state.last_seq.get(&(series.id, year)).copied().unwrap_or(0));
    let outcome = match kind {
        LeavingKind::Placeholder => {
            allocate_next(tx, inv, &series, issue, period, year, base, state)?
        }
        LeavingKind::Given => keep_given(tx, inv, &series, issue, period, year, base, state)?,
    };
    match outcome {
        Ok(result) => Ok(Ok(Some(result))),
        Err(error) => Ok(Err(error)),
    }
}

#[allow(clippy::too_many_arguments)]
fn allocate_next(
    tx: &Tx,
    inv: &mut InvoiceNumber,
    series: &Series,
    issue: Date,
    period: Option<Date>,
    year: i32,
    base: i64,
    state: &mut FlushState,
) -> Result<std::result::Result<NumberingResult, IssueNumberError>> {
    let mut held_by: Option<HeldBy> = None;
    let (seq, number) = if series.number_format.contains("{SEQ}") {
        let mut seq = base + 1;
        let mut number = format_series_number(series, Some(seq), issue, period);
        while let Some(holder) = number_holder(tx, &number, inv.id, state)? {
            if holder.id.is_some() && held_by.is_none() {
                held_by = Some(holder);
            }
            seq += 1;
            number = format_series_number(series, Some(seq), issue, period);
        }
        (Some(seq), number)
    } else {
        let base_number = format_series_number(series, None, issue, period);
        let mut number = base_number.clone();
        let mut n = 1u64;
        while number_holder(tx, &number, inv.id, state)?.is_some() {
            n += 1;
            number = format!("{base_number}-{n}");
        }
        (None, number)
    };
    let printed = if inv.printed_number_edited
        && let Some(printed) = &inv.printed_number
        && !printed.is_empty()
    {
        printed.clone()
    } else {
        format_printed_number(series, &number, seq, issue, period)
    };
    let old_number = inv.invoice_number.clone();
    inv.invoice_number = number.clone();
    let repeated = match check_repeat(tx, inv, &printed, series)? {
        Ok(repeated) => repeated,
        Err(error) => {
            inv.invoice_number = old_number;
            return Ok(Err(error));
        }
    };
    if let Some(seq) = seq {
        store::raise_counter(tx, series.id, year, seq)?;
        state.last_seq.insert((series.id, year), seq);
    }
    state.numbers.insert(number.clone());
    inv.printed_number = Some(printed.clone());
    inv.number_series_id = Some(series.id);
    let draft_said = inv
        .expected_number
        .clone()
        .filter(|said| !said.is_empty() && *said != number);
    Ok(Ok(NumberingResult {
        number,
        printed,
        held_by,
        draft_said,
        repeated,
        old_number,
    }))
}

#[allow(clippy::too_many_arguments)]
fn keep_given(
    tx: &Tx,
    inv: &mut InvoiceNumber,
    series: &Series,
    issue: Date,
    period: Option<Date>,
    year: i32,
    base: i64,
    state: &mut FlushState,
) -> Result<std::result::Result<NumberingResult, IssueNumberError>> {
    let number = inv.invoice_number.clone();
    let seq = series_seq_of(series, &number, issue, period);
    let mut printed = inv.printed_number.clone();
    if printed.as_deref().is_none_or(str::is_empty) && !inv.printed_number_edited {
        printed = Some(format_printed_number(series, &number, seq, issue, period));
    }
    let probe_printed = printed.clone().unwrap_or_else(|| number.clone());
    let repeated = match check_repeat(tx, inv, &probe_printed, series)? {
        Ok(repeated) => repeated,
        Err(error) => return Ok(Err(error)),
    };
    if let Some(seq) = seq
        && seq > base
    {
        store::raise_counter(tx, series.id, year, seq)?;
        state.last_seq.insert((series.id, year), seq);
    }
    if let Some(value) = &printed
        && inv.printed_number.as_deref() != Some(value.as_str())
    {
        inv.printed_number = Some(value.clone());
    }
    if inv.number_series_id.is_none() {
        inv.number_series_id = Some(series.id);
    }
    let printed_out = inv.printed_number.clone().unwrap_or_else(|| number.clone());
    Ok(Ok(NumberingResult {
        number: number.clone(),
        printed: printed_out,
        held_by: None,
        draft_said: None,
        repeated,
        old_number: number,
    }))
}

/// Copies of a saved draft's number (time entries) follow the number it gets.
pub fn number_copies(old: &str, new: &str) -> Option<(String, String)> {
    if old.is_empty() || old == new {
        None
    } else {
        Some((old.to_owned(), new.to_owned()))
    }
}

/// What issuing told about the number, for a message: "Issued as …", with a held or skipped number.
pub fn numbering_message(result: &NumberingResult) -> String {
    let mut text = format!("Issued as {} (No. {}).", result.number, result.printed);
    if let Some(held) = &result.held_by {
        if held.status.as_deref() == Some("draft") {
            text.push_str(&format!(
                " {} is held by draft {}, which has that number set by hand.",
                held.number,
                held.id.map(|i| i.to_string()).unwrap_or_default()
            ));
        } else {
            text.push_str(&format!(
                " {} is already used by invoice #{}.",
                held.number,
                held.id.map(|i| i.to_string()).unwrap_or_default()
            ));
        }
    } else if let Some(expected) = &result.draft_said {
        text.push_str(&format!(
            " The draft said {expected}, but {expected} was issued first from another draft."
        ));
    }
    text
}

/// What "Assign from the series when issued" would do to these drafts, in order.
#[derive(Debug, Clone, Serialize, TS)]
pub struct AssignRow {
    pub id: Option<i64>,
    pub from: String,
    pub to: String,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct AssignPreview {
    pub rows: Vec<AssignRow>,
    pub notes: Vec<String>,
    pub skipped: i64,
}

pub fn assign_from_series_preview(r: &Reader, invoices: &[InvoiceNumber]) -> Result<AssignPreview> {
    let mut rows = Vec::new();
    let mut notes = Vec::new();
    let mut skipped = 0i64;
    let mut taken: BTreeMap<(i64, i32), i64> = BTreeMap::new();
    let today = r.today()?;
    for invoice in invoices {
        let series = if invoice.status_text() == "draft" {
            series_for_invoice(
                r,
                invoice.billing_entity_id,
                invoice.client_id,
                invoice.client_entity_id,
            )?
        } else {
            None
        };
        let Some(series) = series else {
            skipped += 1;
            continue;
        };
        let issue = invoice.issue_date.unwrap_or(today);
        let year = series.counter_year(Some(issue));
        let key = (series.id, year);
        let mut seq = taken
            .get(&key)
            .copied()
            .unwrap_or(store::last_seq(r, series.id, year)?)
            + 1;
        let mut number = format_series_number(&series, Some(seq), issue, invoice.period_end);
        while number_owner(r, &number, invoice.id)?.is_some() {
            seq += 1;
            number = format_series_number(&series, Some(seq), issue, invoice.period_end);
        }
        taken.insert(key, seq);
        rows.push(AssignRow {
            id: invoice.id,
            from: invoice.invoice_number.clone(),
            to: number,
        });
        if series.reset_yearly && seq == 1 && year != today.year() {
            notes.push(format!(
                "{} is for {year}: the {} series has no {year} numbers yet and starts at 1.",
                invoice.id.map(|i| i.to_string()).unwrap_or_default(),
                series_label(r, &series)?
            ));
        }
    }
    Ok(AssignPreview {
        rows,
        notes,
        skipped,
    })
}

// --- the Number row of step 1 (old number_preview_payload) -----------------------------------------

/// What the Number row of step 1 shows for this From, client and Bill to.
#[allow(clippy::too_many_arguments)]
pub fn number_preview_payload(
    r: &Reader,
    billing_entity_id: Option<i64>,
    client_id: Option<i64>,
    client_entity_id: Option<i64>,
    issue_date: Option<Date>,
    period: Option<Date>,
    invoice: Option<&InvoiceNumber>,
    typed_number: &str,
    printed: &str,
) -> Result<serde_json::Value> {
    use serde_json::json;
    let Some(entity_id) = billing_entity_id else {
        return Ok(json!({"series": false}));
    };
    let Some(entity) = store::find_entity(r, entity_id)? else {
        return Ok(json!({"series": false}));
    };
    if !numbers_by_series(r, Some(entity_id))? {
        return Ok(json!({"series": false}));
    }
    let bill_to = bill_to_entity_id(client_entity_id, store::client_entities_on(r)?);
    let Some(series) = store::resolve_series(r, Some(entity_id), client_id, bill_to)? else {
        return Ok(json!({"series": false, "settings_number": true}));
    };
    let exclude = invoice.and_then(|i| i.id);
    let preview = series_preview(r, &series, issue_date, period, exclude)?;
    let issue = issue_date.unwrap_or(r.today()?);
    let mut out = serde_json::Map::new();
    out.insert("series".into(), json!(true));
    out.insert("label".into(), json!(series_label(r, &series)?));
    out.insert("is_default".into(), json!(series.is_default()));
    if let Ok(serde_json::Value::Object(map)) = serde_json::to_value(&preview) {
        for (k, v) in map {
            out.insert(k, v);
        }
    }
    out.insert("entity_url_id".into(), json!(entity.id));
    let typed = typed_number.trim();
    if !typed.is_empty() {
        let owner = number_owner(r, typed, exclude)?;
        let seq = series_seq_of(&series, typed, issue, period);
        let printed_typed = format_printed_number(&series, typed, seq, issue, period);
        let mut typed_obj = serde_json::Map::new();
        typed_obj.insert("number".into(), json!(typed));
        typed_obj.insert(
            "taken".into(),
            owner
                .as_ref()
                .map(|o| serde_json::to_value(o).unwrap_or(serde_json::Value::Null))
                .unwrap_or(serde_json::Value::Null),
        );
        typed_obj.insert("fits".into(), json!(seq.is_some()));
        typed_obj.insert("printed".into(), json!(printed_typed));
        if let Some(seq) = seq
            && seq > preview.seq
        {
            let message = if seq - 1 > preview.seq {
                format!("This skips {} to {}.", preview.seq, seq - 1)
            } else {
                format!("This skips {}.", preview.seq)
            };
            typed_obj.insert("skips".into(), json!(message));
        }
        out.insert("typed".into(), serde_json::Value::Object(typed_obj));
    }
    let typed_printed = out
        .get("typed")
        .and_then(|t| t.get("printed"))
        .and_then(|p| p.as_str())
        .map(str::to_owned);
    let probe_printed = {
        let p = printed.trim();
        if !p.is_empty() {
            p.to_owned()
        } else if let Some(tp) = typed_printed {
            tp
        } else {
            preview.printed.clone()
        }
    };
    if !probe_printed.is_empty()
        && let Some(client_id) = client_id
    {
        let probe = PrintedProbe {
            id: exclude,
            billing_entity_id: Some(entity.id),
            client_id: Some(client_id),
            client_entity_id: bill_to,
            invoice_number: if typed.is_empty() {
                preview.number.clone()
            } else {
                typed.to_owned()
            },
            printed_number: Some(probe_printed.clone()),
            issue_date: Some(issue),
        };
        let repeat = find_printed_duplicate(r, &probe, Some(&probe_printed), false, Some(&series))?;
        out.insert(
            "repeat".into(),
            repeat
                .map(|r| serde_json::to_value(r).unwrap_or(serde_json::Value::Null))
                .unwrap_or(serde_json::Value::Null),
        );
        out.insert("repeat_printed".into(), json!(probe_printed));
    }
    Ok(serde_json::Value::Object(out))
}

// --- checking a series as typed --------------------------------------------------------------------

/// One error or warning of a series form; `use_number` is the Next {SEQ} to offer.
#[derive(Debug, Clone, Serialize, TS)]
pub struct CheckItem {
    pub field: String,
    pub message: String,
    #[serde(rename = "use")]
    pub use_number: Option<String>,
}

#[derive(Debug, Clone, Default)]
pub struct CheckOutcome {
    pub errors: Vec<CheckItem>,
    pub warnings: Vec<CheckItem>,
    pub saved: Option<Series>,
}

/// (first, last, free) numbers already taken from {SEQ} `start` on, or None when `start` is free.
fn taken_run(
    r: &Reader,
    number_format: &str,
    reset_yearly: bool,
    start: i64,
    issue_date: Date,
) -> Result<Option<(String, String, i64)>> {
    let mut seq = start;
    let mut first: Option<String> = None;
    let mut last = String::new();
    loop {
        let number =
            rules::format_series_number(number_format, reset_yearly, Some(seq), issue_date, None);
        if number_owner(r, &number, None)?.is_none() {
            break;
        }
        if first.is_none() {
            first = Some(number.clone());
        }
        last = number;
        seq += 1;
    }
    Ok(first.map(|f| (f, last, seq)))
}

/// The highest {SEQ} the series gave on an issued invoice (of `year` for a yearly counter), or 0.
pub fn max_given_seq(
    r: &Reader,
    series_id: Option<i64>,
    year: i32,
    formats: &[(&str, bool)],
) -> Result<i64> {
    let Some(series_id) = series_id.filter(|id| *id != 0) else {
        return Ok(0);
    };
    let mut q = r.prepare(
        "SELECT invoice_number, issue_date, period_end FROM invoices
         WHERE number_series_id = ?1 AND status <> 'draft'",
    )?;
    let rows = q.query_map([series_id], |row| {
        Ok((
            row.get::<_, String>(0)?,
            row.get::<_, Option<Date>>(1)?,
            row.get::<_, Option<Date>>(2)?,
        ))
    })?;
    let today = r.today()?;
    let mut best = 0i64;
    for row in rows {
        let (number, issue_date, period) = row?;
        let issue_date = issue_date.unwrap_or(today);
        if year != 0 && issue_date.year() != year {
            continue;
        }
        for (format, reset_yearly) in formats {
            if let Some(seq) =
                rules::series_seq_of(format, *reset_yearly, &number, issue_date, period)
            {
                best = best.max(seq);
                break;
            }
        }
    }
    Ok(best)
}

fn error_item(field: &str, message: impl Into<String>, use_number: Option<String>) -> CheckItem {
    CheckItem {
        field: field.to_owned(),
        message: message.into(),
        use_number,
    }
}

/// Errors and warnings for a series as typed. `series` holds the typed client, Bill to and status;
/// its `number_format` and `reset_yearly` are the saved ones (`id == 0` for a new series).
pub fn check_series(
    r: &Reader,
    series: &Series,
    number_format: &str,
    printed_format: &str,
    reset_yearly: bool,
    next_seqs: &[(i32, Option<i64>)],
) -> Result<CheckOutcome> {
    let mut errors: Vec<CheckItem> = Vec::new();
    let mut warnings: Vec<CheckItem> = Vec::new();
    let number_format = number_format.trim();
    let printed_format = {
        let p = printed_format.trim();
        if p.is_empty() {
            rules::DEFAULT_PRINTED_FORMAT
        } else {
            p
        }
    };
    if number_format.is_empty() {
        errors.push(error_item(
            "number_format",
            "Number format is required",
            None,
        ));
        return Ok(CheckOutcome {
            errors,
            warnings,
            saved: None,
        });
    }
    let unknown = rules::unknown_tokens(number_format, &rules::SERIES_TOKENS);
    if !unknown.is_empty() {
        let text = unknown
            .iter()
            .map(|t| format!("{{{t}}}"))
            .collect::<Vec<_>>()
            .join(", ");
        errors.push(error_item(
            "number_format",
            format!("Unknown token(s): {text}"),
            None,
        ));
    }
    let unknown = rules::unknown_tokens(printed_format, &rules::PRINTED_TOKENS);
    if !unknown.is_empty() {
        let text = unknown
            .iter()
            .map(|t| format!("{{{t}}}"))
            .collect::<Vec<_>>()
            .join(", ");
        errors.push(error_item(
            "printed_format",
            format!("Unknown token(s): {text}"),
            None,
        ));
    }
    if series.client_id.is_some() && !number_format.contains("{SEQ}") {
        errors.push(error_item(
            "number_format",
            "A series for a client needs {SEQ}",
            None,
        ));
    }
    if reset_yearly {
        if series.client_id.is_some() {
            errors.push(error_item(
                "reset_yearly",
                "Restart every year is only for the default series of a legal entity.",
                None,
            ));
        }
        if !number_format.contains("{YYYY}") && !number_format.contains("{YY}") {
            errors.push(error_item(
                "reset_yearly",
                "Restart every year needs {YYYY} or {YY} in the number format.",
                None,
            ));
        }
        if number_format.contains("{MM}") {
            errors.push(error_item(
                "number_format",
                "With Restart every year, {YYYY} is the year of the issue date, and {MM} is not allowed.",
                None,
            ));
        }
    }
    if series.id != 0
        && series.reset_yearly != reset_yearly
        && has_issued_invoices(r, Some(series.id))?
    {
        let this_year = r.today()?.year();
        let key = if reset_yearly { this_year } else { 0 };
        let value = next_seqs
            .iter()
            .find(|(year, _)| *year == key)
            .and_then(|(_, v)| *v);
        if value.unwrap_or(0) == 0 {
            errors.push(error_item(
                "reset_yearly",
                "To switch Restart every year on a series with issued invoices, set Next {SEQ} for this year.",
                None,
            ));
        }
    }
    // Two active series that make the same numbers (across all legal entities)
    if series.status == "active" {
        let marker = rules::marker_format(number_format);
        let mut q = r.prepare(
            "SELECT id, billing_entity_id, client_id, client_entity_id, number_format, printed_format,
                    reset_yearly, status, created_at, updated_at
             FROM billing_entity_number_series WHERE status = 'active' ORDER BY id",
        )?;
        let rows = q.query_map([], |row| {
            Ok(Series {
                id: row.get(0)?,
                billing_entity_id: row.get(1)?,
                client_id: row.get(2)?,
                client_entity_id: row.get(3)?,
                number_format: row.get(4)?,
                printed_format: row.get(5)?,
                reset_yearly: row.get(6)?,
                status: row.get(7)?,
                created_at: row.get(8)?,
                updated_at: row.get(9)?,
            })
        })?;
        let others: Vec<Series> = rows.collect::<twb_core::rusqlite::Result<_>>()?;
        drop(q);
        for other in others.into_iter().filter(|o| o.id != series.id) {
            if rules::marker_format(&other.number_format) == marker {
                if other.billing_entity_id == series.billing_entity_id {
                    let label = series_label(r, &other)?;
                    let example = number_format.replacen("{SEQ}", "A-{SEQ}", 1);
                    errors.push(error_item(
                        "number_format",
                        format!(
                            "{label} already uses {}. Two series can't make the same number: add something that tells them apart, e.g. {example}.",
                            other.number_format
                        ),
                        None,
                    ));
                } else {
                    let other_name: String = r
                        .query_row(
                            "SELECT short_name FROM billing_entities WHERE id = ?1",
                            [other.billing_entity_id],
                            |x| x.get(0),
                        )
                        .optional()?
                        .unwrap_or_default();
                    let example = format!("X-{number_format}");
                    errors.push(error_item(
                        "number_format",
                        format!(
                            "{other_name} already uses {}. Numbers are unique across all invoices, so two legal entities can't share a format: add a prefix, e.g. {example}.",
                            other.number_format
                        ),
                        None,
                    ));
                }
                continue;
            }
            if let Some(example) = rules::overlapping_example(number_format, &other.number_format) {
                let label = series_label(r, &other)?;
                warnings.push(error_item(
                    "number_format",
                    format!(
                        "{number_format} can make the same numbers as {label} {} ({example} is both). When that happens, the next free number is taken. You can still save.",
                        other.number_format
                    ),
                    None,
                ));
            }
        }
    }
    // Next {SEQ}: a positive number; numbers from there on that other invoices hold are offered past
    for (year, value) in next_seqs {
        let Some(value) = value else {
            continue;
        };
        let field = format!("next_seq_{year}");
        if *value < 1 {
            errors.push(error_item(&field, "Next {SEQ} must be 1 or more", None));
            continue;
        }
        if !number_format.contains("{SEQ}") || !errors.is_empty() {
            continue;
        }
        let today = r.today()?;
        let issue_day = if *year == 0 {
            today
        } else {
            Date::new(*year, 6, 30)?
        };
        let mut formats: Vec<(&str, bool)> = vec![(number_format, reset_yearly)];
        if !series.number_format.is_empty() {
            formats.push((series.number_format.as_str(), series.reset_yearly));
        }
        let given = max_given_seq(r, Some(series.id), *year, &formats)?;
        if *value <= given {
            let use_base = given + 1;
            let run = taken_run(r, number_format, reset_yearly, use_base, issue_day)?;
            let use_number = match run {
                Some((_, _, free)) => free,
                None => use_base,
            };
            errors.push(error_item(
                &field,
                format!(
                    "Next {{SEQ}} must be above {given}, the last number given in this series."
                ),
                Some(use_number.to_string()),
            ));
            continue;
        }
        if let Some((first, last, free)) =
            taken_run(r, number_format, reset_yearly, *value, issue_day)?
        {
            let message = if first == last {
                format!("{first} is already taken.")
            } else {
                format!("{first} to {last} are already taken.")
            };
            errors.push(error_item(&field, message, Some(free.to_string())));
        }
    }
    Ok(CheckOutcome {
        errors,
        warnings,
        saved: None,
    })
}

// --- the Numbering block of the entity page --------------------------------------------------------

#[derive(Debug, Clone, Serialize, TS)]
pub struct DefaultSeriesView {
    pub series: Series,
    pub next: SeriesPreview,
    pub issued: bool,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct NumberingRow {
    pub series: Series,
    pub client: String,
    pub bill_to: String,
    pub removed: bool,
    pub used_for: String,
    pub idle: bool,
    pub next: i64,
    pub last: Option<PrintedRef>,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct NumberingContext {
    pub default: Option<DefaultSeriesView>,
    pub legacy_format: String,
    pub reset_years: Vec<(i32, i64)>,
    pub plain_next: i64,
    pub rows: Vec<NumberingRow>,
    pub client_entities_on: bool,
    pub today: Date,
}

/// What the Numbering block of the entity page shows: the default series and the series by client.
pub fn numbering_context(
    r: &Reader,
    entity: &BillingEntity,
    today: Option<Date>,
) -> Result<NumberingContext> {
    let today = today.unwrap_or(r.today()?);
    let all_series = store::list_series(r, entity.id)?;
    let default = all_series
        .iter()
        .find(|s| s.client_id.is_none() && s.is_active())
        .cloned();
    let default_view = match &default {
        Some(d) => Some(DefaultSeriesView {
            series: d.clone(),
            next: series_preview(r, d, Some(today), None, None)?,
            issued: has_issued_invoices(r, Some(d.id))?,
        }),
        None => None,
    };
    let plain_next = match &default {
        None => entity.number_counter + 1,
        Some(d) if d.reset_yearly => store::last_seq(r, d.id, today.year())? + 1,
        Some(d) => store::last_seq(r, d.id, 0)? + 1,
    };
    let mut reset_years = Vec::new();
    for year in rules::next_seq_years(true, today) {
        let next = match &default {
            Some(d) if d.reset_yearly => store::last_seq(r, d.id, year)? + 1,
            _ => {
                if year == today.year() {
                    plain_next
                } else {
                    1
                }
            }
        };
        reset_years.push((year, next));
    }
    let bill_to_on = store::client_entities_on(r)?;
    let mut rows = Vec::new();
    for series in all_series.iter().filter(|s| s.client_id.is_some()) {
        let client = match series.client_id {
            Some(id) => r
                .query_row("SELECT name FROM clients WHERE id = ?1", [id], |x| x.get(0))
                .optional()?
                .unwrap_or_default(),
            None => String::new(),
        };
        let bill_to = client_entity_name(r, series.client_entity_id)?;
        let removed = series.client_entity_id.is_some() && bill_to.is_empty();
        let other_bill_to = all_series.iter().any(|o| {
            o.client_id == series.client_id
                && o.client_entity_id.is_some()
                && o.is_active()
                && o.id != series.id
        });
        let used_for = if !series.is_active() {
            "Archived: not picked; its numbers stay on their invoices".to_owned()
        } else if removed {
            "Not picked: the legal entity was removed".to_owned()
        } else if series.client_entity_id.is_some() && !bill_to_on {
            format!(
                "None for now: made for invoices billed to {bill_to}, it waits while client legal entities are off"
            )
        } else if series.client_entity_id.is_some() {
            format!("Invoices to {client} billed to {bill_to}")
        } else if other_bill_to && bill_to_on {
            format!("Other invoices to {client} (any other Bill to, or none)")
        } else {
            format!("All invoices to {client}")
        };
        let idle =
            !series.is_active() || removed || (series.client_entity_id.is_some() && !bill_to_on);
        let last = last_series_invoice(r, series.id)?;
        rows.push(NumberingRow {
            series: series.clone(),
            client,
            bill_to,
            removed,
            used_for,
            idle,
            next: store::last_seq(r, series.id, 0)? + 1,
            last,
        });
    }
    rows.sort_by(|a, b| {
        (
            a.idle,
            a.client.to_lowercase(),
            a.series.client_entity_id.is_none(),
            a.bill_to.clone(),
        )
            .cmp(&(
                b.idle,
                b.client.to_lowercase(),
                b.series.client_entity_id.is_none(),
                b.bill_to.clone(),
            ))
    });
    Ok(NumberingContext {
        default: default_view,
        legacy_format: entity.number_format.clone().unwrap_or_default(),
        reset_years,
        plain_next,
        rows,
        client_entities_on: bill_to_on,
        today,
    })
}

/// A series form's next {SEQ} for a saved series (old `_render_series`).
pub fn series_form_next_seq(r: &Reader, series: Option<&Series>) -> Result<i64> {
    match series {
        Some(s) if s.id != 0 => Ok(store::last_seq(r, s.id, 0)? + 1),
        _ => Ok(1),
    }
}

/// True when the client already has a "new invoice" notification for this invoice.
/// The portal area sends that notification; this reads its table to skip a second one.
pub fn already_notified(r: &Reader, invoice_id: i64, client_id: i64) -> Result<bool> {
    let url = format!("/client-portal/invoices/{invoice_id}");
    let mut q = r.prepare(
        "SELECT link_url, extra_data FROM client_notifications
         WHERE client_id = ?1 AND type = 'invoice_created'",
    )?;
    let rows = q.query_map([client_id], |row| {
        Ok((
            row.get::<_, Option<String>>(0)?,
            row.get::<_, Option<String>>(1)?,
        ))
    })?;
    for row in rows {
        let (link, extra) = row?;
        if link.as_deref() == Some(url.as_str()) {
            return Ok(true);
        }
        if let Some(extra) = extra
            && let Ok(value) = serde_json::from_str::<serde_json::Value>(&extra)
            && value.get("invoice_id").and_then(|v| v.as_i64()) == Some(invoice_id)
        {
            return Ok(true);
        }
    }
    Ok(false)
}

/// The number fields of a saved invoice, for the number-preview door and the engine tests.
pub fn invoice_number_by_id(r: &Reader, id: i64) -> Result<Option<InvoiceNumber>> {
    Ok(r.query_row(
        "SELECT id, invoice_number, printed_number, printed_number_edited, billing_entity_id,
                client_id, client_entity_id, number_series_id, issue_date, period_end, status
         FROM invoices WHERE id = ?1",
        [id],
        |row| {
            Ok(InvoiceNumber {
                id: Some(row.get(0)?),
                invoice_number: row.get(1)?,
                printed_number: row.get(2)?,
                printed_number_edited: row.get(3)?,
                billing_entity_id: row.get(4)?,
                client_id: row.get(5)?,
                client_entity_id: row.get(6)?,
                number_series_id: row.get(7)?,
                issue_date: row.get(8)?,
                period_end: row.get(9)?,
                status: row.get(10)?,
                expected_number: None,
                confirm_duplicate_printed: None,
            })
        },
    )
    .optional()?)
}

/// A short token for a new draft before its id is known (old `uuid4().hex[:8]`).
pub fn draft_token() -> String {
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(1);
    let n = NEXT.fetch_add(1, Ordering::Relaxed);
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0);
    format!(
        "{:08x}",
        (now ^ (n.wrapping_mul(0x9E37_79B9_7F4A_7C15))) as u32
    )
}

/// A helper for the tests of `Error::invalid` text.
pub fn invalid_text(error: &Error) -> String {
    error.message.clone()
}

// --- the Numbering block posted with the entity page (old `_posted_default_series`) ---------------

/// The numbering form fields posted with the entity page.
#[derive(Debug, Clone, Default)]
pub struct PostedNumbering {
    pub number_format: Option<String>,
    pub printed_format: Option<String>,
    pub reset_yearly: bool,
    /// `next_seq_<year>` fields as sent: number, text or null.
    pub next_seqs: BTreeMap<String, serde_json::Value>,
}

/// The default series as posted with the entity page, checked.
#[derive(Debug, Clone)]
pub struct PostedSeries {
    /// Existing series (id > 0), or a new one (id == 0).
    pub series: Series,
    pub created: bool,
    pub number_format: String,
    pub printed_format: String,
    pub reset_yearly: bool,
    pub next_seqs: BTreeMap<i32, i64>,
    pub errors: Vec<CheckItem>,
    pub warnings: Vec<CheckItem>,
}

fn int_field(value: Option<&serde_json::Value>) -> Option<i64> {
    match value {
        None | Some(serde_json::Value::Null) => None,
        Some(serde_json::Value::Number(number)) => Some(number.as_i64().unwrap_or(0)),
        Some(serde_json::Value::String(text)) => {
            let text = text.trim();
            if text.is_empty() {
                None
            } else {
                Some(text.parse::<i64>().unwrap_or(0))
            }
        }
        Some(_) => Some(0),
    }
}

/// The default series as posted with the entity page, checked; None when the page did not change it.
pub fn posted_default_series(
    r: &Reader,
    entity: &BillingEntity,
    posted: &PostedNumbering,
) -> Result<Option<PostedSeries>> {
    let shown = numbering_context(r, entity, None)?;
    let today = shown.today;
    let default_series = shown.default.as_ref().map(|d| d.series.clone());
    let number_format =
        rules::clean_field(posted.number_format.as_deref(), Some(120)).unwrap_or_default();
    let printed_format = rules::clean_field(posted.printed_format.as_deref(), Some(120))
        .unwrap_or_else(|| rules::DEFAULT_PRINTED_FORMAT.to_owned());
    let reset_yearly = posted.reset_yearly;
    let mut typed: BTreeMap<i32, Option<i64>> = BTreeMap::new();
    for year in rules::next_seq_years(reset_yearly, today) {
        let key = year.to_string();
        typed.insert(year, int_field(posted.next_seqs.get(&key)));
    }
    let was = match &default_series {
        None => (
            shown.legacy_format.clone(),
            rules::DEFAULT_PRINTED_FORMAT.to_owned(),
            false,
        ),
        Some(s) => (
            s.number_format.clone(),
            s.printed_format.clone(),
            s.reset_yearly,
        ),
    };
    let was_next: BTreeMap<i32, Option<i64>> = match &default_series {
        Some(s) if s.reset_yearly => shown
            .reset_years
            .iter()
            .map(|(year, next)| (*year, Some(*next)))
            .collect(),
        _ => BTreeMap::from([(0, Some(shown.plain_next))]),
    };
    if (number_format.clone(), printed_format.clone(), reset_yearly) == was && typed == was_next {
        return Ok(None);
    }
    if default_series.is_none() && number_format.is_empty() {
        return Ok(None);
    }
    let created = default_series.is_none();
    let target = match default_series {
        Some(s) => s,
        None => Series {
            id: 0,
            billing_entity_id: entity.id,
            client_id: None,
            client_entity_id: None,
            number_format: String::new(),
            printed_format: String::new(),
            reset_yearly: false,
            status: "active".to_owned(),
            created_at: r.now(),
            updated_at: r.now(),
        },
    };
    let pairs: Vec<(i32, Option<i64>)> = typed.iter().map(|(k, v)| (*k, *v)).collect();
    let outcome = check_series(
        r,
        &target,
        &number_format,
        &printed_format,
        reset_yearly,
        &pairs,
    )?;
    let next_seqs: BTreeMap<i32, i64> = typed
        .into_iter()
        .filter_map(|(year, value)| value.map(|v| (year, v)))
        .collect();
    Ok(Some(PostedSeries {
        series: target,
        created,
        number_format,
        printed_format,
        reset_yearly,
        next_seqs,
        errors: outcome.errors,
        warnings: outcome.warnings,
    }))
}

/// Store a default series checked by `posted_default_series`.
pub fn save_default_series(tx: &Tx, posted: &PostedSeries) -> Result<()> {
    let now = tx.now();
    let id = if posted.created {
        tx.execute(
            "INSERT INTO billing_entity_number_series (billing_entity_id, client_id, client_entity_id,
                 number_format, printed_format, reset_yearly, status, created_at, updated_at)
             VALUES (?1, NULL, NULL, ?2, ?3, ?4, 'active', ?5, ?5)",
            params![
                posted.series.billing_entity_id,
                posted.number_format,
                posted.printed_format,
                posted.reset_yearly,
                now
            ],
        )?;
        tx.last_insert_rowid()
    } else {
        tx.execute(
            "UPDATE billing_entity_number_series SET number_format = ?1, printed_format = ?2,
                 reset_yearly = ?3, updated_at = ?4 WHERE id = ?5",
            params![
                posted.number_format,
                posted.printed_format,
                posted.reset_yearly,
                now,
                posted.series.id
            ],
        )?;
        posted.series.id
    };
    if posted.created {
        let entity_counter: i64 = tx.query_row(
            "SELECT number_counter FROM billing_entities WHERE id = ?1",
            [posted.series.billing_entity_id],
            |x| x.get(0),
        )?;
        if posted.next_seqs.values().all(|v| *v == 0) && entity_counter != 0 {
            store::set_last_seq(tx, id, 0, entity_counter)?;
        }
    }
    store::save_next_seqs(tx, id, &posted.next_seqs)?;
    // The audit log and the live screens get the default series like a client series.
    let saved = store::get_series(tx, posted.series.billing_entity_id, id)?;
    let label = series_label(tx, &saved)?;
    if posted.created {
        tx.log(
            twb_core::Change::created("billing_entity_number_series", id, &label).after(&saved),
        )?;
        tx.event_for(
            "billing_entity_series.created",
            serde_json::json!({"id": id, "billing_entity_id": saved.billing_entity_id}),
            &Audience::new().permission("manage_settings"),
        )?;
    } else {
        tx.log(
            twb_core::Change::updated("billing_entity_number_series", id, &label)
                .before(&posted.series)
                .after(&saved),
        )?;
        tx.event_for(
            "billing_entity_series.updated",
            serde_json::json!({"id": id, "billing_entity_id": saved.billing_entity_id}),
            &Audience::new().permission("manage_settings"),
        )?;
    }
    Ok(())
}
