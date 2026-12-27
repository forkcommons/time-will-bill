//! The doors. Old doors: /api/salesman-email-mappings, /api/unpaid-hours/by-salesman and
//! /api/salesman-reports; the screens use the same doors. All of them are for administrators.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use ts_rs::TS;
use twb_core::serde_json::{Map, Value, json};
use twb_core::{Ctx, Date, Error, Json, Mail, Path, Query, Result};

use crate::rules;
use crate::store::{self, Mapping, SalesmanSummary, UnpaidEntry};

fn sent<'de, D: serde::Deserializer<'de>, T: Deserialize<'de>>(
    d: D,
) -> std::result::Result<Option<Option<T>>, D::Error> {
    Option::<T>::deserialize(d).map(Some)
}

#[derive(Debug, Deserialize, TS)]
pub struct MappingInput {
    #[serde(default)]
    #[ts(optional)]
    pub salesman_initial: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub email_address: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub email_pattern: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub domain: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub notes: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub is_active: Option<bool>,
}

#[derive(Debug, Deserialize, TS)]
pub struct MappingChange {
    #[serde(default)]
    #[ts(optional)]
    pub salesman_initial: Option<String>,
    #[serde(default, deserialize_with = "sent")]
    #[ts(optional)]
    pub email_address: Option<Option<String>>,
    #[serde(default, deserialize_with = "sent")]
    #[ts(optional)]
    pub email_pattern: Option<Option<String>>,
    #[serde(default, deserialize_with = "sent")]
    #[ts(optional)]
    pub domain: Option<Option<String>>,
    #[serde(default, deserialize_with = "sent")]
    #[ts(optional)]
    pub notes: Option<Option<String>>,
    #[serde(default)]
    #[ts(optional)]
    pub is_active: Option<bool>,
}

pub async fn list_mappings(c: Ctx) -> Result<Json<Value>> {
    let _ = c.user()?;
    let mappings: Vec<Mapping> = c.read(store::list).await?;
    Ok(Json(json!({"success": true, "mappings": mappings})))
}

pub async fn create_mapping(c: Ctx, Json(input): Json<MappingInput>) -> Result<Json<Value>> {
    let _ = c.user()?;
    let new = store::NewMapping {
        salesman_initial: input.salesman_initial.unwrap_or_default(),
        email_address: input.email_address,
        email_pattern: input.email_pattern,
        domain: input.domain,
        notes: input.notes,
        is_active: input.is_active,
    };
    let mapping = c.write(move |tx| store::create(tx, new)).await?;
    Ok(Json(json!({
        "success": true,
        "message": "Mapping created successfully",
        "mapping": mapping,
    })))
}

pub async fn update_mapping(
    c: Ctx,
    Path(id): Path<i64>,
    Json(input): Json<MappingChange>,
) -> Result<Json<Value>> {
    let _ = c.user()?;
    let edit = store::MappingEdit {
        salesman_initial: input.salesman_initial,
        email_address: input.email_address,
        email_pattern: input.email_pattern,
        domain: input.domain,
        notes: input.notes,
        is_active: input.is_active,
    };
    let mapping = c.write(move |tx| store::update(tx, id, edit)).await?;
    Ok(Json(json!({
        "success": true,
        "message": "Mapping updated successfully",
        "mapping": mapping,
    })))
}

pub async fn delete_mapping(c: Ctx, Path(id): Path<i64>) -> Result<Json<Value>> {
    let _ = c.user()?;
    c.write(move |tx| store::delete(tx, id)).await?;
    Ok(Json(
        json!({"success": true, "message": "Mapping deleted successfully"}),
    ))
}

fn parse_date_param(raw: Option<&str>, field: &'static str) -> Result<Option<Date>> {
    match raw.map(str::trim).filter(|v| !v.is_empty()) {
        None => Ok(None),
        Some(text) => Date::parse(text)
            .map(Some)
            .map_err(|_| Error::field(field, format!("Invalid {field} format. Use YYYY-MM-DD"))),
    }
}

/// Absent: "salesman". Given (even empty): used as sent, as Python's `get("...", "salesman")`;
/// an empty name matches no client field, so every entry is unassigned.
fn field_name(raw: Option<&str>) -> String {
    match raw {
        None => "salesman".to_owned(),
        Some(text) => text.trim().to_owned(),
    }
}

#[derive(Deserialize)]
pub struct UnpaidQuery {
    start_date: Option<String>,
    end_date: Option<String>,
    salesman_field_name: Option<String>,
}

pub async fn unpaid_hours_by_salesman(
    c: Ctx,
    Query(which): Query<UnpaidQuery>,
) -> Result<Json<Value>> {
    let _ = c.user()?;
    let start = parse_date_param(which.start_date.as_deref(), "start_date")?;
    let end = parse_date_param(which.end_date.as_deref(), "end_date")?;
    let field = field_name(which.salesman_field_name.as_deref());
    let groups: Vec<(String, SalesmanSummary)> = c
        .read(move |r| store::unpaid_hours_by_salesman(r, start, end, &field))
        .await?;
    let mut data = Map::new();
    for (initial, summary) in groups {
        data.insert(initial, serde_json::to_value(&summary)?);
    }
    Ok(Json(json!({"success": true, "data": Value::Object(data)})))
}

#[derive(Debug, Deserialize, TS)]
pub struct PreviewInput {
    #[serde(default)]
    #[ts(optional)]
    pub salesman_initial: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub email_pattern: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub domain: Option<String>,
}

pub async fn preview_email(c: Ctx, Json(input): Json<PreviewInput>) -> Result<Json<Value>> {
    let _ = c.user()?;
    let initial = rules::normalize_initial(input.salesman_initial.as_deref().unwrap_or(""));
    if initial.is_empty() {
        return Err(Error::field(
            "salesman_initial",
            "Salesman initial is required",
        ));
    }
    let lookup = initial.clone();
    let email = c
        .read(move |r| {
            if let Some(mapping) = store::find_by_initial(r, &lookup)? {
                return Ok(mapping.resolved_email);
            }
            Ok(rules::resolve_email(
                &lookup,
                None,
                input.email_pattern.as_deref(),
                input.domain.as_deref(),
            ))
        })
        .await?;
    Ok(Json(json!({
        "success": true,
        "email": email,
        "salesman_initial": initial,
    })))
}

#[derive(Debug, Deserialize, TS)]
pub struct GenerateInput {
    #[serde(default)]
    #[ts(optional)]
    pub start_date: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub end_date: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub salesman_field_name: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub send_emails: Option<bool>,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct GeneratedReport {
    pub salesman_initial: String,
    pub total_hours: twb_core::Dec4,
    pub total_entries: i64,
    pub clients: Vec<String>,
    pub projects: Vec<String>,
    pub entries: Vec<UnpaidEntry>,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct EmailSent {
    pub salesman: String,
    pub email: String,
    pub status: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct GenerateReply {
    pub success: bool,
    pub reports: BTreeMap<String, GeneratedReport>,
    pub emails_sent: Vec<EmailSent>,
    pub total_salesmen: i64,
}

fn range_text(start: Option<Date>, end: Option<Date>) -> Option<String> {
    match (start, end) {
        (None, None) => None,
        (start, end) => Some(format!(
            "{} to {}",
            start.map(|d| d.to_string()).unwrap_or_default(),
            end.map(|d| d.to_string()).unwrap_or_default()
        )),
    }
}

fn mail_text(report: &GeneratedReport) -> String {
    format!(
        "Unpaid Hours Report for {}\n\nTotal Hours: {}\nTotal Entries: {}\n\nClients: {}\n\nProjects: {}\n\nPlease review the attached report for details.\n",
        report.salesman_initial,
        report.total_hours,
        report.total_entries,
        report.clients.join(", "),
        report.projects.join(", "),
    )
}

fn mail_html(report: &GeneratedReport, start: Option<Date>, end: Option<Date>) -> String {
    let esc = rules::html_escape;
    let mut rows = String::new();
    for entry in &report.entries {
        let notes: String = entry.notes.chars().take(50).collect();
        let more = if entry.notes.chars().count() > 50 {
            "..."
        } else {
            ""
        };
        rows.push_str(&format!(
            "<tr><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td style=\"text-align:right\">{}</td><td>{}{}</td></tr>",
            esc(&entry.date),
            esc(&entry.client),
            esc(&entry.project),
            esc(&entry.user),
            entry.duration.format(2).unwrap_or_else(|_| entry.duration.to_string()),
            esc(&notes),
            more,
        ));
    }
    format!(
        "<!DOCTYPE html><html><head><meta charset=\"UTF-8\"></head><body>\
<div style=\"background-color:#1b4d89;color:#fff;padding:16px;text-align:center\">\
<h1>Unpaid Hours Report</h1><p>Salesman: {initial}</p>{range}</div>\
<div style=\"padding:16px\"><p>This report contains all unpaid (unbilled) hours for clients assigned to you ({initial}).</p>\
<p><strong>Total Unpaid Hours:</strong> {hours} ({entries} time entries)</p>\
<p><strong>Clients with Unpaid Hours:</strong> {clients}</p>\
<p><strong>Projects with Unpaid Hours:</strong> {projects}</p>\
<table style=\"width:100%;border-collapse:collapse\"><thead><tr><th>Date</th><th>Client</th><th>Project</th><th>User</th><th style=\"text-align:right\">Hours</th><th>Notes</th></tr></thead>\
<tbody>{rows}</tbody></table>\
<p>Please review these entries and create invoices as needed.</p></div>\
<div style=\"text-align:center;color:#6b7280;font-size:12px\">Time Will Bill</div>\
</body></html>",
        initial = esc(&report.salesman_initial),
        range = range_text(start, end)
            .map(|text| format!("<p>{}</p>", esc(&text)))
            .unwrap_or_default(),
        hours = report
            .total_hours
            .format(2)
            .unwrap_or_else(|_| report.total_hours.to_string()),
        entries = report.total_entries,
        clients = esc(&report.clients.join(", ")),
        projects = esc(&report.projects.join(", ")),
        rows = rows,
    )
}

pub async fn generate_reports(
    c: Ctx,
    Json(input): Json<GenerateInput>,
) -> Result<Json<GenerateReply>> {
    let _ = c.user()?;
    let start = parse_date_param(input.start_date.as_deref(), "start_date")?;
    let end = parse_date_param(input.end_date.as_deref(), "end_date")?;
    let field = field_name(input.salesman_field_name.as_deref());
    let send_emails = input.send_emails.unwrap_or(false);
    let reply = c
        .write(move |tx| {
            let groups = store::unpaid_hours_by_salesman(tx, start, end, &field)?;
            let mut reports: BTreeMap<String, GeneratedReport> = BTreeMap::new();
            let mut emails_sent: Vec<EmailSent> = Vec::new();
            for (initial, summary) in groups {
                if initial == "_UNASSIGNED_" {
                    continue;
                }
                let email = store::email_for_initial(tx, &initial)?;
                if email.is_none() && send_emails {
                    continue;
                }
                let report = GeneratedReport {
                    salesman_initial: initial.clone(),
                    total_hours: summary.total_hours,
                    total_entries: summary.total_entries,
                    clients: summary.clients,
                    projects: summary.projects,
                    entries: summary.entries,
                };
                reports.insert(initial.clone(), report.clone());
                if send_emails && let Some(address) = email {
                    let subject = format!("Unpaid Hours Report - {initial}");
                    let mail = Mail {
                        to: vec![address.clone()],
                        subject,
                        text: mail_text(&report),
                        html: Some(mail_html(&report, start, end)),
                        ..Mail::default()
                    };
                    match mail.check() {
                        Ok(()) => {
                            tx.mail(&mail)?;
                            emails_sent.push(EmailSent {
                                salesman: initial,
                                email: address,
                                status: "sent".to_owned(),
                                error: None,
                            });
                        }
                        Err(_) => {
                            emails_sent.push(EmailSent {
                                salesman: initial,
                                email: address,
                                status: "error".to_owned(),
                                error: Some("An unexpected error occurred".to_owned()),
                            });
                        }
                    }
                }
            }
            Ok(GenerateReply {
                success: true,
                total_salesmen: reports.len() as i64,
                reports,
                emails_sent,
            })
        })
        .await?;
    Ok(Json(reply))
}

/// The old `SalesmanEmailMapping.get_all_active` as a door for other areas.
pub fn active_mappings(r: &twb_core::Reader) -> Result<Vec<Mapping>> {
    store::all_active(r)
}
