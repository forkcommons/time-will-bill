//! The doors of the reports area.

use serde::Deserialize;
use twb_core::axum::http::StatusCode;
use twb_core::axum::response::Response;
use twb_core::rusqlite::OptionalExtension;
use twb_core::serde_json::{Value, json};
use twb_core::table::{Column, ExportFormat, Table};
use twb_core::{Ctx, Date, Error, Json, Path, Query, Reader, Result, User};

use crate::analytics;
use crate::pages;
use crate::rules;
use crate::store::{self, TimeFilters};

fn int_arg(value: Option<&str>, field: &str) -> Result<Option<i64>> {
    match value.map(str::trim).filter(|v| !v.is_empty()) {
        None => Ok(None),
        Some(text) => text
            .parse::<i64>()
            .map(Some)
            .map_err(|_| Error::field(field, "Enter a whole number.")),
    }
}

fn id_arg(value: Option<&str>, field: &str) -> Result<Option<i64>> {
    match int_arg(value, field)? {
        Some(v) if v > 0 => Ok(Some(v)),
        Some(_) => Err(Error::field(field, "Choose a value from the list.")),
        None => Ok(None),
    }
}

fn days(value: Option<&str>, default: i64) -> Result<i64> {
    match int_arg(value, "days")? {
        None => Ok(default),
        Some(v) => Ok(v),
    }
}

async fn today_of(c: &Ctx) -> Result<Date> {
    let user = c.user()?;
    c.read(move |r| r.today_for(&user)).await
}

async fn delimiter(c: &Ctx) -> Result<char> {
    let d: Option<String> = c
        .read(|r| {
            Ok(r.query_row(
                "SELECT export_delimiter FROM settings ORDER BY id LIMIT 1",
                [],
                |x| x.get(0),
            )
            .optional()?)
        })
        .await?;
    Ok(d.and_then(|d| d.chars().next()).unwrap_or(','))
}

async fn company_of(c: &Ctx) -> Result<String> {
    c.read(|r| Ok(r.setting::<String>("company_name").unwrap_or_default()))
        .await
}

// ---------------------------------------------------------------------------------------------
// Options and the main page
// ---------------------------------------------------------------------------------------------

pub async fn options(c: Ctx) -> Result<Json<store::ReportOptions>> {
    let user = c.user()?;
    c.read(move |r| store::options(r, &user)).await.map(Json)
}

pub async fn overview(c: Ctx) -> Result<Json<pages::Overview>> {
    let user = c.user()?;
    c.read(move |r| pages::overview(r, &user)).await.map(Json)
}

pub async fn week_in_review(c: Ctx) -> Result<Json<pages::WeekInReview>> {
    let user = c.user()?;
    c.read(move |r| pages::week_in_review(r, &user))
        .await
        .map(Json)
}

#[derive(Deserialize)]
pub struct PeriodQuery {
    period: Option<String>,
}

pub async fn comparison(c: Ctx, Query(q): Query<PeriodQuery>) -> Result<Json<pages::Comparison>> {
    let user = c.user()?;
    let period = q.period.unwrap_or_else(|| "month".into());
    c.read(move |r| pages::comparison(r, &user, &period))
        .await
        .map(Json)
}

pub async fn summary_page(c: Ctx) -> Result<Json<pages::SummaryPage>> {
    let user = c.user()?;
    c.read(move |r| pages::summary_page(r, &user))
        .await
        .map(Json)
}

// ---------------------------------------------------------------------------------------------
// Summary report (old API and page)
// ---------------------------------------------------------------------------------------------

#[derive(Deserialize)]
pub struct SummaryQuery {
    start_date: Option<String>,
    end_date: Option<String>,
    user_id: Option<String>,
    project_id: Option<String>,
}

fn summary_filters(r: &Reader, user: &User, q: &SummaryQuery) -> Result<pages::SummaryFilters> {
    let today = r.today_for(user)?;
    let (start, end) = rules::date_range(q.start_date.as_deref(), q.end_date.as_deref(), today)?;
    Ok(pages::SummaryFilters {
        start,
        end,
        user_id: id_arg(q.user_id.as_deref(), "user_id")?,
        project_id: id_arg(q.project_id.as_deref(), "project_id")?,
    })
}

pub async fn summary(c: Ctx, Query(q): Query<SummaryQuery>) -> Result<Json<pages::SummaryReport>> {
    let user = c.user()?;
    c.read(move |r| {
        let f = summary_filters(r, &user, &q)?;
        pages::summary_report(r, &user, &f)
    })
    .await
    .map(Json)
}

fn summary_page_table(page: &pages::SummaryPage) -> Table {
    let mut table = Table::new(
        "Summary Report",
        vec![
            Column::new("project", "Project"),
            Column::new("hours", "Total Hours").decimals(2),
            Column::new("entries", "Entries"),
        ],
    );
    for p in &page.top_projects {
        table.row(vec![
            p.project_name.clone().into(),
            p.hours.into(),
            p.entries.into(),
        ]);
    }
    table
}

pub async fn summary_csv(c: Ctx) -> Result<Response> {
    let user = c.user()?;
    let page = c.read(move |r| pages::summary_page(r, &user)).await?;
    let d = delimiter(&c).await?;
    summary_page_table(&page).download(c.user()?.as_ref(), ExportFormat::Csv, "summary_report", d)
}

pub async fn summary_xlsx(c: Ctx) -> Result<Response> {
    let user = c.user()?;
    let page = c.read(move |r| pages::summary_page(r, &user)).await?;
    summary_page_table(&page).download(
        c.user()?.as_ref(),
        ExportFormat::Xlsx,
        "summary_report",
        ',',
    )
}

pub async fn summary_pdf(c: Ctx) -> Result<Response> {
    let user = c.user()?;
    let page = c.read(move |r| pages::summary_page(r, &user)).await?;
    let company = company_of(&c).await?;
    let mut doc = twb_pdf::ReportDoc::new("Summary Report");
    doc.heading = Some(company);
    doc.meta_right
        .push(format!("Generated: {}", twb_core::Instant::now()));
    doc.sections.push(twb_pdf::ReportSection::KeyValues(
        twb_pdf::ReportKeyValues {
            title: Some("Hours".into()),
            rows: vec![
                ("Today".into(), page.today_hours.format(2)?),
                ("Last 7 days".into(), page.week_hours.format(2)?),
                ("Last 30 days".into(), page.month_hours.format(2)?),
            ],
            note: None,
        },
    ));
    let rows = page
        .top_projects
        .iter()
        .map(|p| {
            Ok(vec![
                p.project_name.clone(),
                p.hours.format(2)?,
                p.entries.to_string(),
            ])
        })
        .collect::<Result<Vec<_>>>()?;
    doc.sections
        .push(twb_pdf::ReportSection::Table(twb_pdf::ReportTable::simple(
            &["Project", "Total Hours", "Entries"],
            rows,
        )));
    let pdf = twb_pdf::render_report(&doc).map_err(Error::internal)?;
    twb_core::files::download(pdf, "summary_report.pdf")
}

// ---------------------------------------------------------------------------------------------
// Project report
// ---------------------------------------------------------------------------------------------

#[derive(Deserialize)]
pub struct ProjectQuery {
    start_date: Option<String>,
    end_date: Option<String>,
    project_id: Option<String>,
    user_id: Option<String>,
}

fn project_filters(r: &Reader, user: &User, q: &ProjectQuery) -> Result<pages::ProjectFilters> {
    let today = r.today_for(user)?;
    let (start, end) = rules::date_range(q.start_date.as_deref(), q.end_date.as_deref(), today)?;
    Ok(pages::ProjectFilters {
        start,
        end,
        project_id: id_arg(q.project_id.as_deref(), "project_id")?,
        user_id: id_arg(q.user_id.as_deref(), "user_id")?,
    })
}

pub async fn project_report(
    c: Ctx,
    Query(q): Query<ProjectQuery>,
) -> Result<Json<pages::ProjectReport>> {
    let user = c.user()?;
    c.read(move |r| {
        let f = project_filters(r, &user, &q)?;
        pages::project_report(r, &user, &f)
    })
    .await
    .map(Json)
}

fn project_table(report: &pages::ProjectReport) -> Table {
    let mut table = Table::new(
        "Project Report",
        vec![
            Column::new("project", "Project"),
            Column::new("client", "Client"),
            Column::new("total_hours", "Total Hours").decimals(2),
            Column::new("billable_hours", "Billable Hours").decimals(2),
            Column::new("hourly_rate", "Hourly Rate")
                .price()
                .decimals(2),
            Column::new("billable_amount", "Billable Amount")
                .price()
                .decimals(2),
            Column::new("total_costs", "Total Costs").cost().decimals(2),
            Column::new("billable_costs", "Billable Costs")
                .cost()
                .decimals(2),
            Column::new("fees", "Fees").price().decimals(2),
            Column::new("total_value", "Total Value")
                .price()
                .decimals(2),
        ],
    );
    for p in &report.projects_data {
        table.row(vec![
            p.name.clone().into(),
            p.client.clone().into(),
            p.total_hours.into(),
            p.billable_hours.into(),
            p.hourly_rate.into(),
            p.billable_amount.into(),
            p.total_costs.into(),
            p.billable_costs.into(),
            p.fees.into(),
            p.total_value.into(),
        ]);
    }
    table
}

fn project_meta(report: &pages::ProjectReport) -> Vec<String> {
    vec![
        format!("From: {}", report.start_date),
        format!("To: {}", report.end_date),
    ]
}

pub async fn project_csv(c: Ctx, Query(q): Query<ProjectQuery>) -> Result<Response> {
    let user = c.user()?;
    let reader_user = user.clone();
    let report = c
        .read(move |r| {
            let f = project_filters(r, &reader_user, &q)?;
            pages::project_report(r, &reader_user, &f)
        })
        .await?;
    let d = delimiter(&c).await?;
    project_table(&report).download(
        c.user()?.as_ref(),
        ExportFormat::Csv,
        &format!(
            "project_report_{}_to_{}",
            report.start_date, report.end_date
        ),
        d,
    )
}

pub async fn project_xlsx(c: Ctx, Query(q): Query<ProjectQuery>) -> Result<Response> {
    let user = c.user()?;
    let reader_user = user.clone();
    let report = c
        .read(move |r| {
            let f = project_filters(r, &reader_user, &q)?;
            pages::project_report(r, &reader_user, &f)
        })
        .await?;
    project_table(&report).download(
        c.user()?.as_ref(),
        ExportFormat::Xlsx,
        &format!(
            "project_report_{}_to_{}",
            report.start_date, report.end_date
        ),
        ',',
    )
}

pub async fn project_pdf(c: Ctx, Query(q): Query<ProjectQuery>) -> Result<Response> {
    let user = c.user()?;
    let reader_user = user.clone();
    let report = c
        .read(move |r| {
            let f = project_filters(r, &reader_user, &q)?;
            pages::project_report(r, &reader_user, &f)
        })
        .await?;
    let company = company_of(&c).await?;
    let mut rows: Vec<Vec<String>> = Vec::new();
    for p in &report.projects_data {
        let mut row = vec![
            p.name.clone(),
            p.client.clone().unwrap_or_default(),
            p.total_hours.format(2)?,
            p.billable_hours.format(2)?,
        ];
        if user.see_prices() {
            row.push(
                p.hourly_rate
                    .map(|v| v.format(2))
                    .transpose()?
                    .unwrap_or_default(),
            );
            row.push(p.billable_amount.format(2)?);
        }
        if user.see_costs() {
            row.push(p.total_costs.format(2)?);
        }
        if user.see_prices() {
            row.push(p.total_value.format(2)?);
        }
        rows.push(row);
    }
    let used_headers: Vec<&str> = vec![
        "Project",
        "Client",
        "Total Hours",
        "Billable Hours",
        "Hourly Rate",
        "Billable Amount",
        "Total Costs",
        "Total Value",
    ]
    .into_iter()
    .enumerate()
    .filter(|(i, _)| match *i {
        4 | 5 | 7 => user.see_prices(),
        6 => user.see_costs(),
        _ => true,
    })
    .map(|(_, h)| h)
    .collect();
    let pdf = report_pdf(
        "Project Report",
        &company,
        project_meta(&report),
        twb_pdf::ReportTable::simple(&used_headers, rows),
    )?;
    twb_core::files::download(
        pdf,
        &format!(
            "project_report_{}_to_{}.pdf",
            report.start_date, report.end_date
        ),
    )
}

// ---------------------------------------------------------------------------------------------
// User report
// ---------------------------------------------------------------------------------------------

#[derive(Deserialize)]
pub struct UserQuery {
    start_date: Option<String>,
    end_date: Option<String>,
    user_id: Option<String>,
    project_id: Option<String>,
}

fn user_filters(r: &Reader, user: &User, q: &UserQuery) -> Result<pages::UserFilters> {
    let today = r.today_for(user)?;
    let (start, end) = rules::date_range(q.start_date.as_deref(), q.end_date.as_deref(), today)?;
    Ok(pages::UserFilters {
        start,
        end,
        user_id: id_arg(q.user_id.as_deref(), "user_id")?,
        project_id: id_arg(q.project_id.as_deref(), "project_id")?,
    })
}

pub async fn user_report(c: Ctx, Query(q): Query<UserQuery>) -> Result<Json<pages::UserReport>> {
    let user = c.user()?;
    c.read(move |r| {
        let f = user_filters(r, &user, &q)?;
        pages::user_report(r, &user, &f)
    })
    .await
    .map(Json)
}

fn user_table(report: &pages::UserReport) -> Table {
    let mut table = Table::new(
        "User Report",
        vec![
            Column::new("user", "User"),
            Column::new("total_hours", "Total Hours").decimals(2),
            Column::new("regular_hours", "Regular Hours").decimals(2),
            Column::new("overtime_hours", "Overtime Hours").decimals(2),
            Column::new("undertime_hours", "Undertime Hours").decimals(2),
            Column::new("billable_hours", "Billable Hours").decimals(2),
            Column::new("days_with_overtime", "Days with Overtime"),
            Column::new("days_under", "Days Under"),
        ],
    );
    for row in &report.rows {
        table.row(vec![
            row.username.clone().into(),
            row.hours.into(),
            row.regular_hours.into(),
            row.overtime_hours.into(),
            row.undertime_hours.into(),
            row.billable_hours.into(),
            row.days_with_overtime.into(),
            row.days_under.into(),
        ]);
    }
    table
}

pub async fn user_csv(c: Ctx, Query(q): Query<UserQuery>) -> Result<Response> {
    let user = c.user()?;
    let report = c
        .read(move |r| {
            let f = user_filters(r, &user, &q)?;
            pages::user_report(r, &user, &f)
        })
        .await?;
    let d = delimiter(&c).await?;
    user_table(&report).download(
        c.user()?.as_ref(),
        ExportFormat::Csv,
        &format!("user_report_{}_to_{}", report.start_date, report.end_date),
        d,
    )
}

pub async fn user_xlsx(c: Ctx, Query(q): Query<UserQuery>) -> Result<Response> {
    let user = c.user()?;
    let report = c
        .read(move |r| {
            let f = user_filters(r, &user, &q)?;
            pages::user_report(r, &user, &f)
        })
        .await?;
    user_table(&report).download(
        c.user()?.as_ref(),
        ExportFormat::Xlsx,
        &format!("user_report_{}_to_{}", report.start_date, report.end_date),
        ',',
    )
}

pub async fn user_pdf(c: Ctx, Query(q): Query<UserQuery>) -> Result<Response> {
    let user = c.user()?;
    let report = c
        .read(move |r| {
            let f = user_filters(r, &user, &q)?;
            pages::user_report(r, &user, &f)
        })
        .await?;
    let company = company_of(&c).await?;
    let rows = report
        .rows
        .iter()
        .map(|row| {
            Ok(vec![
                row.username.clone(),
                row.hours.format(2)?,
                row.regular_hours.format(2)?,
                row.overtime_hours.format(2)?,
                row.undertime_hours.format(2)?,
                row.billable_hours.format(2)?,
                row.days_with_overtime.to_string(),
                row.days_under.to_string(),
            ])
        })
        .collect::<Result<Vec<_>>>()?;
    let pdf = report_pdf(
        "User Report",
        &company,
        vec![
            format!("From: {}", report.start_date),
            format!("To: {}", report.end_date),
        ],
        twb_pdf::ReportTable::simple(
            &[
                "User",
                "Total Hours",
                "Regular Hours",
                "Overtime Hours",
                "Undertime Hours",
                "Billable Hours",
                "Days with Overtime",
                "Days Under",
            ],
            rows,
        ),
    )?;
    twb_core::files::download(
        pdf,
        &format!(
            "user_report_{}_to_{}.pdf",
            report.start_date, report.end_date
        ),
    )
}

#[derive(Deserialize)]
pub struct ColumnsQuery {
    #[serde(flatten)]
    filters: UserQuery,
    #[serde(default)]
    columns: Vec<String>,
}

/// Old `/reports/user/export/entries/excel`: one row per time entry with chosen columns.
pub async fn user_entries_xlsx(c: Ctx, Query(q): Query<ColumnsQuery>) -> Result<Response> {
    let user = c.user()?;
    let today = today_of(&c).await?;
    let (start, end) = rules::date_range(
        q.filters.start_date.as_deref(),
        q.filters.end_date.as_deref(),
        today,
    )?;
    let user_id = id_arg(q.filters.user_id.as_deref(), "user_id")?;
    let project_id = id_arg(q.filters.project_id.as_deref(), "project_id")?;
    let columns = if q.columns.is_empty() {
        vec![
            "date".to_owned(),
            "user".to_owned(),
            "project".to_owned(),
            "task".to_owned(),
            "duration_hours".to_owned(),
            "notes".to_owned(),
        ]
    } else {
        q.columns.iter().map(|c| c.trim().to_lowercase()).collect()
    };
    let allowed = [
        "date",
        "user",
        "project",
        "client",
        "task",
        "duration_hours",
        "duration_formatted",
        "notes",
        "tags",
        "billable",
        "source",
        "start_time",
        "end_time",
        "created_at",
    ];
    for col in &columns {
        if !allowed.contains(&col.as_str()) {
            return Err(Error::field("columns", format!("Unknown column {col}.")));
        }
    }
    let f = pages::TimeEntriesFilters {
        start,
        end,
        user_id,
        project_id,
        client_id: None,
        task_id: None,
        billed: "all".into(),
        billable: None,
        source: None,
        tags: Vec::new(),
    };
    let (entries, _) = c
        .read(move |r| pages::time_entries_all(r, &user, &f))
        .await?;
    let labels: Vec<(&'static str, &'static str)> = vec![
        ("date", "Date"),
        ("user", "User"),
        ("project", "Project"),
        ("client", "Client"),
        ("task", "Task"),
        ("duration_hours", "Duration (hours)"),
        ("duration_formatted", "Duration (formatted)"),
        ("notes", "Notes"),
        ("tags", "Tags"),
        ("billable", "Billable"),
        ("source", "Source"),
        ("start_time", "Start Time"),
        ("end_time", "End Time"),
        ("created_at", "Created At"),
    ];
    let cols: Vec<Column> = columns
        .iter()
        .filter_map(|key| {
            labels.iter().find(|(k, _)| k == key).map(|(k, label)| {
                if *k == "duration_hours" {
                    Column::new(k, *label).decimals(2)
                } else {
                    Column::new(k, *label)
                }
            })
        })
        .collect();
    let mut table = Table::new("User Entries", cols);
    for e in &entries {
        let mut row = Vec::new();
        for key in &columns {
            let cell: twb_core::table::Cell = match key.as_str() {
                "date" => e.work_date.into(),
                "user" => e.user_name.clone().into(),
                "project" => e.project_name.clone().into(),
                "client" => e.client_name.clone().into(),
                "task" => e.task_name.clone().into(),
                "duration_hours" => e.hours.into(),
                "duration_formatted" => format_clock(e.duration_seconds).into(),
                "notes" => e.notes.clone().into(),
                "tags" => e.tags.clone().into(),
                "billable" => (if e.billable { "Yes" } else { "No" }).into(),
                "source" => e.source.clone().into(),
                "start_time" => e.start_time.into(),
                "end_time" => e.end_time.into(),
                "created_at" => e.created_at.into(),
                _ => twb_core::table::Cell::Empty,
            };
            row.push(cell);
        }
        table.row(row);
    }
    table.download(
        c.user()?.as_ref(),
        ExportFormat::Xlsx,
        &format!("user_entries_{}_to_{}", start, end),
        ',',
    )
}

// ---------------------------------------------------------------------------------------------
// Task report
// ---------------------------------------------------------------------------------------------

#[derive(Deserialize)]
pub struct TaskQuery {
    start_date: Option<String>,
    end_date: Option<String>,
    project_id: Option<String>,
    user_id: Option<String>,
}

fn task_filters(r: &Reader, user: &User, q: &TaskQuery) -> Result<pages::TaskFilters> {
    let today = r.today_for(user)?;
    let (start, end) = rules::date_range(q.start_date.as_deref(), q.end_date.as_deref(), today)?;
    Ok(pages::TaskFilters {
        start,
        end,
        project_id: id_arg(q.project_id.as_deref(), "project_id")?,
        user_id: id_arg(q.user_id.as_deref(), "user_id")?,
    })
}

pub async fn task_report(c: Ctx, Query(q): Query<TaskQuery>) -> Result<Json<pages::TaskReport>> {
    let user = c.user()?;
    c.read(move |r| {
        let f = task_filters(r, &user, &q)?;
        pages::task_report(r, &user, &f)
    })
    .await
    .map(Json)
}

fn task_table(report: &pages::TaskReport) -> Table {
    let mut table = Table::new(
        "Task Report",
        vec![
            Column::new("task", "Task"),
            Column::new("project", "Project"),
            Column::new("status", "Status"),
            Column::new("completed_at", "Completed At"),
            Column::new("hours", "Hours").decimals(2),
        ],
    );
    for row in &report.rows {
        table.row(vec![
            row.task_name.clone().into(),
            row.project_name.clone().into(),
            row.status.replace('_', " ").into(),
            row.completed_at.map(|i| i.to_string()).into(),
            row.hours.into(),
        ]);
    }
    table
}

pub async fn task_xlsx(c: Ctx, Query(q): Query<TaskQuery>) -> Result<Response> {
    let user = c.user()?;
    let report = c
        .read(move |r| {
            let f = task_filters(r, &user, &q)?;
            pages::task_report(r, &user, &f)
        })
        .await?;
    task_table(&report).download(
        c.user()?.as_ref(),
        ExportFormat::Xlsx,
        &format!("task_report_{}_to_{}", report.start_date, report.end_date),
        ',',
    )
}

pub async fn task_csv(c: Ctx, Query(q): Query<TaskQuery>) -> Result<Response> {
    let user = c.user()?;
    let report = c
        .read(move |r| {
            let f = task_filters(r, &user, &q)?;
            pages::task_report(r, &user, &f)
        })
        .await?;
    let d = delimiter(&c).await?;
    task_table(&report).download(
        c.user()?.as_ref(),
        ExportFormat::Csv,
        &format!("task_report_{}_to_{}", report.start_date, report.end_date),
        d,
    )
}

pub async fn task_pdf(c: Ctx, Query(q): Query<TaskQuery>) -> Result<Response> {
    let user = c.user()?;
    let report = c
        .read(move |r| {
            let f = task_filters(r, &user, &q)?;
            pages::task_report(r, &user, &f)
        })
        .await?;
    let company = company_of(&c).await?;
    let rows = report
        .rows
        .iter()
        .map(|row| {
            Ok(vec![
                row.task_name.clone(),
                row.project_name.clone(),
                row.status.replace('_', " "),
                row.completed_at.map(|i| i.to_string()).unwrap_or_default(),
                row.hours.format(2)?,
            ])
        })
        .collect::<Result<Vec<_>>>()?;
    let pdf = report_pdf(
        "Task Report",
        &company,
        vec![
            format!("From: {}", report.start_date),
            format!("To: {}", report.end_date),
        ],
        twb_pdf::ReportTable::simple(
            &["Task", "Project", "Status", "Completed At", "Hours"],
            rows,
        ),
    )?;
    twb_core::files::download(
        pdf,
        &format!(
            "task_report_{}_to_{}.pdf",
            report.start_date, report.end_date
        ),
    )
}

// ---------------------------------------------------------------------------------------------
// Time entries report and the old export form filters
// ---------------------------------------------------------------------------------------------

#[derive(Deserialize)]
pub struct TimeEntriesQuery {
    start_date: Option<String>,
    end_date: Option<String>,
    user_id: Option<String>,
    project_id: Option<String>,
    client_id: Option<String>,
    task_id: Option<String>,
    billed: Option<String>,
    billable: Option<String>,
    source: Option<String>,
    tags: Option<String>,
    page: Option<String>,
    per_page: Option<String>,
}

fn time_entries_filters(
    r: &Reader,
    user: &User,
    q: &TimeEntriesQuery,
) -> Result<pages::TimeEntriesFilters> {
    let today = r.today_for(user)?;
    let (start, end) = rules::date_range(q.start_date.as_deref(), q.end_date.as_deref(), today)?;
    let billable = match q
        .billable
        .as_deref()
        .map(str::trim)
        .filter(|v| !v.is_empty())
    {
        None => None,
        Some("yes") | Some("true") => Some(true),
        Some("no") | Some("false") => Some(false),
        Some(_) => return Err(Error::field("billable", "Choose yes or no.")),
    };
    Ok(pages::TimeEntriesFilters {
        start,
        end,
        user_id: id_arg(q.user_id.as_deref(), "user_id")?,
        project_id: id_arg(q.project_id.as_deref(), "project_id")?,
        client_id: id_arg(q.client_id.as_deref(), "client_id")?,
        task_id: id_arg(q.task_id.as_deref(), "task_id")?,
        billed: q
            .billed
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("all")
            .to_owned(),
        billable,
        source: q.source.clone(),
        tags: q
            .tags
            .as_deref()
            .map(|t| {
                t.split(',')
                    .map(|s| s.trim().to_owned())
                    .filter(|s| !s.is_empty())
                    .collect()
            })
            .unwrap_or_default(),
    })
}

pub async fn time_entries(
    c: Ctx,
    Query(q): Query<TimeEntriesQuery>,
) -> Result<Json<pages::TimeEntriesReport>> {
    let user = c.user()?;
    let page = int_arg(q.page.as_deref(), "page")?.unwrap_or(1).max(1) as u32;
    let per_page = int_arg(q.per_page.as_deref(), "per_page")?
        .unwrap_or(25)
        .clamp(1, 100) as u32;
    c.read(move |r| {
        let f = time_entries_filters(r, &user, &q)?;
        pages::time_entries_page(r, &user, &f, page, per_page)
    })
    .await
    .map(Json)
}

fn time_entries_table(entries: &[pages::TimeEntryRow]) -> Table {
    let mut table = Table::new(
        "Time Entries Report",
        vec![
            Column::new("date", "Date"),
            Column::new("start_time", "Start"),
            Column::new("end_time", "End"),
            Column::new("user", "User"),
            Column::new("project", "Project"),
            Column::new("task", "Task"),
            Column::new("notes", "Notes"),
            Column::new("duration_hours", "Duration (hours)").decimals(2),
            Column::new("billed", "Billed"),
            Column::new("client", "Client"),
            Column::new("tags", "Tags"),
            Column::new("source", "Source"),
            Column::new("billable", "Billable"),
        ],
    );
    for e in entries {
        table.row(vec![
            e.work_date.into(),
            e.start_time.into(),
            e.end_time.into(),
            e.user_name.clone().into(),
            e.project_name.clone().into(),
            e.task_name.clone().into(),
            e.notes.clone().into(),
            e.hours.into(),
            (if e.billed { "Yes" } else { "No" }).into(),
            e.client_name.clone().into(),
            e.tags.clone().into(),
            e.source.clone().into(),
            (if e.billable { "Yes" } else { "No" }).into(),
        ]);
    }
    table
}

pub async fn time_entries_csv(c: Ctx, Query(q): Query<TimeEntriesQuery>) -> Result<Response> {
    let user = c.user()?;
    let (entries, report) = c
        .read(move |r| {
            let f = time_entries_filters(r, &user, &q)?;
            let (entries, _) = pages::time_entries_all(r, &user, &f)?;
            Ok((entries, (f.start, f.end)))
        })
        .await?;
    let d = delimiter(&c).await?;
    time_entries_table(&entries).download(
        c.user()?.as_ref(),
        ExportFormat::Csv,
        &format!("time_entries_report_{}_to_{}", report.0, report.1),
        d,
    )
}

pub async fn time_entries_xlsx(c: Ctx, Query(q): Query<TimeEntriesQuery>) -> Result<Response> {
    let user = c.user()?;
    let (entries, report) = c
        .read(move |r| {
            let f = time_entries_filters(r, &user, &q)?;
            let (entries, _) = pages::time_entries_all(r, &user, &f)?;
            Ok((entries, (f.start, f.end)))
        })
        .await?;
    time_entries_table(&entries).download(
        c.user()?.as_ref(),
        ExportFormat::Xlsx,
        &format!("time_entries_report_{}_to_{}", report.0, report.1),
        ',',
    )
}

pub async fn time_entries_pdf(c: Ctx, Query(q): Query<TimeEntriesQuery>) -> Result<Response> {
    let user = c.user()?;
    let (entries, (start, end)) = c
        .read(move |r| {
            let f = time_entries_filters(r, &user, &q)?;
            let (entries, _) = pages::time_entries_all(r, &user, &f)?;
            Ok((entries, (f.start, f.end)))
        })
        .await?;
    let company = company_of(&c).await?;
    let rows = entries
        .iter()
        .map(|e| {
            Ok(vec![
                e.work_date.to_string(),
                e.user_name.clone(),
                e.project_name.clone().unwrap_or_default(),
                e.task_name.clone().unwrap_or_default(),
                e.hours.format(2)?,
                e.notes.clone().unwrap_or_default(),
                if e.billed { "Yes".into() } else { "No".into() },
                e.client_name.clone().unwrap_or_default(),
            ])
        })
        .collect::<Result<Vec<_>>>()?;
    let pdf = report_pdf(
        "Time Entries Report",
        &company,
        vec![format!("From: {start}"), format!("To: {end}")],
        twb_pdf::ReportTable::simple(
            &[
                "Date",
                "User",
                "Project",
                "Task",
                "Duration (hours)",
                "Notes",
                "Billed",
                "Client",
            ],
            rows,
        ),
    )?;
    twb_core::files::download(pdf, &format!("time_entries_report_{start}_to_{end}.pdf"))
}

// ---------------------------------------------------------------------------------------------
// Unpaid hours report
// ---------------------------------------------------------------------------------------------

#[derive(Deserialize)]
pub struct UnpaidQuery {
    start_date: Option<String>,
    end_date: Option<String>,
    client_id: Option<String>,
}

fn unpaid_filters(r: &Reader, user: &User, q: &UnpaidQuery) -> Result<pages::UnpaidFilters> {
    let today = r.today_for(user)?;
    let (start, end) = rules::date_range(q.start_date.as_deref(), q.end_date.as_deref(), today)?;
    Ok(pages::UnpaidFilters {
        start,
        end,
        client_id: id_arg(q.client_id.as_deref(), "client_id")?,
    })
}

pub async fn unpaid_hours(
    c: Ctx,
    Query(q): Query<UnpaidQuery>,
) -> Result<Json<pages::UnpaidReport>> {
    let user = c.user()?;
    c.read(move |r| {
        let f = unpaid_filters(r, &user, &q)?;
        pages::unpaid_hours_report(r, &user, &f)
    })
    .await
    .map(Json)
}

fn unpaid_table(report: &pages::UnpaidReport) -> Table {
    let mut table = Table::new(
        "Unpaid Hours Report",
        vec![
            Column::new("client", "Client"),
            Column::new("project", "Project"),
            Column::new("total_hours", "Total Hours").decimals(2),
            Column::new("estimated_amount", "Estimated Amount")
                .price()
                .decimals(2),
        ],
    );
    for client in &report.client_data {
        for project in &client.projects {
            table.row(vec![
                client.client_name.clone().into(),
                project.project_name.clone().into(),
                project.hours.into(),
                project.amount.into(),
            ]);
        }
    }
    table
}

pub async fn unpaid_xlsx(c: Ctx, Query(q): Query<UnpaidQuery>) -> Result<Response> {
    let user = c.user()?;
    let reader_user = user.clone();
    let report = c
        .read(move |r| {
            let f = unpaid_filters(r, &reader_user, &q)?;
            pages::unpaid_hours_report(r, &reader_user, &f)
        })
        .await?;
    unpaid_table(&report).download(
        c.user()?.as_ref(),
        ExportFormat::Xlsx,
        &format!(
            "unpaid_hours_report_{}_to_{}",
            report.start_date, report.end_date
        ),
        ',',
    )
}

pub async fn unpaid_csv(c: Ctx, Query(q): Query<UnpaidQuery>) -> Result<Response> {
    let user = c.user()?;
    let reader_user = user.clone();
    let report = c
        .read(move |r| {
            let f = unpaid_filters(r, &reader_user, &q)?;
            pages::unpaid_hours_report(r, &reader_user, &f)
        })
        .await?;
    let d = delimiter(&c).await?;
    unpaid_table(&report).download(
        c.user()?.as_ref(),
        ExportFormat::Csv,
        &format!(
            "unpaid_hours_report_{}_to_{}",
            report.start_date, report.end_date
        ),
        d,
    )
}

pub async fn unpaid_pdf(c: Ctx, Query(q): Query<UnpaidQuery>) -> Result<Response> {
    let user = c.user()?;
    let reader_user = user.clone();
    let report = c
        .read(move |r| {
            let f = unpaid_filters(r, &reader_user, &q)?;
            pages::unpaid_hours_report(r, &reader_user, &f)
        })
        .await?;
    let company = company_of(&c).await?;
    let mut rows = Vec::new();
    for client in &report.client_data {
        for project in &client.projects {
            let mut row = vec![
                client.client_name.clone(),
                project.project_name.clone(),
                project.hours.format(2)?,
            ];
            if user.see_prices() {
                row.push(project.amount.format(2)?);
            }
            rows.push(row);
        }
    }
    let headers: Vec<&str> = if user.see_prices() {
        vec!["Client", "Project", "Total Hours", "Estimated Amount"]
    } else {
        vec!["Client", "Project", "Total Hours"]
    };
    let pdf = report_pdf(
        "Unpaid Hours Report",
        &company,
        vec![
            format!("From: {}", report.start_date),
            format!("To: {}", report.end_date),
        ],
        twb_pdf::ReportTable::simple(&headers, rows),
    )?;
    twb_core::files::download(
        pdf,
        &format!(
            "unpaid_hours_report_{}_to_{}.pdf",
            report.start_date, report.end_date
        ),
    )
}

// ---------------------------------------------------------------------------------------------
// Estimates vs actuals, missing hours, old unbilled
// ---------------------------------------------------------------------------------------------

#[derive(Deserialize)]
pub struct EstimateQuery {
    project_id: Option<String>,
}

fn estimate_project(q: &EstimateQuery) -> Result<Option<i64>> {
    id_arg(q.project_id.as_deref(), "project_id")
}

pub async fn estimates(
    c: Ctx,
    Query(q): Query<EstimateQuery>,
) -> Result<Json<pages::EstimatesReport>> {
    let user = c.user()?;
    let project_id = estimate_project(&q)?;
    c.read(move |r| pages::estimates_vs_actuals(r, &user, project_id))
        .await
        .map(Json)
}

fn estimates_table(report: &pages::EstimatesReport) -> Table {
    let mut table = Table::new(
        "Estimates vs Actuals",
        vec![
            Column::new("project", "Project"),
            Column::new("estimated_hours", "Estimated (h)").decimals(2),
            Column::new("actual_hours", "Actual (h)").decimals(2),
            Column::new("variance_hours", "Variance (h)").decimals(2),
        ],
    );
    for p in &report.projects {
        table.row(vec![
            p.project_name.clone().into(),
            p.estimated_hours.into(),
            p.actual_hours.into(),
            p.variance_hours.into(),
        ]);
    }
    table
}

pub async fn estimates_csv(c: Ctx, Query(q): Query<EstimateQuery>) -> Result<Response> {
    let user = c.user()?;
    let project_id = estimate_project(&q)?;
    let report = c
        .read(move |r| pages::estimates_vs_actuals(r, &user, project_id))
        .await?;
    let d = delimiter(&c).await?;
    estimates_table(&report).download(
        c.user()?.as_ref(),
        ExportFormat::Csv,
        "estimates_vs_actuals",
        d,
    )
}

pub async fn estimates_xlsx(c: Ctx, Query(q): Query<EstimateQuery>) -> Result<Response> {
    let user = c.user()?;
    let project_id = estimate_project(&q)?;
    let report = c
        .read(move |r| pages::estimates_vs_actuals(r, &user, project_id))
        .await?;
    estimates_table(&report).download(
        c.user()?.as_ref(),
        ExportFormat::Xlsx,
        "estimates_vs_actuals",
        ',',
    )
}

pub async fn estimates_pdf(c: Ctx, Query(q): Query<EstimateQuery>) -> Result<Response> {
    let user = c.user()?;
    let project_id = estimate_project(&q)?;
    let report = c
        .read(move |r| pages::estimates_vs_actuals(r, &user, project_id))
        .await?;
    let company = company_of(&c).await?;
    let rows = report
        .projects
        .iter()
        .map(|p| {
            Ok(vec![
                p.project_name.clone(),
                p.estimated_hours
                    .map(|v| v.format(2))
                    .transpose()?
                    .unwrap_or_default(),
                p.actual_hours.format(2)?,
                p.variance_hours
                    .map(|v| v.format(2))
                    .transpose()?
                    .unwrap_or_default(),
            ])
        })
        .collect::<Result<Vec<_>>>()?;
    let pdf = report_pdf(
        "Estimates vs Actuals",
        &company,
        Vec::new(),
        twb_pdf::ReportTable::simple(
            &["Project", "Estimated (h)", "Actual (h)", "Variance (h)"],
            rows,
        ),
    )?;
    twb_core::files::download(pdf, "estimates_vs_actuals.pdf")
}

#[derive(Deserialize)]
pub struct MissingQuery {
    start_date: Option<String>,
    end_date: Option<String>,
    only_missing: Option<String>,
}

pub async fn missing_hours(
    c: Ctx,
    Query(q): Query<MissingQuery>,
) -> Result<Json<pages::MissingHoursReport>> {
    let start_text = q
        .start_date
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| {
            Error::field(
                "start_date",
                "start_date and end_date are required (YYYY-MM-DD)",
            )
        })?;
    let end_text = q
        .end_date
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| {
            Error::field(
                "end_date",
                "start_date and end_date are required (YYYY-MM-DD)",
            )
        })?;
    let start = Date::parse(start_text)
        .map_err(|_| Error::field("start_date", "Enter a date like 2026-03-04."))?;
    let end = Date::parse(end_text)
        .map_err(|_| Error::field("end_date", "Enter a date like 2026-03-04."))?;
    let only = q
        .only_missing
        .as_deref()
        .map(|s| !matches!(s.trim().to_ascii_lowercase().as_str(), "0" | "false" | "no"))
        .unwrap_or(true);
    c.read(move |r| pages::missing_hours(r, start, end, only))
        .await
        .map(Json)
}

#[derive(Deserialize)]
pub struct UnbilledQuery {
    start_date: Option<String>,
    end_date: Option<String>,
    client_id: Option<String>,
    project_id: Option<String>,
}

pub async fn unbilled(
    c: Ctx,
    Query(q): Query<UnbilledQuery>,
) -> Result<Json<pages::UnbilledReport>> {
    let user = c.user()?;
    let start = q
        .start_date
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(Date::parse)
        .transpose()
        .map_err(|_| Error::field("start_date", "Enter a date like 2026-03-04."))?;
    let end = q
        .end_date
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(Date::parse)
        .transpose()
        .map_err(|_| Error::field("end_date", "Enter a date like 2026-03-04."))?;
    let f = store::UninvoicedFilters {
        start,
        end,
        client_id: id_arg(q.client_id.as_deref(), "client_id")?,
        project_id: id_arg(q.project_id.as_deref(), "project_id")?,
    };
    let _ = user;
    c.read(move |r| pages::unbilled_report(r, &f))
        .await
        .map(Json)
}

// ---------------------------------------------------------------------------------------------
// The four reports of the plan (lines 71, 75, 78, 80)
// ---------------------------------------------------------------------------------------------

#[derive(Deserialize)]
pub struct TimeReportQuery {
    start_date: Option<String>,
    end_date: Option<String>,
    client_id: Option<String>,
    project_id: Option<String>,
    task_id: Option<String>,
    user_id: Option<String>,
    group_by: Option<String>,
}

fn time_filters(r: &Reader, user: &User, q: &TimeReportQuery) -> Result<TimeFilters> {
    let today = r.today_for(user)?;
    let (start, end) = rules::date_range(q.start_date.as_deref(), q.end_date.as_deref(), today)?;
    Ok(TimeFilters {
        start,
        end,
        client_id: id_arg(q.client_id.as_deref(), "client_id")?,
        project_id: id_arg(q.project_id.as_deref(), "project_id")?,
        task_id: id_arg(q.task_id.as_deref(), "task_id")?,
        user_id: id_arg(q.user_id.as_deref(), "user_id")?,
        group_by: q
            .group_by
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("project")
            .to_owned(),
    })
}

pub async fn time_report(
    c: Ctx,
    Query(q): Query<TimeReportQuery>,
) -> Result<Json<store::TimeReport>> {
    let user = c.user()?;
    c.read(move |r| {
        let f = time_filters(r, &user, &q)?;
        store::time_report(r, &user, &f)
    })
    .await
    .map(Json)
}

fn time_table(report: &store::TimeReport) -> Table {
    let group_label = match report.group_by.as_str() {
        "client" => "Client",
        "project" => "Project",
        "task" => "Task",
        _ => "Person",
    };
    let mut table = Table::new(
        "Time Report",
        vec![
            Column::new("name", group_label),
            Column::new("currency", "Currency"),
            Column::new("total_hours", "Total Hours").decimals(2),
            Column::new("billable_hours", "Billable Hours").decimals(2),
            Column::new("non_billable_hours", "Non-billable Hours").decimals(2),
            Column::new("billable_amount", "Billable Amount")
                .price()
                .decimals(2),
        ],
    );
    for row in &report.rows {
        table.row(vec![
            row.name.clone().into(),
            row.currency.clone().into(),
            row.total_hours.into(),
            row.billable_hours.into(),
            row.non_billable_hours.into(),
            row.billable_amount.into(),
        ]);
    }
    table
}

fn time_meta(report: &store::TimeReport) -> Vec<String> {
    vec![
        format!("From: {}", report.start_date),
        format!("To: {}", report.end_date),
    ]
}

pub async fn time_csv(c: Ctx, Query(q): Query<TimeReportQuery>) -> Result<Response> {
    let user = c.user()?;
    let reader_user = user.clone();
    let report = c
        .read(move |r| {
            let f = time_filters(r, &reader_user, &q)?;
            store::time_report(r, &reader_user, &f)
        })
        .await?;
    let d = delimiter(&c).await?;
    time_table(&report).download(
        c.user()?.as_ref(),
        ExportFormat::Csv,
        &format!("time_report_{}_to_{}", report.start_date, report.end_date),
        d,
    )
}

pub async fn time_xlsx(c: Ctx, Query(q): Query<TimeReportQuery>) -> Result<Response> {
    let user = c.user()?;
    let reader_user = user.clone();
    let report = c
        .read(move |r| {
            let f = time_filters(r, &reader_user, &q)?;
            store::time_report(r, &reader_user, &f)
        })
        .await?;
    time_table(&report).download(
        c.user()?.as_ref(),
        ExportFormat::Xlsx,
        &format!("time_report_{}_to_{}", report.start_date, report.end_date),
        ',',
    )
}

pub async fn time_pdf(c: Ctx, Query(q): Query<TimeReportQuery>) -> Result<Response> {
    let user = c.user()?;
    let reader_user = user.clone();
    let report = c
        .read(move |r| {
            let f = time_filters(r, &reader_user, &q)?;
            store::time_report(r, &reader_user, &f)
        })
        .await?;
    let company = company_of(&c).await?;
    let headers: Vec<&str> = if user.see_prices() {
        vec![
            "Group",
            "Currency",
            "Total Hours",
            "Billable Hours",
            "Billable Amount",
        ]
    } else {
        vec!["Group", "Currency", "Total Hours", "Billable Hours"]
    };
    let rows = report
        .rows
        .iter()
        .map(|row| {
            let mut cells = vec![
                row.name.clone(),
                row.currency.clone(),
                row.total_hours.format(2)?,
                row.billable_hours.format(2)?,
            ];
            if user.see_prices() {
                cells.push(row.billable_amount.format(2)?);
            }
            Ok(cells)
        })
        .collect::<Result<Vec<_>>>()?;
    let pdf = report_pdf(
        "Time Report",
        &company,
        time_meta(&report),
        twb_pdf::ReportTable::simple(&headers, rows),
    )?;
    twb_core::files::download(
        pdf,
        &format!(
            "time_report_{}_to_{}.pdf",
            report.start_date, report.end_date
        ),
    )
}

#[derive(Deserialize)]
pub struct UninvoicedQuery {
    start_date: Option<String>,
    end_date: Option<String>,
    client_id: Option<String>,
    project_id: Option<String>,
}

fn uninvoiced_filters(
    r: &Reader,
    user: &User,
    q: &UninvoicedQuery,
) -> Result<store::UninvoicedFilters> {
    let today = r.today_for(user)?;
    let (start, end) = rules::date_range(q.start_date.as_deref(), q.end_date.as_deref(), today)?;
    Ok(store::UninvoicedFilters {
        start: Some(start),
        end: Some(end),
        client_id: id_arg(q.client_id.as_deref(), "client_id")?,
        project_id: id_arg(q.project_id.as_deref(), "project_id")?,
    })
}

pub async fn uninvoiced(
    c: Ctx,
    Query(q): Query<UninvoicedQuery>,
) -> Result<Json<store::UninvoicedReport>> {
    let user = c.user()?;
    c.read(move |r| {
        let f = uninvoiced_filters(r, &user, &q)?;
        store::uninvoiced(r, &f)
    })
    .await
    .map(Json)
}

fn uninvoiced_table(report: &store::UninvoicedReport) -> Table {
    let mut table = Table::new(
        "Uninvoiced Report",
        vec![
            Column::new("client", "Client"),
            Column::new("project", "Project"),
            Column::new("entry_count", "Entries"),
            Column::new("hours", "Hours").decimals(2),
            Column::new("hourly_rate", "Hourly Rate")
                .price()
                .decimals(2),
            Column::new("amount", "Amount").price().decimals(2),
        ],
    );
    for p in &report.projects {
        table.row(vec![
            p.client_name.clone().into(),
            p.project_name.clone().into(),
            p.entry_count.into(),
            p.hours.into(),
            p.hourly_rate.into(),
            p.amount.into(),
        ]);
    }
    table
}

fn uninvoiced_meta(report: &store::UninvoicedReport) -> Vec<String> {
    let mut meta = Vec::new();
    if let Some(s) = report.start_date {
        meta.push(format!("From: {s}"));
    }
    if let Some(e) = report.end_date {
        meta.push(format!("To: {e}"));
    }
    meta
}

pub async fn uninvoiced_csv(c: Ctx, Query(q): Query<UninvoicedQuery>) -> Result<Response> {
    let user = c.user()?;
    let reader_user = user.clone();
    let report = c
        .read(move |r| {
            let f = uninvoiced_filters(r, &reader_user, &q)?;
            store::uninvoiced(r, &f)
        })
        .await?;
    let d = delimiter(&c).await?;
    uninvoiced_table(&report).download(
        c.user()?.as_ref(),
        ExportFormat::Csv,
        &format!(
            "uninvoiced_{}",
            report.end_date.map(|d| d.to_string()).unwrap_or_default()
        ),
        d,
    )
}

pub async fn uninvoiced_xlsx(c: Ctx, Query(q): Query<UninvoicedQuery>) -> Result<Response> {
    let user = c.user()?;
    let reader_user = user.clone();
    let report = c
        .read(move |r| {
            let f = uninvoiced_filters(r, &reader_user, &q)?;
            store::uninvoiced(r, &f)
        })
        .await?;
    uninvoiced_table(&report).download(
        c.user()?.as_ref(),
        ExportFormat::Xlsx,
        &format!(
            "uninvoiced_{}",
            report.end_date.map(|d| d.to_string()).unwrap_or_default()
        ),
        ',',
    )
}

pub async fn uninvoiced_pdf(c: Ctx, Query(q): Query<UninvoicedQuery>) -> Result<Response> {
    let user = c.user()?;
    let reader_user = user.clone();
    let report = c
        .read(move |r| {
            let f = uninvoiced_filters(r, &reader_user, &q)?;
            store::uninvoiced(r, &f)
        })
        .await?;
    let company = company_of(&c).await?;
    let headers: Vec<&str> = if user.see_prices() {
        vec![
            "Client",
            "Project",
            "Entries",
            "Hours",
            "Hourly Rate",
            "Amount",
        ]
    } else {
        vec!["Client", "Project", "Entries", "Hours"]
    };
    let rows = report
        .projects
        .iter()
        .map(|p| {
            let mut cells = vec![
                p.client_name.clone().unwrap_or_default(),
                p.project_name.clone(),
                p.entry_count.to_string(),
                p.hours.format(2)?,
            ];
            if user.see_prices() {
                cells.push(p.hourly_rate.format(2)?);
                cells.push(p.amount.format(2)?);
            }
            Ok(cells)
        })
        .collect::<Result<Vec<_>>>()?;
    let pdf = report_pdf(
        "Uninvoiced Report",
        &company,
        uninvoiced_meta(&report),
        twb_pdf::ReportTable::simple(&headers, rows),
    )?;
    twb_core::files::download(
        pdf,
        &format!(
            "uninvoiced_{}.pdf",
            report.end_date.map(|d| d.to_string()).unwrap_or_default()
        ),
    )
}

#[derive(Deserialize)]
pub struct ReceivablesQuery {
    as_of: Option<String>,
    client_id: Option<String>,
    currency: Option<String>,
}

fn receivables_filters(
    r: &Reader,
    user: &User,
    q: &ReceivablesQuery,
) -> Result<store::ReceivablesFilters> {
    let today = r.today_for(user)?;
    let as_of = rules::date_arg(q.as_of.as_deref(), "as_of", today)?;
    Ok(store::ReceivablesFilters {
        as_of,
        client_id: id_arg(q.client_id.as_deref(), "client_id")?,
        currency: q.currency.clone(),
    })
}

pub async fn receivables(
    c: Ctx,
    Query(q): Query<ReceivablesQuery>,
) -> Result<Json<store::ReceivablesReport>> {
    let user = c.user()?;
    c.read(move |r| {
        let f = receivables_filters(r, &user, &q)?;
        store::receivables(r, &f)
    })
    .await
    .map(Json)
}

fn receivables_table(report: &store::ReceivablesReport) -> Table {
    let mut table = Table::new(
        "Receivables Aging",
        vec![
            Column::new("client", "Client"),
            Column::new("currency", "Currency"),
            Column::new("not_due_amount", "Not due").price().decimals(2),
            Column::new("days_1_30_amount", "1-30 days")
                .price()
                .decimals(2),
            Column::new("days_31_60_amount", "31-60 days")
                .price()
                .decimals(2),
            Column::new("days_61_90_amount", "61-90 days")
                .price()
                .decimals(2),
            Column::new("over_90_amount", "Over 90 days")
                .price()
                .decimals(2),
            Column::new("total_open_amount", "Total open")
                .price()
                .decimals(2),
            Column::new("invoice_count", "Bills"),
        ],
    );
    for row in &report.rows {
        table.row(vec![
            row.client_name.clone().into(),
            row.currency.clone().into(),
            row.not_due_amount.into(),
            row.days_1_30_amount.into(),
            row.days_31_60_amount.into(),
            row.days_61_90_amount.into(),
            row.over_90_amount.into(),
            row.total_open_amount.into(),
            row.invoice_count.into(),
        ]);
    }
    table
}

pub async fn receivables_csv(c: Ctx, Query(q): Query<ReceivablesQuery>) -> Result<Response> {
    let user = c.user()?;
    let reader_user = user.clone();
    let report = c
        .read(move |r| {
            let f = receivables_filters(r, &reader_user, &q)?;
            store::receivables(r, &f)
        })
        .await?;
    let d = delimiter(&c).await?;
    receivables_table(&report).download(
        c.user()?.as_ref(),
        ExportFormat::Csv,
        &format!("receivables_aging_{}", report.as_of),
        d,
    )
}

pub async fn receivables_xlsx(c: Ctx, Query(q): Query<ReceivablesQuery>) -> Result<Response> {
    let user = c.user()?;
    let reader_user = user.clone();
    let report = c
        .read(move |r| {
            let f = receivables_filters(r, &reader_user, &q)?;
            store::receivables(r, &f)
        })
        .await?;
    receivables_table(&report).download(
        c.user()?.as_ref(),
        ExportFormat::Xlsx,
        &format!("receivables_aging_{}", report.as_of),
        ',',
    )
}

pub async fn receivables_pdf(c: Ctx, Query(q): Query<ReceivablesQuery>) -> Result<Response> {
    let user = c.user()?;
    let reader_user = user.clone();
    let report = c
        .read(move |r| {
            let f = receivables_filters(r, &reader_user, &q)?;
            store::receivables(r, &f)
        })
        .await?;
    let company = company_of(&c).await?;
    let headers: Vec<&str> = if user.see_prices() {
        vec![
            "Client",
            "Currency",
            "Not due",
            "1-30 days",
            "31-60 days",
            "61-90 days",
            "Over 90 days",
            "Total open",
        ]
    } else {
        vec!["Client", "Currency"]
    };
    let rows = report
        .rows
        .iter()
        .map(|row| {
            let mut cells = vec![row.client_name.clone(), row.currency.clone()];
            if user.see_prices() {
                cells.push(row.not_due_amount.format(2)?);
                cells.push(row.days_1_30_amount.format(2)?);
                cells.push(row.days_31_60_amount.format(2)?);
                cells.push(row.days_61_90_amount.format(2)?);
                cells.push(row.over_90_amount.format(2)?);
                cells.push(row.total_open_amount.format(2)?);
            }
            Ok(cells)
        })
        .collect::<Result<Vec<_>>>()?;
    let pdf = report_pdf(
        "Receivables Aging",
        &company,
        vec![format!("As of: {}", report.as_of)],
        twb_pdf::ReportTable::simple(&headers, rows),
    )?;
    twb_core::files::download(pdf, &format!("receivables_aging_{}.pdf", report.as_of))
}

#[derive(Deserialize)]
pub struct ProfitQuery {
    start_date: Option<String>,
    end_date: Option<String>,
}

fn profit_filters(r: &Reader, user: &User, q: &ProfitQuery) -> Result<store::ProfitFilters> {
    let today = r.today_for(user)?;
    let (start, end) = rules::date_range(q.start_date.as_deref(), q.end_date.as_deref(), today)?;
    Ok(store::ProfitFilters { start, end })
}

pub async fn profit(c: Ctx, Query(q): Query<ProfitQuery>) -> Result<Json<store::ProfitReport>> {
    let user = c.user()?;
    c.read(move |r| {
        let f = profit_filters(r, &user, &q)?;
        store::profitability(r, &f)
    })
    .await
    .map(Json)
}

fn profit_table(report: &store::ProfitReport) -> Table {
    let mut table = Table::new(
        "Profit Report",
        vec![
            Column::new("project", "Project"),
            Column::new("work_value", "Value of Work")
                .price()
                .decimals(2),
            Column::new("revenue", "Payments Received")
                .price()
                .decimals(2),
            Column::new("labor_cost", "Cost of People")
                .cost()
                .decimals(2),
            Column::new("expenses", "Expenses").cost().decimals(2),
            Column::new("project_costs", "Other Costs")
                .cost()
                .decimals(2),
            Column::new("total_cost", "Total Cost").cost().decimals(2),
            Column::new("margin", "Profit").cost().decimals(2),
            Column::new("margin_percent", "Profit %").cost().decimals(2),
        ],
    );
    for row in &report.rows {
        table.row(vec![
            row.project_name.clone().into(),
            row.work_value.into(),
            if row.revenue_mixed_currencies {
                twb_core::table::Cell::Text("Mixed currencies".into())
            } else {
                row.revenue.into()
            },
            row.labor_cost.into(),
            if row.expenses_mixed_currencies {
                twb_core::table::Cell::Text("Mixed currencies".into())
            } else {
                row.expenses.into()
            },
            if row.project_costs_mixed_currencies {
                twb_core::table::Cell::Text("Mixed currencies".into())
            } else {
                row.project_costs.into()
            },
            row.total_cost.into(),
            row.margin.into(),
            row.margin_percent.into(),
        ]);
    }
    table
}

pub async fn profit_csv(c: Ctx, Query(q): Query<ProfitQuery>) -> Result<Response> {
    let user = c.user()?;
    let reader_user = user.clone();
    let report = c
        .read(move |r| {
            let f = profit_filters(r, &reader_user, &q)?;
            store::profitability(r, &f)
        })
        .await?;
    let d = delimiter(&c).await?;
    profit_table(&report).download(
        c.user()?.as_ref(),
        ExportFormat::Csv,
        &format!("profit_report_{}_to_{}", report.start_date, report.end_date),
        d,
    )
}

pub async fn profit_xlsx(c: Ctx, Query(q): Query<ProfitQuery>) -> Result<Response> {
    let user = c.user()?;
    let reader_user = user.clone();
    let report = c
        .read(move |r| {
            let f = profit_filters(r, &reader_user, &q)?;
            store::profitability(r, &f)
        })
        .await?;
    profit_table(&report).download(
        c.user()?.as_ref(),
        ExportFormat::Xlsx,
        &format!("profit_report_{}_to_{}", report.start_date, report.end_date),
        ',',
    )
}

fn profit_table_for_pdf(report: &store::ProfitReport, user: &User) -> Result<twb_pdf::ReportTable> {
    let show_money = user.see_prices();
    let show_cost = user.see_costs();
    let headers: Vec<&str> = if show_money && show_cost {
        vec![
            "Project",
            "Value of Work",
            "Payments Received",
            "Cost of People",
            "Expenses",
            "Other Costs",
            "Profit",
            "Profit %",
        ]
    } else if show_money {
        vec!["Project", "Value of Work", "Payments Received"]
    } else if show_cost {
        vec![
            "Project",
            "Cost of People",
            "Expenses",
            "Other Costs",
            "Profit",
            "Profit %",
        ]
    } else {
        vec!["Project"]
    };
    let rows = report
        .rows
        .iter()
        .map(|row| {
            let mut cells = vec![row.project_name.clone()];
            if show_money {
                cells.push(row.work_value.format(2)?);
                cells.push(if row.revenue_mixed_currencies {
                    "Mixed currencies".into()
                } else {
                    row.revenue.format(2)?
                });
            }
            if show_cost {
                cells.push(row.labor_cost.format(2)?);
                cells.push(if row.expenses_mixed_currencies {
                    "Mixed currencies".into()
                } else {
                    row.expenses.format(2)?
                });
                cells.push(if row.project_costs_mixed_currencies {
                    "Mixed currencies".into()
                } else {
                    row.project_costs.format(2)?
                });
                cells.push(match row.margin {
                    Some(v) => v.format(2)?,
                    None => "Mixed currencies".into(),
                });
                cells.push(match row.margin_percent {
                    Some(v) => format!("{}%", v.format(1)?),
                    None => "—".into(),
                });
            }
            Ok(cells)
        })
        .collect::<Result<Vec<_>>>()?;
    Ok(twb_pdf::ReportTable::simple(&headers, rows))
}

pub async fn profit_pdf(c: Ctx, Query(q): Query<ProfitQuery>) -> Result<Response> {
    let user = c.user()?;
    let reader_user = user.clone();
    let report = c
        .read(move |r| {
            let f = profit_filters(r, &reader_user, &q)?;
            store::profitability(r, &f)
        })
        .await?;
    let company = company_of(&c).await?;
    let table = profit_table_for_pdf(&report, &user)?;
    let pdf = report_pdf(
        "Profit Report",
        &company,
        vec![
            format!("From: {}", report.start_date),
            format!("To: {}", report.end_date),
        ],
        table,
    )?;
    twb_core::files::download(
        pdf,
        &format!(
            "profit_report_{}_to_{}.pdf",
            report.start_date, report.end_date
        ),
    )
}

// ---------------------------------------------------------------------------------------------
// Analytics doors
// ---------------------------------------------------------------------------------------------

#[derive(Deserialize)]
pub struct DaysQuery {
    days: Option<String>,
    weeks: Option<String>,
    period: Option<String>,
    user_id: Option<String>,
    date: Option<String>,
}

fn analytics_days(q: &DaysQuery) -> Result<i64> {
    // A year at most: more points would only take memory and time.
    Ok(days(q.days.as_deref(), 30)?.clamp(1, 365))
}

pub async fn hours_by_day(
    c: Ctx,
    Query(q): Query<DaysQuery>,
) -> Result<Json<analytics::ChartData>> {
    let user = c.user()?;
    let days = analytics_days(&q)?;
    c.read(move |r| analytics::hours_by_day(r, &user, days))
        .await
        .map(Json)
}

pub async fn hours_by_hour(
    c: Ctx,
    Query(q): Query<DaysQuery>,
) -> Result<Json<analytics::ChartData>> {
    let user = c.user()?;
    let days = analytics_days(&q)?;
    c.read(move |r| analytics::hours_by_hour(r, &user, days))
        .await
        .map(Json)
}

pub async fn hours_by_project(
    c: Ctx,
    Query(q): Query<DaysQuery>,
) -> Result<Json<analytics::ChartData>> {
    let user = c.user()?;
    let days = analytics_days(&q)?;
    c.read(move |r| analytics::hours_by_project(r, &user, days))
        .await
        .map(Json)
}

pub async fn hours_by_user(
    c: Ctx,
    Query(q): Query<DaysQuery>,
) -> Result<Json<analytics::ChartData>> {
    let user = c.user()?;
    if !user.is_admin {
        return Err(Error::forbidden());
    }
    let days = analytics_days(&q)?;
    c.read(move |r| analytics::hours_by_user(r, days))
        .await
        .map(Json)
}

pub async fn billable_vs_nonbillable(
    c: Ctx,
    Query(q): Query<DaysQuery>,
) -> Result<Json<analytics::ChartData>> {
    let user = c.user()?;
    let days = analytics_days(&q)?;
    c.read(move |r| analytics::billable_vs_nonbillable(r, &user, days))
        .await
        .map(Json)
}

pub async fn weekly_trends(
    c: Ctx,
    Query(q): Query<DaysQuery>,
) -> Result<Json<analytics::ChartData>> {
    let user = c.user()?;
    let weeks = days(q.weeks.as_deref(), 12)?.clamp(1, 52);
    c.read(move |r| analytics::weekly_trends(r, &user, weeks))
        .await
        .map(Json)
}

pub async fn project_efficiency(
    c: Ctx,
    Query(q): Query<DaysQuery>,
) -> Result<Json<analytics::EfficiencyData>> {
    let user = c.user()?;
    let days = analytics_days(&q)?;
    c.read(move |r| analytics::project_efficiency(r, &user, days))
        .await
        .map(Json)
}

pub async fn today_by_task(
    c: Ctx,
    Query(q): Query<DaysQuery>,
) -> Result<Json<analytics::TodayByTask>> {
    let user = c.user()?;
    let today = today_of(&c).await?;
    let date = match q.date.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        Some(text) => {
            Date::parse(text).map_err(|_| Error::field("date", "Enter a date like 2026-03-04."))?
        }
        None => today,
    };
    let user_id = id_arg(q.user_id.as_deref(), "user_id")?;
    c.read(move |r| analytics::today_by_task(r, &user, date, user_id))
        .await
        .map(Json)
}

pub async fn summary_with_comparison(
    c: Ctx,
    Query(q): Query<DaysQuery>,
) -> Result<Json<analytics::SummaryWithComparison>> {
    let user = c.user()?;
    let days = analytics_days(&q)?;
    c.read(move |r| analytics::summary_with_comparison(r, &user, days))
        .await
        .map(Json)
}

pub async fn task_completion(
    c: Ctx,
    Query(q): Query<DaysQuery>,
) -> Result<Json<analytics::TaskCompletion>> {
    let user = c.user()?;
    let days = analytics_days(&q)?;
    c.read(move |r| analytics::task_completion(r, &user, days))
        .await
        .map(Json)
}

pub async fn revenue_metrics(
    c: Ctx,
    Query(q): Query<DaysQuery>,
) -> Result<Json<analytics::RevenueMetrics>> {
    let user = c.user()?;
    let days = analytics_days(&q)?;
    c.read(move |r| analytics::revenue_metrics(r, &user, days))
        .await
        .map(Json)
}

pub async fn insights(
    c: Ctx,
    Query(q): Query<DaysQuery>,
) -> Result<Json<analytics::InsightsReply>> {
    let user = c.user()?;
    let days = analytics_days(&q)?;
    c.read(move |r| analytics::insights(r, &user, days))
        .await
        .map(Json)
}

pub async fn profitability(
    c: Ctx,
    Query(q): Query<DaysQuery>,
) -> Result<Json<analytics::ProfitabilityReply>> {
    let user = c.user()?;
    if !user.is_admin {
        return Err(Error::forbidden());
    }
    let days = analytics_days(&q)?;
    c.read(move |r| analytics::profitability(r, days))
        .await
        .map(Json)
}

pub async fn productivity_stats(
    c: Ctx,
    Query(q): Query<DaysQuery>,
) -> Result<Json<analytics::ProductivityStats>> {
    let user = c.user()?;
    let period = match int_arg(q.period.as_deref(), "period")? {
        Some(v) => v.clamp(1, 90),
        None => 30,
    };
    c.read(move |r| analytics::productivity_stats(r, &user, period))
        .await
        .map(Json)
}

pub async fn stats(c: Ctx) -> Result<Json<analytics::StatsReply>> {
    let user = c.user()?;
    c.read(move |r| analytics::stats(r, &user)).await.map(Json)
}

pub async fn week_comparison(c: Ctx) -> Result<Json<analytics::WeekComparison>> {
    let user = c.user()?;
    c.read(move |r| analytics::week_comparison(r, &user))
        .await
        .map(Json)
}

// ---------------------------------------------------------------------------------------------
// Saved views and share links
// ---------------------------------------------------------------------------------------------

#[derive(Deserialize)]
pub struct ViewQuery {
    report: Option<String>,
}

pub async fn saved_views_list(c: Ctx, Query(q): Query<ViewQuery>) -> Result<Json<Value>> {
    let user = c.user()?;
    let report = q.report;
    let views = c
        .read(move |r| pages::list_views(r, &user, report.as_deref()))
        .await?;
    Ok(Json(json!({ "views": views })))
}

pub async fn saved_view_save(
    c: Ctx,
    Json(input): Json<pages::SavedViewInput>,
) -> Result<(StatusCode, Json<Value>)> {
    let user = c.user()?;
    let view = c
        .write(move |tx| pages::save_view(tx, &user, &input))
        .await?;
    Ok((StatusCode::CREATED, Json(json!({ "view": view }))))
}

pub async fn saved_view_delete(c: Ctx, Path(id): Path<i64>) -> Result<Json<Value>> {
    let user = c.user()?;
    c.write(move |tx| pages::delete_view(tx, &user, id)).await?;
    Ok(Json(json!({ "success": true })))
}

#[derive(Deserialize)]
pub struct ShareInput {
    expiry: Option<String>,
    password: Option<String>,
}

pub async fn share_create(
    c: Ctx,
    Path(view_id): Path<i64>,
    Json(input): Json<ShareInput>,
) -> Result<(StatusCode, Json<Value>)> {
    let user = c.user()?;
    let base = c
        .read(|r| Ok(r.setting::<String>("app_base_url").unwrap_or_default()))
        .await?;
    let link = c
        .write(move |tx| {
            pages::create_share_link(
                tx,
                &user,
                view_id,
                input.expiry.as_deref(),
                input.password.as_deref(),
                Some(&base),
            )
        })
        .await?;
    let url = link.url.clone();
    Ok((
        StatusCode::CREATED,
        Json(json!({
            "message": "Share link created successfully",
            "link": link,
            "url": url,
        })),
    ))
}

pub async fn share_revoke(
    c: Ctx,
    Path((view_id, token)): Path<(i64, String)>,
) -> Result<Json<Value>> {
    let user = c.user()?;
    c.write(move |tx| pages::revoke_share_link(tx, &user, view_id, &token))
        .await?;
    Ok(Json(
        json!({ "message": "Share link revoked successfully" }),
    ))
}

/// Old `/csp-report`: browsers post Content-Security-Policy violations without a session.
/// One address may send 60 a minute.
pub async fn csp_report(c: Ctx, Json(payload): Json<Value>) -> Result<StatusCode> {
    let ip = c.ip;
    c.read(move |r| twb_core::auth::check_csp_limit(r, ip))
        .await?;
    c.write(move |tx| twb_core::auth::record_csp_report(tx, ip))
        .await?;
    let report = payload.get("csp-report").unwrap_or(&payload);
    if let Some(map) = report.as_object() {
        let part = |key: &str| map.get(key).and_then(|v| v.as_str()).unwrap_or("?");
        tracing::warn!(
            "CSP violation: directive={} blocked={} document={}",
            part("violated-directive"),
            part("blocked-uri"),
            part("document-uri")
        );
    }
    Ok(StatusCode::NO_CONTENT)
}

// ---------------------------------------------------------------------------------------------
// Small helpers
// ---------------------------------------------------------------------------------------------

fn format_clock(seconds: i64) -> String {
    let s = seconds.max(0);
    format!("{:02}:{:02}:{:02}", s / 3600, (s % 3600) / 60, s % 60)
}

fn report_pdf(
    title: &str,
    company: &str,
    meta: Vec<String>,
    table: twb_pdf::ReportTable,
) -> Result<Vec<u8>> {
    let mut doc = twb_pdf::ReportDoc::new(title);
    doc.heading = Some(company.to_owned());
    doc.meta_left = meta;
    doc.meta_right
        .push(format!("Generated: {}", twb_core::Instant::now()));
    doc.sections.push(twb_pdf::ReportSection::Table(table));
    twb_pdf::render_report(&doc).map_err(Error::internal)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;
    use twb_core::Dec4;

    fn user_with(permissions: &[&str]) -> User {
        User {
            id: 1,
            username: "tester".to_owned(),
            full_name: None,
            email: None,
            role: "user".to_owned(),
            is_admin: false,
            is_super_admin: false,
            roles: Vec::new(),
            permissions: permissions
                .iter()
                .map(|p| (*p).to_owned())
                .collect::<BTreeSet<_>>(),
            hidden_modules_by_role: Vec::new(),
            client_id: None,
            client_portal_enabled: false,
            portal_only: false,
            timezone: None,
            week_start_day: 1,
            language: None,
            theme: None,
        }
    }

    fn sample_report() -> store::ProfitReport {
        let z = Dec4::ZERO;
        store::ProfitReport {
            rows: vec![store::ProfitRow {
                project_id: Some(1),
                project_name: "Site".to_owned(),
                revenue: Dec4::parse("100").unwrap(),
                revenue_currency: Some("EUR".to_owned()),
                revenue_mixed_currencies: false,
                work_value: Dec4::parse("120").unwrap(),
                labor_cost: Dec4::parse("40").unwrap(),
                expenses: z,
                expenses_currency: Some("EUR".to_owned()),
                expenses_mixed_currencies: false,
                project_costs: z,
                project_costs_currency: Some("EUR".to_owned()),
                project_costs_mixed_currencies: false,
                total_cost: Some(Dec4::parse("40").unwrap()),
                margin: Some(Dec4::parse("80").unwrap()),
                margin_currency: Some("EUR".to_owned()),
                margin_percent: Some(Dec4::parse("66.7").unwrap()),
                mixed_currencies: false,
                unknown_cost_hours: z,
            }],
            totals: store::ProfitTotals {
                work_value: None,
                revenue: None,
                labor_cost: None,
                expenses: None,
                project_costs: None,
                total_cost: None,
                margin: None,
                margin_percent: None,
                unknown_cost_hours: z,
                work_value_currency: None,
                revenue_currency: None,
                labor_cost_currency: None,
                expenses_currency: None,
                project_costs_currency: None,
                margin_currency: None,
            },
            unknown_cost_hours: z,
            mixed_currency: false,
            currencies: Vec::new(),
            default_currency: "EUR".to_owned(),
            start_date: Date::parse("2026-03-01").unwrap(),
            end_date: Date::parse("2026-03-04").unwrap(),
        }
    }

    #[test]
    fn profit_pdf_cost_headers_match_the_cells() {
        let report = sample_report();
        let cost_only = user_with(&["view_all_reports", "see_costs"]);
        let table = profit_table_for_pdf(&report, &cost_only).unwrap();
        let headers: Vec<&str> = table.columns.iter().map(|c| c.header.as_str()).collect();
        assert_eq!(headers.len(), 6);
        assert_eq!(table.rows[0].cells.len(), 6);
        assert_eq!(headers[0], "Project");
        assert!(headers.contains(&"Cost of People"));
        assert!(headers.contains(&"Profit"));
        assert!(!headers.contains(&"Value of Work"));
        let none = user_with(&["view_all_reports"]);
        let table = profit_table_for_pdf(&report, &none).unwrap();
        assert_eq!(table.columns.len(), 1);
        assert_eq!(table.rows[0].cells.len(), 1);
    }
}
