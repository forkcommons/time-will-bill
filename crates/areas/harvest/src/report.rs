//! The load report and the view the move-in screen shows (`_report_view` in the old routes).

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use ts_rs::TS;
use twb_core::Dec4;

pub const REPORT_KINDS: [&str; 12] = [
    "users",
    "clients",
    "contacts",
    "projects",
    "tasks",
    "rates",
    "time_entries",
    "expense_categories",
    "expenses",
    "invoices",
    "payments",
    "fees",
];

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct KindCounts {
    pub users: i64,
    pub clients: i64,
    pub contacts: i64,
    pub projects: i64,
    pub tasks: i64,
    pub rates: i64,
    pub time_entries: i64,
    pub expense_categories: i64,
    pub expenses: i64,
    pub invoices: i64,
    pub payments: i64,
    pub fees: i64,
}

impl KindCounts {
    pub fn bump(&mut self, kind: &str) {
        match kind {
            "users" => self.users += 1,
            "clients" => self.clients += 1,
            "contacts" => self.contacts += 1,
            "projects" => self.projects += 1,
            "tasks" => self.tasks += 1,
            "rates" => self.rates += 1,
            "time_entries" => self.time_entries += 1,
            "expense_categories" => self.expense_categories += 1,
            "expenses" => self.expenses += 1,
            "invoices" => self.invoices += 1,
            "payments" => self.payments += 1,
            "fees" => self.fees += 1,
            _ => {}
        }
    }

    pub fn get(&self, kind: &str) -> i64 {
        match kind {
            "users" => self.users,
            "clients" => self.clients,
            "contacts" => self.contacts,
            "projects" => self.projects,
            "tasks" => self.tasks,
            "rates" => self.rates,
            "time_entries" => self.time_entries,
            "expense_categories" => self.expense_categories,
            "expenses" => self.expenses,
            "invoices" => self.invoices,
            "payments" => self.payments,
            "fees" => self.fees,
            _ => 0,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HoursSide {
    pub file: BTreeMap<i32, Dec4>,
    pub database: BTreeMap<i32, Dec4>,
    pub ok: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AmountSide {
    pub file: BTreeMap<i32, Dec4>,
    pub database: BTreeMap<i32, Dec4>,
    pub ok: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UninvoicedHours {
    pub file: Dec4,
    pub database: Dec4,
    pub ok: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WrongRateRow {
    pub name: String,
    pub hours: Dec4,
    pub harvest_value: Dec4,
    pub local_value: Dec4,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RateDifferenceExample {
    pub harvest_entry_id: Value,
    pub local_entry_id: i64,
    pub project_id: Option<i64>,
    pub user_id: i64,
    pub spent_date: Value,
    pub hours: Dec4,
    pub harvest_rate: Dec4,
    pub local_rate: Dec4,
    pub rate_difference: Dec4,
    pub money_difference: Dec4,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RateDifferences {
    pub count: i64,
    pub money_difference: Dec4,
    pub examples: Vec<RateDifferenceExample>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RunningTimer {
    pub id: Value,
    pub user_id: Option<String>,
    pub project_id: Option<String>,
    pub spent_date: Option<String>,
    pub hours: Dec4,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HarvestAdministrator {
    pub id: Value,
    pub email: Option<String>,
    pub name: Option<String>,
    pub username: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InvoiceTotals {
    pub count: i64,
    pub total: Dec4,
    pub tax: Dec4,
    pub harvest_paid: Dec4,
    pub owed: Dec4,
}

pub type InvoiceGroups = BTreeMap<String, BTreeMap<String, InvoiceTotals>>;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InvoiceSide {
    pub file: InvoiceGroups,
    pub database: InvoiceGroups,
    pub ok: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct CountTotal {
    pub count: i64,
    pub total: Dec4,
}

pub type ExpenseGroups = BTreeMap<String, CountTotal>;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UninvoicedExpenses {
    pub file: CountTotal,
    pub database: CountTotal,
    pub by_currency: BTreeMap<String, ExpenseGroups>,
    pub ok: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExpenseSide {
    pub file: ExpenseGroups,
    pub database: ExpenseGroups,
    pub ok: bool,
    pub uninvoiced_billable: UninvoicedExpenses,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct ClosedBills {
    pub count: i64,
    pub owed: Dec4,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ClosedSide {
    pub file: ClosedBills,
    pub database: ClosedBills,
    pub ok: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ReceiptsSide {
    pub copied: i64,
    pub copied_ids: Vec<String>,
    pub missing: i64,
    pub missing_ids: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RetainersSide {
    pub count: i64,
    pub note: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FeeSide {
    pub count: i64,
    pub total: Dec4,
    pub unbilled: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FeesSide {
    pub file: FeeSide,
    pub database: FeeSide,
    pub ok: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DifferenceRow {
    pub kind: String,
    pub harvest_id: String,
    pub bill_number: Option<String>,
    pub field: String,
    pub harvest_value: Value,
    pub stored_value: Value,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct DifferentRows {
    pub invoices: Vec<DifferenceRow>,
    pub expenses: Vec<DifferenceRow>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Report {
    pub ok: bool,
    pub saved: bool,
    pub dry_run: bool,
    #[serde(default)]
    pub account_id: String,
    pub created: KindCounts,
    pub already_there: KindCounts,
    pub skipped: KindCounts,
    pub hours_by_year: HoursSide,
    pub hours_differing_years: Vec<i32>,
    pub billable_amount_by_year: AmountSide,
    pub uninvoiced_billable_hours: UninvoicedHours,
    pub unbilled_at_wrong_rate: Vec<WrongRateRow>,
    pub rate_differences: RateDifferences,
    pub warnings: Vec<String>,
    pub running_timers: Vec<RunningTimer>,
    pub harvest_administrators: Vec<HarvestAdministrator>,
    pub not_loaded: BTreeMap<String, i64>,
    pub created_users_notice: Option<String>,
    pub invoices: InvoiceSide,
    pub expenses: ExpenseSide,
    pub closed: ClosedSide,
    pub receipts: ReceiptsSide,
    pub retainers: RetainersSide,
    pub fees: FeesSide,
    pub different: DifferentRows,
}

impl Default for HoursSide {
    fn default() -> Self {
        Self {
            file: BTreeMap::new(),
            database: BTreeMap::new(),
            ok: true,
        }
    }
}
impl Default for AmountSide {
    fn default() -> Self {
        Self {
            file: BTreeMap::new(),
            database: BTreeMap::new(),
            ok: true,
        }
    }
}
impl Default for UninvoicedHours {
    fn default() -> Self {
        Self {
            file: Dec4::ZERO,
            database: Dec4::ZERO,
            ok: true,
        }
    }
}
impl Default for RateDifferences {
    fn default() -> Self {
        Self {
            count: 0,
            money_difference: Dec4::ZERO,
            examples: Vec::new(),
        }
    }
}
impl Default for InvoiceSide {
    fn default() -> Self {
        Self {
            file: BTreeMap::new(),
            database: BTreeMap::new(),
            ok: true,
        }
    }
}
impl Default for UninvoicedExpenses {
    fn default() -> Self {
        Self {
            file: CountTotal {
                count: 0,
                total: Dec4::ZERO,
            },
            database: CountTotal {
                count: 0,
                total: Dec4::ZERO,
            },
            by_currency: BTreeMap::new(),
            ok: true,
        }
    }
}
impl Default for ExpenseSide {
    fn default() -> Self {
        Self {
            file: BTreeMap::new(),
            database: BTreeMap::new(),
            ok: true,
            uninvoiced_billable: UninvoicedExpenses::default(),
        }
    }
}
impl Default for ClosedSide {
    fn default() -> Self {
        Self {
            file: ClosedBills {
                count: 0,
                owed: Dec4::ZERO,
            },
            database: ClosedBills {
                count: 0,
                owed: Dec4::ZERO,
            },
            ok: true,
        }
    }
}
impl Default for RetainersSide {
    fn default() -> Self {
        Self {
            count: 0,
            note: "Retainer balances must be entered by hand.".to_owned(),
        }
    }
}
impl Default for FeesSide {
    fn default() -> Self {
        Self {
            file: FeeSide {
                count: 0,
                total: Dec4::ZERO,
                unbilled: None,
            },
            database: FeeSide {
                count: 0,
                total: Dec4::ZERO,
                unbilled: Some(0),
            },
            ok: true,
        }
    }
}

// ---------------------------------------------------------------------------
// The view the screen gets
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
pub struct KindRow {
    pub kind: String,
    pub count: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
pub struct YearRow {
    pub year: String,
    pub harvest: Dec4,
    pub here: Dec4,
    pub difference: Dec4,
    pub ok: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
pub struct UninvoicedHoursView {
    pub file: Dec4,
    pub database: Dec4,
    pub ok: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
pub struct WrongRateView {
    pub name: String,
    pub hours: Dec4,
    pub harvest_value: Dec4,
    pub local_value: Dec4,
    pub difference: Dec4,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
pub struct RateExampleView {
    pub spent_date: String,
    pub hours: Dec4,
    pub harvest_rate: Dec4,
    pub local_rate: Dec4,
    pub money_difference: Dec4,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
pub struct InvoiceRowView {
    pub currency: String,
    pub state: String,
    pub count: i64,
    pub total: Dec4,
    pub tax: Dec4,
    pub harvest_paid: Dec4,
    pub owed: Dec4,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
pub struct ExpenseRowView {
    pub currency: String,
    pub count: i64,
    pub total: Dec4,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
pub struct DifferenceRowView {
    pub kind: String,
    pub harvest_id: String,
    pub bill_number: Option<String>,
    pub field: String,
    pub harvest_value: Option<String>,
    pub stored_value: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
pub struct FeeFileView {
    pub count: i64,
    pub total: Dec4,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
pub struct FeeDatabaseView {
    pub count: i64,
    pub total: Dec4,
    pub unbilled: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
pub struct ReportView {
    pub ok: bool,
    pub saved: bool,
    pub dry_run: bool,
    pub created_rows: Vec<KindRow>,
    pub already_there_rows: Vec<KindRow>,
    pub skipped_rows: Vec<KindRow>,
    pub created_users_notice: String,
    pub hours_rows: Vec<YearRow>,
    pub hours_ok: bool,
    pub differing_years: Vec<String>,
    pub amount_rows: Vec<YearRow>,
    pub amount_ok: bool,
    pub uninvoiced_hours: UninvoicedHoursView,
    pub wrong_rates: Vec<WrongRateView>,
    pub wrong_total: Dec4,
    pub rate_difference_count: i64,
    pub rate_difference_money: Dec4,
    pub rate_examples: Vec<RateExampleView>,
    pub invoice_rows_harvest: Vec<InvoiceRowView>,
    pub invoice_rows_here: Vec<InvoiceRowView>,
    pub invoices_ok: bool,
    pub expense_rows_harvest: Vec<ExpenseRowView>,
    pub expense_rows_here: Vec<ExpenseRowView>,
    pub expenses_ok: bool,
    pub expense_uninvoiced_file: CountTotal,
    pub expense_uninvoiced_here: CountTotal,
    pub expense_uninvoiced_ok: bool,
    pub closed_harvest: ClosedBills,
    pub closed_here: ClosedBills,
    pub closed_ok: bool,
    pub receipts_copied: i64,
    pub receipts_missing: i64,
    pub retainers_count: i64,
    pub retainers_note: String,
    pub fee_file: FeeFileView,
    pub fee_database: FeeDatabaseView,
    pub fees_ok: bool,
    pub different_rows: Vec<DifferenceRowView>,
    pub warnings: Vec<String>,
    pub not_loaded_rows: Vec<KindRow>,
    pub not_saved_lines: Vec<String>,
    pub running_timers_count: i64,
    pub harvest_admin_count: i64,
}

impl ReportView {
    /// For a person who may not see prices: removes the rows whose keys are shared with hours and
    /// the text rows that print amounts (the other money keys are hidden by core).
    pub fn hide_prices(&mut self) {
        self.amount_rows.clear();
        self.wrong_rates.clear();
        self.rate_examples.clear();
        self.different_rows.clear();
        self.warnings.clear();
    }
}

fn kind_rows(counts: &KindCounts) -> Vec<KindRow> {
    let mut out = Vec::new();
    for kind in REPORT_KINDS {
        let count = counts.get(kind);
        if count != 0 {
            out.push(KindRow {
                kind: kind.to_owned(),
                count,
            });
        }
    }
    out
}

fn not_loaded_rows(map: &BTreeMap<String, i64>) -> Vec<KindRow> {
    let mut rows = Vec::new();
    for kind in REPORT_KINDS {
        if let Some(count) = map.get(kind).filter(|c| **c != 0) {
            rows.push(KindRow {
                kind: kind.to_owned(),
                count: *count,
            });
        }
    }
    let mut rest: Vec<&String> = map
        .keys()
        .filter(|k| !REPORT_KINDS.contains(&k.as_str()))
        .collect();
    rest.sort();
    for kind in rest {
        let count = map[kind];
        if count != 0 {
            rows.push(KindRow {
                kind: kind.clone(),
                count,
            });
        }
    }
    rows
}

fn plain(value: Option<&Value>) -> Option<String> {
    match value? {
        Value::Null => None,
        Value::String(s) => Some(s.clone()),
        Value::Number(n) => Some(n.to_string()),
        Value::Bool(b) => Some(if *b { "true" } else { "false" }.to_owned()),
        other => Some(other.to_string()),
    }
}

fn invoice_rows(groups: &InvoiceGroups) -> Vec<InvoiceRowView> {
    let mut rows = Vec::new();
    for (currency, states) in groups {
        for (state, bucket) in states {
            if bucket.count == 0 {
                continue;
            }
            rows.push(InvoiceRowView {
                currency: currency.clone(),
                state: state.clone(),
                count: bucket.count,
                total: bucket.total,
                tax: bucket.tax,
                harvest_paid: bucket.harvest_paid,
                owed: bucket.owed,
            });
        }
    }
    rows
}

fn expense_rows(groups: &ExpenseGroups) -> Vec<ExpenseRowView> {
    groups
        .iter()
        .filter(|(_, b)| b.count != 0)
        .map(|(currency, b)| ExpenseRowView {
            currency: currency.clone(),
            count: b.count,
            total: b.total,
        })
        .collect()
}

/// The lines the old `_not_saved_lines` gave (`cli.py`).
pub fn not_saved_lines(report: &Report) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    let mut needs_empty_copy = false;
    if !report.hours_by_year.ok || !report.hours_differing_years.is_empty() {
        if !report.hours_differing_years.is_empty() {
            let years = report
                .hours_differing_years
                .iter()
                .map(|y| y.to_string())
                .collect::<Vec<_>>()
                .join(", ");
            lines.push(format!("Hours differ for {years}."));
        } else {
            lines.push("Hours differ between Harvest and the database.".to_owned());
        }
        needs_empty_copy = true;
    }
    if !report.uninvoiced_billable_hours.ok {
        lines.push(format!(
            "Uninvoiced billable hours differ between Harvest and the database (Harvest {}, database {}).",
            report.uninvoiced_billable_hours.file, report.uninvoiced_billable_hours.database
        ));
        needs_empty_copy = true;
    }
    let running = report.running_timers.len() as i64;
    let mut failed_skipped: Vec<String> = Vec::new();
    for kind in [
        "users", "clients", "projects", "tasks", "expenses", "invoices", "payments",
    ] {
        let count = report.skipped.get(kind);
        if count != 0 {
            failed_skipped.push(format!("{kind} {count}"));
        }
    }
    let time_entries_skipped = (report.skipped.time_entries - running).max(0);
    if time_entries_skipped != 0 {
        failed_skipped.push(format!("time_entries {time_entries_skipped}"));
    }
    if !failed_skipped.is_empty() {
        lines.push(format!("Rows were skipped: {}.", failed_skipped.join(", ")));
    }
    if !report.invoices.ok {
        lines.push("Invoice totals differ between Harvest and the database.".to_owned());
    }
    if !report.expenses.ok {
        lines.push("Expense totals differ between Harvest and the database.".to_owned());
    }
    if !report.expenses.uninvoiced_billable.ok {
        lines.push(
            "Uninvoiced billable expenses differ between Harvest and the database.".to_owned(),
        );
    }
    if !report.closed.ok {
        lines.push("Closed bills differ between Harvest and the database.".to_owned());
    }
    if !report.fees.ok {
        lines.push("Harvest fees were not all loaded.".to_owned());
    }
    if needs_empty_copy {
        lines.push(
            "Hours were billed or changed in Harvest after an earlier load, so load into an empty copy."
                .to_owned(),
        );
    }
    if lines.is_empty() {
        lines.push("The final comparison did not pass.".to_owned());
    }
    lines
}

pub fn report_view(report: &Report) -> ReportView {
    let mut years: Vec<i32> = report
        .hours_by_year
        .file
        .keys()
        .chain(report.hours_by_year.database.keys())
        .copied()
        .collect();
    years.sort();
    years.dedup();
    let hours_rows = years
        .iter()
        .map(|year| {
            let file = report
                .hours_by_year
                .file
                .get(year)
                .copied()
                .unwrap_or(Dec4::ZERO);
            let here = report
                .hours_by_year
                .database
                .get(year)
                .copied()
                .unwrap_or(Dec4::ZERO);
            YearRow {
                year: year.to_string(),
                harvest: file,
                here,
                difference: file.sub(here).unwrap_or(Dec4::ZERO),
                ok: !report.hours_differing_years.contains(year),
            }
        })
        .collect();
    let mut amount_years: Vec<i32> = report
        .billable_amount_by_year
        .file
        .keys()
        .chain(report.billable_amount_by_year.database.keys())
        .copied()
        .collect();
    amount_years.sort();
    amount_years.dedup();
    let amount_rows = amount_years
        .iter()
        .map(|year| {
            let file = report
                .billable_amount_by_year
                .file
                .get(year)
                .copied()
                .unwrap_or(Dec4::ZERO);
            let here = report
                .billable_amount_by_year
                .database
                .get(year)
                .copied()
                .unwrap_or(Dec4::ZERO);
            YearRow {
                year: year.to_string(),
                harvest: file,
                here,
                difference: file.sub(here).unwrap_or(Dec4::ZERO),
                ok: report.billable_amount_by_year.ok,
            }
        })
        .collect();
    let mut wrong_rates = Vec::new();
    let mut wrong_total = Dec4::ZERO;
    for row in &report.unbilled_at_wrong_rate {
        let difference = row.harvest_value.sub(row.local_value).unwrap_or(Dec4::ZERO);
        wrong_total = wrong_total.add(difference).unwrap_or(wrong_total);
        wrong_rates.push(WrongRateView {
            name: row.name.clone(),
            hours: row.hours,
            harvest_value: row.harvest_value,
            local_value: row.local_value,
            difference,
        });
    }
    let rate_examples = report
        .rate_differences
        .examples
        .iter()
        .map(|e| RateExampleView {
            spent_date: plain(Some(&e.spent_date)).unwrap_or_default(),
            hours: e.hours,
            harvest_rate: e.harvest_rate,
            local_rate: e.local_rate,
            money_difference: e.money_difference,
        })
        .collect();
    let mut different_rows = Vec::new();
    for (kind, entries) in [
        ("invoice", &report.different.invoices),
        ("expense", &report.different.expenses),
    ] {
        for entry in entries {
            different_rows.push(DifferenceRowView {
                kind: kind.to_owned(),
                harvest_id: entry.harvest_id.clone(),
                bill_number: entry.bill_number.clone(),
                field: entry.field.clone(),
                harvest_value: plain(Some(&entry.harvest_value)),
                stored_value: plain(Some(&entry.stored_value)),
            });
        }
    }
    let not_saved = if report.ok {
        Vec::new()
    } else {
        not_saved_lines(report)
    };
    ReportView {
        ok: report.ok,
        saved: report.saved,
        dry_run: report.dry_run,
        created_rows: kind_rows(&report.created),
        already_there_rows: kind_rows(&report.already_there),
        skipped_rows: kind_rows(&report.skipped),
        created_users_notice: report.created_users_notice.clone().unwrap_or_default(),
        hours_rows,
        hours_ok: report.hours_by_year.ok,
        differing_years: report
            .hours_differing_years
            .iter()
            .map(|y| y.to_string())
            .collect(),
        amount_rows,
        amount_ok: report.billable_amount_by_year.ok,
        uninvoiced_hours: UninvoicedHoursView {
            file: report.uninvoiced_billable_hours.file,
            database: report.uninvoiced_billable_hours.database,
            ok: report.uninvoiced_billable_hours.ok,
        },
        wrong_rates,
        wrong_total,
        rate_difference_count: report.rate_differences.count,
        rate_difference_money: report.rate_differences.money_difference,
        rate_examples,
        invoice_rows_harvest: invoice_rows(&report.invoices.file),
        invoice_rows_here: invoice_rows(&report.invoices.database),
        invoices_ok: report.invoices.ok,
        expense_rows_harvest: expense_rows(&report.expenses.file),
        expense_rows_here: expense_rows(&report.expenses.database),
        expenses_ok: report.expenses.ok,
        expense_uninvoiced_file: CountTotal {
            count: report.expenses.uninvoiced_billable.file.count,
            total: report.expenses.uninvoiced_billable.file.total,
        },
        expense_uninvoiced_here: CountTotal {
            count: report.expenses.uninvoiced_billable.database.count,
            total: report.expenses.uninvoiced_billable.database.total,
        },
        expense_uninvoiced_ok: report.expenses.uninvoiced_billable.ok,
        closed_harvest: report.closed.file.clone(),
        closed_here: report.closed.database.clone(),
        closed_ok: report.closed.ok,
        receipts_copied: report.receipts.copied,
        receipts_missing: report.receipts.missing,
        retainers_count: report.retainers.count,
        retainers_note: report.retainers.note.clone(),
        fee_file: FeeFileView {
            count: report.fees.file.count,
            total: report.fees.file.total,
        },
        fee_database: FeeDatabaseView {
            count: report.fees.database.count,
            total: report.fees.database.total,
            unbilled: report.fees.database.unbilled.unwrap_or(0),
        },
        fees_ok: report.fees.ok,
        different_rows,
        warnings: report.warnings.clone(),
        not_loaded_rows: not_loaded_rows(&report.not_loaded),
        not_saved_lines: not_saved,
        running_timers_count: report.running_timers.len() as i64,
        harvest_admin_count: report.harvest_administrators.len() as i64,
    }
}
