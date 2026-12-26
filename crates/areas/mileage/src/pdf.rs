//! The mileage and per diem PDF reports, as the old `mileage_pdf.py` and `per_diem_pdf.py`:
//! landscape A4, a title and period line, active filters, the table with a totals row and page
//! numbers. Columns that show a price or an amount are left out for a person without `see_prices`.

use twb_core::{Dec4, Error, Result};
use twb_pdf::{
    Align, FilterItem, Margins, ReportColumn, ReportDoc, ReportRow, ReportRowKind, ReportSection,
    ReportTable,
};

use crate::store::{MileageEntry, PerDiem};

fn column(header: &str, weight: f32, align: Align) -> ReportColumn {
    ReportColumn {
        header: header.to_owned(),
        align,
        weight: Some(weight),
    }
}

fn row(cells: Vec<String>) -> ReportRow {
    ReportRow {
        cells,
        kind: ReportRowKind::Normal,
    }
}

fn money(value: Dec4) -> String {
    value.format(2).unwrap_or_else(|_| value.to_string())
}

fn filter_items(filters: &[(String, String)]) -> Vec<FilterItem> {
    filters
        .iter()
        .map(|(label, value)| FilterItem::Pair {
            label: label.clone(),
            value: value.clone(),
        })
        .collect()
}

fn doc(
    title: &str,
    period: &str,
    generated: &str,
    filters: &[(String, String)],
    table: ReportTable,
) -> ReportDoc {
    let mut report = ReportDoc::new(title);
    report.landscape = true;
    report.margins_mm = Some(Margins::all(10.0));
    report.accent = Some("#1e3a5f".to_owned());
    report.meta_left = vec![period.to_owned()];
    report.meta_right = vec![generated.to_owned()];
    report.filters = filter_items(filters);
    report.sections = vec![ReportSection::Table(table)];
    report
}

/// "Period: ..." / "From: ..." / "Until: ..." as the old report headers.
pub fn period_text(start: Option<&str>, end: Option<&str>) -> String {
    match (
        start.filter(|s| !s.is_empty()),
        end.filter(|s| !s.is_empty()),
    ) {
        (Some(start), Some(end)) => format!("Period: {start} to {end}"),
        (Some(start), None) => format!("From: {start}"),
        (None, Some(end)) => format!("Until: {end}"),
        (None, None) => "Period: All dates".to_owned(),
    }
}

/// Widths of the old mileage report in cm: Date, User, Purpose, Route, Distance, Amount, Status.
const MILEAGE_WIDTHS: [f32; 7] = [2.2, 2.6, 4.0, 9.0, 2.2, 2.5, 2.2];

pub fn mileage_report(
    entries: &[MileageEntry],
    period: &str,
    generated: &str,
    filters: &[(String, String)],
    show_amounts: bool,
) -> ReportDoc {
    let mut columns = vec![
        column("Date", MILEAGE_WIDTHS[0], Align::Left),
        column("User", MILEAGE_WIDTHS[1], Align::Left),
        column("Purpose", MILEAGE_WIDTHS[2], Align::Left),
        column("Route", MILEAGE_WIDTHS[3], Align::Left),
        column("Distance (km)", MILEAGE_WIDTHS[4], Align::Right),
    ];
    if show_amounts {
        columns.push(column("Amount", MILEAGE_WIDTHS[5], Align::Right));
    }
    columns.push(column("Status", MILEAGE_WIDTHS[6], Align::Left));

    let mut rows = Vec::with_capacity(entries.len());
    let mut total_km = Dec4::ZERO;
    let mut total_amount = Dec4::ZERO;
    for entry in entries {
        total_km = total_km.add(entry.distance_km).unwrap_or(total_km);
        total_amount = total_amount.add(entry.total_amount).unwrap_or(total_amount);
        let route = format!("{} → {}", entry.start_location, entry.end_location);
        let mut cells = vec![
            entry.trip_date.to_string(),
            entry
                .user_name
                .clone()
                .or_else(|| entry.user.clone())
                .unwrap_or_default(),
            entry.purpose.clone(),
            route,
            entry.distance_km.format(2).unwrap_or_default(),
        ];
        if show_amounts {
            cells.push(money(entry.total_amount));
        }
        cells.push(entry.status.as_str().to_owned());
        rows.push(row(cells));
    }

    let mut totals = vec![
        String::new(),
        String::new(),
        "Total".to_owned(),
        String::new(),
        total_km.format(2).unwrap_or_default(),
    ];
    if show_amounts {
        totals.push(money(total_amount));
    }
    totals.push(String::new());

    let table = ReportTable {
        title: None,
        columns,
        rows,
        totals,
        empty_text: Some("No mileage entries found for the selected filters.".to_owned()),
        note: None,
        highlight_totals: Some(true),
    };
    doc("Mileage Report", period, generated, filters, table)
}

/// Widths of the old per diem report in cm: Start Date, End Date, User, Purpose, Location,
/// Full / Half Days, Amount, Status.
const PER_DIEM_WIDTHS: [f32; 8] = [2.2, 2.2, 2.4, 5.0, 5.0, 2.4, 2.5, 2.0];

pub fn per_diem_report(
    entries: &[PerDiem],
    period: &str,
    generated: &str,
    filters: &[(String, String)],
    show_amounts: bool,
) -> ReportDoc {
    let mut columns = vec![
        column("Start Date", PER_DIEM_WIDTHS[0], Align::Left),
        column("End Date", PER_DIEM_WIDTHS[1], Align::Left),
        column("User", PER_DIEM_WIDTHS[2], Align::Left),
        column("Trip Purpose", PER_DIEM_WIDTHS[3], Align::Left),
        column("Location", PER_DIEM_WIDTHS[4], Align::Left),
        column("Full / Half Days", PER_DIEM_WIDTHS[5], Align::Center),
    ];
    if show_amounts {
        columns.push(column("Amount", PER_DIEM_WIDTHS[6], Align::Right));
    }
    columns.push(column("Status", PER_DIEM_WIDTHS[7], Align::Left));

    let mut rows = Vec::with_capacity(entries.len());
    let mut total_amount = Dec4::ZERO;
    for entry in entries {
        total_amount = total_amount
            .add(entry.calculated_amount)
            .unwrap_or(total_amount);
        let location = match &entry.city {
            Some(city) if !city.is_empty() => format!("{city}, {}", entry.country),
            _ => entry.country.clone(),
        };
        let mut cells = vec![
            entry.start_date.to_string(),
            entry.end_date.to_string(),
            entry
                .user_name
                .clone()
                .or_else(|| entry.user.clone())
                .unwrap_or_default(),
            entry.trip_purpose.clone(),
            location,
            format!("{} / {}", entry.full_days, entry.half_days),
        ];
        if show_amounts {
            cells.push(money(entry.calculated_amount));
        }
        cells.push(entry.status.as_str().to_owned());
        rows.push(row(cells));
    }

    let mut totals = vec![
        String::new(),
        String::new(),
        String::new(),
        "Total".to_owned(),
        String::new(),
        String::new(),
    ];
    if show_amounts {
        totals.push(money(total_amount));
    }
    totals.push(String::new());

    let table = ReportTable {
        title: None,
        columns,
        rows,
        totals,
        empty_text: Some("No per diem claims found for the selected filters.".to_owned()),
        note: None,
        highlight_totals: Some(true),
    };
    doc("Per Diem Report", period, generated, filters, table)
}

/// Renders a report into PDF bytes.
pub fn render(doc: &ReportDoc) -> Result<Vec<u8>> {
    twb_pdf::render_report(doc).map_err(Error::internal)
}

/// The name of an export as the old program wrote it: `mileage_export_all_to_all`.
pub fn export_stem(prefix: &str, start: Option<&str>, end: Option<&str>) -> String {
    let start = start.filter(|s| !s.is_empty()).unwrap_or("all");
    let end = end.filter(|s| !s.is_empty()).unwrap_or("all");
    format!("{prefix}_{start}_to_{end}")
}
