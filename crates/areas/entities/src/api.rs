//! The doors of the Legal entities and Client legal entities modules.
//!
//! Old pages: /admin/legal-entities, /admin/legal-entities/new, /admin/legal-entities/<id>,
//! /admin/legal-entities/<id>/accounts/..., /admin/legal-entities/<id>/series/...,
//! /admin/legal-entities/<id>/preview-pdf, /clients/<id>/legal-entities/... and
//! /invoices/number-preview (used by the invoice forms).

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use ts_rs::TS;
use twb_core::axum::http::StatusCode;
use twb_core::axum::response::Response;
use twb_core::rusqlite::OptionalExtension;
use twb_core::serde_json::{Value, json};
use twb_core::{Ctx, Date, Error, Json, ListQuery, Path, Query, Reader, Result, Upload, User};

use crate::forms::{self, ClientFormContext};
use crate::numbering::{self, CheckItem, NumberingContext, SeriesPreview};
use crate::pdf;
use crate::store::{
    self, AccountInput, AccountView, BillingEntity, ClientEntityInput, ClientEntityView,
    ClientRecord, EntityRawInput, PaymentAccount, Series, TemplateOptions,
};

fn sent<'de, D: serde::Deserializer<'de>>(
    d: D,
) -> std::result::Result<Option<Option<String>>, D::Error> {
    Option::<String>::deserialize(d).map(Some)
}

fn opt_i64<'de, D: serde::Deserializer<'de>>(d: D) -> std::result::Result<Option<i64>, D::Error> {
    let value = Option::<Value>::deserialize(d)?;
    int_value(value).map_err(serde::de::Error::custom)
}

fn int_value(value: Option<Value>) -> std::result::Result<Option<i64>, String> {
    let bad = || "Enter a whole number.".to_owned();
    match value {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Number(n)) => n.as_i64().map(Some).ok_or_else(bad),
        Some(Value::String(s)) => {
            let text = s.trim();
            if text.is_empty() {
                Ok(None)
            } else {
                text.parse::<i64>().map(Some).map_err(|_| bad())
            }
        }
        Some(_) => Err(bad()),
    }
}

// --- legal entities -------------------------------------------------------------------------------

/// One entity in the list (GET /api/v1/legal-entities).
#[derive(Debug, Deserialize, TS)]
pub struct EntityInput {
    #[serde(default)]
    #[ts(optional)]
    pub short_name: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub legal_name: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub country: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub registration_number: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub vat_number: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub address: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub email: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub phone: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub website: Option<String>,
    #[serde(default, deserialize_with = "sent")]
    #[ts(optional, type = "string | null")]
    pub pdf_template: Option<Option<String>>,
    #[serde(default)]
    #[ts(optional)]
    pub number_format: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub default_vat_category: Option<String>,
    #[serde(default)]
    #[ts(optional, type = "string | number | null")]
    pub default_tax_rate: Option<Value>,
    #[serde(default)]
    #[ts(optional)]
    pub default_vat_exemption_code: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub default_vat_exemption_reason: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub default_terms: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub numbering: Option<NumberingInput>,
}

impl EntityInput {
    fn raw(&self) -> EntityRawInput {
        EntityRawInput {
            short_name: self.short_name.clone(),
            legal_name: self.legal_name.clone(),
            country: self.country.clone(),
            registration_number: self.registration_number.clone(),
            vat_number: self.vat_number.clone(),
            address: self.address.clone(),
            email: self.email.clone(),
            phone: self.phone.clone(),
            website: self.website.clone(),
            pdf_template: self.pdf_template.clone(),
            default_vat_category: self.default_vat_category.clone(),
            default_tax_rate: self.default_tax_rate.clone(),
            default_vat_exemption_code: self.default_vat_exemption_code.clone(),
            default_vat_exemption_reason: self.default_vat_exemption_reason.clone(),
            default_terms: self.default_terms.clone(),
        }
    }
}

/// The numbering block of the entity page as posted with Save changes.
#[derive(Debug, Clone, Default, Deserialize, TS)]
pub struct NumberingInput {
    #[serde(default)]
    pub posted: bool,
    #[serde(default)]
    pub number_format: Option<String>,
    #[serde(default)]
    pub printed_format: Option<String>,
    #[serde(default)]
    pub reset_yearly: bool,
    #[serde(default)]
    #[ts(type = "Record<string, number | string | null>")]
    pub next_seqs: BTreeMap<String, Value>,
}

/// What the detail and save replies of an entity hold.
#[derive(Debug, Clone, Serialize, TS)]
pub struct EntityRecord {
    pub billing_entity: BillingEntity,
    pub accounts: Vec<AccountView>,
    pub numbering: NumberingContext,
    pub is_used: bool,
    pub templates: TemplateOptions,
    pub warnings: Vec<CheckItem>,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct EntityBrief {
    pub id: i64,
    pub short_name: String,
    pub legal_name: String,
}

fn brief(entity: &BillingEntity) -> EntityBrief {
    EntityBrief {
        id: entity.id,
        short_name: entity.short_name.clone(),
        legal_name: entity.legal_name.clone(),
    }
}

fn entity_record(r: &Reader, id: i64) -> Result<EntityRecord> {
    let entity = store::get_entity(r, id)?;
    Ok(EntityRecord {
        accounts: store::account_views(r, id)?,
        numbering: numbering::numbering_context(r, &entity, None)?,
        is_used: store::entity_is_used(r, id)?,
        templates: store::template_options(r)?,
        warnings: Vec::new(),
        billing_entity: entity,
    })
}

fn numbering_error(errors: Vec<CheckItem>, warnings: Vec<CheckItem>) -> Error {
    let mut error = Error::invalid("Some entries are not right. Please check them.");
    let mut list = Vec::new();
    for item in &errors {
        let mut message = item.message.clone();
        if let Some(use_number) = &item.use_number {
            message.push_str(&format!(" Use {use_number}."));
        }
        error
            .fields
            .entry(item.field.clone())
            .and_modify(|old| {
                old.push(' ');
                old.push_str(&message);
            })
            .or_insert(message);
        list.push(json!({
            "field": item.field,
            "message": item.message,
            "use": item.use_number,
        }));
    }
    let _ = error.extra.insert("numbering_errors", Value::Array(list));
    let _ = error.extra.insert(
        "warnings",
        serde_json::to_value(warnings).unwrap_or(Value::Null),
    );
    error
}

/// `GET /api/v1/legal-entities` (old Admin → Our legal entities).
pub async fn list_entities(c: Ctx, Query(query): Query<ListQuery>) -> Result<Json<Value>> {
    let user = c.user()?;
    let page = c
        .read(move |r| store::page_entities(r, &user, &query))
        .await?;
    Ok(Json(page.also_as("billing_entities")?))
}

/// `GET /api/v1/legal-entities/{id}`: details, accounts, defaults, numbering.
pub async fn get_entity(c: Ctx, Path(id): Path<i64>) -> Result<Json<EntityRecord>> {
    let _user = c.user()?;
    let record = c.read(move |r| entity_record(r, id)).await?;
    Ok(Json(record))
}

/// `GET /api/v1/legal-entities/templates`: the invoice template choices of the Add entity page.
pub async fn templates(c: Ctx) -> Result<Json<TemplateOptions>> {
    let _user = c.user()?;
    let options = c.read(store::template_options).await?;
    Ok(Json(options))
}

/// `POST /api/v1/legal-entities`: a new legal entity (the old Add entity page).
pub async fn create_entity(
    c: Ctx,
    Json(input): Json<EntityInput>,
) -> Result<(StatusCode, Json<EntityRecord>)> {
    let _user = c.user()?;
    let record = c
        .write(move |tx| {
            let raw = input.raw();
            let entity = store::create_entity(tx, &raw, input.number_format.as_deref(), None)?;
            entity_record(tx, entity.id)
        })
        .await?;
    Ok((StatusCode::CREATED, Json(record)))
}

/// `PUT /api/v1/legal-entities/{id}`: details, invoice defaults and numbering of the page together.
pub async fn update_entity(
    c: Ctx,
    Path(id): Path<i64>,
    Json(input): Json<EntityInput>,
) -> Result<Json<EntityRecord>> {
    let _user = c.user()?;
    let record = c
        .write(move |tx| {
            let entity = store::get_entity(tx, id)?;
            let raw = input.raw();
            let values = store::clean_entity_values(tx, &raw, Some(&entity))?;
            let posted = match &input.numbering {
                Some(numbering) if numbering.posted => {
                    let posted = numbering::PostedNumbering {
                        number_format: numbering.number_format.clone(),
                        printed_format: numbering.printed_format.clone(),
                        reset_yearly: numbering.reset_yearly,
                        next_seqs: numbering.next_seqs.clone(),
                    };
                    numbering::posted_default_series(tx, &entity, &posted)?
                }
                _ => None,
            };
            let warnings = posted
                .as_ref()
                .map(|p| p.warnings.clone())
                .unwrap_or_default();
            let errors = posted
                .as_ref()
                .map(|p| p.errors.clone())
                .unwrap_or_default();
            if !errors.is_empty() {
                return Err(numbering_error(errors, warnings));
            }
            let _updated = store::update_entity_values(tx, &entity, &values)?;
            if let Some(posted) = &posted {
                numbering::save_default_series(tx, posted)?;
            }
            let new = store::get_entity(tx, id)?;
            tx.log(
                twb_core::Change::updated("billing_entity", id, &new.short_name)
                    .before(&entity)
                    .after(&new),
            )?;
            let _ = tx.event_for(
                "billing_entity.updated",
                json!({"id": id}),
                &twb_core::Audience::new().permission("manage_settings"),
            );
            let mut record = entity_record(tx, id)?;
            record.warnings = warnings;
            Ok(record)
        })
        .await?;
    Ok(Json(record))
}

/// `POST /api/v1/legal-entities/{id}/archive`: archive or restore.
pub async fn archive_entity(c: Ctx, Path(id): Path<i64>) -> Result<Json<Value>> {
    let _user = c.user()?;
    let entity = c
        .write(move |tx| store::toggle_entity_archive(tx, id))
        .await?;
    Ok(Json(json!({"billing_entity": entity})))
}

/// `DELETE /api/v1/legal-entities/{id}`: only when no invoice uses it.
pub async fn delete_entity(c: Ctx, Path(id): Path<i64>) -> Result<Json<Value>> {
    let _user = c.user()?;
    c.write(move |tx| store::delete_entity(tx, id)).await?;
    Ok(Json(json!({"message": "Legal entity deleted"})))
}

/// `GET /api/v1/legal-entities/{id}/logo`: the current logo picture.
pub async fn get_logo(c: Ctx, Path(id): Path<i64>) -> Result<Response> {
    let _user = c.user()?;
    let path = c
        .read(move |r| {
            let entity = store::get_entity(r, id)?;
            entity
                .logo_filename
                .filter(|p| !p.is_empty())
                .ok_or_else(|| Error::not_found("This legal entity has no logo."))
        })
        .await?;
    let name = path.rsplit('/').next().unwrap_or("logo");
    c.app.files().download(&path, name).await
}

const LOGO_ERROR: &str = "Logo must be a PNG or JPG image";

/// `POST /api/v1/legal-entities/{id}/logo`: upload a logo (multipart field `logo`).
pub async fn upload_logo(c: Ctx, Path(id): Path<i64>, upload: Upload) -> Result<Json<Value>> {
    let _user = c.user()?;
    let file = upload
        .files
        .into_iter()
        .find(|f| f.field == "logo")
        .filter(|f| !f.name.is_empty())
        .ok_or_else(|| Error::field("logo", LOGO_ERROR))?;
    if crate::rules::logo_extension(&file.name).is_none() {
        return Err(Error::field("logo", LOGO_ERROR));
    }
    // Refuse a missing entity before a file is stored, and remove the file if the write fails.
    c.read(move |r| store::get_entity(r, id)).await?;
    let stored = c
        .app
        .files()
        .save(
            "logos",
            &file.name,
            &file.bytes,
            twb_core::files::Rules::IMAGES,
        )
        .await
        .map_err(|_| Error::field("logo", LOGO_ERROR))?;
    let path = stored.path.clone();
    let cleanup = path.clone();
    let result = c
        .write(move |tx| {
            let entity = store::get_entity(tx, id)?;
            store::set_entity_logo(tx, &entity, Some(&path))
        })
        .await;
    match result {
        Ok(entity) => Ok(Json(json!({"billing_entity": entity}))),
        Err(e) => {
            let _ = c.app.files().delete(&cleanup).await;
            Err(e)
        }
    }
}

/// `DELETE /api/v1/legal-entities/{id}/logo`: drop the current logo (the file stays for old invoices).
pub async fn remove_logo(c: Ctx, Path(id): Path<i64>) -> Result<Json<Value>> {
    let _user = c.user()?;
    let entity = c
        .write(move |tx| {
            let entity = store::get_entity(tx, id)?;
            store::set_entity_logo(tx, &entity, None)
        })
        .await?;
    Ok(Json(json!({"billing_entity": entity})))
}

/// `GET /api/v1/legal-entities/{id}/preview-pdf?template=`: a trial invoice from this entity.
pub async fn preview_pdf(
    c: Ctx,
    Path(id): Path<i64>,
    Query(query): Query<PreviewQuery>,
) -> Result<Response> {
    let _user = c.user()?;
    pdf::preview_pdf(&c, id, query.template).await
}

#[derive(Debug, Default, Deserialize)]
pub struct PreviewQuery {
    template: Option<String>,
}

// --- payment accounts -----------------------------------------------------------------------------

#[derive(Debug, Clone, Default, Deserialize, TS)]
pub struct AccountInputDto {
    #[serde(default)]
    #[ts(optional)]
    pub currency: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub iban: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub bank_name: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub status: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub details_text: Option<String>,
}

impl From<&AccountInputDto> for AccountInput {
    fn from(input: &AccountInputDto) -> AccountInput {
        AccountInput {
            currency: input.currency.clone(),
            iban: input.iban.clone(),
            bank_name: input.bank_name.clone(),
            status: input.status.clone(),
            details_text: input.details_text.clone(),
        }
    }
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct AccountPage {
    pub payment_account: AccountView,
    pub entity: EntityBrief,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct AccountListReply {
    pub accounts: Vec<AccountView>,
    pub entity: EntityBrief,
}

/// `GET /api/v1/legal-entities/{entity_id}/accounts`
pub async fn list_accounts(c: Ctx, Path(entity_id): Path<i64>) -> Result<Json<AccountListReply>> {
    let _user = c.user()?;
    let reply = c
        .read(move |r| {
            let entity = store::get_entity(r, entity_id)?;
            Ok(AccountListReply {
                accounts: store::account_views(r, entity_id)?,
                entity: brief(&entity),
            })
        })
        .await?;
    Ok(Json(reply))
}

/// `GET /api/v1/legal-entities/{entity_id}/accounts/{account_id}`: the Edit account page.
pub async fn get_account(
    c: Ctx,
    Path((entity_id, account_id)): Path<(i64, i64)>,
) -> Result<Json<AccountPage>> {
    let _user = c.user()?;
    let reply = c
        .read(move |r| {
            let entity = store::get_entity(r, entity_id)?;
            let account = store::get_account(r, entity_id, account_id)?;
            let used = store::account_is_used(r, account.id)?;
            Ok(AccountPage {
                payment_account: AccountView::of(&account, used),
                entity: brief(&entity),
            })
        })
        .await?;
    Ok(Json(reply))
}

/// `POST /api/v1/legal-entities/{entity_id}/accounts`: a new payment account.
pub async fn create_account(
    c: Ctx,
    Path(entity_id): Path<i64>,
    Json(input): Json<AccountInputDto>,
) -> Result<(StatusCode, Json<AccountPage>)> {
    let _user = c.user()?;
    let reply = c
        .write(move |tx| {
            let entity = store::get_entity(tx, entity_id)?;
            let account = store::create_account(tx, entity_id, &AccountInput::from(&input))?;
            Ok(AccountPage {
                payment_account: AccountView::of(&account, false),
                entity: brief(&entity),
            })
        })
        .await?;
    Ok((StatusCode::CREATED, Json(reply)))
}

/// `PUT /api/v1/legal-entities/{entity_id}/accounts/{account_id}`: save a payment account.
pub async fn update_account(
    c: Ctx,
    Path((entity_id, account_id)): Path<(i64, i64)>,
    Json(input): Json<AccountInputDto>,
) -> Result<Json<AccountPage>> {
    let _user = c.user()?;
    let reply = c
        .write(move |tx| {
            let entity = store::get_entity(tx, entity_id)?;
            let account =
                store::update_account(tx, entity_id, account_id, &AccountInput::from(&input))?;
            let used = store::account_is_used(tx, account.id)?;
            Ok(AccountPage {
                payment_account: AccountView::of(&account, used),
                entity: brief(&entity),
            })
        })
        .await?;
    Ok(Json(reply))
}

/// `POST /api/v1/legal-entities/{entity_id}/accounts/{account_id}/archive`
pub async fn archive_account(
    c: Ctx,
    Path((entity_id, account_id)): Path<(i64, i64)>,
) -> Result<Json<AccountPage>> {
    let _user = c.user()?;
    let reply = c
        .write(move |tx| {
            let entity = store::get_entity(tx, entity_id)?;
            let account = store::toggle_account_archive(tx, entity_id, account_id)?;
            let used = store::account_is_used(tx, account.id)?;
            Ok(AccountPage {
                payment_account: AccountView::of(&account, used),
                entity: brief(&entity),
            })
        })
        .await?;
    Ok(Json(reply))
}

/// `DELETE /api/v1/legal-entities/{entity_id}/accounts/{account_id}`
pub async fn delete_account(
    c: Ctx,
    Path((entity_id, account_id)): Path<(i64, i64)>,
) -> Result<Json<Value>> {
    let _user = c.user()?;
    c.write(move |tx| store::delete_account(tx, entity_id, account_id))
        .await?;
    Ok(Json(json!({"message": "Payment account deleted"})))
}

// --- number series --------------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, TS)]
pub struct ClientChoice {
    pub id: i64,
    pub name: String,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct ClientEntityChoice {
    pub id: i64,
    pub legal_name: String,
}

/// The Add / Edit series page data (old `_render_series`).
#[derive(Debug, Clone, Serialize, TS)]
pub struct SeriesFormData {
    pub entity: EntityBrief,
    pub series: Option<Series>,
    pub next_seq: i64,
    pub preview: Option<SeriesPreview>,
    pub clients: Vec<ClientChoice>,
    pub client_entities: BTreeMap<String, Vec<ClientEntityChoice>>,
    pub client_entities_on: bool,
    pub kept_bill_to: String,
}

fn series_form_data(
    r: &Reader,
    entity: &BillingEntity,
    series: Option<Series>,
) -> Result<SeriesFormData> {
    let mut clients: Vec<ClientChoice> = {
        let mut q =
            r.prepare("SELECT id, name FROM clients WHERE status = 'active' ORDER BY name, id")?;
        let rows = q.query_map([], |row| {
            Ok(ClientChoice {
                id: row.get(0)?,
                name: row.get(1)?,
            })
        })?;
        rows.collect::<twb_core::rusqlite::Result<_>>()?
    };
    if let Some(series) = &series
        && let Some(client_id) = series.client_id
        && !clients.iter().any(|c| c.id == client_id)
        && let Some(name) = r
            .query_row(
                "SELECT name FROM clients WHERE id = ?1",
                [client_id],
                |row| row.get::<_, String>(0),
            )
            .optional()?
    {
        clients.push(ClientChoice {
            id: client_id,
            name: name.clone(),
        });
        let _ = name;
    }
    let ids: Vec<i64> = clients.iter().map(|c| c.id).collect();
    let choices = numbering::client_entity_choices(r, &ids)?;
    let client_entities: BTreeMap<String, Vec<ClientEntityChoice>> = choices
        .into_iter()
        .map(|(client_id, list)| {
            (
                client_id.to_string(),
                list.into_iter()
                    .map(|(id, legal_name)| ClientEntityChoice { id, legal_name })
                    .collect(),
            )
        })
        .collect();
    let on = store::client_entities_on(r)?;
    let preview = match &series {
        Some(s) if s.id != 0 && !s.number_format.is_empty() => {
            Some(numbering::series_preview(r, s, None, None, None)?)
        }
        _ => None,
    };
    let kept_bill_to = match &series {
        Some(s) if !on && s.client_entity_id.is_some() => {
            numbering::client_entity_name(r, s.client_entity_id)?
        }
        _ => String::new(),
    };
    let next_seq = numbering::series_form_next_seq(r, series.as_ref())?;
    Ok(SeriesFormData {
        entity: brief(entity),
        series,
        next_seq,
        preview,
        clients,
        client_entities,
        client_entities_on: on,
        kept_bill_to,
    })
}

/// `GET /api/v1/legal-entities/{entity_id}/series/choices`: the Add series page.
pub async fn series_choices(c: Ctx, Path(entity_id): Path<i64>) -> Result<Json<SeriesFormData>> {
    let _user = c.user()?;
    let data = c
        .read(move |r| {
            let entity = store::get_entity(r, entity_id)?;
            series_form_data(r, &entity, None)
        })
        .await?;
    Ok(Json(data))
}

/// `GET /api/v1/legal-entities/{entity_id}/series/{series_id}`: the Edit series page.
pub async fn get_series_form(
    c: Ctx,
    Path((entity_id, series_id)): Path<(i64, i64)>,
) -> Result<Json<SeriesFormData>> {
    let _user = c.user()?;
    let data = c
        .read(move |r| {
            let entity = store::get_entity(r, entity_id)?;
            let series = store::get_series(r, entity_id, series_id)?;
            if series.client_id.is_none() {
                return Err(Error::invalid(
                    "The default series is edited on the entity page",
                ));
            }
            series_form_data(r, &entity, Some(series))
        })
        .await?;
    Ok(Json(data))
}

#[derive(Debug, Clone, Default, Deserialize, TS)]
pub struct SeriesInput {
    #[serde(default, deserialize_with = "opt_i64")]
    #[ts(optional, type = "number | null")]
    pub client_id: Option<i64>,
    #[serde(default, deserialize_with = "opt_i64")]
    #[ts(optional, type = "number | null")]
    pub client_entity_id: Option<i64>,
    #[serde(default)]
    #[ts(optional)]
    pub number_format: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub printed_format: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub status: Option<String>,
    #[serde(default, deserialize_with = "opt_i64")]
    #[ts(optional, type = "number | null")]
    pub next_seq_0: Option<i64>,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct SeriesReply {
    pub series: Series,
    pub warnings: Vec<CheckItem>,
}

fn clean_format(value: Option<&str>, limit: usize, fallback: &str) -> String {
    crate::rules::clean_field(value, Some(limit)).unwrap_or_else(|| fallback.to_owned())
}

/// `POST /api/v1/legal-entities/{entity_id}/series`: a series for a client.
pub async fn create_series(
    c: Ctx,
    Path(entity_id): Path<i64>,
    Json(input): Json<SeriesInput>,
) -> Result<(StatusCode, Json<SeriesReply>)> {
    let _user = c.user()?;
    let reply = c
        .write(move |tx| {
            let _entity = store::get_entity(tx, entity_id)?;
            let Some(client_id) = input.client_id else {
                return Err(
                    Error::invalid("Choose a client").and_field("client_id", "Choose a client")
                );
            };
            let bill_to = input.client_entity_id;
            if let Some(bill_to_id) = bill_to
                && numbering::client_entity_owner(tx, bill_to_id)? != Some(client_id)
            {
                return Err(
                    Error::invalid("That legal entity is not one of this client's").and_field(
                        "client_entity_id",
                        "That legal entity is not one of this client's",
                    ),
                );
            }
            let status = crate::rules::status_or_active(input.status.as_deref());
            let number_format = clean_format(input.number_format.as_deref(), 120, "");
            let printed_format = clean_format(
                input.printed_format.as_deref(),
                120,
                crate::rules::DEFAULT_PRINTED_FORMAT,
            );
            let outcome = store::save_series(
                tx,
                entity_id,
                None,
                client_id,
                bill_to,
                &number_format,
                &printed_format,
                status,
                input.next_seq_0,
            )?;
            if !outcome.errors.is_empty() {
                return Err(numbering_error(outcome.errors, outcome.warnings));
            }
            let series = outcome
                .saved
                .ok_or_else(|| Error::internal("series not saved"))?;
            Ok(SeriesReply {
                series,
                warnings: outcome.warnings,
            })
        })
        .await?;
    Ok((StatusCode::CREATED, Json(reply)))
}

/// `PUT /api/v1/legal-entities/{entity_id}/series/{series_id}`: save a series.
pub async fn update_series(
    c: Ctx,
    Path((entity_id, series_id)): Path<(i64, i64)>,
    Json(input): Json<SeriesInput>,
) -> Result<Json<SeriesReply>> {
    let _user = c.user()?;
    let reply = c
        .write(move |tx| {
            let _entity = store::get_entity(tx, entity_id)?;
            let existing = store::get_series(tx, entity_id, series_id)?;
            if existing.client_id.is_none() {
                return Err(Error::invalid(
                    "The default series is edited on the entity page",
                ));
            }
            let Some(client_id) = input.client_id else {
                return Err(
                    Error::invalid("Choose a client").and_field("client_id", "Choose a client")
                );
            };
            let mut bill_to = input.client_entity_id;
            if !store::client_entities_on(tx)? && existing.client_id == Some(client_id) {
                // The form has no Bill to while the module is off: the series keeps what it was made for
                bill_to = existing.client_entity_id;
            } else if let Some(bill_to_id) = bill_to
                && numbering::client_entity_owner(tx, bill_to_id)? != Some(client_id)
            {
                return Err(
                    Error::invalid("That legal entity is not one of this client's").and_field(
                        "client_entity_id",
                        "That legal entity is not one of this client's",
                    ),
                );
            }
            let status = crate::rules::status_or_active(input.status.as_deref());
            let number_format = clean_format(input.number_format.as_deref(), 120, "");
            let printed_format = clean_format(
                input.printed_format.as_deref(),
                120,
                crate::rules::DEFAULT_PRINTED_FORMAT,
            );
            let outcome = store::save_series(
                tx,
                entity_id,
                Some(&existing),
                client_id,
                bill_to,
                &number_format,
                &printed_format,
                status,
                input.next_seq_0,
            )?;
            if !outcome.errors.is_empty() {
                return Err(numbering_error(outcome.errors, outcome.warnings));
            }
            let series = outcome
                .saved
                .ok_or_else(|| Error::internal("series not saved"))?;
            Ok(SeriesReply {
                series,
                warnings: outcome.warnings,
            })
        })
        .await?;
    Ok(Json(reply))
}

// --- number preview (old /invoices/number-preview) -----------------------------------------------

#[derive(Debug, Default, Deserialize)]
pub struct NumberPreviewQuery {
    client_id: Option<String>,
    client_entity_id: Option<String>,
    issue_date: Option<String>,
    period_end: Option<String>,
    invoice_id: Option<String>,
    number: Option<String>,
    printed: Option<String>,
}

fn parse_query_id(value: Option<&str>) -> Result<Option<i64>> {
    let Some(text) = value.map(str::trim).filter(|t| !t.is_empty()) else {
        return Ok(None);
    };
    text.parse::<i64>()
        .map(Some)
        .map_err(|_| Error::invalid("Enter a whole number."))
}

fn parse_query_date(value: Option<&str>) -> Result<Option<Date>> {
    match value.map(str::trim).filter(|t| !t.is_empty()) {
        None => Ok(None),
        Some(text) => Date::parse(text).map(Some),
    }
}

/// `GET /api/v1/legal-entities/{entity_id}/number-preview`: the Number row of step 1 (JSON, nothing written).
pub async fn number_preview(
    c: Ctx,
    Path(entity_id): Path<i64>,
    Query(query): Query<NumberPreviewQuery>,
) -> Result<Json<Value>> {
    let user = c.user()?;
    let client_id = parse_query_id(query.client_id.as_deref())?;
    let client_entity_id = parse_query_id(query.client_entity_id.as_deref())?;
    let issue_date = parse_query_date(query.issue_date.as_deref())?;
    let period_end = parse_query_date(query.period_end.as_deref())?;
    let invoice_id = parse_query_id(query.invoice_id.as_deref())?;
    let number = query.number.unwrap_or_default();
    let printed = query.printed.unwrap_or_default();
    let payload = c
        .read(move |r| {
            let scope = user.scope(r)?;
            if let Some(id) = client_id
                && !scope.allows_client(id)
            {
                return Err(Error::not_found("Client not found"));
            }
            if let Some(id) = client_entity_id
                && let Some(owner) = numbering::client_entity_owner(r, id)?
                && !scope.allows_client(owner)
            {
                return Err(Error::not_found("Client not found"));
            }
            let invoice = match invoice_id {
                Some(id) => {
                    let owner: Option<(i64, Option<i64>)> = r
                        .query_row(
                            "SELECT created_by, client_id FROM invoices WHERE id = ?1",
                            [id],
                            |row| Ok((row.get(0)?, row.get(1)?)),
                        )
                        .optional()?;
                    let Some((owner, invoice_client)) = owner else {
                        return Err(Error::not_found("Invoice not found"));
                    };
                    if !user.is_admin
                        && (owner != user.id
                            || invoice_client.is_some_and(|c| !scope.allows_client(c)))
                    {
                        return Err(Error::not_found("Invoice not found"));
                    }
                    numbering::invoice_number_by_id(r, id)?
                }
                None => None,
            };
            let client_id = client_id.or_else(|| invoice.as_ref().and_then(|i| i.client_id));
            let mut payload = numbering::number_preview_payload(
                r,
                Some(entity_id),
                client_id,
                client_entity_id,
                issue_date,
                period_end,
                invoice.as_ref(),
                &number,
                &printed,
            )?;
            // A typed number that belongs to another person's hidden invoice is not shown.
            if let Some(typed) = payload.get_mut("typed").and_then(Value::as_object_mut)
                && typed.get("taken").is_some_and(|v| !v.is_null())
                && !user.is_admin
            {
                let visible: i64 = r.query_row(
                    &format!(
                        "SELECT count(*) FROM invoices WHERE invoice_number = ?1
                           AND (created_by = ?2 OR {})",
                        scope.clients("client_id")
                    ),
                    twb_core::rusqlite::params![number.trim(), user.id],
                    |row| row.get(0),
                )?;
                if visible == 0 {
                    typed.insert("taken".to_owned(), Value::Null);
                }
            }
            Ok(payload)
        })
        .await?;
    Ok(Json(payload))
}

// --- client legal entities ------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, TS)]
pub struct ClientEntitiesReply {
    pub client: ClientRecord,
    pub can_edit: bool,
    pub entities: Vec<ClientEntityView>,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct ClientEntityPage {
    pub client: ClientRecord,
    pub can_edit: bool,
    pub entity: ClientEntityView,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct ClientNewPage {
    pub client: ClientRecord,
    pub can_edit: bool,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct ClientEntityReply {
    pub client_entity: ClientEntityView,
}

#[derive(Debug, Clone, Default, Deserialize, TS)]
pub struct ClientEntityInputDto {
    #[serde(default)]
    #[ts(optional)]
    pub legal_name: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub registration_number: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub vat_number: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub country: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub address: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub email: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub status: Option<String>,
}

impl From<&ClientEntityInputDto> for ClientEntityInput {
    fn from(input: &ClientEntityInputDto) -> ClientEntityInput {
        ClientEntityInput {
            legal_name: input.legal_name.clone(),
            registration_number: input.registration_number.clone(),
            vat_number: input.vat_number.clone(),
            country: input.country.clone(),
            address: input.address.clone(),
            email: input.email.clone(),
            status: input.status.clone(),
        }
    }
}

/// `GET /api/v1/clients/{client_id}/legal-entities`: the client's legal entities card.
pub async fn list_client_entities(
    c: Ctx,
    Path(client_id): Path<i64>,
) -> Result<Json<ClientEntitiesReply>> {
    let user = c.user()?;
    let reply = c
        .read(move |r| {
            let client = store::client_for_view(r, &user, client_id)?;
            let can_edit = store::can_edit_client(&user, &client);
            Ok(ClientEntitiesReply {
                client,
                can_edit,
                entities: store::client_entity_views(r, client_id)?,
            })
        })
        .await?;
    Ok(Json(reply))
}

/// `GET /api/v1/clients/{client_id}/legal-entities/new`: the Add legal entity page.
pub async fn new_client_entity(c: Ctx, Path(client_id): Path<i64>) -> Result<Json<ClientNewPage>> {
    let user = c.user()?;
    let reply = c
        .read(move |r| {
            let client = store::client_for_edit(r, &user, client_id)?;
            Ok(ClientNewPage {
                client,
                can_edit: true,
            })
        })
        .await?;
    Ok(Json(reply))
}

/// `GET /api/v1/clients/{client_id}/legal-entities/{entity_id}`: the Edit legal entity page.
pub async fn get_client_entity(
    c: Ctx,
    Path((client_id, entity_id)): Path<(i64, i64)>,
) -> Result<Json<ClientEntityPage>> {
    let user = c.user()?;
    let reply = c
        .read(move |r| {
            let client = store::client_for_edit(r, &user, client_id)?;
            let entity = store::get_client_entity(r, client_id, entity_id)?;
            let used = store::client_entity_is_used(r, entity.id)?;
            Ok(ClientEntityPage {
                client,
                can_edit: true,
                entity: ClientEntityView::of(&entity, used),
            })
        })
        .await?;
    Ok(Json(reply))
}

/// `POST /api/v1/clients/{client_id}/legal-entities`
pub async fn create_client_entity(
    c: Ctx,
    Path(client_id): Path<i64>,
    Json(input): Json<ClientEntityInputDto>,
) -> Result<(StatusCode, Json<ClientEntityReply>)> {
    let user = c.user()?;
    let reply = c
        .write(move |tx| {
            let _client = store::client_for_edit(tx, &user, client_id)?;
            let entity =
                store::create_client_entity(tx, client_id, &ClientEntityInput::from(&input))?;
            Ok(ClientEntityReply {
                client_entity: ClientEntityView::of(&entity, false),
            })
        })
        .await?;
    Ok((StatusCode::CREATED, Json(reply)))
}

/// `PUT /api/v1/clients/{client_id}/legal-entities/{entity_id}`
pub async fn update_client_entity(
    c: Ctx,
    Path((client_id, entity_id)): Path<(i64, i64)>,
    Json(input): Json<ClientEntityInputDto>,
) -> Result<Json<ClientEntityReply>> {
    let user = c.user()?;
    let reply = c
        .write(move |tx| {
            let _client = store::client_for_edit(tx, &user, client_id)?;
            let entity = store::update_client_entity(
                tx,
                client_id,
                entity_id,
                &ClientEntityInput::from(&input),
            )?;
            let used = store::client_entity_is_used(tx, entity.id)?;
            Ok(ClientEntityReply {
                client_entity: ClientEntityView::of(&entity, used),
            })
        })
        .await?;
    Ok(Json(reply))
}

/// `POST /api/v1/clients/{client_id}/legal-entities/{entity_id}/archive`
pub async fn archive_client_entity(
    c: Ctx,
    Path((client_id, entity_id)): Path<(i64, i64)>,
) -> Result<Json<ClientEntityReply>> {
    let user = c.user()?;
    let reply = c
        .write(move |tx| {
            let _client = store::client_for_edit(tx, &user, client_id)?;
            let entity = store::toggle_client_entity_archive(tx, client_id, entity_id)?;
            let used = store::client_entity_is_used(tx, entity.id)?;
            Ok(ClientEntityReply {
                client_entity: ClientEntityView::of(&entity, used),
            })
        })
        .await?;
    Ok(Json(reply))
}

/// `DELETE /api/v1/clients/{client_id}/legal-entities/{entity_id}`
pub async fn delete_client_entity(
    c: Ctx,
    Path((client_id, entity_id)): Path<(i64, i64)>,
) -> Result<Json<Value>> {
    let user = c.user()?;
    c.write(move |tx| {
        let _client = store::client_for_edit(tx, &user, client_id)?;
        store::delete_client_entity(tx, client_id, entity_id)
    })
    .await?;
    Ok(Json(json!({"message": "Legal entity deleted"})))
}

// --- helpers for other areas (the clients / bills areas call these signatures) --------------------

/// Used by the clients area for the legal-entities card: None when the module is off.
pub fn client_entities_card(
    r: &Reader,
    user: &User,
    client_id: i64,
) -> Result<Option<ClientEntitiesReply>> {
    if !store::client_entities_on(r)? {
        return Ok(None);
    }
    let client = store::client_for_view(r, user, client_id)?;
    let can_edit = store::can_edit_client(user, &client);
    Ok(Some(ClientEntitiesReply {
        client,
        can_edit,
        entities: store::client_entity_views(r, client_id)?,
    }))
}

/// Used by the bills area: the Bill to form context.
pub fn bill_to_context(
    r: &Reader,
    projects: &[(i64, i64)],
    invoice: Option<(Option<i64>, i64, Option<i64>)>,
    client_id: Option<i64>,
) -> Result<ClientFormContext> {
    forms::client_form_context(r, projects, invoice, client_id)
}

/// Used by the bills area: the payment account of an invoice when it has one.
pub fn payment_account(r: &Reader, id: i64) -> Result<Option<PaymentAccount>> {
    Ok(r.query_row(
        "SELECT id, billing_entity_id, currency, iban, bank_name, status, details_text, created_at, updated_at
         FROM payment_accounts WHERE id = ?1",
        [id],
        |row| {
            Ok(PaymentAccount {
                id: row.get(0)?,
                billing_entity_id: row.get(1)?,
                currency: row.get(2)?,
                iban: row.get(3)?,
                bank_name: row.get(4)?,
                status: row.get(5)?,
                details_text: row.get(6)?,
                created_at: row.get(7)?,
                updated_at: row.get(8)?,
            })
        },
    )
    .optional()?)
}
