//! The doors. Old doors: /api/v1/leads, /api/v1/deals, /api/deals/<id>/contacts and
//! /api/v1/gamification/leaderboard; the screens use the same doors.

use serde::{Deserialize, Serialize};
use ts_rs::TS;
use twb_core::axum::http::StatusCode;
use twb_core::serde_json::{Value, json};
use twb_core::{Ctx, Date, Dec4, Error, Json, ListQuery, Path, Query, Result};

use crate::gamification;
use crate::store::{self, Deal, DealActivity, Lead, LeadActivity, TagsInput};

fn forbidden(text: &str) -> Error {
    Error {
        message: text.to_owned(),
        ..Error::forbidden()
    }
}

fn sent<'de, D: serde::Deserializer<'de>, T: Deserialize<'de>>(
    d: D,
) -> std::result::Result<Option<Option<T>>, D::Error> {
    Option::<T>::deserialize(d).map(Some)
}

fn tags_from_value(value: Option<Value>) -> Option<TagsInput> {
    match value {
        None | Some(Value::Null) => None,
        Some(Value::String(text)) => Some(TagsInput::Text(text)),
        Some(Value::Array(list)) => Some(TagsInput::List(
            list.into_iter()
                .filter_map(|v| v.as_str().map(str::to_owned))
                .collect(),
        )),
        Some(other) => Some(TagsInput::Text(other.to_string())),
    }
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct Pagination {
    pub page: u32,
    pub per_page: u32,
    pub total: i64,
    pub pages: i64,
    pub has_next: bool,
    pub has_prev: bool,
    pub next_page: Option<u32>,
    pub prev_page: Option<u32>,
}

fn pagination(total: i64, page: u32, per_page: u32) -> Pagination {
    let pages = if per_page == 0 {
        0
    } else {
        (total + i64::from(per_page) - 1) / i64::from(per_page)
    };
    let has_next = i64::from(page) < pages;
    let has_prev = page > 1;
    Pagination {
        page,
        per_page,
        total,
        pages,
        has_next,
        has_prev,
        next_page: has_next.then(|| page + 1),
        prev_page: has_prev.then(|| page - 1),
    }
}

#[derive(Debug, Serialize, TS)]
pub struct LeadList {
    pub items: Vec<Lead>,
    pub total: i64,
    pub page: u32,
    pub per_page: u32,
    pub leads: Vec<Lead>,
    pub pagination: Pagination,
}

#[derive(Debug, Serialize, TS)]
pub struct DealList {
    pub items: Vec<Deal>,
    pub total: i64,
    pub page: u32,
    pub per_page: u32,
    pub deals: Vec<Deal>,
    pub pagination: Pagination,
}

#[derive(Debug, Serialize, TS)]
pub struct QuoteChoices {
    pub quotes: Vec<store::QuoteChoice>,
}

// ==================== Lead inputs ====================

#[derive(Debug, Deserialize, TS)]
pub struct LeadInput {
    #[serde(default)]
    #[ts(optional)]
    pub first_name: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub last_name: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub company_name: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub email: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub phone: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub title: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub source: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub status: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub score: Option<i64>,
    #[serde(default)]
    #[ts(optional)]
    pub estimated_value: Option<Dec4>,
    #[serde(default)]
    #[ts(optional)]
    pub currency_code: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub notes: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    #[ts(type = "string | string[] | null")]
    pub tags: Option<Value>,
    #[serde(default)]
    #[ts(optional)]
    pub owner_id: Option<i64>,
}

#[derive(Debug, Deserialize, TS)]
pub struct LeadChange {
    #[serde(default)]
    #[ts(optional)]
    pub first_name: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub last_name: Option<String>,
    #[serde(default, deserialize_with = "sent")]
    #[ts(optional)]
    pub company_name: Option<Option<String>>,
    #[serde(default, deserialize_with = "sent")]
    #[ts(optional)]
    pub email: Option<Option<String>>,
    #[serde(default, deserialize_with = "sent")]
    #[ts(optional)]
    pub phone: Option<Option<String>>,
    #[serde(default, deserialize_with = "sent")]
    #[ts(optional)]
    pub title: Option<Option<String>>,
    #[serde(default, deserialize_with = "sent")]
    #[ts(optional)]
    pub source: Option<Option<String>>,
    #[serde(default)]
    #[ts(optional)]
    pub status: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub score: Option<i64>,
    #[serde(default, deserialize_with = "sent")]
    #[ts(optional)]
    pub estimated_value: Option<Option<Dec4>>,
    #[serde(default)]
    #[ts(optional)]
    pub currency_code: Option<String>,
    #[serde(default, deserialize_with = "sent")]
    #[ts(optional)]
    pub notes: Option<Option<String>>,
    #[serde(default, deserialize_with = "sent")]
    #[ts(optional)]
    #[ts(type = "string | string[] | null")]
    pub tags: Option<Option<Value>>,
    #[serde(default, deserialize_with = "sent")]
    #[ts(optional)]
    pub owner_id: Option<Option<i64>>,
}

#[derive(Deserialize)]
pub struct LeadWhich {
    status: Option<String>,
    source: Option<String>,
    owner: Option<i64>,
    search: Option<String>,
}

pub async fn list_leads(
    c: Ctx,
    Query(which): Query<LeadWhich>,
    Query(mut query): Query<ListQuery>,
) -> Result<Json<LeadList>> {
    let user = c.user()?;
    let status = match which.status.as_deref() {
        None => store::LeadStatusFilter::Active,
        Some(text) if text.trim().is_empty() => store::LeadStatusFilter::Active,
        Some(text) if text.trim() == "all" => store::LeadStatusFilter::All,
        Some(text) => store::LeadStatusFilter::One(store::LeadStatus::parse(text)?),
    };
    let filter = store::LeadFilter {
        status,
        source: which.source,
        owner: which.owner,
    };
    if let Some(search) = which.search.clone()
        && query.q.as_deref().map(str::trim).is_none_or(str::is_empty)
    {
        query.q = Some(search);
    }
    if query.per_page.is_none() {
        query.per_page = Some(50);
    }
    let page = c
        .read(move |r| store::lead_page(r, &user, &filter, &query))
        .await?;
    let pag = pagination(page.total, page.page, page.per_page);
    Ok(Json(LeadList {
        items: page.items.clone(),
        leads: page.items,
        total: page.total,
        page: page.page,
        per_page: page.per_page,
        pagination: pag,
    }))
}

pub async fn get_lead(c: Ctx, Path(id): Path<i64>) -> Result<Json<Value>> {
    let user = c.user()?;
    let lead = c.read(move |r| store::get_lead(r, &user, id)).await?;
    Ok(Json(json!({"lead": lead})))
}

pub async fn create_lead(
    c: Ctx,
    Json(input): Json<LeadInput>,
) -> Result<(StatusCode, Json<Value>)> {
    let user = c.user()?;
    let new = store::NewLead {
        first_name: input.first_name.unwrap_or_default(),
        last_name: input.last_name.unwrap_or_default(),
        company_name: input.company_name,
        email: input.email,
        phone: input.phone,
        title: input.title,
        source: input.source,
        status: input.status,
        score: input.score,
        estimated_value: input.estimated_value,
        currency_code: input.currency_code,
        notes: input.notes,
        tags: tags_from_value(input.tags),
        owner_id: input.owner_id,
    };
    let lead = c
        .write(move |tx| store::create_lead(tx, &user, new))
        .await?;
    Ok((
        StatusCode::CREATED,
        Json(json!({"message": "Lead created successfully", "lead": lead})),
    ))
}

pub async fn update_lead(
    c: Ctx,
    Path(id): Path<i64>,
    Json(input): Json<LeadChange>,
) -> Result<Json<Value>> {
    let user = c.user()?;
    let edit = store::LeadEdit {
        first_name: input.first_name,
        last_name: input.last_name,
        company_name: input.company_name,
        email: input.email,
        phone: input.phone,
        title: input.title,
        source: input.source,
        status: input.status,
        score: input.score,
        estimated_value: input.estimated_value,
        currency_code: input.currency_code,
        notes: input.notes,
        tags: input.tags.map(tags_from_value),
        owner_id: input.owner_id,
    };
    let lead = c
        .write(move |tx| store::update_lead(tx, &user, id, edit))
        .await?;
    Ok(Json(
        json!({"message": "Lead updated successfully", "lead": lead}),
    ))
}

pub async fn delete_lead(c: Ctx, Path(id): Path<i64>) -> Result<Json<Value>> {
    let user = c.user()?;
    c.write(move |tx| store::delete_lead(tx, &user, id)).await?;
    Ok(Json(json!({"message": "Lead deleted successfully"})))
}

pub async fn list_lead_activities(c: Ctx, Path(id): Path<i64>) -> Result<Json<Value>> {
    let user = c.user()?;
    let activities: Vec<LeadActivity> = c
        .read(move |r| {
            store::visible_lead(r, &user, id)?;
            store::lead_activities(r, id, 100)
        })
        .await?;
    Ok(Json(json!({"activities": activities})))
}

pub async fn create_lead_activity(
    c: Ctx,
    Path(id): Path<i64>,
    Json(input): Json<store::ActivityInput>,
) -> Result<(StatusCode, Json<Value>)> {
    let user = c.user()?;
    let activity = c
        .write(move |tx| store::create_lead_activity(tx, &user, id, input))
        .await?;
    Ok((
        StatusCode::CREATED,
        Json(json!({"message": "Activity created", "activity": activity})),
    ))
}

pub async fn lead_email_threads(c: Ctx, Path(id): Path<i64>) -> Result<Json<Value>> {
    let user = c.user()?;
    let threads = c
        .read(move |r| {
            store::visible_lead(r, &user, id)?;
            store::threads_for(r, "lead_id", id, 20)
        })
        .await?;
    Ok(Json(json!({"email_threads": threads})))
}

pub async fn convert_lead_to_client(
    c: Ctx,
    Path(id): Path<i64>,
    Json(input): Json<store::ConvertToClientInput>,
) -> Result<Json<Value>> {
    let user = c.user()?;
    if !user.is_admin && !user.can("create_clients") {
        return Err(forbidden("You do not have permission to create clients"));
    }
    let converted = c
        .write(move |tx| store::convert_to_client(tx, &user, id, input))
        .await?;
    let contact = twb_core::serde_json::to_value(&converted.contact)?;
    Ok(Json(json!({
        "message": "Lead converted to client",
        "lead": converted.lead,
        "client": {
            "id": converted.client_id,
            "name": converted.client_name,
            "email": converted.client_email,
            "status": "active",
        },
        "contact": contact,
    })))
}

pub async fn convert_lead_to_deal(
    c: Ctx,
    Path(id): Path<i64>,
    Json(input): Json<store::ConvertToDealInput>,
) -> Result<Json<Value>> {
    let user = c.user()?;
    let converted = c
        .write(move |tx| store::convert_to_deal(tx, &user, id, input))
        .await?;
    Ok(Json(json!({
        "message": "Lead converted to deal",
        "lead": converted.lead,
        "deal": converted.deal,
    })))
}

pub async fn mark_lead_lost(c: Ctx, Path(id): Path<i64>) -> Result<Json<Value>> {
    let user = c.user()?;
    let lead = c.write(move |tx| store::mark_lost(tx, &user, id)).await?;
    Ok(Json(
        json!({"message": "Lead marked as lost", "lead": lead}),
    ))
}

pub async fn lead_sources(c: Ctx) -> Result<Json<store::LeadSourceAnalytics>> {
    let user = c.user()?;
    let analytics = c
        .read(move |r| store::lead_source_analytics(r, &user))
        .await?;
    Ok(Json(analytics))
}

// ==================== Deal inputs ====================

#[derive(Debug, Deserialize, TS)]
pub struct DealInput {
    #[serde(default)]
    #[ts(optional)]
    pub name: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub client_id: Option<i64>,
    #[serde(default)]
    #[ts(optional)]
    pub contact_id: Option<i64>,
    #[serde(default)]
    #[ts(optional)]
    pub lead_id: Option<i64>,
    #[serde(default)]
    #[ts(optional)]
    pub description: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub stage: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub value: Option<Dec4>,
    #[serde(default)]
    #[ts(optional)]
    pub currency_code: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub probability: Option<i64>,
    #[serde(default)]
    #[ts(optional)]
    pub expected_close_date: Option<Date>,
    #[serde(default)]
    #[ts(optional)]
    pub status: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub loss_reason: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub related_quote_id: Option<i64>,
    #[serde(default)]
    #[ts(optional)]
    pub related_project_id: Option<i64>,
    #[serde(default)]
    #[ts(optional)]
    pub notes: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub owner_id: Option<i64>,
}

#[derive(Debug, Deserialize, TS)]
pub struct DealChange {
    #[serde(default)]
    #[ts(optional)]
    pub name: Option<String>,
    #[serde(default, deserialize_with = "sent")]
    #[ts(optional)]
    pub description: Option<Option<String>>,
    #[serde(default, deserialize_with = "sent")]
    #[ts(optional)]
    pub loss_reason: Option<Option<String>>,
    #[serde(default, deserialize_with = "sent")]
    #[ts(optional)]
    pub notes: Option<Option<String>>,
    #[serde(default)]
    #[ts(optional)]
    pub currency_code: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub status: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub stage: Option<String>,
    #[serde(default, deserialize_with = "sent")]
    #[ts(optional)]
    pub client_id: Option<Option<i64>>,
    #[serde(default, deserialize_with = "sent")]
    #[ts(optional)]
    pub contact_id: Option<Option<i64>>,
    #[serde(default, deserialize_with = "sent")]
    #[ts(optional)]
    pub lead_id: Option<Option<i64>>,
    #[serde(default, deserialize_with = "sent")]
    #[ts(optional)]
    pub related_quote_id: Option<Option<i64>>,
    #[serde(default, deserialize_with = "sent")]
    #[ts(optional)]
    pub related_project_id: Option<Option<i64>>,
    #[serde(default, deserialize_with = "sent")]
    #[ts(optional)]
    pub owner_id: Option<Option<i64>>,
    #[serde(default, deserialize_with = "sent")]
    #[ts(optional)]
    pub probability: Option<Option<i64>>,
    #[serde(default, deserialize_with = "sent")]
    #[ts(optional)]
    pub value: Option<Option<Dec4>>,
    #[serde(default, deserialize_with = "sent")]
    #[ts(optional)]
    pub expected_close_date: Option<Option<Date>>,
    #[serde(default, deserialize_with = "sent")]
    #[ts(optional)]
    pub actual_close_date: Option<Option<Date>>,
}

#[derive(Deserialize)]
pub struct DealWhich {
    status: Option<String>,
    stage: Option<String>,
    owner: Option<i64>,
}

pub async fn list_deals(
    c: Ctx,
    Query(which): Query<DealWhich>,
    Query(mut query): Query<ListQuery>,
) -> Result<Json<DealList>> {
    let user = c.user()?;
    let status = match which.status.as_deref() {
        None => store::DealStatusFilter::Open,
        Some(text) => match text.trim() {
            "" | "all" => store::DealStatusFilter::All,
            "open" => store::DealStatusFilter::Open,
            "won" => store::DealStatusFilter::Won,
            "lost" => store::DealStatusFilter::Lost,
            other => {
                return Err(Error::field(
                    "status",
                    format!("There is no deal status {other}. Choose all, open, won or lost."),
                ));
            }
        },
    };
    let filter = store::DealFilter {
        status,
        stage: which.stage,
        owner: which.owner,
    };
    if query.per_page.is_none() {
        query.per_page = Some(50);
    }
    let page = c
        .read(move |r| store::deal_page(r, &user, &filter, &query))
        .await?;
    let pag = pagination(page.total, page.page, page.per_page);
    Ok(Json(DealList {
        items: page.items.clone(),
        deals: page.items,
        total: page.total,
        page: page.page,
        per_page: page.per_page,
        pagination: pag,
    }))
}

pub async fn get_deal(c: Ctx, Path(id): Path<i64>) -> Result<Json<Value>> {
    let user = c.user()?;
    let deal = c.read(move |r| store::visible_deal(r, &user, id)).await?;
    Ok(Json(json!({"deal": deal})))
}

pub async fn create_deal(
    c: Ctx,
    Json(input): Json<DealInput>,
) -> Result<(StatusCode, Json<Value>)> {
    let user = c.user()?;
    let new = store::NewDeal {
        name: input.name.unwrap_or_default(),
        client_id: input.client_id,
        contact_id: input.contact_id,
        lead_id: input.lead_id,
        description: input.description,
        stage: input.stage,
        value: input.value,
        currency_code: input.currency_code,
        probability: input.probability,
        expected_close_date: input.expected_close_date,
        status: input.status,
        loss_reason: input.loss_reason,
        related_quote_id: input.related_quote_id,
        related_project_id: input.related_project_id,
        notes: input.notes,
        owner_id: input.owner_id,
    };
    let deal = c
        .write(move |tx| store::create_deal(tx, &user, new))
        .await?;
    Ok((
        StatusCode::CREATED,
        Json(json!({"message": "Deal created successfully", "deal": deal})),
    ))
}

pub async fn update_deal(
    c: Ctx,
    Path(id): Path<i64>,
    Json(input): Json<DealChange>,
) -> Result<Json<Value>> {
    let user = c.user()?;
    let edit = store::DealEdit {
        name: input.name,
        description: input.description,
        loss_reason: input.loss_reason,
        notes: input.notes,
        currency_code: input.currency_code,
        status: input.status,
        stage: input.stage,
        client_id: input.client_id,
        contact_id: input.contact_id,
        lead_id: input.lead_id,
        related_quote_id: input.related_quote_id,
        related_project_id: input.related_project_id,
        owner_id: input.owner_id,
        probability: input.probability,
        value: input.value,
        expected_close_date: input.expected_close_date,
        actual_close_date: input.actual_close_date,
    };
    let deal = c
        .write(move |tx| store::update_deal(tx, &user, id, edit))
        .await?;
    Ok(Json(
        json!({"message": "Deal updated successfully", "deal": deal}),
    ))
}

pub async fn delete_deal(c: Ctx, Path(id): Path<i64>) -> Result<Json<Value>> {
    let user = c.user()?;
    c.write(move |tx| store::delete_deal(tx, &user, id)).await?;
    Ok(Json(json!({"message": "Deal deleted successfully"})))
}

pub async fn list_deal_activities(c: Ctx, Path(id): Path<i64>) -> Result<Json<Value>> {
    let user = c.user()?;
    let activities: Vec<DealActivity> = c
        .read(move |r| {
            store::visible_deal(r, &user, id)?;
            store::deal_activities(r, id, 100)
        })
        .await?;
    Ok(Json(json!({"activities": activities})))
}

pub async fn create_deal_activity(
    c: Ctx,
    Path(id): Path<i64>,
    Json(input): Json<store::ActivityInput>,
) -> Result<(StatusCode, Json<Value>)> {
    let user = c.user()?;
    let activity = c
        .write(move |tx| store::create_deal_activity(tx, &user, id, input))
        .await?;
    Ok((
        StatusCode::CREATED,
        Json(json!({"message": "Activity created", "activity": activity})),
    ))
}

#[derive(Debug, Deserialize, TS)]
pub struct StageInput {
    #[serde(default)]
    #[ts(optional)]
    pub stage: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub loss_reason: Option<String>,
}

pub async fn deal_stage(
    c: Ctx,
    Path(id): Path<i64>,
    Json(input): Json<StageInput>,
) -> Result<Json<Value>> {
    let user = c.user()?;
    let stage = store::StageInput {
        stage: input.stage,
        loss_reason: input.loss_reason,
    };
    let deal = c
        .write(move |tx| store::change_stage(tx, &user, id, stage))
        .await?;
    Ok(Json(json!({"message": "Deal stage updated", "deal": deal})))
}

#[derive(Debug, Default, Deserialize, TS)]
pub struct CloseWonInput {
    #[serde(default)]
    #[ts(optional)]
    pub close_date: Option<Date>,
}

#[derive(Debug, Default, Deserialize, TS)]
pub struct CloseLostInput {
    #[serde(default)]
    #[ts(optional)]
    pub loss_reason: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub close_date: Option<Date>,
}

pub async fn deal_close_won(
    c: Ctx,
    Path(id): Path<i64>,
    Json(input): Json<CloseWonInput>,
) -> Result<Json<Value>> {
    let user = c.user()?;
    let deal = c
        .write(move |tx| {
            store::close_won(
                tx,
                &user,
                id,
                store::CloseWonInput {
                    close_date: input.close_date,
                },
            )
        })
        .await?;
    Ok(Json(json!({"message": "Deal closed as won", "deal": deal})))
}

pub async fn deal_close_lost(
    c: Ctx,
    Path(id): Path<i64>,
    Json(input): Json<CloseLostInput>,
) -> Result<Json<Value>> {
    let user = c.user()?;
    let deal = c
        .write(move |tx| {
            store::close_lost(
                tx,
                &user,
                id,
                store::CloseLostInput {
                    loss_reason: input.loss_reason,
                    close_date: input.close_date,
                },
            )
        })
        .await?;
    Ok(Json(
        json!({"message": "Deal closed as lost", "deal": deal}),
    ))
}

pub async fn deal_forecast(c: Ctx) -> Result<Json<Value>> {
    let user = c.user()?;
    let forecast = c.read(move |r| store::deal_forecast(r, &user)).await?;
    Ok(Json(json!({"forecast": forecast})))
}

pub async fn deal_email_threads(c: Ctx, Path(id): Path<i64>) -> Result<Json<Value>> {
    let user = c.user()?;
    let threads = c
        .read(move |r| {
            store::visible_deal(r, &user, id)?;
            store::threads_for(r, "deal_id", id, 20)
        })
        .await?;
    Ok(Json(json!({"email_threads": threads})))
}

pub async fn deal_contacts(c: Ctx, Path(id): Path<i64>) -> Result<Json<Value>> {
    let user = c.user()?;
    let contacts = c.read(move |r| store::deal_contacts(r, &user, id)).await?;
    Ok(Json(json!({"contacts": contacts})))
}

pub async fn deal_pipeline(c: Ctx, Query(which): Query<DealWhich>) -> Result<Json<Value>> {
    let user = c.user()?;
    let deals = c
        .read(move |r| store::pipeline_deals(r, &user, which.owner))
        .await?;
    Ok(Json(json!({"deals": deals})))
}

pub async fn crm_options(c: Ctx) -> Result<Json<QuoteChoices>> {
    let user = c.user()?;
    let quotes = c.read(move |r| store::quote_choices(r, &user)).await?;
    Ok(Json(QuoteChoices { quotes }))
}

#[derive(Deserialize)]
pub struct LeaderboardQuery {
    board_id: Option<i64>,
    limit: Option<i64>,
}

pub async fn leaderboard(c: Ctx, Query(which): Query<LeaderboardQuery>) -> Result<Json<Value>> {
    let _ = c.user()?;
    let limit = which.limit.filter(|l| *l != 0).unwrap_or(50).clamp(1, 100);
    let (board, entries) = c
        .write(move |tx| {
            gamification::ensure_default_board(tx)?;
            let board = match which.board_id {
                Some(id) => gamification::find_board(tx, id)?,
                None => gamification::first_active_board(tx)?,
            };
            let Some(board) = board else {
                return Ok((None, Vec::new()));
            };
            gamification::calculate_leaderboard(tx, board.id)?;
            let entries = gamification::get_leaderboard(tx, &board, limit)?;
            Ok((Some(board), entries))
        })
        .await?;
    Ok(Json(json!({"leaderboard": board, "entries": entries})))
}
