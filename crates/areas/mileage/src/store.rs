//! Reading and writing `mileage`, `mileage_tracks`, `per_diems` and `per_diem_rates`.

use serde::{Deserialize, Serialize};
use ts_rs::TS;
use twb_core::rusqlite::{OptionalExtension, Row, params};
use twb_core::{
    Audience, Change, Date, Dec4, Error, Filter, Instant, ListQuery, ListSpec, Page, Reader,
    Result, Tx, Tz, User, list,
};

use crate::rules::{self, Status};

fn sql_err(e: Error) -> twb_core::rusqlite::Error {
    twb_core::rusqlite::Error::ToSqlConversionFailure(Box::new(e))
}

fn clean(text: Option<String>) -> Option<String> {
    text.map(|t| t.trim().to_owned()).filter(|t| !t.is_empty())
}

fn non_empty(value: &str, field: &str, message: &str) -> Result<String> {
    let text = value.trim();
    if text.is_empty() {
        Err(Error::field(field, message))
    } else {
        Ok(text.to_owned())
    }
}

/// The client the whole office is locked to, when the office set one.
pub fn locked_client_id(r: &Reader) -> Result<Option<i64>> {
    Ok(r.query_row(
        "SELECT locked_client_id FROM settings ORDER BY id LIMIT 1",
        [],
        |x| x.get::<_, Option<i64>>(0),
    )
    .optional()?
    .flatten())
}

/// The export delimiter of the office (setting `export_delimiter`, read from its row).
pub fn export_delimiter(r: &Reader) -> char {
    let found: Option<String> = r
        .query_row(
            "SELECT export_delimiter FROM settings ORDER BY id LIMIT 1",
            [],
            |x| x.get(0),
        )
        .optional()
        .ok()
        .flatten();
    found.and_then(|d| d.chars().next()).unwrap_or(',')
}

fn office_currency(r: &Reader) -> Result<String> {
    let code: String = r.setting("currency")?;
    Ok(if code.trim().is_empty() {
        "EUR".to_owned()
    } else {
        code
    })
}

fn check_exists(r: &Reader, table: &'static str, field: &str, id: Option<i64>) -> Result<()> {
    let Some(id) = id else { return Ok(()) };
    let found: bool = r.query_row(
        &format!("SELECT count(*) > 0 FROM {table} WHERE id = ?1"),
        [id],
        |x| x.get(0),
    )?;
    if found {
        Ok(())
    } else {
        Err(Error::field(field, "This entry does not exist."))
    }
}

/// Checks a project and the client lock: the client becomes the locked one, and the project
/// must belong to it.
fn check_client_lock(
    r: &Reader,
    project_id: Option<i64>,
    client_id: Option<i64>,
) -> Result<Option<i64>> {
    let locked = locked_client_id(r)?;
    if let Some(locked) = locked {
        if let Some(project_id) = project_id {
            let belongs: Option<i64> = r
                .query_row(
                    "SELECT client_id FROM projects WHERE id = ?1",
                    [project_id],
                    |x| x.get(0),
                )
                .optional()?
                .flatten();
            if belongs != Some(locked) {
                return Err(Error::field(
                    "project_id",
                    "Selected project does not match the locked client.",
                ));
            }
        }
        return Ok(Some(locked));
    }
    Ok(client_id)
}

// ===========================================================================
// Mileage
// ===========================================================================

#[derive(Debug, Clone, Serialize, TS)]
pub struct MileageEntry {
    pub id: i64,
    pub user_id: i64,
    pub project_id: Option<i64>,
    pub client_id: Option<i64>,
    pub expense_id: Option<i64>,
    pub trip_date: Date,
    pub purpose: String,
    pub description: Option<String>,
    pub start_location: String,
    pub end_location: String,
    pub start_odometer: Option<Dec4>,
    pub end_odometer: Option<Dec4>,
    pub distance_km: Dec4,
    pub distance_miles: Option<Dec4>,
    #[ts(type = "number | null")]
    pub rate_per_km: Dec4,
    pub rate_per_mile: Option<Dec4>,
    pub currency_code: String,
    pub vehicle_type: Option<String>,
    pub vehicle_description: Option<String>,
    pub license_plate: Option<String>,
    #[ts(type = "number | null")]
    pub calculated_amount: Dec4,
    pub is_round_trip: bool,
    pub total_distance_km: Dec4,
    #[ts(type = "number | null")]
    pub total_amount: Dec4,
    pub status: Status,
    pub approved_by: Option<i64>,
    pub approved_at: Option<Instant>,
    pub rejection_reason: Option<String>,
    pub reimbursed: bool,
    pub reimbursed_at: Option<Instant>,
    pub notes: Option<String>,
    pub created_at: Instant,
    pub updated_at: Instant,
    pub user: Option<String>,
    pub user_name: Option<String>,
    pub project: Option<String>,
    pub client: Option<String>,
    pub approver: Option<String>,
    pub expense_title: Option<String>,
    #[ts(type = "number | null")]
    pub expense_amount: Option<Dec4>,
    #[ts(type = "number | null")]
    pub expense_total: Option<Dec4>,
}

const MILEAGE_SELECT: &str = "m.id, m.user_id, m.project_id, m.client_id, m.expense_id, m.trip_date, m.purpose,
    m.description, m.start_location, m.end_location, m.start_odometer, m.end_odometer, m.distance_km,
    m.distance_miles, m.rate_per_km, m.rate_per_mile, m.currency_code, m.vehicle_type,
    m.vehicle_description, m.license_plate, m.calculated_amount, m.is_round_trip, m.status,
    m.approved_by, m.approved_at, m.rejection_reason, m.reimbursed, m.reimbursed_at, m.notes,
    m.created_at, m.updated_at,
    u.username, COALESCE(NULLIF(TRIM(u.full_name), ''), u.username),
    p.name, c.name, a.username,
    e.title, e.amount,
    CASE WHEN e.id IS NULL THEN NULL ELSE COALESCE(e.amount, 0) + COALESCE(e.tax_amount, 0) END";

const MILEAGE_FROM: &str = "mileage m
    LEFT JOIN users u ON u.id = m.user_id
    LEFT JOIN projects p ON p.id = m.project_id
    LEFT JOIN clients c ON c.id = m.client_id
    LEFT JOIN users a ON a.id = m.approved_by
    LEFT JOIN expenses e ON e.id = m.expense_id";

fn read_mileage(row: &Row) -> twb_core::rusqlite::Result<MileageEntry> {
    let distance_km: Dec4 = row.get(12)?;
    let calculated: Dec4 = row.get(20)?;
    let round_trip: bool = row.get(21)?;
    let currency: String = row.get(16)?;
    let total_distance = rules::total_distance_km(distance_km, round_trip).map_err(sql_err)?;
    let total_amount = rules::total_amount(calculated, round_trip, &currency).map_err(sql_err)?;
    Ok(MileageEntry {
        id: row.get(0)?,
        user_id: row.get(1)?,
        project_id: row.get(2)?,
        client_id: row.get(3)?,
        expense_id: row.get(4)?,
        trip_date: row.get(5)?,
        purpose: row.get(6)?,
        description: row.get(7)?,
        start_location: row.get(8)?,
        end_location: row.get(9)?,
        start_odometer: row.get(10)?,
        end_odometer: row.get(11)?,
        distance_km,
        distance_miles: row.get(13)?,
        rate_per_km: row.get(14)?,
        rate_per_mile: row.get(15)?,
        currency_code: currency,
        vehicle_type: row.get(17)?,
        vehicle_description: row.get(18)?,
        license_plate: row.get(19)?,
        calculated_amount: calculated,
        is_round_trip: round_trip,
        total_distance_km: total_distance,
        total_amount,
        status: row.get(22)?,
        approved_by: row.get(23)?,
        approved_at: row.get(24)?,
        rejection_reason: row.get(25)?,
        reimbursed: row.get(26)?,
        reimbursed_at: row.get(27)?,
        notes: row.get(28)?,
        created_at: row.get(29)?,
        updated_at: row.get(30)?,
        user: row.get(31)?,
        user_name: row.get(32)?,
        project: row.get(33)?,
        client: row.get(34)?,
        approver: row.get(35)?,
        expense_title: row.get(36)?,
        expense_amount: row.get(37)?,
        expense_total: row.get(38)?,
    })
}

pub fn find_mileage(r: &Reader, id: i64) -> Result<Option<MileageEntry>> {
    Ok(r.query_row(
        &format!("SELECT {MILEAGE_SELECT} FROM {MILEAGE_FROM} WHERE m.id = ?1"),
        [id],
        read_mileage,
    )
    .optional()?)
}

pub fn get_mileage(r: &Reader, id: i64) -> Result<MileageEntry> {
    find_mileage(r, id)?.ok_or_else(|| Error::not_found("Mileage entry not found"))
}

/// Owner, approver and an admin who sees prices may see an entry. A person without `see_prices`
/// sees only their own rows and the rows they may approve.
pub fn can_view_mileage(user: &User, entry: &MileageEntry) -> bool {
    (user.is_admin && user.see_prices())
        || entry.user_id == user.id
        || entry.approved_by == Some(user.id)
        || (entry.status == Status::Pending && user.is_admin)
}

/// Only the owner and an admin may change an entry.
pub fn can_edit_mileage(user: &User, entry: &MileageEntry) -> bool {
    user.is_admin || entry.user_id == user.id
}

/// Visible to this person, else 404.
pub fn visible_mileage(r: &Reader, user: &User, id: i64) -> Result<MileageEntry> {
    let entry = get_mileage(r, id)?;
    if can_view_mileage(user, &entry) {
        Ok(entry)
    } else {
        Err(Error::not_found("Mileage entry not found"))
    }
}

pub fn editable_mileage(r: &Reader, user: &User, id: i64) -> Result<MileageEntry> {
    let entry = get_mileage(r, id)?;
    if !can_view_mileage(user, &entry) {
        return Err(Error::not_found("Mileage entry not found"));
    }
    if !can_edit_mileage(user, &entry) {
        return Err(Error::forbidden());
    }
    Ok(entry)
}

#[derive(Debug, Clone, Default)]
pub struct MileageFilter {
    pub status: Option<Status>,
    pub project_id: Option<i64>,
    pub client_id: Option<i64>,
    pub start_date: Option<Date>,
    pub end_date: Option<Date>,
    pub search: Option<String>,
    /// Only an admin may ask for another person's entries.
    pub user_id: Option<i64>,
}

fn mileage_filter(r: &Reader, user: &User, f: &MileageFilter) -> Result<Filter> {
    let scope = user.scope(r)?;
    let full_view = scope.is_admin && user.see_prices();
    let mut filter = Filter::new();
    if !full_view {
        if let Some(other) = f.user_id
            && other != scope.user_id
        {
            return Err(Error::forbidden());
        }
        let pending = if scope.is_admin {
            " OR m.status = 'pending'"
        } else {
            ""
        };
        filter.and(format!(
            "(m.user_id = {} OR m.approved_by = {}{pending})",
            scope.user_id, scope.user_id
        ));
    } else if let Some(user_id) = f.user_id {
        filter.bind("m.user_id = ?", user_id);
    }
    if let Some(status) = f.status {
        filter.bind("m.status = ?", status.as_str().to_owned());
    }
    if let Some(project_id) = f.project_id {
        filter.bind("m.project_id = ?", project_id);
    }
    let locked = locked_client_id(r)?;
    let client_id = locked.or(f.client_id);
    if let Some(client_id) = client_id {
        filter.bind("m.client_id = ?", client_id);
    }
    if let Some(start) = f.start_date {
        filter.bind("m.trip_date >= ?", start.to_string());
    }
    if let Some(end) = f.end_date {
        filter.bind("m.trip_date <= ?", end.to_string());
    }
    Ok(filter)
}

fn with_search(query: &ListQuery, search: Option<&str>) -> ListQuery {
    let mut q = query.clone();
    if q.q.as_deref().is_none_or(|s| s.trim().is_empty())
        && let Some(s) = clean(search.map(str::to_owned))
    {
        q.q = Some(s);
    }
    q
}

pub fn page_mileage(
    r: &Reader,
    user: &User,
    f: &MileageFilter,
    query: &ListQuery,
) -> Result<Page<MileageEntry>> {
    const SPEC: ListSpec = ListSpec {
        select: MILEAGE_SELECT,
        from: MILEAGE_FROM,
        sort: &[
            ("trip_date", "m.trip_date"),
            ("purpose", "m.purpose"),
            ("distance_km", "m.distance_km"),
            ("status", "m.status"),
            ("created_at", "m.created_at"),
        ],
        price_sort: &[
            ("calculated_amount", "m.calculated_amount"),
            ("rate_per_km", "m.rate_per_km"),
            ("total_amount", "m.calculated_amount"),
        ],
        default_sort: "-trip_date",
        search: &[
            "m.purpose",
            "m.description",
            "m.start_location",
            "m.end_location",
        ],
        ..ListSpec::DEFAULT
    };
    let filter = mileage_filter(r, user, f)?;
    let query = with_search(query, f.search.as_deref());
    list(r, user, &SPEC, &query, filter, read_mileage)
}

/// The three numbers of the old list page.
#[derive(Debug, Clone, Serialize, TS)]
pub struct MileageSummary {
    pub total_distance: Dec4,
    #[ts(type = "number | null")]
    pub total_amount: Dec4,
    pub total_entries: i64,
}

pub fn summary_mileage(
    r: &Reader,
    user: &User,
    f: &MileageFilter,
    query: &ListQuery,
) -> Result<MileageSummary> {
    let scope = user.scope(r)?;
    let full_view = scope.is_admin && user.see_prices();
    let visible = if full_view {
        "1=1".to_owned()
    } else {
        format!("(user_id = {0} OR approved_by = {0})", scope.user_id)
    };
    // Old get_total_distance: status approved or reimbursed, date range, one person.
    let total_distance: Dec4 = r.query_row(
        &format!(
            "SELECT COALESCE(SUM(distance_km), 0) FROM mileage
             WHERE status IN ('approved', 'reimbursed') AND {visible}
               AND (?1 IS NULL OR trip_date >= ?1) AND (?2 IS NULL OR trip_date <= ?2)"
        ),
        params![
            f.start_date.map(|d| d.to_string()),
            f.end_date.map(|d| d.to_string())
        ],
        |x| x.get(0),
    )?;
    // Old total_amount: status approved or reimbursed, doubled for a round trip.
    let total_amount: Dec4 = r.query_row(
        &format!(
            "SELECT COALESCE(SUM(calculated_amount * CASE WHEN is_round_trip = 1 THEN 2 ELSE 1 END), 0)
             FROM mileage WHERE status IN ('approved', 'reimbursed') AND {visible}"
        ),
        [],
        |x| x.get(0),
    )?;
    let mut count_query = query.clone();
    count_query.page = Some(1);
    count_query.per_page = Some(1);
    let page = page_mileage(r, user, f, &count_query)?;
    Ok(MileageSummary {
        total_distance,
        total_amount,
        total_entries: page.total,
    })
}

/// The expense fields an entry from a mileage record gets (old `Mileage.create_expense`).
struct NewExpense<'a> {
    user_id: i64,
    project_id: Option<i64>,
    client_id: Option<i64>,
    title: &'a str,
    description: &'a str,
    category: &'a str,
    amount: Dec4,
    currency_code: &'a str,
    expense_date: Date,
    notes: Option<&'a str>,
}

/// A title made from long place names stays inside the titles that expenses accept.
fn cut_title(title: String) -> String {
    if title.chars().count() > 200 {
        title.chars().take(200).collect()
    } else {
        title
    }
}

/// Creates the expense through the expenses area, the one owner of `expenses`.
fn insert_expense(tx: &Tx, new: NewExpense<'_>) -> Result<i64> {
    let values = twb_expenses::store::ExpenseValues {
        title: new.title.to_owned(),
        description: Some(new.description.to_owned()),
        category: new.category.to_owned(),
        amount: new.amount,
        currency_code: new.currency_code.to_owned(),
        tax_amount: Dec4::ZERO,
        tax_rate: Dec4::ZERO,
        quantity: None,
        unit: None,
        unit_price: None,
        payment_method: None,
        payment_date: None,
        // A mileage or per diem expense is meant to go on a bill (old decision, compare item 4).
        billable: true,
        reimbursable: true,
        project_id: new.project_id,
        client_id: new.client_id,
        expense_date: new.expense_date,
        receipt_path: None,
        receipt_number: None,
        vendor: None,
        notes: new.notes.map(str::to_owned),
        tags: Vec::new(),
    };
    let expense = twb_expenses::store::create(tx, new.user_id, &values, None)?;
    Ok(expense.id)
}

/// The expense linked to a claim, when it still exists.
fn linked_expense(
    r: &Reader,
    expense_id: Option<i64>,
) -> Result<Option<twb_expenses::store::Expense>> {
    match expense_id {
        Some(id) => twb_expenses::store::find(r, id),
        None => Ok(None),
    }
}

/// An expense that is on a bill (or marked invoiced) is billed: its claim may not change or
/// delete it. The caller says what to do first.
fn expense_billed(expense: &twb_expenses::store::Expense) -> bool {
    expense.invoiced || expense.invoice_id.is_some()
}

fn billed_text(what: &str) -> Error {
    Error::conflict(format!(
        "This {what} is linked to an expense on a bill. Remove the expense from the bill first."
    ))
}

#[allow(clippy::too_many_arguments)]
fn linked_values(
    old: &twb_expenses::store::Expense,
    title: &str,
    description: &str,
    amount: Dec4,
    currency: &str,
    expense_date: Date,
    project_id: Option<i64>,
    client_id: Option<i64>,
) -> twb_expenses::store::ExpenseValues {
    twb_expenses::store::ExpenseValues {
        title: title.to_owned(),
        description: Some(description.to_owned()),
        category: old.category.clone(),
        amount,
        currency_code: currency.to_owned(),
        tax_amount: old.tax_amount,
        tax_rate: old.tax_rate,
        quantity: old.quantity,
        unit: old.unit.clone(),
        unit_price: old.unit_price,
        payment_method: old.payment_method.clone(),
        payment_date: old.payment_date,
        billable: old.billable,
        reimbursable: old.reimbursable,
        project_id,
        client_id,
        expense_date,
        receipt_path: old.receipt_path.clone(),
        receipt_number: old.receipt_number.clone(),
        vendor: old.vendor.clone(),
        notes: old.notes.clone(),
        tags: old.tags.clone(),
    }
}

fn same_money(a: Dec4, b: Dec4) -> bool {
    matches!((a.round_to(2), b.round_to(2)), (Ok(x), Ok(y)) if x == y)
}

fn same_expense(
    old: &twb_expenses::store::Expense,
    new: &twb_expenses::store::ExpenseValues,
) -> bool {
    old.title == new.title
        && old.description == new.description
        && same_money(old.amount, new.amount)
        && old.currency_code.eq_ignore_ascii_case(&new.currency_code)
        && old.expense_date == new.expense_date
        && old.project_id == new.project_id
        && old.client_id == new.client_id
}

/// Bring the linked expense of a mileage entry up to date (or remove it when the amount is zero).
fn sync_mileage_expense(
    tx: &Tx,
    old: Option<twb_expenses::store::Expense>,
    entry: &MileageEntry,
) -> Result<()> {
    let Some(old) = old else {
        return Ok(());
    };
    let total = rules::total_amount(
        entry.calculated_amount,
        entry.is_round_trip,
        &entry.currency_code,
    )?;
    if total <= Dec4::ZERO {
        twb_expenses::store::hard_delete(tx, &old)?;
        tx.execute(
            "UPDATE mileage SET expense_id = NULL WHERE id = ?1",
            [entry.id],
        )?;
        return Ok(());
    }
    let title = cut_title(format!(
        "Mileage: {} to {}",
        entry.start_location, entry.end_location
    ));
    let description = format!(
        "{}\nDistance: {} km @ {} {}/km",
        entry.purpose, entry.total_distance_km, entry.rate_per_km, entry.currency_code
    );
    let values = linked_values(
        &old,
        &title,
        &description,
        total,
        &entry.currency_code,
        entry.trip_date,
        entry.project_id,
        entry.client_id,
    );
    if !same_expense(&old, &values) {
        twb_expenses::store::update(tx, &old, &values)?;
    }
    Ok(())
}

/// Bring the linked expense of a per diem claim up to date (or remove it when the amount is zero).
fn sync_per_diem_expense(
    tx: &Tx,
    old: Option<twb_expenses::store::Expense>,
    claim: &PerDiem,
) -> Result<()> {
    let Some(old) = old else {
        return Ok(());
    };
    if claim.calculated_amount <= Dec4::ZERO {
        twb_expenses::store::hard_delete(tx, &old)?;
        tx.execute(
            "UPDATE per_diems SET expense_id = NULL WHERE id = ?1",
            [claim.id],
        )?;
        return Ok(());
    }
    let location = match &claim.city {
        Some(city) => format!("{city}, {}", claim.country),
        None => claim.country.clone(),
    };
    let title = cut_title(format!("Per Diem: {location}"));
    let description = format!(
        "{}\n{} to {} ({} days)",
        claim.trip_purpose, claim.start_date, claim.end_date, claim.total_days
    );
    let values = linked_values(
        &old,
        &title,
        &description,
        claim.calculated_amount,
        &claim.currency_code,
        claim.start_date,
        claim.project_id,
        claim.client_id,
    );
    if !same_expense(&old, &values) {
        twb_expenses::store::update(tx, &old, &values)?;
    }
    Ok(())
}

/// Delete the linked expense of a claim that is being deleted, unless it is on a bill.
fn remove_linked_expense(tx: &Tx, expense_id: Option<i64>, what: &str) -> Result<()> {
    let Some(expense) = linked_expense(tx, expense_id)? else {
        return Ok(());
    };
    if expense_billed(&expense) {
        return Err(billed_text(what));
    }
    twb_expenses::store::hard_delete(tx, &expense)?;
    Ok(())
}

pub struct NewMileage {
    pub user_id: i64,
    pub trip_date: Date,
    pub purpose: String,
    pub description: Option<String>,
    pub start_location: String,
    pub end_location: String,
    pub distance_km: Dec4,
    pub rate_per_km: Dec4,
    pub start_odometer: Option<Dec4>,
    pub end_odometer: Option<Dec4>,
    pub project_id: Option<i64>,
    pub client_id: Option<i64>,
    pub currency_code: Option<String>,
    pub vehicle_type: Option<String>,
    pub vehicle_description: Option<String>,
    pub license_plate: Option<String>,
    pub is_round_trip: bool,
    pub notes: Option<String>,
    pub status: Status,
    pub create_expense: bool,
}

pub fn create_mileage(tx: &Tx, new: NewMileage) -> Result<MileageEntry> {
    let purpose = non_empty(&new.purpose, "purpose", "Purpose is required.")?;
    let start_location = non_empty(
        &new.start_location,
        "start_location",
        "Start location is required.",
    )?;
    let end_location = non_empty(
        &new.end_location,
        "end_location",
        "End location is required.",
    )?;
    check_exists(tx, "users", "user_id", Some(new.user_id))?;
    check_exists(tx, "projects", "project_id", new.project_id)?;
    let client_id = check_client_lock(tx, new.project_id, new.client_id)?;
    check_exists(tx, "clients", "client_id", client_id)?;
    let currency = match clean(new.currency_code) {
        Some(c) => c.to_ascii_uppercase(),
        None => office_currency(tx)?,
    };
    // The old column kept distance to two decimals (Numeric(10, 2)); the amount and the miles are
    // worked out from the distance as given.
    let distance_km = new.distance_km.round_to(2)?;
    let calculated = rules::amount(new.distance_km, new.rate_per_km, &currency)?;
    let miles = rules::distance_miles(new.distance_km)?;
    let now = tx.now();
    tx.execute(
        "INSERT INTO mileage (user_id, project_id, client_id, trip_date, purpose, description,
             start_location, end_location, start_odometer, end_odometer, distance_km, distance_miles,
             rate_per_km, rate_per_mile, currency_code, vehicle_type, vehicle_description,
             license_plate, calculated_amount, is_round_trip, status, reimbursed, notes,
             created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, NULL, ?14, ?15, ?16, ?17,
             ?18, ?19, ?20, 0, ?21, ?22, ?22)",
        params![
            new.user_id,
            new.project_id,
            client_id,
            new.trip_date,
            purpose,
            clean(new.description),
            start_location,
            end_location,
            new.start_odometer,
            new.end_odometer,
            distance_km,
            miles,
            new.rate_per_km,
            currency,
            clean(new.vehicle_type),
            clean(new.vehicle_description),
            clean(new.license_plate),
            calculated,
            new.is_round_trip,
            new.status.as_str(),
            clean(new.notes),
            now
        ],
    )?;
    let id = tx.last_insert_rowid();
    if new.create_expense {
        let entry = get_mileage(tx, id)?;
        let total = rules::total_amount(
            entry.calculated_amount,
            entry.is_round_trip,
            &entry.currency_code,
        )?;
        // An expense of zero makes no sense, so the mileage entry stays without one.
        if total > Dec4::ZERO {
            let title = cut_title(format!(
                "Mileage: {} to {}",
                entry.start_location, entry.end_location
            ));
            let description = format!(
                "{}\nDistance: {} km @ {} {}/km",
                entry.purpose, entry.total_distance_km, entry.rate_per_km, entry.currency_code
            );
            let expense_id = insert_expense(
                tx,
                NewExpense {
                    user_id: entry.user_id,
                    project_id: entry.project_id,
                    client_id: entry.client_id,
                    title: &title,
                    description: &description,
                    category: "travel",
                    amount: total,
                    currency_code: &entry.currency_code,
                    expense_date: entry.trip_date,
                    notes: None,
                },
            )?;
            tx.execute(
                "UPDATE mileage SET expense_id = ?1, updated_at = ?2 WHERE id = ?3",
                params![expense_id, tx.now(), id],
            )?;
        }
    }
    let entry = get_mileage(tx, id)?;
    tx.log(Change::created("mileage", id, &entry.purpose).after(&entry))?;
    tx.event_for(
        "mileage.created",
        serde_json::json!({"id": id, "user_id": entry.user_id}),
        &Audience::new()
            .user(entry.user_id)
            .or_can("view_all_time_entries"),
    )?;
    Ok(entry)
}

/// A field that is `None` stays. `Some(None)` removes a nullable value.
#[derive(Default)]
pub struct MileageEdit {
    pub trip_date: Option<Date>,
    pub purpose: Option<String>,
    pub description: Option<Option<String>>,
    pub start_location: Option<String>,
    pub end_location: Option<String>,
    pub distance_km: Option<Dec4>,
    pub rate_per_km: Option<Dec4>,
    pub start_odometer: Option<Option<Dec4>>,
    pub end_odometer: Option<Option<Dec4>>,
    pub project_id: Option<Option<i64>>,
    pub client_id: Option<Option<i64>>,
    pub currency_code: Option<String>,
    pub vehicle_type: Option<Option<String>>,
    pub vehicle_description: Option<Option<String>>,
    pub license_plate: Option<Option<String>>,
    pub is_round_trip: Option<bool>,
    pub notes: Option<Option<String>>,
    pub status: Option<Status>,
}

pub fn update_mileage(tx: &Tx, user: &User, id: i64, edit: MileageEdit) -> Result<MileageEntry> {
    let old = editable_mileage(tx, user, id)?;
    if !user.is_admin && matches!(old.status, Status::Approved | Status::Reimbursed) {
        return Err(Error::conflict(
            "Cannot edit approved or reimbursed mileage entries",
        ));
    }
    let old_expense = linked_expense(tx, old.expense_id)?;
    if let Some(expense) = &old_expense
        && expense_billed(expense)
    {
        return Err(billed_text("mileage entry"));
    }
    let purpose = match edit.purpose {
        Some(p) => non_empty(&p, "purpose", "Purpose is required.")?,
        None => old.purpose.clone(),
    };
    let start_location = match edit.start_location {
        Some(s) => non_empty(&s, "start_location", "Start location is required.")?,
        None => old.start_location.clone(),
    };
    let end_location = match edit.end_location {
        Some(e) => non_empty(&e, "end_location", "End location is required.")?,
        None => old.end_location.clone(),
    };
    let project_id = match edit.project_id {
        Some(p) => p,
        None => old.project_id,
    };
    let client_id = match edit.client_id {
        Some(c) => c,
        None => old.client_id,
    };
    check_exists(tx, "projects", "project_id", project_id)?;
    let client_id = check_client_lock(tx, project_id, client_id)?;
    check_exists(tx, "clients", "client_id", client_id)?;
    let currency = match clean(edit.currency_code) {
        Some(c) => c.to_ascii_uppercase(),
        None => old.currency_code.clone(),
    };
    let distance_given = edit.distance_km.unwrap_or(old.distance_km);
    // As on create: stored to two decimals, the amount worked out from the distance as given.
    let distance = distance_given.round_to(2)?;
    let rate = edit.rate_per_km.unwrap_or(old.rate_per_km);
    let round_trip = edit.is_round_trip.unwrap_or(old.is_round_trip);
    let calculated = rules::amount(distance_given, rate, &currency)?;
    let miles = if edit.distance_km.is_some() {
        Some(rules::distance_miles(distance_given)?)
    } else {
        old.distance_miles
    };
    let take = |change: Option<Option<String>>, before: &Option<String>| match change {
        Some(v) => clean(v),
        None => before.clone(),
    };
    let description = take(edit.description, &old.description);
    let vehicle_type = take(edit.vehicle_type, &old.vehicle_type);
    let vehicle_description = take(edit.vehicle_description, &old.vehicle_description);
    let license_plate = take(edit.license_plate, &old.license_plate);
    let notes = take(edit.notes, &old.notes);
    let start_odometer = match edit.start_odometer {
        Some(v) => v,
        None => old.start_odometer,
    };
    let end_odometer = match edit.end_odometer {
        Some(v) => v,
        None => old.end_odometer,
    };
    tx.execute(
        "UPDATE mileage SET trip_date = ?1, purpose = ?2, description = ?3, start_location = ?4,
             end_location = ?5, distance_km = ?6, distance_miles = ?7, rate_per_km = ?8,
             currency_code = ?9, vehicle_type = ?10, vehicle_description = ?11, license_plate = ?12,
             calculated_amount = ?13, is_round_trip = ?14, project_id = ?15, client_id = ?16,
             start_odometer = ?17, end_odometer = ?18, notes = ?19, status = ?20, updated_at = ?21
         WHERE id = ?22",
        params![
            edit.trip_date.unwrap_or(old.trip_date),
            purpose,
            description,
            start_location,
            end_location,
            distance,
            miles,
            rate,
            currency,
            vehicle_type,
            vehicle_description,
            license_plate,
            calculated,
            round_trip,
            project_id,
            client_id,
            start_odometer,
            end_odometer,
            notes,
            // Only the approve, reject and reimburse doors change the status.
            old.status.as_str(),
            tx.now(),
            id
        ],
    )?;
    let entry = get_mileage(tx, id)?;
    sync_mileage_expense(tx, old_expense, &entry)?;
    tx.log(
        Change::updated("mileage", id, &entry.purpose)
            .before(&old)
            .after(&entry),
    )?;
    tx.event_for(
        "mileage.updated",
        serde_json::json!({"id": id, "user_id": entry.user_id}),
        &Audience::new()
            .user(entry.user_id)
            .or_can("view_all_time_entries"),
    )?;
    Ok(entry)
}

pub fn delete_mileage(tx: &Tx, user: &User, id: i64) -> Result<()> {
    let old = editable_mileage(tx, user, id)?;
    remove_linked_expense(tx, old.expense_id, "mileage entry")?;
    tx.execute("DELETE FROM mileage WHERE id = ?1", [id])?;
    tx.log(Change::deleted("mileage", id, &old.purpose).before(&old))?;
    tx.event_for(
        "mileage.deleted",
        serde_json::json!({"id": id, "user_id": old.user_id}),
        &Audience::new()
            .user(old.user_id)
            .or_can("view_all_time_entries"),
    )
}

/// Result of a bulk action: how many changed and how many were skipped.
#[derive(Debug, Clone, Serialize, TS)]
pub struct BulkResult {
    pub updated: i64,
    pub skipped: i64,
}

pub fn bulk_delete_mileage(tx: &Tx, user: &User, ids: &[i64]) -> Result<BulkResult> {
    if ids.is_empty() {
        return Err(Error::invalid("No mileage entries selected for deletion"));
    }
    let (mut deleted, mut skipped) = (0i64, 0i64);
    for id in ids {
        let Some(old) = find_mileage(tx, *id)? else {
            continue;
        };
        // A row this person may not see counts as not found.
        if !can_view_mileage(user, &old) {
            skipped += 1;
            continue;
        }
        // The single door's steps; one bad row must not undo the rows already deleted.
        match delete_mileage(tx, user, *id) {
            Ok(()) => deleted += 1,
            Err(_) => skipped += 1,
        }
    }
    Ok(BulkResult {
        updated: deleted,
        skipped,
    })
}

pub fn bulk_status_mileage(
    tx: &Tx,
    user: &User,
    ids: &[i64],
    status: Status,
    reason: &str,
) -> Result<BulkResult> {
    if ids.is_empty() {
        return Err(Error::invalid("No mileage entries selected"));
    }
    let (mut updated, mut skipped) = (0i64, 0i64);
    for id in ids {
        let Some(old) = find_mileage(tx, *id)? else {
            continue;
        };
        // A row this person may not see counts as not found.
        if !can_view_mileage(user, &old) {
            skipped += 1;
            continue;
        }
        let result = match status {
            Status::Pending => {
                if !can_edit_mileage(user, &old) {
                    Err(Error::forbidden())
                } else {
                    tx.execute(
                        "UPDATE mileage SET status = 'pending', updated_at = ?1 WHERE id = ?2",
                        params![tx.now(), id],
                    )?;
                    let entry = get_mileage(tx, *id)?;
                    tx.log(
                        Change::updated("mileage", *id, &entry.purpose)
                            .before(&old)
                            .after(&entry),
                    )?;
                    tx.event_for(
                        "mileage.updated",
                        serde_json::json!({"id": id, "user_id": entry.user_id}),
                        &Audience::new()
                            .user(entry.user_id)
                            .or_can("view_all_time_entries"),
                    )?;
                    Ok(())
                }
            }
            Status::Approved => approve_mileage(tx, user, *id, "").map(|_| ()),
            Status::Rejected => reject_mileage(tx, user, *id, reason).map(|_| ()),
            Status::Reimbursed => reimburse_mileage(tx, user, *id).map(|_| ()),
        };
        match result {
            Ok(()) => updated += 1,
            Err(_) => skipped += 1,
        }
    }
    Ok(BulkResult { updated, skipped })
}

fn admin_only(user: &User) -> Result<()> {
    if user.is_admin {
        Ok(())
    } else {
        Err(Error::forbidden())
    }
}

pub fn approve_mileage(tx: &Tx, user: &User, id: i64, notes: &str) -> Result<MileageEntry> {
    admin_only(user)?;
    let old = get_mileage(tx, id)?;
    if old.status != Status::Pending {
        return Err(Error::conflict(
            "Only pending mileage entries can be approved",
        ));
    }
    let now = tx.now();
    let notes = rules::with_approval_notes(old.notes.clone(), notes);
    tx.execute(
        "UPDATE mileage SET status = 'approved', approved_by = ?1, approved_at = ?2, notes = ?3,
             updated_at = ?2 WHERE id = ?4",
        params![user.id, now, notes, id],
    )?;
    let entry = get_mileage(tx, id)?;
    tx.log(
        Change::updated("mileage", id, &entry.purpose)
            .before(&old)
            .after(&entry),
    )?;
    tx.event_for(
        "mileage.approved",
        serde_json::json!({"id": id, "user_id": entry.user_id}),
        &Audience::new()
            .user(entry.user_id)
            .or_can("view_all_time_entries"),
    )?;
    Ok(entry)
}

pub fn reject_mileage(tx: &Tx, user: &User, id: i64, reason: &str) -> Result<MileageEntry> {
    admin_only(user)?;
    let old = get_mileage(tx, id)?;
    if old.status != Status::Pending {
        return Err(Error::conflict(
            "Only pending mileage entries can be rejected",
        ));
    }
    let reason = reason.trim();
    if reason.is_empty() {
        return Err(Error::field(
            "rejection_reason",
            "Rejection reason is required",
        ));
    }
    let now = tx.now();
    tx.execute(
        "UPDATE mileage SET status = 'rejected', approved_by = ?1, approved_at = ?2,
             rejection_reason = ?3, updated_at = ?2 WHERE id = ?4",
        params![user.id, now, reason, id],
    )?;
    let entry = get_mileage(tx, id)?;
    tx.log(
        Change::updated("mileage", id, &entry.purpose)
            .before(&old)
            .after(&entry),
    )?;
    tx.event_for(
        "mileage.rejected",
        serde_json::json!({"id": id, "user_id": entry.user_id}),
        &Audience::new()
            .user(entry.user_id)
            .or_can("view_all_time_entries"),
    )?;
    Ok(entry)
}

/// Old `DELETE /api/v1/mileage/<id>`: the owner or an admin rejects the entry (status rejected).
pub fn api_reject_mileage(tx: &Tx, user: &User, id: i64) -> Result<MileageEntry> {
    let old = editable_mileage(tx, user, id)?;
    remove_linked_expense(tx, old.expense_id, "mileage entry")?;
    tx.execute(
        "UPDATE mileage SET status = 'rejected', updated_at = ?1 WHERE id = ?2",
        params![tx.now(), id],
    )?;
    let entry = get_mileage(tx, id)?;
    tx.log(
        Change::updated("mileage", id, &entry.purpose)
            .before(&old)
            .after(&entry),
    )?;
    tx.event_for(
        "mileage.rejected",
        serde_json::json!({"id": id, "user_id": entry.user_id}),
        &Audience::new()
            .user(entry.user_id)
            .or_can("view_all_time_entries"),
    )?;
    Ok(entry)
}

pub fn reimburse_mileage(tx: &Tx, user: &User, id: i64) -> Result<MileageEntry> {
    admin_only(user)?;
    let old = visible_mileage(tx, user, id)?;
    if old.status != Status::Approved {
        return Err(Error::conflict(
            "Only approved mileage entries can be marked as reimbursed",
        ));
    }
    let now = tx.now();
    tx.execute(
        "UPDATE mileage SET reimbursed = 1, reimbursed_at = ?1, status = 'reimbursed',
             updated_at = ?1 WHERE id = ?2",
        params![now, id],
    )?;
    let entry = get_mileage(tx, id)?;
    tx.log(
        Change::updated("mileage", id, &entry.purpose)
            .before(&old)
            .after(&entry),
    )?;
    tx.event_for(
        "mileage.reimbursed",
        serde_json::json!({"id": id, "user_id": entry.user_id}),
        &Audience::new()
            .user(entry.user_id)
            .or_can("view_all_time_entries"),
    )?;
    Ok(entry)
}

/// Entries waiting for approval, newest trip first; of one person when `user_id` is given.
pub fn pending_mileage(r: &Reader, user_id: Option<i64>) -> Result<Vec<MileageEntry>> {
    let mut q = r.prepare(&format!(
        "SELECT {MILEAGE_SELECT} FROM {MILEAGE_FROM} WHERE m.status = 'pending' AND (?1 IS NULL OR m.user_id = ?1)
         ORDER BY m.trip_date DESC, m.id DESC"
    ))?;
    let rows = q.query_map([user_id], read_mileage)?;
    Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
}

/// Total distance of approved and reimbursed entries of one person (old `get_total_distance`).
pub fn total_distance_km(
    r: &Reader,
    user_id: Option<i64>,
    start_date: Option<Date>,
    end_date: Option<Date>,
) -> Result<Dec4> {
    Ok(r.query_row(
        "SELECT COALESCE(SUM(distance_km), 0) FROM mileage
         WHERE status IN ('approved', 'reimbursed')
           AND (?1 IS NULL OR user_id = ?1)
           AND (?2 IS NULL OR trip_date >= ?2)
           AND (?3 IS NULL OR trip_date <= ?3)",
        params![
            user_id,
            start_date.map(|d| d.to_string()),
            end_date.map(|d| d.to_string())
        ],
        |x| x.get(0),
    )?)
}

// ===========================================================================
// Per diem
// ===========================================================================

#[derive(Debug, Clone, Serialize, TS)]
pub struct PerDiem {
    pub id: i64,
    pub user_id: i64,
    pub project_id: Option<i64>,
    pub client_id: Option<i64>,
    pub expense_id: Option<i64>,
    pub per_diem_rate_id: Option<i64>,
    pub trip_purpose: String,
    pub description: Option<String>,
    pub start_date: Date,
    pub end_date: Date,
    pub departure_time: Option<String>,
    pub return_time: Option<String>,
    pub country: String,
    pub city: Option<String>,
    pub full_days: i64,
    pub half_days: i64,
    pub total_days: Dec4,
    pub trip_duration: i64,
    pub breakfast_provided: i64,
    pub lunch_provided: i64,
    pub dinner_provided: i64,
    #[ts(type = "number | null")]
    pub full_day_rate: Dec4,
    #[ts(type = "number | null")]
    pub half_day_rate: Dec4,
    pub breakfast_deduction: Option<Dec4>,
    pub lunch_deduction: Option<Dec4>,
    pub dinner_deduction: Option<Dec4>,
    #[ts(type = "number | null")]
    pub calculated_amount: Dec4,
    pub currency_code: String,
    pub status: Status,
    pub approved_by: Option<i64>,
    pub approved_at: Option<Instant>,
    pub rejection_reason: Option<String>,
    pub reimbursed: bool,
    pub reimbursed_at: Option<Instant>,
    pub notes: Option<String>,
    pub created_at: Instant,
    pub updated_at: Instant,
    pub user: Option<String>,
    pub user_name: Option<String>,
    pub project: Option<String>,
    pub client: Option<String>,
    pub approver: Option<String>,
    pub expense_title: Option<String>,
    #[ts(type = "number | null")]
    pub expense_amount: Option<Dec4>,
}

const PER_DIEM_SELECT: &str =
    "d.id, d.user_id, d.project_id, d.client_id, d.expense_id, d.per_diem_rate_id,
    d.trip_purpose, d.description, d.start_date, d.end_date, d.departure_time, d.return_time,
    d.country, d.city, d.full_days, d.half_days, d.breakfast_provided, d.lunch_provided,
    d.dinner_provided, d.full_day_rate, d.half_day_rate, d.breakfast_deduction, d.lunch_deduction,
    d.dinner_deduction, d.calculated_amount, d.currency_code, d.status, d.approved_by,
    d.approved_at, d.rejection_reason, d.reimbursed, d.reimbursed_at, d.notes, d.created_at,
    d.updated_at,
    u.username, COALESCE(NULLIF(TRIM(u.full_name), ''), u.username),
    p.name, c.name, a.username,
    e.title, e.amount";

const PER_DIEM_FROM: &str = "per_diems d
    LEFT JOIN users u ON u.id = d.user_id
    LEFT JOIN projects p ON p.id = d.project_id
    LEFT JOIN clients c ON c.id = d.client_id
    LEFT JOIN users a ON a.id = d.approved_by
    LEFT JOIN expenses e ON e.id = d.expense_id";

fn nonzero(value: Option<Dec4>) -> Option<Dec4> {
    value.filter(|v| !v.is_zero())
}

fn read_per_diem(row: &Row) -> twb_core::rusqlite::Result<PerDiem> {
    let full_days: i64 = row.get(14)?;
    let half_days: i64 = row.get(15)?;
    let start: Date = row.get(8)?;
    let end: Date = row.get(9)?;
    let days = rules::total_days(full_days, half_days).map_err(sql_err)?;
    Ok(PerDiem {
        id: row.get(0)?,
        user_id: row.get(1)?,
        project_id: row.get(2)?,
        client_id: row.get(3)?,
        expense_id: row.get(4)?,
        per_diem_rate_id: row.get(5)?,
        trip_purpose: row.get(6)?,
        description: row.get(7)?,
        start_date: start,
        end_date: end,
        departure_time: row.get(10)?,
        return_time: row.get(11)?,
        country: row.get(12)?,
        city: row.get(13)?,
        full_days,
        half_days,
        total_days: days,
        trip_duration: rules::trip_duration(start, end),
        breakfast_provided: row.get(16)?,
        lunch_provided: row.get(17)?,
        dinner_provided: row.get(18)?,
        full_day_rate: row.get(19)?,
        half_day_rate: row.get(20)?,
        breakfast_deduction: nonzero(row.get(21)?),
        lunch_deduction: nonzero(row.get(22)?),
        dinner_deduction: nonzero(row.get(23)?),
        calculated_amount: row.get(24)?,
        currency_code: row.get(25)?,
        status: row.get(26)?,
        approved_by: row.get(27)?,
        approved_at: row.get(28)?,
        rejection_reason: row.get(29)?,
        reimbursed: row.get(30)?,
        reimbursed_at: row.get(31)?,
        notes: row.get(32)?,
        created_at: row.get(33)?,
        updated_at: row.get(34)?,
        user: row.get(35)?,
        user_name: row.get(36)?,
        project: row.get(37)?,
        client: row.get(38)?,
        approver: row.get(39)?,
        expense_title: row.get(40)?,
        expense_amount: row.get(41)?,
    })
}

pub fn find_per_diem(r: &Reader, id: i64) -> Result<Option<PerDiem>> {
    Ok(r.query_row(
        &format!("SELECT {PER_DIEM_SELECT} FROM {PER_DIEM_FROM} WHERE d.id = ?1"),
        [id],
        read_per_diem,
    )
    .optional()?)
}

pub fn get_per_diem(r: &Reader, id: i64) -> Result<PerDiem> {
    find_per_diem(r, id)?.ok_or_else(|| Error::not_found("Per diem claim not found"))
}

pub fn can_view_per_diem(user: &User, claim: &PerDiem) -> bool {
    (user.is_admin && user.see_prices())
        || claim.user_id == user.id
        || claim.approved_by == Some(user.id)
        || (claim.status == Status::Pending && user.is_admin)
}

pub fn can_edit_per_diem(user: &User, claim: &PerDiem) -> bool {
    user.is_admin || claim.user_id == user.id
}

pub fn visible_per_diem(r: &Reader, user: &User, id: i64) -> Result<PerDiem> {
    let claim = get_per_diem(r, id)?;
    if can_view_per_diem(user, &claim) {
        Ok(claim)
    } else {
        Err(Error::not_found("Per diem claim not found"))
    }
}

pub fn editable_per_diem(r: &Reader, user: &User, id: i64) -> Result<PerDiem> {
    let claim = get_per_diem(r, id)?;
    if !can_view_per_diem(user, &claim) {
        return Err(Error::not_found("Per diem claim not found"));
    }
    if !can_edit_per_diem(user, &claim) {
        return Err(Error::forbidden());
    }
    Ok(claim)
}

#[derive(Debug, Clone, Default)]
pub struct PerDiemFilter {
    pub status: Option<Status>,
    pub project_id: Option<i64>,
    pub client_id: Option<i64>,
    pub start_date: Option<Date>,
    pub end_date: Option<Date>,
    pub search: Option<String>,
}

fn per_diem_filter(r: &Reader, user: &User, f: &PerDiemFilter) -> Result<Filter> {
    let scope = user.scope(r)?;
    let full_view = scope.is_admin && user.see_prices();
    let mut filter = Filter::new();
    if !full_view {
        let pending = if scope.is_admin {
            " OR d.status = 'pending'"
        } else {
            ""
        };
        filter.and(format!(
            "(d.user_id = {} OR d.approved_by = {}{pending})",
            scope.user_id, scope.user_id
        ));
    }
    if let Some(status) = f.status {
        filter.bind("d.status = ?", status.as_str().to_owned());
    }
    if let Some(project_id) = f.project_id {
        filter.bind("d.project_id = ?", project_id);
    }
    let locked = locked_client_id(r)?;
    let client_id = locked.or(f.client_id);
    if let Some(client_id) = client_id {
        filter.bind("d.client_id = ?", client_id);
    }
    if let Some(start) = f.start_date {
        filter.bind("d.start_date >= ?", start.to_string());
    }
    if let Some(end) = f.end_date {
        filter.bind("d.end_date <= ?", end.to_string());
    }
    Ok(filter)
}

pub fn page_per_diem(
    r: &Reader,
    user: &User,
    f: &PerDiemFilter,
    query: &ListQuery,
) -> Result<Page<PerDiem>> {
    const SPEC: ListSpec = ListSpec {
        select: PER_DIEM_SELECT,
        from: PER_DIEM_FROM,
        sort: &[
            ("start_date", "d.start_date"),
            ("end_date", "d.end_date"),
            ("trip_purpose", "d.trip_purpose"),
            ("country", "d.country"),
            ("status", "d.status"),
            ("created_at", "d.created_at"),
        ],
        price_sort: &[
            ("calculated_amount", "d.calculated_amount"),
            ("full_day_rate", "d.full_day_rate"),
        ],
        default_sort: "-start_date",
        search: &["d.trip_purpose", "d.description", "d.country", "d.city"],
        ..ListSpec::DEFAULT
    };
    let filter = per_diem_filter(r, user, f)?;
    let query = with_search(query, f.search.as_deref());
    list(r, user, &SPEC, &query, filter, read_per_diem)
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct PerDiemSummary {
    pub total_claims: i64,
    #[ts(type = "number | null")]
    pub total_amount: Dec4,
}

pub fn summary_per_diem(
    r: &Reader,
    user: &User,
    f: &PerDiemFilter,
    query: &ListQuery,
) -> Result<PerDiemSummary> {
    let scope = user.scope(r)?;
    let full_view = scope.is_admin && user.see_prices();
    let visible = if full_view {
        "1=1".to_owned()
    } else {
        format!("(user_id = {0} OR approved_by = {0})", scope.user_id)
    };
    let total_amount: Dec4 = r.query_row(
        &format!(
            "SELECT COALESCE(SUM(calculated_amount), 0) FROM per_diems
             WHERE status IN ('approved', 'reimbursed') AND {visible}"
        ),
        [],
        |x| x.get(0),
    )?;
    let mut count_query = query.clone();
    count_query.page = Some(1);
    count_query.per_page = Some(1);
    let page = page_per_diem(r, user, f, &count_query)?;
    Ok(PerDiemSummary {
        total_claims: page.total,
        total_amount,
    })
}

pub struct NewPerDiem {
    pub user_id: i64,
    pub trip_purpose: String,
    pub description: Option<String>,
    pub start_date: Date,
    pub end_date: Date,
    pub departure_time: Option<i32>,
    pub return_time: Option<i32>,
    pub country: String,
    pub city: Option<String>,
    pub full_days: Option<i64>,
    pub half_days: Option<i64>,
    pub auto_calculate_days: bool,
    pub breakfast_provided: i64,
    pub lunch_provided: i64,
    pub dinner_provided: i64,
    pub full_day_rate: Option<Dec4>,
    pub half_day_rate: Option<Dec4>,
    pub breakfast_deduction: Option<Option<Dec4>>,
    pub lunch_deduction: Option<Option<Dec4>>,
    pub dinner_deduction: Option<Option<Dec4>>,
    pub per_diem_rate_id: Option<i64>,
    pub project_id: Option<i64>,
    pub client_id: Option<i64>,
    pub currency_code: Option<String>,
    pub notes: Option<String>,
    pub status: Status,
    pub create_expense: bool,
}

pub fn create_per_diem(tx: &Tx, new: NewPerDiem) -> Result<PerDiem> {
    let trip_purpose = non_empty(
        &new.trip_purpose,
        "trip_purpose",
        "Trip purpose is required.",
    )?;
    let country = non_empty(&new.country, "country", "Country is required.")?;
    if new.start_date > new.end_date {
        return Err(Error::field(
            "end_date",
            "Start date must be before end date",
        ));
    }
    check_exists(tx, "users", "user_id", Some(new.user_id))?;
    check_exists(tx, "projects", "project_id", new.project_id)?;
    let client_id = check_client_lock(tx, new.project_id, new.client_id)?;
    check_exists(tx, "clients", "client_id", client_id)?;
    let city = clean(new.city);

    // Explicit rates, or the rate of the location on the start date (old web form).
    let looked_up = if new.full_day_rate.is_none() || new.half_day_rate.is_none() {
        let rate = rate_for_location(tx, &country, city.as_deref(), new.start_date)?;
        match rate {
            Some(rate) => Some(rate),
            None => {
                return Err(Error::field(
                    "country",
                    "No per diem rate found for this location. Please configure rates first.",
                ));
            }
        }
    } else {
        None
    };
    let rate_id = new.per_diem_rate_id.or(looked_up.as_ref().map(|r| r.id));
    let full_day_rate = match new.full_day_rate {
        Some(v) => v,
        None => looked_up
            .as_ref()
            .map(|r| r.full_day_rate)
            .unwrap_or(Dec4::ZERO),
    };
    let half_day_rate = match new.half_day_rate {
        Some(v) => v,
        None => looked_up
            .as_ref()
            .map(|r| r.half_day_rate)
            .unwrap_or(Dec4::ZERO),
    };
    let currency = match clean(new.currency_code) {
        Some(c) => c.to_ascii_uppercase(),
        None => match &looked_up {
            Some(rate) => rate.currency_code.clone(),
            None => office_currency(tx)?,
        },
    };
    let deduction = |given: &Option<Option<Dec4>>, from_rate: Option<Dec4>| -> Dec4 {
        match given {
            Some(Some(v)) => *v,
            Some(None) => Dec4::ZERO,
            None => from_rate.unwrap_or(Dec4::ZERO),
        }
    };
    let breakfast_deduction = deduction(
        &new.breakfast_deduction,
        looked_up.as_ref().and_then(|r| r.breakfast_rate),
    );
    let lunch_deduction = deduction(
        &new.lunch_deduction,
        looked_up.as_ref().and_then(|r| r.lunch_rate),
    );
    let dinner_deduction = deduction(
        &new.dinner_deduction,
        looked_up.as_ref().and_then(|r| r.dinner_rate),
    );
    let (full_days, half_days) = if new.auto_calculate_days {
        rules::calculate_days(
            new.start_date,
            new.end_date,
            new.departure_time,
            new.return_time,
        )
    } else {
        (
            new.full_days.unwrap_or(0).max(0),
            new.half_days.unwrap_or(0).max(0),
        )
    };
    for (count, field) in [
        (new.breakfast_provided, "breakfast_provided"),
        (new.lunch_provided, "lunch_provided"),
        (new.dinner_provided, "dinner_provided"),
    ] {
        if count < 0 {
            return Err(Error::field(field, "Meal counts cannot be negative."));
        }
    }
    let calculated = rules::per_diem_amount(
        full_day_rate,
        full_days,
        half_day_rate,
        half_days,
        breakfast_deduction,
        new.breakfast_provided,
        lunch_deduction,
        new.lunch_provided,
        dinner_deduction,
        new.dinner_provided,
        &currency,
    )?;
    let now = tx.now();
    tx.execute(
        "INSERT INTO per_diems (user_id, project_id, client_id, per_diem_rate_id, trip_purpose,
             description, start_date, end_date, departure_time, return_time, country, city,
             full_days, half_days, breakfast_provided, lunch_provided, dinner_provided,
             full_day_rate, half_day_rate, breakfast_deduction, lunch_deduction, dinner_deduction,
             calculated_amount, currency_code, status, reimbursed, notes, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17,
             ?18, ?19, ?20, ?21, ?22, ?23, ?24, ?25, 0, ?26, ?27, ?27)",
        params![
            new.user_id,
            new.project_id,
            client_id,
            rate_id,
            trip_purpose,
            clean(new.description),
            new.start_date,
            new.end_date,
            new.departure_time.map(rules::format_time),
            new.return_time.map(rules::format_time),
            country,
            city,
            full_days,
            half_days,
            new.breakfast_provided,
            new.lunch_provided,
            new.dinner_provided,
            full_day_rate,
            half_day_rate,
            breakfast_deduction,
            lunch_deduction,
            dinner_deduction,
            calculated,
            currency,
            new.status.as_str(),
            clean(new.notes),
            now
        ],
    )?;
    let id = tx.last_insert_rowid();
    if new.create_expense {
        let claim = get_per_diem(tx, id)?;
        // An expense of zero makes no sense, so the claim stays without one.
        if claim.calculated_amount > Dec4::ZERO {
            let location = match &claim.city {
                Some(city) => format!("{city}, {}", claim.country),
                None => claim.country.clone(),
            };
            let title = cut_title(format!("Per Diem: {location}"));
            let description = format!(
                "{}\n{} to {} ({} days)",
                claim.trip_purpose, claim.start_date, claim.end_date, claim.total_days
            );
            let expense_id = insert_expense(
                tx,
                NewExpense {
                    user_id: claim.user_id,
                    project_id: claim.project_id,
                    client_id: claim.client_id,
                    title: &title,
                    description: &description,
                    category: "meals",
                    amount: claim.calculated_amount,
                    currency_code: &claim.currency_code,
                    expense_date: claim.start_date,
                    notes: None,
                },
            )?;
            tx.execute(
                "UPDATE per_diems SET expense_id = ?1, updated_at = ?2 WHERE id = ?3",
                params![expense_id, tx.now(), id],
            )?;
        }
    }
    let claim = get_per_diem(tx, id)?;
    tx.log(Change::created("per_diem", id, &claim.trip_purpose).after(&claim))?;
    tx.event_for(
        "per_diem.created",
        serde_json::json!({"id": id, "user_id": claim.user_id}),
        &Audience::new()
            .user(claim.user_id)
            .or_can("view_all_time_entries"),
    )?;
    Ok(claim)
}

#[derive(Default)]
pub struct PerDiemEdit {
    pub trip_purpose: Option<String>,
    pub description: Option<Option<String>>,
    pub start_date: Option<Date>,
    pub end_date: Option<Date>,
    pub departure_time: Option<Option<i32>>,
    pub return_time: Option<Option<i32>>,
    pub country: Option<String>,
    pub city: Option<Option<String>>,
    pub full_days: Option<i64>,
    pub half_days: Option<i64>,
    pub breakfast_provided: Option<i64>,
    pub lunch_provided: Option<i64>,
    pub dinner_provided: Option<i64>,
    pub full_day_rate: Option<Dec4>,
    pub half_day_rate: Option<Dec4>,
    pub breakfast_deduction: Option<Option<Dec4>>,
    pub lunch_deduction: Option<Option<Dec4>>,
    pub dinner_deduction: Option<Option<Dec4>>,
    pub project_id: Option<Option<i64>>,
    pub client_id: Option<Option<i64>>,
    pub currency_code: Option<String>,
    pub notes: Option<Option<String>>,
    pub status: Option<Status>,
    pub per_diem_rate_id: Option<Option<i64>>,
}

pub fn update_per_diem(tx: &Tx, user: &User, id: i64, edit: PerDiemEdit) -> Result<PerDiem> {
    let old = editable_per_diem(tx, user, id)?;
    if !user.is_admin && matches!(old.status, Status::Approved | Status::Reimbursed) {
        return Err(Error::conflict(
            "Cannot edit approved or reimbursed per diem claims",
        ));
    }
    let old_expense = linked_expense(tx, old.expense_id)?;
    if let Some(expense) = &old_expense
        && expense_billed(expense)
    {
        return Err(billed_text("per diem claim"));
    }
    let trip_purpose = match edit.trip_purpose {
        Some(p) => non_empty(&p, "trip_purpose", "Trip purpose is required.")?,
        None => old.trip_purpose.clone(),
    };
    let country = match edit.country {
        Some(c) => non_empty(&c, "country", "Country is required.")?,
        None => old.country.clone(),
    };
    let start_date = edit.start_date.unwrap_or(old.start_date);
    let end_date = edit.end_date.unwrap_or(old.end_date);
    if start_date > end_date {
        return Err(Error::field(
            "end_date",
            "Start date must be before end date",
        ));
    }
    let project_id = match edit.project_id {
        Some(p) => p,
        None => old.project_id,
    };
    let client_id = match edit.client_id {
        Some(c) => c,
        None => old.client_id,
    };
    check_exists(tx, "projects", "project_id", project_id)?;
    let client_id = check_client_lock(tx, project_id, client_id)?;
    check_exists(tx, "clients", "client_id", client_id)?;
    let take = |change: Option<Option<String>>, before: &Option<String>| match change {
        Some(v) => clean(v),
        None => before.clone(),
    };
    let description = take(edit.description, &old.description);
    let city = take(edit.city, &old.city);
    let notes = take(edit.notes, &old.notes);
    let departure_time = match edit.departure_time {
        Some(v) => v,
        None => old
            .departure_time
            .as_deref()
            .and_then(|t| rules::parse_time(t).ok()),
    };
    let return_time = match edit.return_time {
        Some(v) => v,
        None => old
            .return_time
            .as_deref()
            .and_then(|t| rules::parse_time(t).ok()),
    };
    let currency = match clean(edit.currency_code) {
        Some(c) => c.to_ascii_uppercase(),
        None => old.currency_code.clone(),
    };
    let full_day_rate = edit.full_day_rate.unwrap_or(old.full_day_rate);
    let half_day_rate = edit.half_day_rate.unwrap_or(old.half_day_rate);
    let deduction = |change: Option<Option<Dec4>>, before: Option<Dec4>| -> Dec4 {
        match change {
            Some(v) => v.unwrap_or(Dec4::ZERO),
            None => before.unwrap_or(Dec4::ZERO),
        }
    };
    let breakfast_deduction = deduction(edit.breakfast_deduction, old.breakfast_deduction);
    let lunch_deduction = deduction(edit.lunch_deduction, old.lunch_deduction);
    let dinner_deduction = deduction(edit.dinner_deduction, old.dinner_deduction);
    let full_days = edit.full_days.unwrap_or(old.full_days).max(0);
    let half_days = edit.half_days.unwrap_or(old.half_days).max(0);
    let breakfast_provided = edit.breakfast_provided.unwrap_or(old.breakfast_provided);
    let lunch_provided = edit.lunch_provided.unwrap_or(old.lunch_provided);
    let dinner_provided = edit.dinner_provided.unwrap_or(old.dinner_provided);
    for (count, field) in [
        (breakfast_provided, "breakfast_provided"),
        (lunch_provided, "lunch_provided"),
        (dinner_provided, "dinner_provided"),
    ] {
        if count < 0 {
            return Err(Error::field(field, "Meal counts cannot be negative."));
        }
    }
    let calculated = rules::per_diem_amount(
        full_day_rate,
        full_days,
        half_day_rate,
        half_days,
        breakfast_deduction,
        breakfast_provided,
        lunch_deduction,
        lunch_provided,
        dinner_deduction,
        dinner_provided,
        &currency,
    )?;
    let rate_id = match edit.per_diem_rate_id {
        Some(v) => v,
        None => old.per_diem_rate_id,
    };
    tx.execute(
        "UPDATE per_diems SET trip_purpose = ?1, description = ?2, start_date = ?3, end_date = ?4,
             departure_time = ?5, return_time = ?6, country = ?7, city = ?8, full_days = ?9,
             half_days = ?10, breakfast_provided = ?11, lunch_provided = ?12, dinner_provided = ?13,
             full_day_rate = ?14, half_day_rate = ?15, breakfast_deduction = ?16,
             lunch_deduction = ?17, dinner_deduction = ?18, calculated_amount = ?19,
             currency_code = ?20, project_id = ?21, client_id = ?22, notes = ?23, status = ?24,
             per_diem_rate_id = ?25, updated_at = ?26
         WHERE id = ?27",
        params![
            trip_purpose,
            description,
            start_date,
            end_date,
            departure_time.map(rules::format_time),
            return_time.map(rules::format_time),
            country,
            city,
            full_days,
            half_days,
            breakfast_provided,
            lunch_provided,
            dinner_provided,
            full_day_rate,
            half_day_rate,
            breakfast_deduction,
            lunch_deduction,
            dinner_deduction,
            calculated,
            currency,
            project_id,
            client_id,
            notes,
            // Only the approve, reject and reimburse doors change the status.
            old.status.as_str(),
            rate_id,
            tx.now(),
            id
        ],
    )?;
    let claim = get_per_diem(tx, id)?;
    sync_per_diem_expense(tx, old_expense, &claim)?;
    tx.log(
        Change::updated("per_diem", id, &claim.trip_purpose)
            .before(&old)
            .after(&claim),
    )?;
    tx.event_for(
        "per_diem.updated",
        serde_json::json!({"id": id, "user_id": claim.user_id}),
        &Audience::new()
            .user(claim.user_id)
            .or_can("view_all_time_entries"),
    )?;
    Ok(claim)
}

pub fn delete_per_diem(tx: &Tx, user: &User, id: i64) -> Result<()> {
    let old = editable_per_diem(tx, user, id)?;
    remove_linked_expense(tx, old.expense_id, "per diem claim")?;
    tx.execute("DELETE FROM per_diems WHERE id = ?1", [id])?;
    tx.log(Change::deleted("per_diem", id, &old.trip_purpose).before(&old))?;
    tx.event_for(
        "per_diem.deleted",
        serde_json::json!({"id": id, "user_id": old.user_id}),
        &Audience::new()
            .user(old.user_id)
            .or_can("view_all_time_entries"),
    )
}

pub fn bulk_delete_per_diem(tx: &Tx, user: &User, ids: &[i64]) -> Result<BulkResult> {
    if ids.is_empty() {
        return Err(Error::invalid("No per diem claims selected for deletion"));
    }
    let (mut deleted, mut skipped) = (0i64, 0i64);
    for id in ids {
        let Some(old) = find_per_diem(tx, *id)? else {
            continue;
        };
        // A row this person may not see counts as not found.
        if !can_view_per_diem(user, &old) {
            skipped += 1;
            continue;
        }
        // The single door's steps; one bad row must not undo the rows already deleted.
        match delete_per_diem(tx, user, *id) {
            Ok(()) => deleted += 1,
            Err(_) => skipped += 1,
        }
    }
    Ok(BulkResult {
        updated: deleted,
        skipped,
    })
}

pub fn bulk_status_per_diem(
    tx: &Tx,
    user: &User,
    ids: &[i64],
    status: Status,
    reason: &str,
) -> Result<BulkResult> {
    if ids.is_empty() {
        return Err(Error::invalid("No per diem claims selected"));
    }
    let (mut updated, mut skipped) = (0i64, 0i64);
    for id in ids {
        let Some(old) = find_per_diem(tx, *id)? else {
            continue;
        };
        // A row this person may not see counts as not found.
        if !can_view_per_diem(user, &old) {
            skipped += 1;
            continue;
        }
        let result = match status {
            Status::Pending => {
                if !can_edit_per_diem(user, &old) {
                    Err(Error::forbidden())
                } else {
                    tx.execute(
                        "UPDATE per_diems SET status = 'pending', updated_at = ?1 WHERE id = ?2",
                        params![tx.now(), id],
                    )?;
                    let claim = get_per_diem(tx, *id)?;
                    tx.log(
                        Change::updated("per_diem", *id, &claim.trip_purpose)
                            .before(&old)
                            .after(&claim),
                    )?;
                    tx.event_for(
                        "per_diem.updated",
                        serde_json::json!({"id": id, "user_id": claim.user_id}),
                        &Audience::new()
                            .user(claim.user_id)
                            .or_can("view_all_time_entries"),
                    )?;
                    Ok(())
                }
            }
            Status::Approved => approve_per_diem(tx, user, *id, "").map(|_| ()),
            Status::Rejected => reject_per_diem(tx, user, *id, reason).map(|_| ()),
            Status::Reimbursed => {
                if !user.is_admin {
                    Err(Error::forbidden())
                } else {
                    mark_per_diem_reimbursed(tx, *id).map(|_| ())
                }
            }
        };
        match result {
            Ok(()) => updated += 1,
            Err(_) => skipped += 1,
        }
    }
    Ok(BulkResult { updated, skipped })
}

pub fn approve_per_diem(tx: &Tx, user: &User, id: i64, notes: &str) -> Result<PerDiem> {
    admin_only(user)?;
    let old = get_per_diem(tx, id)?;
    if old.status != Status::Pending {
        return Err(Error::conflict(
            "Only pending per diem claims can be approved",
        ));
    }
    let now = tx.now();
    let notes = rules::with_approval_notes(old.notes.clone(), notes);
    tx.execute(
        "UPDATE per_diems SET status = 'approved', approved_by = ?1, approved_at = ?2, notes = ?3,
             updated_at = ?2 WHERE id = ?4",
        params![user.id, now, notes, id],
    )?;
    let claim = get_per_diem(tx, id)?;
    tx.log(
        Change::updated("per_diem", id, &claim.trip_purpose)
            .before(&old)
            .after(&claim),
    )?;
    tx.event_for(
        "per_diem.approved",
        serde_json::json!({"id": id, "user_id": claim.user_id}),
        &Audience::new()
            .user(claim.user_id)
            .or_can("view_all_time_entries"),
    )?;
    Ok(claim)
}

pub fn reject_per_diem(tx: &Tx, user: &User, id: i64, reason: &str) -> Result<PerDiem> {
    admin_only(user)?;
    let old = get_per_diem(tx, id)?;
    if old.status != Status::Pending {
        return Err(Error::conflict(
            "Only pending per diem claims can be rejected",
        ));
    }
    let reason = reason.trim();
    if reason.is_empty() {
        return Err(Error::field(
            "rejection_reason",
            "Rejection reason is required",
        ));
    }
    let now = tx.now();
    tx.execute(
        "UPDATE per_diems SET status = 'rejected', approved_by = ?1, approved_at = ?2,
             rejection_reason = ?3, updated_at = ?2 WHERE id = ?4",
        params![user.id, now, reason, id],
    )?;
    let claim = get_per_diem(tx, id)?;
    tx.log(
        Change::updated("per_diem", id, &claim.trip_purpose)
            .before(&old)
            .after(&claim),
    )?;
    tx.event_for(
        "per_diem.rejected",
        serde_json::json!({"id": id, "user_id": claim.user_id}),
        &Audience::new()
            .user(claim.user_id)
            .or_can("view_all_time_entries"),
    )?;
    Ok(claim)
}

/// Old `DELETE /api/v1/per-diems/<id>`: the owner or an admin rejects the claim (status rejected).
pub fn api_reject_per_diem(tx: &Tx, user: &User, id: i64) -> Result<PerDiem> {
    let old = editable_per_diem(tx, user, id)?;
    remove_linked_expense(tx, old.expense_id, "per diem claim")?;
    tx.execute(
        "UPDATE per_diems SET status = 'rejected', updated_at = ?1 WHERE id = ?2",
        params![tx.now(), id],
    )?;
    let claim = get_per_diem(tx, id)?;
    tx.log(
        Change::updated("per_diem", id, &claim.trip_purpose)
            .before(&old)
            .after(&claim),
    )?;
    tx.event_for(
        "per_diem.rejected",
        serde_json::json!({"id": id, "user_id": claim.user_id}),
        &Audience::new()
            .user(claim.user_id)
            .or_can("view_all_time_entries"),
    )?;
    Ok(claim)
}

/// Old `PerDiem.mark_as_reimbursed`: only an approved claim.
pub fn mark_per_diem_reimbursed(tx: &Tx, id: i64) -> Result<PerDiem> {
    let old = get_per_diem(tx, id)?;
    if old.status != Status::Approved {
        return Err(Error::conflict(
            "Only approved per diem claims can be marked as reimbursed",
        ));
    }
    let now = tx.now();
    tx.execute(
        "UPDATE per_diems SET reimbursed = 1, reimbursed_at = ?1, status = 'reimbursed',
             updated_at = ?1 WHERE id = ?2",
        params![now, id],
    )?;
    let claim = get_per_diem(tx, id)?;
    tx.log(
        Change::updated("per_diem", id, &claim.trip_purpose)
            .before(&old)
            .after(&claim),
    )?;
    tx.event_for(
        "per_diem.reimbursed",
        serde_json::json!({"id": id, "user_id": claim.user_id}),
        &Audience::new()
            .user(claim.user_id)
            .or_can("view_all_time_entries"),
    )?;
    Ok(claim)
}

pub fn pending_per_diems(r: &Reader, user_id: Option<i64>) -> Result<Vec<PerDiem>> {
    let mut q = r.prepare(&format!(
        "SELECT {PER_DIEM_SELECT} FROM {PER_DIEM_FROM} WHERE d.status = 'pending' AND (?1 IS NULL OR d.user_id = ?1)
         ORDER BY d.start_date DESC, d.id DESC"
    ))?;
    let rows = q.query_map([user_id], read_per_diem)?;
    Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
}

// ===========================================================================
// Per diem rates
// ===========================================================================

#[derive(Debug, Clone, Serialize, TS)]
pub struct PerDiemRate {
    pub id: i64,
    pub country: String,
    pub city: Option<String>,
    #[ts(type = "number | null")]
    pub full_day_rate: Dec4,
    #[ts(type = "number | null")]
    pub half_day_rate: Dec4,
    pub breakfast_rate: Option<Dec4>,
    pub lunch_rate: Option<Dec4>,
    pub dinner_rate: Option<Dec4>,
    pub incidental_rate: Option<Dec4>,
    pub currency_code: String,
    pub effective_from: Date,
    pub effective_to: Option<Date>,
    pub is_active: bool,
    pub notes: Option<String>,
    pub created_at: Instant,
    pub updated_at: Instant,
}

const RATE_SELECT: &str =
    "id, country, city, full_day_rate, half_day_rate, breakfast_rate, lunch_rate,
    dinner_rate, incidental_rate, currency_code, effective_from, effective_to, is_active, notes,
    created_at, updated_at";

fn read_rate(row: &Row) -> twb_core::rusqlite::Result<PerDiemRate> {
    Ok(PerDiemRate {
        id: row.get(0)?,
        country: row.get(1)?,
        city: row.get(2)?,
        full_day_rate: row.get(3)?,
        half_day_rate: row.get(4)?,
        breakfast_rate: nonzero(row.get(5)?),
        lunch_rate: nonzero(row.get(6)?),
        dinner_rate: nonzero(row.get(7)?),
        incidental_rate: nonzero(row.get(8)?),
        currency_code: row.get(9)?,
        effective_from: row.get(10)?,
        effective_to: row.get(11)?,
        is_active: row.get(12)?,
        notes: row.get(13)?,
        created_at: row.get(14)?,
        updated_at: row.get(15)?,
    })
}

pub fn find_rate(r: &Reader, id: i64) -> Result<Option<PerDiemRate>> {
    Ok(r.query_row(
        &format!("SELECT {RATE_SELECT} FROM per_diem_rates WHERE id = ?1"),
        [id],
        read_rate,
    )
    .optional()?)
}

pub fn get_rate(r: &Reader, id: i64) -> Result<PerDiemRate> {
    find_rate(r, id)?.ok_or_else(|| Error::not_found("Per diem rate not found"))
}

/// The rate of a location on a date (old `PerDiemRate.get_rate_for_location`): a city rate
/// first, then the country rate without a city.
pub fn rate_for_location(
    r: &Reader,
    country: &str,
    city: Option<&str>,
    date: Date,
) -> Result<Option<PerDiemRate>> {
    let day = date.to_string();
    if let Some(city) = city.map(str::trim).filter(|c| !c.is_empty()) {
        let found = r
            .query_row(
                &format!(
                    "SELECT {RATE_SELECT} FROM per_diem_rates
                     WHERE country = ?1 AND city = ?2 AND is_active = 1 AND effective_from <= ?3
                       AND (effective_to IS NULL OR effective_to >= ?3)
                     ORDER BY id LIMIT 1"
                ),
                params![country, city, day],
                read_rate,
            )
            .optional()?;
        if found.is_some() {
            return Ok(found);
        }
    }
    Ok(r.query_row(
        &format!(
            "SELECT {RATE_SELECT} FROM per_diem_rates
             WHERE country = ?1 AND city IS NULL AND is_active = 1 AND effective_from <= ?2
               AND (effective_to IS NULL OR effective_to >= ?2)
             ORDER BY id LIMIT 1"
        ),
        params![country, day],
        read_rate,
    )
    .optional()?)
}

pub fn page_rates(r: &Reader, user: &User, query: &ListQuery) -> Result<Page<PerDiemRate>> {
    const SPEC: ListSpec = ListSpec {
        select: RATE_SELECT,
        from: "per_diem_rates",
        sort: &[
            ("country", "country"),
            ("city", "city"),
            ("effective_from", "effective_from"),
            ("created_at", "created_at"),
        ],
        price_sort: &[
            ("full_day_rate", "full_day_rate"),
            ("half_day_rate", "half_day_rate"),
        ],
        default_sort: "country",
        search: &["country", "city"],
        ..ListSpec::DEFAULT
    };
    let mut filter = Filter::new();
    filter.and("is_active = 1");
    list(r, user, &SPEC, query, filter, read_rate)
}

pub struct NewRate {
    pub country: String,
    pub city: Option<String>,
    pub full_day_rate: Dec4,
    pub half_day_rate: Dec4,
    pub breakfast_rate: Option<Dec4>,
    pub lunch_rate: Option<Dec4>,
    pub dinner_rate: Option<Dec4>,
    pub incidental_rate: Option<Dec4>,
    pub currency_code: Option<String>,
    pub effective_from: Date,
    pub effective_to: Option<Date>,
    pub is_active: bool,
    pub notes: Option<String>,
}

pub fn create_rate(tx: &Tx, new: NewRate) -> Result<PerDiemRate> {
    let country = non_empty(&new.country, "country", "Country is required.")?;
    let currency = match clean(new.currency_code) {
        Some(c) => c.to_ascii_uppercase(),
        None => office_currency(tx)?,
    };
    let now = tx.now();
    tx.execute(
        "INSERT INTO per_diem_rates (country, city, full_day_rate, half_day_rate, breakfast_rate,
             lunch_rate, dinner_rate, incidental_rate, currency_code, effective_from, effective_to,
             is_active, notes, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?14)",
        params![
            country,
            clean(new.city),
            new.full_day_rate,
            new.half_day_rate,
            new.breakfast_rate,
            new.lunch_rate,
            new.dinner_rate,
            new.incidental_rate,
            currency,
            new.effective_from,
            new.effective_to,
            new.is_active,
            clean(new.notes),
            now
        ],
    )?;
    let id = tx.last_insert_rowid();
    let rate = get_rate(tx, id)?;
    tx.log(
        Change::created(
            "per_diem_rate",
            id,
            format!(
                "{}, {}",
                rate.country,
                rate.city.clone().unwrap_or_default()
            ),
        )
        .after(&rate),
    )?;
    tx.event("per_diem_rate.created", serde_json::json!({"id": id}))?;
    Ok(rate)
}

#[derive(Default)]
pub struct RateEdit {
    pub country: Option<String>,
    pub city: Option<Option<String>>,
    pub full_day_rate: Option<Dec4>,
    pub half_day_rate: Option<Dec4>,
    pub breakfast_rate: Option<Option<Dec4>>,
    pub lunch_rate: Option<Option<Dec4>>,
    pub dinner_rate: Option<Option<Dec4>>,
    pub incidental_rate: Option<Option<Dec4>>,
    pub currency_code: Option<String>,
    pub effective_from: Option<Date>,
    pub effective_to: Option<Option<Date>>,
    pub is_active: Option<bool>,
    pub notes: Option<Option<String>>,
}

pub fn update_rate(tx: &Tx, id: i64, edit: RateEdit) -> Result<PerDiemRate> {
    let old = get_rate(tx, id)?;
    let country = match edit.country {
        Some(c) => non_empty(&c, "country", "Country is required.")?,
        None => old.country.clone(),
    };
    let take = |change: Option<Option<String>>, before: &Option<String>| match change {
        Some(v) => clean(v),
        None => before.clone(),
    };
    let city = take(edit.city, &old.city);
    let notes = take(edit.notes, &old.notes);
    let currency = match clean(edit.currency_code) {
        Some(c) => c.to_ascii_uppercase(),
        None => old.currency_code.clone(),
    };
    let rate_value = |change: Option<Option<Dec4>>, before: Option<Dec4>| -> Option<Dec4> {
        match change {
            Some(v) => v.filter(|d| !d.is_zero()),
            None => before,
        }
    };
    let breakfast_rate = rate_value(edit.breakfast_rate, old.breakfast_rate);
    let lunch_rate = rate_value(edit.lunch_rate, old.lunch_rate);
    let dinner_rate = rate_value(edit.dinner_rate, old.dinner_rate);
    let incidental_rate = rate_value(edit.incidental_rate, old.incidental_rate);
    let effective_to = match edit.effective_to {
        Some(v) => v,
        None => old.effective_to,
    };
    tx.execute(
        "UPDATE per_diem_rates SET country = ?1, city = ?2, full_day_rate = ?3, half_day_rate = ?4,
             breakfast_rate = ?5, lunch_rate = ?6, dinner_rate = ?7, incidental_rate = ?8,
             currency_code = ?9, effective_from = ?10, effective_to = ?11, is_active = ?12,
             notes = ?13, updated_at = ?14 WHERE id = ?15",
        params![
            country,
            city,
            edit.full_day_rate.unwrap_or(old.full_day_rate),
            edit.half_day_rate.unwrap_or(old.half_day_rate),
            breakfast_rate,
            lunch_rate,
            dinner_rate,
            incidental_rate,
            currency,
            edit.effective_from.unwrap_or(old.effective_from),
            effective_to,
            edit.is_active.unwrap_or(old.is_active),
            notes,
            tx.now(),
            id
        ],
    )?;
    let rate = get_rate(tx, id)?;
    tx.log(
        Change::updated(
            "per_diem_rate",
            id,
            format!(
                "{}, {}",
                rate.country,
                rate.city.clone().unwrap_or_default()
            ),
        )
        .before(&old)
        .after(&rate),
    )?;
    tx.event("per_diem_rate.updated", serde_json::json!({"id": id}))?;
    Ok(rate)
}

pub fn delete_rate(tx: &Tx, id: i64) -> Result<()> {
    let old = get_rate(tx, id)?;
    let count: i64 = tx.query_row(
        "SELECT count(*) FROM per_diems WHERE per_diem_rate_id = ?1",
        [id],
        |x| x.get(0),
    )?;
    if count > 0 {
        return Err(Error::conflict(format!(
            "Cannot delete rate: It is being used by {count} per diem claim(s). Deactivate it instead."
        )));
    }
    tx.execute("DELETE FROM per_diem_rates WHERE id = ?1", [id])?;
    tx.log(
        Change::deleted(
            "per_diem_rate",
            id,
            format!("{}, {}", old.country, old.city.clone().unwrap_or_default()),
        )
        .before(&old),
    )?;
    tx.event("per_diem_rate.deleted", serde_json::json!({"id": id}))
}

// ===========================================================================
// GPS tracks
// ===========================================================================

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
pub struct TrackPoint {
    pub lat: f64,
    pub lng: f64,
    pub timestamp: Instant,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct MileageTrack {
    pub id: i64,
    pub expense_id: Option<i64>,
    pub user_id: i64,
    pub start_location: Option<String>,
    pub end_location: Option<String>,
    pub start_latitude: Option<f64>,
    pub start_longitude: Option<f64>,
    pub end_latitude: Option<f64>,
    pub end_longitude: Option<f64>,
    pub distance_km: Option<Dec4>,
    pub distance_miles: Option<Dec4>,
    pub track_points: Option<Vec<TrackPoint>>,
    pub started_at: Instant,
    pub ended_at: Option<Instant>,
    pub duration_seconds: Option<i64>,
    pub method: String,
    pub notes: Option<String>,
    pub created_at: Instant,
    pub updated_at: Instant,
}

const TRACK_SELECT: &str = "id, expense_id, user_id, start_location, end_location, start_latitude,
    start_longitude, end_latitude, end_longitude, distance_km, distance_miles, track_points,
    started_at, ended_at, duration_seconds, method, notes, created_at, updated_at";

fn read_track(row: &Row) -> twb_core::rusqlite::Result<MileageTrack> {
    let points: Option<String> = row.get(11)?;
    let track_points = match points {
        Some(text) if !text.trim().is_empty() => serde_json::from_str(&text).ok(),
        _ => None,
    };
    Ok(MileageTrack {
        id: row.get(0)?,
        expense_id: row.get(1)?,
        user_id: row.get(2)?,
        start_location: row.get(3)?,
        end_location: row.get(4)?,
        start_latitude: row.get(5)?,
        start_longitude: row.get(6)?,
        end_latitude: row.get(7)?,
        end_longitude: row.get(8)?,
        distance_km: row.get(9)?,
        distance_miles: row.get(10)?,
        track_points,
        started_at: row.get(12)?,
        ended_at: row.get(13)?,
        duration_seconds: row.get(14)?,
        method: row.get(15)?,
        notes: row.get(16)?,
        created_at: row.get(17)?,
        updated_at: row.get(18)?,
    })
}

pub fn find_track(r: &Reader, id: i64) -> Result<Option<MileageTrack>> {
    Ok(r.query_row(
        &format!("SELECT {TRACK_SELECT} FROM mileage_tracks WHERE id = ?1"),
        [id],
        read_track,
    )
    .optional()?)
}

pub fn get_track(r: &Reader, id: i64) -> Result<MileageTrack> {
    find_track(r, id)?.ok_or_else(|| Error::not_found("Track not found"))
}

/// Own track, or any track for an admin.
pub fn owned_track(r: &Reader, user: &User, id: i64) -> Result<MileageTrack> {
    let track = get_track(r, id)?;
    if track.user_id == user.id || user.is_admin {
        Ok(track)
    } else {
        Err(Error::not_found("Track not found"))
    }
}

pub fn start_track(
    tx: &Tx,
    user: &User,
    latitude: Option<f64>,
    longitude: Option<f64>,
    location: Option<String>,
) -> Result<MileageTrack> {
    let now = tx.now();
    tx.execute(
        "INSERT INTO mileage_tracks (user_id, start_location, start_latitude, start_longitude,
             started_at, method, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, 'gps', ?5, ?5)",
        params![user.id, clean(location), latitude, longitude, now],
    )?;
    let id = tx.last_insert_rowid();
    let track = get_track(tx, id)?;
    tx.log(Change::created("mileage_track", id, format!("Track {id}")).after(&track))?;
    Ok(track)
}

pub fn add_track_point(
    tx: &Tx,
    user: &User,
    id: i64,
    latitude: f64,
    longitude: f64,
) -> Result<MileageTrack> {
    let old = owned_track(tx, user, id)?;
    let mut points = old.track_points.clone().unwrap_or_default();
    points.push(TrackPoint {
        lat: latitude,
        lng: longitude,
        timestamp: tx.now(),
    });
    let text = serde_json::to_string(&points)?;
    tx.execute(
        "UPDATE mileage_tracks SET track_points = ?1, updated_at = ?2 WHERE id = ?3",
        params![text, tx.now(), id],
    )?;
    let track = get_track(tx, id)?;
    tx.log(
        Change::updated("mileage_track", id, format!("Track {id}"))
            .before(&old)
            .after(&track),
    )?;
    Ok(track)
}

pub fn stop_track(
    tx: &Tx,
    user: &User,
    id: i64,
    latitude: Option<f64>,
    longitude: Option<f64>,
    location: Option<String>,
) -> Result<MileageTrack> {
    let old = owned_track(tx, user, id)?;
    if old.ended_at.is_some() {
        return Err(Error::invalid("Tracking already stopped")
            .with("success", false)
            .with("message", "Tracking already stopped"));
    }
    let now = tx.now();
    let points: Vec<(f64, f64)> = old
        .track_points
        .as_deref()
        .unwrap_or(&[])
        .iter()
        .map(|p| (p.lat, p.lng))
        .collect();
    let km = if points.len() > 1 {
        rules::track_distance_km(&points)
    } else if let (Some(lat1), Some(lon1), Some(lat2), Some(lon2)) =
        (old.start_latitude, old.start_longitude, latitude, longitude)
    {
        Some(rules::haversine_km(lat1, lon1, lat2, lon2))
    } else {
        None
    };
    let (distance_km, distance_miles) = match km {
        Some(km) => {
            let exact = rules::dec4_km(km)?;
            (Some(exact), Some(rules::distance_miles(exact)?))
        }
        None => (None, None),
    };
    let duration = now.seconds_since(old.started_at).max(0);
    tx.execute(
        "UPDATE mileage_tracks SET end_latitude = ?1, end_longitude = ?2, end_location = ?3,
             ended_at = ?4, duration_seconds = ?5, distance_km = ?6, distance_miles = ?7,
             updated_at = ?4 WHERE id = ?8",
        params![
            latitude,
            longitude,
            clean(location),
            now,
            duration,
            distance_km,
            distance_miles,
            id
        ],
    )?;
    let track = get_track(tx, id)?;
    tx.log(
        Change::updated("mileage_track", id, format!("Track {id}"))
            .before(&old)
            .after(&track),
    )?;
    Ok(track)
}

/// The expense the old GPS service made from a track (category travel, default rate 0.5).
#[derive(Debug, Clone, Serialize, TS)]
pub struct ExpenseRef {
    pub id: i64,
    pub user_id: i64,
    pub project_id: Option<i64>,
    pub client_id: Option<i64>,
    pub title: String,
    pub category: String,
    #[ts(type = "number | null")]
    pub amount: Dec4,
    pub currency_code: String,
    pub expense_date: Date,
    pub description: Option<String>,
    pub notes: Option<String>,
    pub status: String,
}

pub fn create_expense_from_track(
    tx: &Tx,
    user: &User,
    id: i64,
    project_id: Option<i64>,
    rate_per_km: Option<Dec4>,
) -> Result<(ExpenseRef, MileageTrack)> {
    let old = owned_track(tx, user, id)?;
    // The money of another person needs the right to see it.
    if old.user_id != user.id && !(user.is_admin && user.see_prices()) {
        return Err(Error::not_found("Track not found"));
    }
    if old.expense_id.is_some() {
        return Err(Error::conflict(
            "An expense was already created from this track.",
        ));
    }
    if old.ended_at.is_none() {
        return Err(
            Error::invalid("Tracking must be stopped before creating expense")
                .with("success", false)
                .with(
                    "message",
                    "Tracking must be stopped before creating expense",
                ),
        );
    }
    let Some(distance_km) = old.distance_km else {
        return Err(Error::invalid("Distance not calculated")
            .with("success", false)
            .with("message", "Distance not calculated"));
    };
    check_exists(tx, "projects", "project_id", project_id)?;
    let rate = rate_per_km.unwrap_or(Dec4::from_raw(5000));
    let amount = distance_km.mul_round(rate, twb_core::currency_decimals("EUR"))?;
    let title = cut_title(format!(
        "Mileage: {} → {}",
        old.start_location
            .clone()
            .unwrap_or_else(|| "Start".to_owned()),
        old.end_location.clone().unwrap_or_else(|| "End".to_owned())
    ));
    let notes = format!(
        "GPS tracked: {}km ({} miles)",
        distance_km,
        old.distance_miles.unwrap_or(Dec4::ZERO)
    );
    let expense_date = old.started_at.date_in(Tz::UTC);
    let expense_id = insert_expense(
        tx,
        NewExpense {
            user_id: old.user_id,
            project_id,
            client_id: None,
            title: &title,
            description: &title,
            category: "travel",
            amount,
            currency_code: "EUR",
            expense_date,
            notes: Some(&notes),
        },
    )?;
    tx.execute(
        "UPDATE mileage_tracks SET expense_id = ?1, updated_at = ?2 WHERE id = ?3",
        params![expense_id, tx.now(), id],
    )?;
    let track = get_track(tx, id)?;
    tx.log(
        Change::updated("mileage_track", id, format!("Track {id}"))
            .before(&old)
            .after(&track),
    )?;
    let expense = ExpenseRef {
        id: expense_id,
        user_id: old.user_id,
        project_id,
        client_id: None,
        title: title.clone(),
        category: "travel".to_owned(),
        amount,
        currency_code: "EUR".to_owned(),
        expense_date,
        description: Some(title),
        notes: Some(notes),
        status: "pending".to_owned(),
    };
    Ok((expense, track))
}

// ===========================================================================
// For the "all my data" export of the export area (old app/utils/data_export.py)
// ===========================================================================

/// One mileage entry in the export of a person's own data (old `_mileage_to_dict`).
#[derive(Debug, Clone, Serialize)]
pub struct ExportedMileage {
    pub id: i64,
    pub user_id: i64,
    pub project_id: Option<i64>,
    pub distance: Dec4,
    pub unit: &'static str,
    pub purpose: String,
    pub date: Date,
    pub created_at: Instant,
}

pub fn export_of_user_mileage(r: &Reader, user_id: i64) -> Result<Vec<ExportedMileage>> {
    let mut q = r.prepare(
        "SELECT id, user_id, project_id, distance_km, purpose, trip_date, created_at
         FROM mileage WHERE user_id = ?1 ORDER BY trip_date, id",
    )?;
    let rows = q.query_map([user_id], |x| {
        Ok(ExportedMileage {
            id: x.get(0)?,
            user_id: x.get(1)?,
            project_id: x.get(2)?,
            distance: x.get(3)?,
            unit: "km",
            purpose: x.get(4)?,
            date: x.get(5)?,
            created_at: x.get(6)?,
        })
    })?;
    Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
}

/// One per diem claim in the export of a person's own data (old `_per_diem_to_dict`).
#[derive(Debug, Clone, Serialize)]
pub struct ExportedPerDiem {
    pub id: i64,
    pub user_id: i64,
    pub project_id: Option<i64>,
    pub date: Date,
    pub amount: Dec4,
    pub description: String,
    pub created_at: Instant,
}

pub fn export_of_user_per_diem(r: &Reader, user_id: i64) -> Result<Vec<ExportedPerDiem>> {
    let mut q = r.prepare(
        "SELECT id, user_id, project_id, start_date, calculated_amount, trip_purpose, created_at
         FROM per_diems WHERE user_id = ?1 ORDER BY start_date, id",
    )?;
    let rows = q.query_map([user_id], |x| {
        Ok(ExportedPerDiem {
            id: x.get(0)?,
            user_id: x.get(1)?,
            project_id: x.get(2)?,
            date: x.get(3)?,
            amount: x.get(4)?,
            description: x.get(5)?,
            created_at: x.get(6)?,
        })
    })?;
    Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
}

/// All mileage rows (the admin data export uses the same dict shape).
pub fn export_all_mileage(r: &Reader) -> Result<Vec<ExportedMileage>> {
    let mut q = r.prepare(
        "SELECT id, user_id, project_id, distance_km, purpose, trip_date, created_at
         FROM mileage ORDER BY id",
    )?;
    let rows = q.query_map([], |x| {
        Ok(ExportedMileage {
            id: x.get(0)?,
            user_id: x.get(1)?,
            project_id: x.get(2)?,
            distance: x.get(3)?,
            unit: "km",
            purpose: x.get(4)?,
            date: x.get(5)?,
            created_at: x.get(6)?,
        })
    })?;
    Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
}

pub fn export_all_per_diem(r: &Reader) -> Result<Vec<ExportedPerDiem>> {
    let mut q = r.prepare(
        "SELECT id, user_id, project_id, start_date, calculated_amount, trip_purpose, created_at
         FROM per_diems ORDER BY id",
    )?;
    let rows = q.query_map([], |x| {
        Ok(ExportedPerDiem {
            id: x.get(0)?,
            user_id: x.get(1)?,
            project_id: x.get(2)?,
            date: x.get(3)?,
            amount: x.get(4)?,
            description: x.get(5)?,
            created_at: x.get(6)?,
        })
    })?;
    Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
}
