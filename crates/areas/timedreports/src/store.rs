//! Reading and writing `report_email_schedules`, as the old `app/services/scheduled_report_service.py`
//! and `app/routes/scheduled_reports.py`. Saved views are read through the public functions of
//! `twb_ownreports`; this area has no SQL on their table.

use std::collections::btree_map::Entry;
use std::collections::{BTreeMap, BTreeSet};

use serde::Serialize;
use serde_json::{Map, Value, json};
use ts_rs::TS;
use twb_core::axum::http::StatusCode;
use twb_core::rusqlite::{OptionalExtension, Row, params};
use twb_core::{App, Change, Error, Instant, Mail, Reader, Result, Tx, User};

use crate::emails;
use crate::report_data;
use crate::rules;

/// One scheduled report (`report_email_schedules`), with the name of its saved view.
#[derive(Debug, Clone, Serialize, TS)]
pub struct Schedule {
    pub id: i64,
    pub saved_view_id: i64,
    pub saved_view_name: Option<String>,
    pub recipients: String,
    pub cadence: String,
    pub cron: Option<String>,
    pub timezone: Option<String>,
    pub next_run_at: Option<Instant>,
    pub last_run_at: Option<Instant>,
    pub active: bool,
    pub split_by_salesman: bool,
    pub salesman_field_name: Option<String>,
    pub email_distribution_mode: Option<String>,
    pub recipient_email_template: Option<String>,
    pub use_last_month_dates: bool,
    pub created_by: i64,
    pub created_at: Instant,
    pub updated_at: Instant,
}

const COLUMNS: &str = "s.id, s.saved_view_id, s.recipients, s.cadence, s.cron, s.timezone,
    s.next_run_at, s.last_run_at, s.active, s.split_by_salesman, s.salesman_field_name,
    s.email_distribution_mode, s.recipient_email_template, s.use_last_month_dates, s.created_by,
    s.created_at, s.updated_at";

fn from_row(x: &Row) -> twb_core::rusqlite::Result<Schedule> {
    Ok(Schedule {
        id: x.get(0)?,
        saved_view_id: x.get(1)?,
        saved_view_name: None,
        recipients: x.get(2)?,
        cadence: x.get(3)?,
        cron: x.get(4)?,
        timezone: x.get(5)?,
        next_run_at: x.get(6)?,
        last_run_at: x.get(7)?,
        active: x.get(8)?,
        split_by_salesman: x.get(9)?,
        salesman_field_name: x.get(10)?,
        email_distribution_mode: x.get(11)?,
        recipient_email_template: x.get(12)?,
        use_last_month_dates: x.get(13)?,
        created_by: x.get(14)?,
        created_at: x.get(15)?,
        updated_at: x.get(16)?,
    })
}

/// A saved report view, read through `ownreports` (the owner of that table).
pub fn find_view(r: &Reader, id: i64) -> Result<Option<twb_ownreports::store::SavedViewRow>> {
    twb_ownreports::store::saved_view_find(r, id)
}

fn view_visible(view: &twb_ownreports::store::SavedViewRow, user: &User) -> bool {
    view.owner_id == user.id || view.scope == "team" || view.scope == "public" || user.is_admin
}

fn with_view_name(r: &Reader, schedule: &mut Schedule) -> Result<()> {
    schedule.saved_view_name = find_view(r, schedule.saved_view_id)?.map(|view| view.name);
    Ok(())
}

pub fn find(r: &Reader, id: i64) -> Result<Option<Schedule>> {
    let schedule: Option<Schedule> = r
        .query_row(
            &format!("SELECT {COLUMNS} FROM report_email_schedules s WHERE s.id = ?1"),
            [id],
            from_row,
        )
        .optional()?;
    match schedule {
        Some(mut schedule) => {
            with_view_name(r, &mut schedule)?;
            Ok(Some(schedule))
        }
        None => Ok(None),
    }
}

pub fn get(r: &Reader, id: i64) -> Result<Schedule> {
    find(r, id)?.ok_or_else(|| Error::not_found("Schedule not found"))
}

/// The old `list_schedules(user_id, active_only)`: by next run, soonest first.
pub fn list_schedules(
    r: &Reader,
    user_id: Option<i64>,
    active_only: bool,
) -> Result<Vec<Schedule>> {
    let mut cond = String::from("1=1");
    let mut values: Vec<i64> = Vec::new();
    if let Some(id) = user_id {
        cond.push_str(" AND s.created_by = ?");
        values.push(id);
    }
    if active_only {
        cond.push_str(" AND s.active = 1");
    }
    let sql = format!(
        "SELECT {COLUMNS} FROM report_email_schedules s
         WHERE {cond} ORDER BY s.next_run_at ASC, s.id ASC"
    );
    let mut q = r.prepare(&sql)?;
    let rows = q
        .query_map(twb_core::rusqlite::params_from_iter(values), from_row)?
        .collect::<twb_core::rusqlite::Result<Vec<_>>>()?;
    let mut out = Vec::with_capacity(rows.len());
    for mut schedule in rows {
        with_view_name(r, &mut schedule)?;
        out.push(schedule);
    }
    Ok(out)
}

/// One choice of the old `GET /api/reports/saved-views` (the views of this person).
#[derive(Debug, Clone, Serialize, TS)]
pub struct SavedViewChoice {
    pub id: i64,
    pub name: String,
    pub scope: String,
}

pub fn list_saved_views(r: &Reader, user_id: i64) -> Result<Vec<SavedViewChoice>> {
    let mut rows = twb_ownreports::store::saved_views_of_owner(r, user_id)?;
    rows.sort_by_key(|row| row.id);
    Ok(rows
        .into_iter()
        .map(|row| SavedViewChoice {
            id: row.id,
            name: row.name,
            scope: row.scope,
        })
        .collect())
}

pub struct NewSchedule {
    pub saved_view_id: i64,
    pub recipients: String,
    pub cadence: String,
    pub cron: Option<String>,
    pub timezone: Option<String>,
    pub split_by_salesman: bool,
    pub salesman_field_name: Option<String>,
    pub email_distribution_mode: Option<String>,
    pub recipient_email_template: Option<String>,
    pub use_last_month_dates: bool,
}

fn clean(text: Option<String>) -> Option<String> {
    text.map(|t| t.trim().to_owned()).filter(|t| !t.is_empty())
}

/// The old `create_schedule`: checks the view, works out the next run, and stores the row.
pub fn create_schedule(tx: &Tx, user: &User, new: NewSchedule) -> Result<Schedule> {
    let recipients = new.recipients.trim().to_owned();
    let cadence = new.cadence.trim().to_owned();
    if new.saved_view_id <= 0
        || recipients.is_empty()
        || cadence.is_empty()
        || !rules::CADENCES.contains(&cadence.as_str())
    {
        return Err(Error::invalid("Please fill in all required fields."));
    }
    let view = find_view(tx, new.saved_view_id)?
        .ok_or_else(|| Error::invalid("Saved report view not found."))?;
    if !view_visible(&view, user) {
        return Err(Error::invalid("Saved report view not found."));
    }
    let custom_field = clean(new.salesman_field_name);
    if new.split_by_salesman && custom_field.is_none() {
        return Err(Error::invalid(
            "Please specify a custom field name when enabling report iteration.",
        ));
    }
    let office = tx.office_zone()?;
    let now = tx.now();
    let next_run_at = rules::calculate_next_run(now, office, &cadence, new.cron.as_deref())?;
    let distribution = clean(new.email_distribution_mode)
        .or_else(|| (!new.split_by_salesman).then(|| "single".to_owned()));
    tx.execute(
        "INSERT INTO report_email_schedules (saved_view_id, recipients, cadence, cron, timezone,
             next_run_at, last_run_at, active, split_by_salesman, salesman_field_name,
             email_distribution_mode, recipient_email_template, use_last_month_dates, created_by,
             created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, NULL, 1, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?13)",
        params![
            new.saved_view_id,
            recipients,
            cadence,
            clean(new.cron),
            clean(new.timezone),
            next_run_at,
            new.split_by_salesman,
            custom_field,
            distribution,
            clean(new.recipient_email_template),
            new.use_last_month_dates,
            user.id,
            now,
        ],
    )?;
    let schedule = get(tx, tx.last_insert_rowid())?;
    tx.log(
        Change::created(
            "report_email_schedule",
            schedule.id,
            schedule.saved_view_name.clone().unwrap_or_default(),
        )
        .after(&schedule),
    )?;
    Ok(schedule)
}

/// The old `update_schedule`: only the creator may change it.
#[derive(Default)]
pub struct ScheduleEdit {
    pub recipients: Option<String>,
    pub cadence: Option<String>,
    pub cron: Option<Option<String>>,
    pub timezone: Option<Option<String>>,
    pub active: Option<bool>,
}

pub fn update_schedule(tx: &Tx, user_id: i64, id: i64, edit: ScheduleEdit) -> Result<Schedule> {
    let old = find(tx, id)?.ok_or_else(|| Error::invalid("Schedule not found."))?;
    if old.created_by != user_id {
        return Err(Error::new(
            StatusCode::FORBIDDEN,
            "forbidden",
            "You do not have permission to edit this schedule.",
        ));
    }
    let recalc = edit.cadence.is_some() || edit.cron.is_some() || edit.timezone.is_some();
    let recipients = match edit.recipients {
        Some(value) => value.trim().to_owned(),
        None => old.recipients.clone(),
    };
    let cadence_changed = edit.cadence.is_some();
    let cadence = match edit.cadence {
        Some(value) => value.trim().to_owned(),
        None => old.cadence.clone(),
    };
    let cron = match edit.cron {
        Some(value) => clean(value),
        None => old.cron.clone(),
    };
    let timezone = match edit.timezone {
        Some(value) => clean(value),
        None => old.timezone.clone(),
    };
    let active = edit.active.unwrap_or(old.active);
    if recipients.is_empty() || cadence.is_empty() {
        return Err(Error::invalid("Please fill in all required fields."));
    }
    if cadence_changed && !rules::CADENCES.contains(&cadence.as_str()) {
        return Err(Error::invalid("Please fill in all required fields."));
    }
    let now = tx.now();
    let next_run_at = if recalc {
        let office = tx.office_zone()?;
        Some(rules::calculate_next_run(
            now,
            office,
            &cadence,
            cron.as_deref(),
        )?)
    } else {
        old.next_run_at
    };
    tx.execute(
        "UPDATE report_email_schedules SET recipients = ?1, cadence = ?2, cron = ?3, timezone = ?4,
             active = ?5, next_run_at = ?6, updated_at = ?7 WHERE id = ?8",
        params![
            recipients,
            cadence,
            cron,
            timezone,
            active,
            next_run_at,
            now,
            id
        ],
    )?;
    let schedule = get(tx, id)?;
    tx.log(
        Change::updated(
            "report_email_schedule",
            id,
            schedule.saved_view_name.clone().unwrap_or_default(),
        )
        .before(&old)
        .after(&schedule),
    )?;
    Ok(schedule)
}

/// The old `delete_schedule`: only the creator may delete it.
pub fn delete_schedule(tx: &Tx, user_id: i64, id: i64) -> Result<()> {
    let schedule = find(tx, id)?.ok_or_else(|| Error::invalid("Schedule not found."))?;
    if schedule.created_by != user_id {
        return Err(Error::new(
            StatusCode::FORBIDDEN,
            "forbidden",
            "You do not have permission to delete this schedule.",
        ));
    }
    tx.execute("DELETE FROM report_email_schedules WHERE id = ?1", [id])?;
    tx.log(
        Change::deleted(
            "report_email_schedule",
            id,
            schedule.saved_view_name.clone().unwrap_or_default(),
        )
        .before(&schedule),
    )?;
    Ok(())
}

/// The old toggle API: the creator or an administrator.
pub fn toggle_schedule(tx: &Tx, user: &User, id: i64) -> Result<Schedule> {
    let old = get(tx, id)?;
    if old.created_by != user.id && !user.is_admin {
        return Err(Error::new(
            StatusCode::FORBIDDEN,
            "forbidden",
            "Permission denied",
        ));
    }
    tx.execute(
        "UPDATE report_email_schedules SET active = ?1, updated_at = ?2 WHERE id = ?3",
        params![!old.active, tx.now(), id],
    )?;
    let schedule = get(tx, id)?;
    tx.log(
        Change::updated(
            "report_email_schedule",
            id,
            schedule.saved_view_name.clone().unwrap_or_default(),
        )
        .before(&old)
        .after(&schedule),
    )?;
    Ok(schedule)
}

/// The answer of the old `fix_scheduled` screen action.
#[derive(Debug, Clone, Serialize, TS)]
pub struct FixOutcome {
    /// "deleted", "deactivated" or "reactivated".
    pub outcome: String,
    pub message: String,
}

/// The old `fix_scheduled`: removes a schedule whose saved view is gone, deactivates one whose
/// view cannot be read, and reactivates a valid one.
pub fn fix_schedule(tx: &Tx, user: &User, id: i64) -> Result<FixOutcome> {
    let schedule = get(tx, id)?;
    if schedule.created_by != user.id && !user.is_admin {
        return Err(Error::new(
            StatusCode::FORBIDDEN,
            "forbidden",
            "You do not have permission to fix this schedule.",
        ));
    }
    let Some(view) = find_view(tx, schedule.saved_view_id)? else {
        tx.execute("DELETE FROM report_email_schedules WHERE id = ?1", [id])?;
        tx.log(
            Change::deleted(
                "report_email_schedule",
                id,
                schedule.saved_view_name.clone().unwrap_or_default(),
            )
            .before(&schedule),
        )?;
        return Ok(FixOutcome {
            outcome: "deleted".to_owned(),
            message: "Scheduled report deleted: saved view no longer exists.".to_owned(),
        });
    };
    let invalid = match serde_json::from_str::<Value>(&view.config_json) {
        Err(_) => Some("Scheduled report deactivated: could not parse configuration."),
        Ok(value) if !value.is_object() => {
            Some("Scheduled report deactivated: invalid configuration.")
        }
        Ok(_) => None,
    };
    if let Some(message) = invalid {
        if schedule.active {
            tx.execute(
                "UPDATE report_email_schedules SET active = 0, updated_at = ?1 WHERE id = ?2",
                params![tx.now(), id],
            )?;
            let updated = get(tx, id)?;
            tx.log(
                Change::updated("report_email_schedule", id, &view.name)
                    .before(&schedule)
                    .after(&updated),
            )?;
        }
        return Ok(FixOutcome {
            outcome: "deactivated".to_owned(),
            message: message.to_owned(),
        });
    }
    if !schedule.active {
        tx.execute(
            "UPDATE report_email_schedules SET active = 1, updated_at = ?1 WHERE id = ?2",
            params![tx.now(), id],
        )?;
        let updated = get(tx, id)?;
        tx.log(
            Change::updated("report_email_schedule", id, &view.name)
                .before(&schedule)
                .after(&updated),
        )?;
    }
    Ok(FixOutcome {
        outcome: "reactivated".to_owned(),
        message: "Scheduled report validated and reactivated.".to_owned(),
    })
}

/// The answer of sending a scheduled report now.
#[derive(Debug, Clone, Serialize, TS)]
pub struct TriggerOutcome {
    pub message: String,
    pub sent_count: i64,
}

fn recipients_of(text: &str) -> Vec<String> {
    text.split(',')
        .map(str::trim)
        .filter(|part| !part.is_empty())
        .map(str::to_owned)
        .collect()
}

/// The person of the office with this e-mail address, when there is one. `None`: the owner's
/// rights speak for the address.
fn recipient_user(tx: &Tx, to: &str) -> Result<Option<i64>> {
    Ok(tx
        .query_row(
            "SELECT id FROM users
             WHERE is_active = 1 AND email IS NOT NULL AND lower(trim(email)) = lower(trim(?1))
             ORDER BY id LIMIT 1",
            [to],
            |x| x.get(0),
        )
        .optional()?)
}

fn queue_mail(tx: &Tx, to: &str, subject: &str, text: &str, html: &str) -> Result<bool> {
    let mail = Mail {
        to: vec![to.to_owned()],
        subject: subject.to_owned(),
        text: text.to_owned(),
        html: Some(html.to_owned()),
        ..Mail::default()
    };
    match mail.check() {
        Ok(()) => {
            tx.mail(&mail)?;
            Ok(true)
        }
        Err(error) => {
            tracing::warn!("Scheduled report mail to {to} skipped: {error}");
            Ok(false)
        }
    }
}

/// The old `generate_and_send_report`: sends the report now, then moves the last and next runs.
pub async fn generate_and_send_report(app: &App, schedule_id: i64) -> Result<TriggerOutcome> {
    app.write(move |tx| generate_in_tx(tx, schedule_id)).await
}

fn generate_in_tx(tx: &Tx, schedule_id: i64) -> Result<TriggerOutcome> {
    let schedule = find(tx, schedule_id)?
        .filter(|s| s.active)
        .ok_or_else(|| Error::invalid("Schedule not found or inactive."))?;
    let view = find_view(tx, schedule.saved_view_id)?
        .ok_or_else(|| Error::invalid("Saved report view not found."))?;
    let config: Value = serde_json::from_str(&view.config_json).unwrap_or_else(|_| json!({}));
    let office = tx.office_zone()?;
    let now = tx.now();
    let generated_at = rules::local_stamp(now, office);

    let iterative_field = if view.iterative_report_generation {
        clean(view.iterative_custom_field_name.clone())
    } else {
        None
    };
    let legacy_split = if schedule.split_by_salesman {
        clean(schedule.salesman_field_name.clone())
    } else {
        None
    };
    if let Some(field) = iterative_field.or(legacy_split) {
        return send_split_in_tx(tx, &schedule, &view, &config, &field, office, &generated_at);
    }

    if !config.is_object() {
        return Err(Error::invalid(
            "Invalid report configuration. Please check the saved report view.",
        ));
    }
    let subject = format!("Scheduled Report: {}", view.name);
    let recipients = recipients_of(&schedule.recipients);
    let mut rendered: BTreeMap<Option<i64>, (String, String)> = BTreeMap::new();
    let mut sent_count = 0i64;
    for recipient in &recipients {
        let viewer = recipient_user(tx, recipient)?;
        let (text, html) = match rendered.entry(viewer) {
            Entry::Occupied(entry) => entry.into_mut(),
            Entry::Vacant(entry) => {
                let data = report_data::generate_for(tx, &config, schedule.created_by, viewer)?;
                let (text, html) = emails::scheduled_report(
                    &view.name,
                    &view.name,
                    &data.summary,
                    &data.data,
                    &generated_at,
                    None,
                );
                entry.insert((text, html))
            }
        };
        if queue_mail(tx, recipient, &subject, text, html)? {
            sent_count += 1;
        }
    }
    if sent_count == 0 {
        return Err(Error::invalid("No recipients were sent the report."));
    }
    finish_run(tx, &schedule, office, &view.name)?;
    Ok(TriggerOutcome {
        message: format!("Report sent to {sent_count} recipients."),
        sent_count,
    })
}

fn send_split_in_tx(
    tx: &Tx,
    schedule: &Schedule,
    view: &twb_ownreports::store::SavedViewRow,
    config: &Value,
    field: &str,
    office: twb_core::Tz,
    generated_at: &str,
) -> Result<TriggerOutcome> {
    let mut config_map = config.as_object().cloned().ok_or_else(|| {
        Error::invalid("Invalid report configuration. Please check the saved report view.")
    })?;
    let today = tx.today()?;
    if schedule.cadence == "monthly" && schedule.use_last_month_dates {
        let (start, end) = rules::previous_month(today)?;
        let filters = config_map.entry("filters").or_insert_with(|| json!({}));
        if !filters.is_object() {
            *filters = json!({});
        }
        if let Some(map) = filters.as_object_mut() {
            map.insert("start_date".to_owned(), json!(start.to_string()));
            map.insert("end_date".to_owned(), json!(end.to_string()));
        }
    }
    let mut date_filters = config_map
        .get("filters")
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    if date_filters.is_empty() && config_map.contains_key("start_date") {
        date_filters = config_map.clone();
    }
    let end_date = date_filters
        .get("end_date")
        .and_then(Value::as_str)
        .and_then(rules::parse_date_loose)
        .unwrap_or(today);
    let start_date = date_filters
        .get("start_date")
        .and_then(Value::as_str)
        .and_then(rules::parse_date_loose)
        .unwrap_or_else(|| end_date.add_days(-30));

    let values =
        report_data::custom_field_values_for(tx, schedule.created_by, start_date, end_date, field)?;
    if values.is_empty() {
        return Err(Error::invalid(format!(
            "No unique values found for custom field '{field}'"
        )));
    }
    let defaults = recipients_of(&schedule.recipients);
    let mut sent_count = 0i64;
    let mut errors: Vec<String> = Vec::new();
    for value in &values {
        let mut modified = config_map.clone();
        let filters = modified.entry("filters").or_insert_with(|| json!({}));
        if !filters.is_object() {
            *filters = json!({});
        }
        if let Some(map) = filters.as_object_mut() {
            map.insert(
                "custom_field_filter".to_owned(),
                json!({field.to_owned(): value.clone()}),
            );
        }
        let html_name = format!("{} ({field}={value})", view.name);
        let text_title = format!("{} - {field}={value}", view.name);
        let subject = format!("Scheduled Report: {text_title}");
        let mapping_email = if schedule.email_distribution_mode.as_deref() == Some("mapping") {
            twb_salesreports::store::email_for_initial(tx, value)?
        } else {
            None
        };
        let targets = rules::recipients_for_field_value(
            schedule.email_distribution_mode.as_deref(),
            schedule.recipient_email_template.as_deref(),
            value,
            &defaults,
            mapping_email.as_deref(),
        );
        let modified_value = Value::Object(modified);
        let mut rendered: BTreeMap<Option<i64>, (String, String)> = BTreeMap::new();
        for recipient in &targets {
            let viewer = recipient_user(tx, recipient)?;
            let (text, html) = match rendered.entry(viewer) {
                Entry::Occupied(entry) => entry.into_mut(),
                Entry::Vacant(entry) => {
                    let data = report_data::generate_for(
                        tx,
                        &modified_value,
                        schedule.created_by,
                        viewer,
                    )?;
                    let (text, html) = emails::scheduled_report(
                        &html_name,
                        &text_title,
                        &data.summary,
                        &data.data,
                        generated_at,
                        Some((field, value)),
                    );
                    entry.insert((text, html))
                }
            };
            if queue_mail(tx, recipient, &subject, text, html)? {
                sent_count += 1;
            } else {
                errors.push(format!("Error sending to {recipient} ({field}={value})"));
            }
        }
    }
    let mut message = format!(
        "Reports sent for {} unique {} values to {} recipient(s).",
        values.len(),
        field,
        defaults.len()
    );
    if !errors.is_empty() {
        message.push_str(&format!(" Errors: {}", errors.len()));
    }
    if sent_count == 0 {
        return Err(Error::invalid("No recipients were sent the report."));
    }
    finish_run(tx, schedule, office, &view.name)?;
    Ok(TriggerOutcome {
        message,
        sent_count,
    })
}

fn finish_run(tx: &Tx, schedule: &Schedule, office: twb_core::Tz, name: &str) -> Result<()> {
    let now = tx.now();
    let next = rules::calculate_next_run(now, office, &schedule.cadence, schedule.cron.as_deref())?;
    tx.execute(
        "UPDATE report_email_schedules SET last_run_at = ?1, next_run_at = ?2, updated_at = ?1 WHERE id = ?3",
        params![now, next, schedule.id],
    )?;
    let updated = get(tx, schedule.id)?;
    tx.log(
        Change::updated("report_email_schedule", schedule.id, name)
            .before(schedule)
            .after(&updated),
    )?;
    Ok(())
}

/// The unique values of a field for a test or a screen, oldest first, in the owner's scope.
pub fn field_values(
    r: &Reader,
    owner_id: i64,
    start: twb_core::Date,
    end: twb_core::Date,
    field: &str,
) -> Result<Vec<String>> {
    let values: BTreeSet<String> =
        report_data::custom_field_values(r, owner_id, start, end, field)?
            .into_iter()
            .collect();
    Ok(values.into_iter().collect())
}

/// Helper for the screens: the map of a parsed config when it is an object.
pub fn object_of(config: &Value) -> Map<String, Value> {
    config.as_object().cloned().unwrap_or_default()
}
