//! The doors. Old doors: /api/v1/clients, /api/v1/contacts, /api/v1/client-notes and the old screens.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};
use ts_rs::TS;
use twb_core::axum::http::{HeaderValue, StatusCode, header};
use twb_core::axum::response::{IntoResponse, Response};
use twb_core::serde_json::{Value, json};
use twb_core::{
    Ctx, Date, Dec4, Error, Instant, Json, ListQuery, Mail, Path, Query, Reader, Result, Upload,
    User,
};

use crate::rules::{self, ClientStatus};
use crate::store::{
    self, BulkResult, ClientDetail, ClientEdit, Contact, ContactEdit, ContactFields, CustomFields,
    NewAttachment, NewClient, NewCommunication, TemplateFields,
};

fn forbidden(text: &str) -> Error {
    Error {
        message: text.to_owned(),
        ..Error::forbidden()
    }
}

fn module_on(r: &Reader, user: &User, id: &str) -> Result<bool> {
    let disabled: String = r.setting("disabled_module_ids")?;
    let disabled: BTreeSet<String> = serde_json::from_str(&disabled).unwrap_or_default();
    let who = twb_core::modules::Who {
        is_admin: user.is_admin,
        is_super_admin: user.is_super_admin,
        hidden_by_role: &user.hidden_modules_by_role,
    };
    Ok(twb_core::modules::is_enabled(id, &disabled, &who))
}

// ==================== Custom fields input ====================

fn fields_from_value(value: Value) -> std::result::Result<CustomFields, String> {
    match value {
        Value::Null => Ok(CustomFields::new()),
        Value::Object(map) => Ok(map
            .into_iter()
            .filter_map(|(key, value)| match value {
                Value::Null => None,
                Value::String(text) => Some((key, text)),
                other => Some((key, other.to_string())),
            })
            .collect()),
        _ => Err("Custom fields must be a map of names to values.".to_owned()),
    }
}

fn opt_fields<'de, D: serde::Deserializer<'de>>(
    d: D,
) -> std::result::Result<Option<CustomFields>, D::Error> {
    match Option::<Value>::deserialize(d)? {
        None | Some(Value::Null) => Ok(None),
        Some(value) => fields_from_value(value)
            .map(Some)
            .map_err(serde::de::Error::custom),
    }
}

fn double_fields<'de, D: serde::Deserializer<'de>>(
    d: D,
) -> std::result::Result<Option<Option<CustomFields>>, D::Error> {
    match Option::<Value>::deserialize(d)? {
        None => Ok(Some(None)),
        Some(Value::Null) => Ok(Some(Some(CustomFields::new()))),
        Some(value) => fields_from_value(value)
            .map(|m| Some(Some(m)))
            .map_err(serde::de::Error::custom),
    }
}

fn double<'de, D: serde::Deserializer<'de>, T: Deserialize<'de>>(
    d: D,
) -> std::result::Result<Option<Option<T>>, D::Error> {
    Option::<T>::deserialize(d).map(Some)
}

// ==================== Client inputs ====================

#[derive(Debug, Deserialize, TS)]
pub struct ClientInput {
    #[serde(default)]
    #[ts(optional)]
    pub name: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub description: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub contact_person: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub email: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub phone: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub address: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub street: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub postcode: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub city: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub country: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub vat_id: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub leitweg_id: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub sdi_codice_destinatario: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub pec_email: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub codice_fiscale: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub provincia: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub default_hourly_rate: Option<Dec4>,
    #[serde(default)]
    #[ts(optional)]
    pub billable: Option<bool>,
    #[serde(default)]
    #[ts(optional)]
    pub prepaid_hours_monthly: Option<Dec4>,
    #[serde(default)]
    #[ts(optional)]
    pub prepaid_reset_day: Option<i64>,
    /// Accepted as the old API did; a client is always named by `name`.
    #[serde(default)]
    #[ts(optional)]
    pub company: Option<String>,
    #[serde(default, deserialize_with = "opt_fields")]
    #[ts(optional)]
    pub custom_fields: Option<CustomFields>,
}

#[derive(Debug, Deserialize, TS)]
pub struct ClientChange {
    #[serde(default)]
    #[ts(optional)]
    pub name: Option<String>,
    #[serde(default, deserialize_with = "double")]
    #[ts(optional)]
    pub description: Option<Option<String>>,
    #[serde(default, deserialize_with = "double")]
    #[ts(optional)]
    pub contact_person: Option<Option<String>>,
    #[serde(default, deserialize_with = "double")]
    #[ts(optional)]
    pub email: Option<Option<String>>,
    #[serde(default, deserialize_with = "double")]
    #[ts(optional)]
    pub phone: Option<Option<String>>,
    #[serde(default, deserialize_with = "double")]
    #[ts(optional)]
    pub address: Option<Option<String>>,
    #[serde(default, deserialize_with = "double")]
    #[ts(optional)]
    pub street: Option<Option<String>>,
    #[serde(default, deserialize_with = "double")]
    #[ts(optional)]
    pub postcode: Option<Option<String>>,
    #[serde(default, deserialize_with = "double")]
    #[ts(optional)]
    pub city: Option<Option<String>>,
    #[serde(default, deserialize_with = "double")]
    #[ts(optional)]
    pub country: Option<Option<String>>,
    #[serde(default, deserialize_with = "double")]
    #[ts(optional)]
    pub vat_id: Option<Option<String>>,
    #[serde(default, deserialize_with = "double")]
    #[ts(optional)]
    pub leitweg_id: Option<Option<String>>,
    #[serde(default, deserialize_with = "double")]
    #[ts(optional)]
    pub sdi_codice_destinatario: Option<Option<String>>,
    #[serde(default, deserialize_with = "double")]
    #[ts(optional)]
    pub pec_email: Option<Option<String>>,
    #[serde(default, deserialize_with = "double")]
    #[ts(optional)]
    pub codice_fiscale: Option<Option<String>>,
    #[serde(default, deserialize_with = "double")]
    #[ts(optional)]
    pub provincia: Option<Option<String>>,
    #[serde(default, deserialize_with = "double")]
    #[ts(optional)]
    pub default_hourly_rate: Option<Option<Dec4>>,
    #[serde(default)]
    #[ts(optional)]
    pub billable: Option<bool>,
    #[serde(default, deserialize_with = "double")]
    #[ts(optional)]
    pub prepaid_hours_monthly: Option<Option<Dec4>>,
    #[serde(default)]
    #[ts(optional)]
    pub prepaid_reset_day: Option<i64>,
    #[serde(default)]
    #[ts(optional)]
    pub portal_enabled: Option<bool>,
    #[serde(default)]
    #[ts(optional)]
    pub portal_issues_enabled: Option<bool>,
    #[serde(default, deserialize_with = "double")]
    #[ts(optional)]
    pub portal_username: Option<Option<String>>,
    /// Empty or absent keeps the password.
    #[serde(default)]
    #[ts(optional)]
    pub portal_password: Option<String>,
    #[serde(default, deserialize_with = "double")]
    #[ts(optional)]
    pub custom_domain: Option<Option<String>>,
    #[serde(default, deserialize_with = "double")]
    #[ts(optional)]
    pub reminder_policy_id: Option<Option<i64>>,
    #[serde(default, deserialize_with = "double_fields")]
    #[ts(optional)]
    pub custom_fields: Option<Option<CustomFields>>,
}

#[derive(Deserialize)]
pub struct Which {
    pub status: Option<String>,
    pub search: Option<String>,
    pub q: Option<String>,
}

#[derive(Deserialize)]
pub struct PollQuery {
    pub after_id: Option<i64>,
}

// ==================== Clients ====================

fn pagination(page: u32, per_page: u32, total: i64) -> Value {
    let pages = if per_page == 0 {
        0
    } else {
        (total + i64::from(per_page) - 1) / i64::from(per_page)
    };
    let page_i = i64::from(page);
    json!({
        "page": page,
        "per_page": per_page,
        "total": total,
        "pages": pages,
        "has_next": page_i < pages,
        "has_prev": page > 1,
        "next_page": (page_i < pages).then_some(page + 1),
        "prev_page": (page > 1).then_some(page - 1),
    })
}

pub async fn list(
    c: Ctx,
    Query(which): Query<Which>,
    Query(mut query): Query<ListQuery>,
) -> Result<Json<Value>> {
    let user = c.user()?;
    let status = which
        .status
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty() && *s != "all")
        .map(ClientStatus::parse)
        .transpose()?;
    let search = which
        .search
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty());
    if query.q.as_deref().map(str::trim).unwrap_or("").is_empty() {
        query.q = search;
    }
    if query.per_page.is_none() {
        query.per_page = Some(50);
    }
    let page = c
        .read(move |r| store::page(r, &user, status, &query))
        .await?;
    let (page_no, per_page, total) = (page.page, page.per_page, page.total);
    let mut reply = page.also_as("clients")?;
    reply["pagination"] = pagination(page_no, per_page, total);
    Ok(Json(reply))
}

/// `GET /api/v1/clients/{id}/email-threads`: the synced mail threads linked to this client (old
/// `EmailSyncService.threads_for_client`).
pub async fn client_email_threads(c: Ctx, Path(id): Path<i64>) -> Result<Json<Value>> {
    let user = c.user()?;
    let threads = c
        .read(move |r| {
            let _ = store::visible_client(r, &user, id)?;
            store::client_email_threads(r, id, 20)
        })
        .await?;
    Ok(Json(json!({"email_threads": threads})))
}

pub async fn get(c: Ctx, Path(id): Path<i64>) -> Result<Json<ClientDetail>> {
    let user = c.user()?;
    let detail = c
        .read(move |r| {
            let stored = store::visible_client(r, &user, id)?;
            let client = store::build_client(r, &stored, &user)?;
            let contacts = store::active_contacts(r, Some(id))?;
            let projects = store::client_project_list(r, &user, id)?;
            let recent_time_entries = store::recent_entries(r, &user, id)?;
            let attachments = store::attachments_of(r, id)?;
            let prepaid_overview = store::prepaid_overview(r, &stored)?;
            let custom_field_definitions = store::custom_field_definitions(r)?;
            let links = crate::helpers::rendered_links(r, id)?;
            let unbilled_preview = store::unbilled_preview(r, id)?;
            let can_invoice_unbilled_time =
                (user.is_admin || user.can("create_invoices")) && module_on(r, &user, "invoices")?;
            Ok(ClientDetail {
                client,
                contacts,
                projects,
                recent_time_entries,
                attachments,
                prepaid_overview,
                custom_field_definitions,
                links,
                can_invoice_unbilled_time,
                unbilled_preview,
            })
        })
        .await?;
    Ok(Json(detail))
}

pub async fn create(c: Ctx, Json(input): Json<ClientInput>) -> Result<(StatusCode, Json<Value>)> {
    let user = c.user()?;
    if !rules::can_create_client(&user) {
        return Err(forbidden("You do not have permission to create clients"));
    }
    let new = NewClient {
        name: input.name.unwrap_or_default(),
        description: input.description,
        contact_person: input.contact_person,
        email: input.email,
        phone: input.phone,
        address: input.address,
        street: input.street,
        postcode: input.postcode,
        city: input.city,
        country: input.country,
        vat_id: input.vat_id,
        leitweg_id: input.leitweg_id,
        sdi_codice_destinatario: input.sdi_codice_destinatario,
        pec_email: input.pec_email,
        codice_fiscale: input.codice_fiscale,
        provincia: input.provincia,
        default_hourly_rate: input.default_hourly_rate,
        billable: input.billable,
        prepaid_hours_monthly: input.prepaid_hours_monthly,
        prepaid_reset_day: input.prepaid_reset_day,
        custom_fields: input.custom_fields,
    };
    let client = c.write(move |tx| store::create(tx, &user, new)).await?;
    Ok((
        StatusCode::CREATED,
        Json(json!({"message": "Client created successfully", "client": client})),
    ))
}

pub async fn update(
    c: Ctx,
    Path(id): Path<i64>,
    Json(mut input): Json<ClientChange>,
) -> Result<Json<Value>> {
    let user = c.user()?;
    let password = input.portal_password.take();
    let hash = match password.as_deref().map(str::trim).filter(|p| !p.is_empty()) {
        Some(pw) => Some(
            twb_core::auth::hash_password(pw)
                .map_err(|e| Error::field("portal_password", e.message))?,
        ),
        None => None,
    };
    let edit = ClientEdit {
        name: input.name,
        description: input.description,
        contact_person: input.contact_person,
        email: input.email,
        phone: input.phone,
        address: input.address,
        street: input.street,
        postcode: input.postcode,
        city: input.city,
        country: input.country,
        vat_id: input.vat_id,
        leitweg_id: input.leitweg_id,
        sdi_codice_destinatario: input.sdi_codice_destinatario,
        pec_email: input.pec_email,
        codice_fiscale: input.codice_fiscale,
        provincia: input.provincia,
        default_hourly_rate: input.default_hourly_rate,
        billable: input.billable,
        prepaid_hours_monthly: input.prepaid_hours_monthly,
        prepaid_reset_day: input.prepaid_reset_day,
        portal_enabled: input.portal_enabled,
        portal_issues_enabled: input.portal_issues_enabled,
        portal_username: input.portal_username,
        portal_password_hash: hash,
        custom_domain: input.custom_domain,
        reminder_policy_id: input.reminder_policy_id,
        custom_fields: input.custom_fields,
        ..ClientEdit::default()
    };
    let (client, cascaded) = c
        .write(move |tx| store::update(tx, &user, id, edit))
        .await?;
    // The portal may have been switched off or given a new password.
    c.app.recheck_live();
    Ok(Json(json!({
        "message": "Client updated successfully",
        "client": client,
        "cascaded_projects": cascaded,
    })))
}

pub async fn delete(c: Ctx, Path(id): Path<i64>) -> Result<StatusCode> {
    let user = c.user()?;
    let paths = c.write(move |tx| store::delete(tx, &user, id)).await?;
    c.app.recheck_live();
    for path in paths {
        let _ = c.app.files().delete(&path).await;
    }
    Ok(StatusCode::NO_CONTENT)
}

pub async fn archive(c: Ctx, Path(id): Path<i64>) -> Result<Json<Value>> {
    let user = c.user()?;
    let client = c
        .write(move |tx| store::set_status(tx, &user, id, ClientStatus::Inactive))
        .await?;
    c.app.recheck_live();
    Ok(Json(
        json!({"message": format!("Client \"{}\" archived successfully", client.name), "client": client}),
    ))
}

pub async fn activate(c: Ctx, Path(id): Path<i64>) -> Result<Json<Value>> {
    let user = c.user()?;
    let client = c
        .write(move |tx| store::set_status(tx, &user, id, ClientStatus::Active))
        .await?;
    Ok(Json(
        json!({"message": format!("Client \"{}\" activated successfully", client.name), "client": client}),
    ))
}

#[derive(Debug, Deserialize, TS)]
pub struct BulkIds {
    #[serde(default, alias = "client_ids[]")]
    pub client_ids: Vec<i64>,
}

#[derive(Debug, Deserialize, TS)]
pub struct BulkStatusInput {
    #[serde(default, alias = "client_ids[]")]
    pub client_ids: Vec<i64>,
    #[serde(default)]
    pub new_status: String,
}

pub async fn bulk_delete(c: Ctx, Json(input): Json<BulkIds>) -> Result<Json<BulkResult>> {
    let user = c.user()?;
    if !rules::has_any_delete_permission(&user) {
        return Err(forbidden("You do not have permission to delete clients"));
    }
    if input.client_ids.is_empty() {
        return Err(Error::field(
            "client_ids",
            "No clients selected for deletion",
        ));
    }
    let ids = input.client_ids;
    let (result, files) = c
        .write(move |tx| store::bulk_delete(tx, &user, &ids))
        .await?;
    c.app.recheck_live();
    for path in files {
        let _ = c.app.files().delete(&path).await;
    }
    Ok(Json(result))
}

pub async fn bulk_status(c: Ctx, Json(input): Json<BulkStatusInput>) -> Result<Json<BulkResult>> {
    let user = c.user()?;
    if !rules::has_any_edit_permission(&user) {
        return Err(forbidden(
            "You do not have permission to change client status",
        ));
    }
    if input.client_ids.is_empty() {
        return Err(Error::field("client_ids", "No clients selected"));
    }
    let status = ClientStatus::parse(&input.new_status)
        .map_err(|_| Error::field("new_status", "Invalid status"))?;
    if status == ClientStatus::Archived {
        // The old bulk-status screen offered only active and inactive.
        return Err(Error::field("new_status", "Invalid status"));
    }
    let ids = input.client_ids;
    let result = c
        .write(move |tx| store::bulk_status(tx, &user, &ids, status))
        .await?;
    c.app.recheck_live();
    Ok(Json(result))
}

pub async fn options(c: Ctx) -> Result<Json<Value>> {
    let user = c.user()?;
    let list = c
        .read(move |r| store::get_active_clients_for_user(r, &user))
        .await?;
    Ok(Json(json!({"clients": list})))
}

#[derive(Debug, Serialize, TS)]
pub struct CustomFieldsReply {
    pub custom_fields: Vec<store::CustomFieldDef>,
}

pub async fn custom_fields(c: Ctx) -> Result<Json<CustomFieldsReply>> {
    let _ = c.user()?;
    let custom_fields = c.read(store::custom_field_definitions).await?;
    Ok(Json(CustomFieldsReply { custom_fields }))
}

#[derive(Debug, Serialize, TS)]
pub struct ReminderPoliciesReply {
    pub reminder_policies: Vec<store::ReminderPolicy>,
}

pub async fn reminder_policies(c: Ctx) -> Result<Json<ReminderPoliciesReply>> {
    let _ = c.user()?;
    let reminder_policies = c.read(store::reminder_policies).await?;
    Ok(Json(ReminderPoliciesReply { reminder_policies }))
}

// ==================== Export ====================

fn csv_cell(text: &str) -> String {
    if text.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", text.replace('"', "\"\""))
    } else {
        text.to_owned()
    }
}

fn csv_line(cells: &[String]) -> String {
    cells
        .iter()
        .map(|c| csv_cell(c))
        .collect::<Vec<_>>()
        .join(",")
}

fn export_csv(
    r: &Reader,
    user: &User,
    status: Option<ClientStatus>,
    search: Option<&str>,
) -> Result<(String, String)> {
    let clients = store::export_clients(r, user, status, search)?;
    let mut field_names: BTreeSet<String> = BTreeSet::new();
    let mut contacts_of: Vec<Vec<Contact>> = Vec::with_capacity(clients.len());
    let mut max_contacts = 0;
    for client in &clients {
        field_names.extend(client.custom_fields.keys().cloned());
        let contacts = store::active_contacts(r, Some(client.id))?;
        max_contacts = max_contacts.max(contacts.len());
        contacts_of.push(contacts);
    }
    let slots = max_contacts.max(3);
    let mut header: Vec<String> = [
        "name",
        "description",
        "contact_person",
        "email",
        "phone",
        "address",
        "default_hourly_rate",
        "status",
        "prepaid_hours_monthly",
        "prepaid_reset_day",
    ]
    .iter()
    .map(|s| (*s).to_owned())
    .collect();
    for name in &field_names {
        header.push(format!("custom_field_{name}"));
    }
    for i in 1..=slots {
        for column in [
            "first_name",
            "last_name",
            "email",
            "phone",
            "mobile",
            "title",
            "department",
            "role",
            "is_primary",
            "address",
            "notes",
            "tags",
        ] {
            header.push(format!("contact_{i}_{column}"));
        }
    }
    let mut lines = vec![csv_line(&header)];
    let rates_ok = user.see_prices();
    for (client, contacts) in clients.iter().zip(contacts_of.iter()) {
        let mut row: Vec<String> = vec![
            client.name.clone(),
            client.description.clone().unwrap_or_default(),
            client.contact_person.clone().unwrap_or_default(),
            client.email.clone().unwrap_or_default(),
            client.phone.clone().unwrap_or_default(),
            client.address.clone().unwrap_or_default(),
            match client.default_hourly_rate {
                Some(rate) if rates_ok => rate.format(2).unwrap_or_else(|_| rate.to_string()),
                _ => String::new(),
            },
            client.status.as_str().to_owned(),
            match client.prepaid_hours_monthly {
                Some(h) => h.format(2).unwrap_or_else(|_| h.to_string()),
                None => String::new(),
            },
            client.prepaid_reset_day.to_string(),
        ];
        for name in &field_names {
            row.push(client.custom_fields.get(name).cloned().unwrap_or_default());
        }
        for i in 0..slots {
            if let Some(c) = contacts.get(i) {
                row.extend([
                    c.first_name.clone(),
                    c.last_name.clone(),
                    c.email.clone().unwrap_or_default(),
                    c.phone.clone().unwrap_or_default(),
                    c.mobile.clone().unwrap_or_default(),
                    c.title.clone().unwrap_or_default(),
                    c.department.clone().unwrap_or_default(),
                    c.role.clone().unwrap_or_default(),
                    if c.is_primary { "true" } else { "false" }.to_owned(),
                    c.address.clone().unwrap_or_default(),
                    c.notes.clone().unwrap_or_default(),
                    c.tags.join(","),
                ]);
            } else {
                row.extend((0..12).map(|_| String::new()));
            }
        }
        lines.push(csv_line(&row));
    }
    let stamp = r.now().chrono().format("%Y%m%d_%H%M%S");
    let mut csv = lines.join("\r\n");
    csv.push_str("\r\n");
    Ok((csv, format!("clients_export_{stamp}.csv")))
}

pub async fn export(c: Ctx, Query(which): Query<Which>) -> Result<Response> {
    let user = c.user()?;
    // Same default as the list: no status means all clients.
    let status = match which.status.as_deref().map(str::trim) {
        None | Some("") | Some("all") => None,
        Some(other) => Some(ClientStatus::parse(other)?),
    };
    let search = which
        .q
        .or(which.search)
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty());
    let (csv, filename) = c
        .read(move |r| export_csv(r, &user, status, search.as_deref()))
        .await?;
    let mut response = csv.into_response();
    response.headers_mut().insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("text/csv; charset=utf-8"),
    );
    let disposition = format!("attachment; filename=\"{filename}\"");
    response.headers_mut().insert(
        header::CONTENT_DISPOSITION,
        HeaderValue::from_str(&disposition).map_err(Error::internal)?,
    );
    Ok(response)
}

// ==================== Portal email + invoice ====================

pub async fn send_portal_password_email(c: Ctx, Path(id): Path<i64>) -> Result<Json<Value>> {
    let user = c.user()?;
    let email = c
        .write(move |tx| {
            let stored = store::editable_client(tx, &user, id)?;
            if !stored.portal_enabled {
                return Err(Error::invalid("Client portal is not enabled for this client."));
            }
            if stored.portal_username.is_none() {
                return Err(Error::invalid("Portal username is not set for this client."));
            }
            let Some(email) = stored.email.clone() else {
                return Err(Error::invalid(
                    "Client email address is not set. Cannot send password setup email.",
                ));
            };
            let (token, _) = store::set_password_setup_token(tx, id)?;
            let base: String = tx.setting("app_base_url")?;
            let base = base.trim().trim_end_matches('/');
            let url = format!("{base}/client-portal/set-password?token={token}");
            let text = format!(
                "Hello {},\n\nYou have been granted access to the Time Will Bill Client Portal.\n\nTo set your password and access the portal, click this link:\n{url}\n\nThis link will expire in 24 hours.\n",
                stored.name
            );
            tx.mail(&Mail::to(email.clone(), "Set your portal password", text))?;
            Ok(email)
        })
        .await?;
    Ok(Json(json!({
        "success": true,
        "message": format!("Password setup email sent successfully to {email}"),
    })))
}

// ==================== Notes ====================

#[derive(Deserialize)]
pub struct NotesQuery {
    pub page: Option<u32>,
    pub per_page: Option<u32>,
    pub order_by_important: Option<bool>,
}

#[derive(Debug, Deserialize, TS)]
pub struct NoteInput {
    #[serde(default)]
    #[ts(optional)]
    pub content: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub is_important: Option<bool>,
}

#[derive(Debug, Deserialize, TS)]
pub struct NoteChange {
    #[serde(default)]
    #[ts(optional)]
    pub content: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub is_important: Option<bool>,
}

pub async fn list_notes(
    c: Ctx,
    Path(client_id): Path<i64>,
    Query(q): Query<NotesQuery>,
) -> Result<Json<Value>> {
    let user = c.user()?;
    let page = q.page.unwrap_or(1).max(1);
    let per_page = q.per_page.unwrap_or(50).clamp(1, 100);
    let important_first = q.order_by_important.unwrap_or(true);
    let (notes, total) = c
        .read(move |r| {
            let _ = store::visible_client(r, &user, client_id)?;
            let notes = store::notes_of_client(
                r,
                &user,
                client_id,
                important_first,
                Some(per_page),
                (page - 1) * per_page,
            )?;
            let total = store::count_notes_of_client(r, client_id)?;
            Ok((notes, total))
        })
        .await?;
    let items = notes.clone();
    let reply = json!({
        "success": true,
        "items": items,
        "notes": notes,
        "total": total,
        "page": page,
        "per_page": per_page,
        "pagination": pagination(page, per_page, total),
    });
    Ok(Json(reply))
}

pub async fn create_note(
    c: Ctx,
    Path(client_id): Path<i64>,
    Json(input): Json<NoteInput>,
) -> Result<(StatusCode, Json<Value>)> {
    let user = c.user()?;
    let content = input.content.unwrap_or_default();
    let important = input.is_important.unwrap_or(false);
    let note = c
        .write(move |tx| store::create_note(tx, &user, client_id, &content, important))
        .await?;
    Ok((
        StatusCode::CREATED,
        Json(json!({"message": "Client note created successfully", "note": note})),
    ))
}

pub async fn get_note(c: Ctx, Path(note_id): Path<i64>) -> Result<Json<Value>> {
    let user = c.user()?;
    let note = c
        .read(move |r| store::visible_note(r, &user, note_id).map(|(n, _)| n))
        .await?;
    Ok(Json(json!({"success": true, "note": note})))
}

pub async fn update_note(
    c: Ctx,
    Path(note_id): Path<i64>,
    Json(input): Json<NoteChange>,
) -> Result<Json<Value>> {
    let user = c.user()?;
    let content = input.content;
    let important = input.is_important;
    let note = c
        .write(move |tx| store::update_note(tx, &user, note_id, content.as_deref(), important))
        .await?;
    Ok(Json(
        json!({"success": true, "message": "Client note updated successfully", "note": note}),
    ))
}

pub async fn delete_note(c: Ctx, Path(note_id): Path<i64>) -> Result<Json<Value>> {
    let user = c.user()?;
    c.write(move |tx| store::delete_note(tx, &user, note_id))
        .await?;
    Ok(Json(json!({"message": "Client note deleted successfully"})))
}

pub async fn toggle_important(
    c: Ctx,
    Path((client_id, note_id)): Path<(i64, i64)>,
) -> Result<Json<Value>> {
    let user = c.user()?;
    let note = c
        .write(move |tx| store::toggle_note_important(tx, &user, client_id, note_id))
        .await?;
    Ok(Json(
        json!({"success": true, "is_important": note.is_important, "note": note}),
    ))
}

#[derive(Deserialize)]
pub struct ImportantQuery {
    pub client_id: Option<i64>,
}

pub async fn important_notes(c: Ctx, Query(q): Query<ImportantQuery>) -> Result<Json<Value>> {
    let user = c.user()?;
    let client_id = q.client_id;
    let notes = c
        .read(move |r| store::notes_visible(r, &user, true, client_id, None, None))
        .await?;
    Ok(Json(json!({"success": true, "notes": notes})))
}

#[derive(Deserialize)]
pub struct LimitQuery {
    pub limit: Option<i64>,
}

pub async fn recent_notes(c: Ctx, Query(q): Query<LimitQuery>) -> Result<Json<Value>> {
    let user = c.user()?;
    let limit = Some(q.limit.unwrap_or(10));
    let notes = c
        .read(move |r| store::notes_visible(r, &user, false, None, None, limit))
        .await?;
    Ok(Json(json!({"success": true, "notes": notes})))
}

pub async fn user_notes(
    c: Ctx,
    Path(user_id): Path<i64>,
    Query(q): Query<LimitQuery>,
) -> Result<Json<Value>> {
    let user = c.user()?;
    if !user.is_admin && user.id != user_id {
        return Err(forbidden("Permission denied"));
    }
    let limit = q.limit;
    let notes = c
        .read(move |r| store::notes_visible(r, &user, false, None, Some(user_id), limit))
        .await?;
    Ok(Json(json!({"success": true, "notes": notes})))
}

// ==================== Contacts ====================

#[derive(Debug, Deserialize, TS)]
pub struct ContactInput {
    #[serde(default)]
    #[ts(optional)]
    pub first_name: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub last_name: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub email: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub phone: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub mobile: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub title: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub department: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub role: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub is_primary: Option<bool>,
    #[serde(default)]
    #[ts(optional)]
    pub address: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub notes: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub tags: Option<String>,
}

#[derive(Debug, Deserialize, TS)]
pub struct ContactChange {
    #[serde(default)]
    #[ts(optional)]
    pub first_name: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub last_name: Option<String>,
    #[serde(default, deserialize_with = "double")]
    #[ts(optional)]
    pub email: Option<Option<String>>,
    #[serde(default, deserialize_with = "double")]
    #[ts(optional)]
    pub phone: Option<Option<String>>,
    #[serde(default, deserialize_with = "double")]
    #[ts(optional)]
    pub mobile: Option<Option<String>>,
    #[serde(default, deserialize_with = "double")]
    #[ts(optional)]
    pub title: Option<Option<String>>,
    #[serde(default, deserialize_with = "double")]
    #[ts(optional)]
    pub department: Option<Option<String>>,
    #[serde(default, deserialize_with = "double")]
    #[ts(optional)]
    pub role: Option<Option<String>>,
    #[serde(default)]
    #[ts(optional)]
    pub is_primary: Option<bool>,
    #[serde(default, deserialize_with = "double")]
    #[ts(optional)]
    pub address: Option<Option<String>>,
    #[serde(default, deserialize_with = "double")]
    #[ts(optional)]
    pub notes: Option<Option<String>>,
    #[serde(default, deserialize_with = "double")]
    #[ts(optional)]
    pub tags: Option<Option<String>>,
}

pub async fn list_contacts(c: Ctx, Path(client_id): Path<i64>) -> Result<Json<Value>> {
    let user = c.user()?;
    let contacts = c
        .read(move |r| {
            let _ = store::visible_client(r, &user, client_id)?;
            store::active_contacts(r, Some(client_id))
        })
        .await?;
    Ok(Json(json!({"contacts": contacts})))
}

pub async fn create_contact(
    c: Ctx,
    Path(client_id): Path<i64>,
    Json(input): Json<ContactInput>,
) -> Result<(StatusCode, Json<Value>)> {
    let user = c.user()?;
    let fields = ContactFields {
        first_name: input.first_name.unwrap_or_default(),
        last_name: input.last_name.unwrap_or_default(),
        email: input.email,
        phone: input.phone,
        mobile: input.mobile,
        title: input.title,
        department: input.department,
        role: input.role,
        is_primary: input.is_primary.unwrap_or(false),
        address: input.address,
        notes: input.notes,
        tags: input.tags,
    };
    let contact = c
        .write(move |tx| store::create_contact(tx, &user, client_id, fields))
        .await?;
    Ok((
        StatusCode::CREATED,
        Json(json!({"message": "Contact created successfully", "contact": contact})),
    ))
}

pub async fn get_contact(c: Ctx, Path(contact_id): Path<i64>) -> Result<Json<Value>> {
    let user = c.user()?;
    let contact = c
        .read(move |r| {
            let contact = store::contact_by_id(r, contact_id)?
                .ok_or_else(|| Error::not_found("Contact not found"))?;
            let _ = store::visible_client(r, &user, contact.client_id)
                .map_err(|_| Error::not_found("Contact not found"))?;
            Ok(contact)
        })
        .await?;
    Ok(Json(json!({"contact": contact})))
}

pub async fn update_contact(
    c: Ctx,
    Path(contact_id): Path<i64>,
    Json(input): Json<ContactChange>,
) -> Result<Json<Value>> {
    let user = c.user()?;
    let edit = ContactEdit {
        first_name: input.first_name,
        last_name: input.last_name,
        email: input.email,
        phone: input.phone,
        mobile: input.mobile,
        title: input.title,
        department: input.department,
        role: input.role,
        is_primary: input.is_primary,
        address: input.address,
        notes: input.notes,
        tags: input.tags,
    };
    let contact = c
        .write(move |tx| store::update_contact(tx, &user, contact_id, edit))
        .await?;
    Ok(Json(
        json!({"message": "Contact updated successfully", "contact": contact}),
    ))
}

pub async fn delete_contact(c: Ctx, Path(contact_id): Path<i64>) -> Result<Json<Value>> {
    let user = c.user()?;
    c.write(move |tx| store::delete_contact(tx, &user, contact_id))
        .await?;
    Ok(Json(json!({"message": "Contact deleted successfully"})))
}

pub async fn set_primary_contact(c: Ctx, Path(contact_id): Path<i64>) -> Result<Json<Value>> {
    let user = c.user()?;
    let contact = c
        .write(move |tx| store::set_primary_contact(tx, &user, contact_id))
        .await?;
    Ok(Json(
        json!({"message": "Contact set as primary", "contact": contact}),
    ))
}

pub async fn list_communications(c: Ctx, Path(contact_id): Path<i64>) -> Result<Json<Value>> {
    let user = c.user()?;
    let communications = c
        .read(move |r| {
            let contact = store::contact_by_id(r, contact_id)?
                .ok_or_else(|| Error::not_found("Contact not found"))?;
            let _ = store::visible_client(r, &user, contact.client_id)
                .map_err(|_| Error::not_found("Contact not found"))?;
            store::communications_of(r, contact_id, 100)
        })
        .await?;
    Ok(Json(json!({"communications": communications})))
}

fn parse_time(field: &'static str, text: &str) -> Result<Instant> {
    let t = text.trim();
    if let Ok(instant) = Instant::parse(t) {
        return Ok(instant);
    }
    if let Ok(date) = Date::parse(t) {
        return Instant::parse(&format!("{date}T00:00:00Z"));
    }
    if t.len() == 16
        && let Ok(instant) = Instant::parse(&format!("{t}:00Z"))
    {
        return Ok(instant);
    }
    Err(Error::field(
        field,
        "Enter a date and time, like 2026-03-04T09:30:00Z.",
    ))
}

#[derive(Debug, Deserialize, TS)]
pub struct CommunicationInput {
    #[serde(rename = "type", default)]
    #[ts(optional)]
    pub kind: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub subject: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub content: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub direction: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub status: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub communication_date: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub follow_up_date: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub related_project_id: Option<i64>,
    #[serde(default)]
    #[ts(optional)]
    pub related_quote_id: Option<i64>,
    #[serde(default)]
    #[ts(optional)]
    pub related_deal_id: Option<i64>,
}

pub async fn create_communication(
    c: Ctx,
    Path(contact_id): Path<i64>,
    Json(input): Json<CommunicationInput>,
) -> Result<(StatusCode, Json<Value>)> {
    let user = c.user()?;
    let communication_date = match input.communication_date.as_deref().map(str::trim) {
        Some(t) if !t.is_empty() => Some(parse_time("communication_date", t)?),
        _ => None,
    };
    let follow_up_date = match input.follow_up_date.as_deref().map(str::trim) {
        Some(t) if !t.is_empty() => Some(parse_time("follow_up_date", t)?),
        _ => None,
    };
    let new = NewCommunication {
        contact_id,
        kind: input.kind.unwrap_or_else(|| "note".to_owned()),
        subject: input.subject,
        content: input.content,
        direction: input.direction.unwrap_or_else(|| "outbound".to_owned()),
        status: input.status,
        communication_date,
        follow_up_date,
        related_project_id: input.related_project_id,
        related_quote_id: input.related_quote_id,
        related_deal_id: input.related_deal_id,
    };
    let communication = c
        .write(move |tx| store::create_communication(tx, &user, new))
        .await?;
    Ok((
        StatusCode::CREATED,
        Json(json!({"message": "Communication created", "communication": communication})),
    ))
}

// ==================== Communication templates ====================

#[derive(Debug, Deserialize, TS)]
pub struct TemplateInput {
    #[serde(default)]
    #[ts(optional)]
    pub name: Option<String>,
    #[serde(rename = "type", default)]
    #[ts(optional)]
    pub kind: Option<String>,
    #[serde(default, deserialize_with = "double")]
    #[ts(optional)]
    pub subject: Option<Option<String>>,
    #[serde(default, deserialize_with = "double")]
    #[ts(optional)]
    pub content: Option<Option<String>>,
    #[serde(default)]
    #[ts(optional)]
    pub direction: Option<String>,
}

pub async fn list_templates(c: Ctx) -> Result<Json<Value>> {
    let _ = c.user()?;
    let templates = c.read(store::active_templates).await?;
    Ok(Json(json!({"templates": templates})))
}

pub async fn get_template(c: Ctx, Path(id): Path<i64>) -> Result<Json<Value>> {
    let _ = c.user()?;
    let template = c.read(move |r| store::template_by_id(r, id)).await?;
    Ok(Json(json!({"template": template})))
}

pub async fn create_template(
    c: Ctx,
    Json(input): Json<TemplateInput>,
) -> Result<(StatusCode, Json<Value>)> {
    let user = c.user()?;
    let fields = TemplateFields {
        name: input.name.unwrap_or_default(),
        kind: input.kind,
        subject: input.subject,
        content: input.content,
        direction: input.direction,
    };
    let template = c
        .write(move |tx| store::create_template(tx, &user, fields))
        .await?;
    Ok((
        StatusCode::CREATED,
        Json(json!({"message": "Template created", "template": template})),
    ))
}

pub async fn update_template(
    c: Ctx,
    Path(id): Path<i64>,
    Json(input): Json<TemplateInput>,
) -> Result<Json<Value>> {
    let _ = c.user()?;
    let fields = TemplateFields {
        name: input.name.unwrap_or_default(),
        kind: input.kind,
        subject: input.subject,
        content: input.content,
        direction: input.direction,
    };
    let template = c
        .write(move |tx| store::update_template(tx, id, fields))
        .await?;
    Ok(Json(
        json!({"message": "Template updated", "template": template}),
    ))
}

// ==================== Attachments ====================

const ATTACHMENT_RULES: twb_core::files::Rules = twb_core::files::Rules {
    max_bytes: 10 * 1024 * 1024,
    extensions: &[
        "png", "jpg", "jpeg", "gif", "webp", "svg", "pdf", "doc", "docx", "txt", "rtf", "xls",
        "xlsx", "zip", "rar", "odt", "ods", "csv",
    ],
};

pub async fn list_attachments(c: Ctx, Path(client_id): Path<i64>) -> Result<Json<Value>> {
    let user = c.user()?;
    let attachments = c
        .read(move |r| {
            let _ = store::visible_client(r, &user, client_id)?;
            store::attachments_of(r, client_id)
        })
        .await?;
    Ok(Json(json!({"attachments": attachments})))
}

pub async fn upload_attachment(
    c: Ctx,
    Path(client_id): Path<i64>,
    upload: Upload,
) -> Result<(StatusCode, Json<Value>)> {
    let user = c.user()?;
    let checker = user.clone();
    c.read(move |r| store::editable_client(r, &checker, client_id).map(|_| ()))
        .await?;
    let file = upload
        .files
        .iter()
        .find(|f| f.field == "file")
        .or_else(|| upload.files.first());
    let Some(file) = file else {
        return Err(Error::field("file", "No file provided"));
    };
    if file.name.trim().is_empty() {
        return Err(Error::field("file", "No file selected"));
    }
    let mut description = upload.fields.get("description").cloned();
    let mut visible = upload
        .fields
        .get("is_visible_to_client")
        .is_some_and(|v| matches!(v.as_str(), "true" | "on" | "1"));
    if let Some(data) = upload.fields.get("data")
        && let Ok(Value::Object(map)) = serde_json::from_str::<Value>(data)
    {
        if let Some(text) = map.get("description").and_then(Value::as_str) {
            description = Some(text.to_owned());
        }
        if let Some(value) = map.get("is_visible_to_client") {
            visible = value.as_bool().unwrap_or_else(|| {
                value
                    .as_str()
                    .is_some_and(|s| matches!(s, "true" | "on" | "1"))
            });
        }
    }
    let stored = c
        .app
        .files()
        .save(
            "client_attachments",
            &file.name,
            &file.bytes,
            ATTACHMENT_RULES,
        )
        .await?;
    let filename = stored
        .path
        .rsplit('/')
        .next()
        .unwrap_or(&stored.name)
        .to_owned();
    let new = NewAttachment {
        client_id,
        filename,
        original_filename: stored.name.clone(),
        file_path: stored.path.clone(),
        file_size: stored.size as i64,
        mime_type: Some(stored.mime.to_owned()),
        description: rules::clean(description.as_deref().unwrap_or("")),
        is_visible_to_client: visible,
        uploaded_by: user.id,
    };
    match c
        .write(move |tx| store::create_attachment(tx, new, &user))
        .await
    {
        Ok(attachment) => Ok((
            StatusCode::CREATED,
            Json(json!({"message": "Attachment uploaded successfully", "attachment": attachment})),
        )),
        Err(e) => {
            let _ = c.app.files().delete(&stored.path).await;
            Err(e)
        }
    }
}

pub async fn download_attachment(c: Ctx, Path(id): Path<i64>) -> Result<Response> {
    let user = c.user()?;
    let (path, name) = c
        .read(move |r| {
            let (client_id, path, name) = store::attachment_file(r, id)?
                .ok_or_else(|| Error::not_found("Attachment not found"))?;
            let _ = store::visible_client(r, &user, client_id)
                .map_err(|_| Error::not_found("Attachment not found"))?;
            Ok((path, name))
        })
        .await?;
    c.app.files().download(&path, &name).await
}

pub async fn delete_attachment(c: Ctx, Path(id): Path<i64>) -> Result<StatusCode> {
    let user = c.user()?;
    let (path, _) = c
        .write(move |tx| store::delete_attachment(tx, &user, id))
        .await?;
    let _ = c.app.files().delete(&path).await;
    Ok(StatusCode::NO_CONTENT)
}

// ==================== Messages ====================

pub async fn list_messages(c: Ctx, Path(id): Path<i64>) -> Result<Json<Value>> {
    let user = c.user()?;
    let messages = c
        .write(move |tx| {
            let _ = store::visible_client(tx, &user, id)?;
            store::mark_thread_read(tx, id)?;
            store::messages_of(tx, id, None)
        })
        .await?;
    Ok(Json(json!({"messages": messages, "unread_count": 0})))
}

#[derive(Debug, Deserialize, TS)]
pub struct MessageInput {
    #[serde(default)]
    #[ts(optional)]
    pub body: Option<String>,
}

pub async fn send_message(
    c: Ctx,
    Path(id): Path<i64>,
    Json(input): Json<MessageInput>,
) -> Result<(StatusCode, Json<Value>)> {
    let user = c.user()?;
    let body = input.body.unwrap_or_default();
    let message = c
        .write(move |tx| store::send_message(tx, &user, id, &body))
        .await?;
    Ok((
        StatusCode::CREATED,
        Json(json!({"success": true, "message": message})),
    ))
}

pub async fn poll_messages(
    c: Ctx,
    Path(id): Path<i64>,
    Query(q): Query<PollQuery>,
) -> Result<Json<Value>> {
    let user = c.user()?;
    let messages = c
        .read(move |r| {
            let _ = store::visible_client(r, &user, id)?;
            store::messages_of(r, id, q.after_id)
        })
        .await?;
    Ok(Json(json!({"messages": messages})))
}
