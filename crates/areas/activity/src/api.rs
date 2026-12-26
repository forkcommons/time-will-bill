//! The doors of the activity log and the audit log.
//! Old doors: /api/v1/activities, /api/v1/audit-logs, /api/activities, /api/activity,
//! /api/activity/timeline, /api/activities/stats, /api/audit-logs, /api/audit-logs/status.

use serde::{Deserialize, Serialize};
use ts_rs::TS;
use twb_core::serde_json::{Value, json};
use twb_core::{Ctx, Instant, Json, Path, Query, Result};

use crate::rules;
use crate::store::{
    self, ActivityFilter, ActivityStats, AuditChoices, AuditFilter, AuditLogEntry, AuditUserChoice,
    TimelineEntry,
};

const DEFAULT_PER_PAGE: u32 = 50;
const MAX_PER_PAGE: u32 = 100;

#[derive(Debug, Default, Deserialize)]
pub struct ActivityQuery {
    limit: Option<u32>,
    per_page: Option<u32>,
    page: Option<u32>,
    user_id: Option<i64>,
    entity_type: Option<String>,
    action: Option<String>,
    start_date: Option<String>,
    end_date: Option<String>,
}

fn text(value: Option<String>) -> Option<String> {
    value.map(|v| v.trim().to_owned()).filter(|v| !v.is_empty())
}

fn per_page(query: &ActivityQuery) -> u32 {
    query
        .per_page
        .or(query.limit)
        .unwrap_or(DEFAULT_PER_PAGE)
        .clamp(1, MAX_PER_PAGE)
}

fn filter_of(query: &ActivityQuery, only_user: Option<i64>) -> Result<ActivityFilter> {
    let start = text(query.start_date.clone())
        .map(|t| rules::parse_bound(&t, false))
        .transpose()?;
    let end = text(query.end_date.clone())
        .map(|t| rules::parse_bound(&t, true))
        .transpose()?;
    Ok(ActivityFilter {
        only_user,
        user_id: query.user_id,
        entity_type: text(query.entity_type.clone()),
        action: text(query.action.clone()),
        start,
        end,
    })
}

fn pages_of(total: i64, per_page: u32) -> i64 {
    if total <= 0 {
        0
    } else {
        (total + i64::from(per_page) - 1) / i64::from(per_page)
    }
}

/// `GET /api/v1/activities` (API key `read:reports`, old `/api/activities`).
pub async fn list(c: Ctx, Query(query): Query<ActivityQuery>) -> Result<Json<Value>> {
    let user = c.user()?;
    // Non-admins only see their own activities, as the old list door.
    let only_user = (!user.is_admin).then_some(user.id);
    let filter = filter_of(&query, only_user)?;
    let (page, per_page) = (query.page.unwrap_or(1).max(1), per_page(&query));
    let (items, total) = c
        .read(move |r| store::page(r, &filter, page, per_page))
        .await?;
    let pages = pages_of(total, per_page);
    let reply = twb_core::Page {
        items,
        total,
        page,
        per_page,
    }
    .also_as("activities")?;
    let mut reply = reply;
    reply["pages"] = json!(pages);
    reply["current_page"] = json!(page);
    reply["has_next"] = json!(i64::from(page) < pages);
    reply["has_prev"] = json!(page > 1);
    Ok(Json(reply))
}

/// `GET /api/v1/activity` (old `/api/activity`, module Activity Feed).
/// Every signed-in person sees the feed; the old door did not limit it.
pub async fn feed(c: Ctx, Query(query): Query<ActivityQuery>) -> Result<Json<Value>> {
    let _user = c.user()?;
    let filter = filter_of(&query, None)?;
    let (page, per_page) = (query.page.unwrap_or(1).max(1), per_page(&query));
    let (items, total) = c
        .read(move |r| store::page(r, &filter, page, per_page))
        .await?;
    let pages = pages_of(total, per_page);
    let mut reply = twb_core::Page {
        items,
        total,
        page,
        per_page,
    }
    .also_as("activities")?;
    reply["pagination"] = json!({
        "page": page,
        "per_page": per_page,
        "total": total,
        "pages": pages,
        "has_next": i64::from(page) < pages,
        "has_prev": page > 1,
    });
    Ok(Json(reply))
}

#[derive(Debug, Serialize, TS)]
pub struct ActivityChoices {
    pub entity_types: Vec<String>,
    pub actions: Vec<String>,
}

/// `GET /api/v1/activity/filters`: the values the filters of the feed offer.
pub async fn feed_filters(c: Ctx) -> Result<Json<ActivityChoices>> {
    let _user = c.user()?;
    let (entity_types, actions) = c.read(store::distinct_types_and_actions).await?;
    Ok(Json(ActivityChoices {
        entity_types,
        actions,
    }))
}

#[derive(Debug, Deserialize)]
pub struct StatsQuery {
    days: Option<i64>,
}

/// `GET /api/v1/activities/stats` (old `/api/activities/stats`).
pub async fn stats(c: Ctx, Query(query): Query<StatsQuery>) -> Result<Json<ActivityStats>> {
    let user = c.user()?;
    let only_user = (!user.is_admin).then_some(user.id);
    let days = query.days.unwrap_or(7);
    let stats = c
        .read(move |r| {
            let since = r.now().add_seconds(-days.saturating_mul(86_400));
            store::stats(r, only_user, since, days)
        })
        .await?;
    Ok(Json(stats))
}

#[derive(Debug, Serialize, TS)]
pub struct TimelineReply {
    pub success: bool,
    pub activities: Vec<TimelineEntry>,
}

/// `GET /api/v1/activities/timeline` (old `/api/activity/timeline`): the last 7 days, 20 rows.
pub async fn timeline(c: Ctx) -> Result<Json<TimelineReply>> {
    let user = c.user()?;
    let only_user = (!user.is_admin).then_some(user.id);
    let activities = c
        .read(move |r| {
            let since = r.now().add_seconds(-7 * 86_400);
            store::timeline(r, only_user, since, 20)
        })
        .await?;
    Ok(Json(TimelineReply {
        success: true,
        activities,
    }))
}

#[derive(Debug, Default, Deserialize)]
pub struct AuditQuery {
    page: Option<u32>,
    per_page: Option<u32>,
    limit: Option<u32>,
    entity_type: Option<String>,
    entity_id: Option<i64>,
    user_id: Option<i64>,
    action: Option<String>,
    days: Option<i64>,
}

fn audit_filter(query: &AuditQuery, now: Instant) -> AuditFilter {
    let since = query
        .days
        .filter(|d| *d > 0)
        .map(|d| now.add_seconds(-d.saturating_mul(86_400)));
    AuditFilter {
        entity_type: text(query.entity_type.clone()),
        entity_id: query.entity_id,
        user_id: query.user_id,
        action: text(query.action.clone()),
        since,
    }
}

/// `GET /api/v1/audit-logs` (API key `admin:all`, old `/api/audit-logs`).
pub async fn audit_list(c: Ctx, Query(query): Query<AuditQuery>) -> Result<Json<Value>> {
    let user = c.user()?;
    let page = query.page.unwrap_or(1).max(1);
    let per_page = query
        .per_page
        .or(query.limit)
        .unwrap_or(100)
        .clamp(1, MAX_PER_PAGE);
    let filter = audit_filter(&query, c.app.now());
    let (items, total) = c
        .read(move |r| store::audit_page(r, &user, &filter, page, per_page))
        .await?;
    let count = items.len() as i64;
    let mut reply = twb_core::Page {
        items,
        total,
        page,
        per_page,
    }
    .also_as("audit_logs")?;
    reply["count"] = json!(count);
    Ok(Json(reply))
}

#[derive(Debug, Serialize, TS)]
pub struct AuditStatusReply {
    pub table_exists: bool,
    pub enabled: bool,
    pub total_logs: i64,
    pub recent_logs: Vec<AuditLogEntry>,
}

/// `GET /api/v1/audit-logs/status` (old `/api/audit-logs/status`).
pub async fn audit_status(c: Ctx) -> Result<Json<AuditStatusReply>> {
    let user = c.user()?;
    let (total_logs, recent_logs) = c.read(move |r| store::audit_status(r, &user)).await?;
    Ok(Json(AuditStatusReply {
        table_exists: true,
        enabled: true,
        total_logs,
        recent_logs,
    }))
}

#[derive(Debug, Serialize, TS)]
pub struct AuditChoicesReply {
    pub entity_types: Vec<String>,
    pub users: Vec<AuditUserChoice>,
    pub entity_ids: Vec<i64>,
    pub actions: Vec<String>,
}

/// `GET /api/v1/audit-logs/filters`: the values the filters of the audit log page offer.
pub async fn audit_filters(c: Ctx) -> Result<Json<AuditChoicesReply>> {
    let _user = c.user()?;
    let choices: AuditChoices = c.read(store::audit_choices).await?;
    Ok(Json(AuditChoicesReply {
        entity_types: choices.entity_types,
        users: choices.users,
        entity_ids: choices.entity_ids,
        actions: vec![
            "created".to_owned(),
            "updated".to_owned(),
            "deleted".to_owned(),
        ],
    }))
}

/// `GET /api/v1/audit-logs/{id}`: one entry with its decoded before and after states.
pub async fn audit_get(c: Ctx, Path(id): Path<i64>) -> Result<Json<Value>> {
    let user = c.user()?;
    let log = c.read(move |r| store::audit_get(r, &user, id)).await?;
    Ok(Json(json!({ "audit_log": log })))
}

#[derive(Debug, Default, Deserialize)]
pub struct HistoryQuery {
    page: Option<u32>,
    per_page: Option<u32>,
}

/// `GET /api/v1/audit-logs/entity/{entity_type}/{entity_id}`: the history of one entity.
pub async fn entity_history(
    c: Ctx,
    Path((entity_type, entity_id)): Path<(String, i64)>,
    Query(query): Query<HistoryQuery>,
) -> Result<Json<Value>> {
    let user = c.user()?;
    let page = query.page.unwrap_or(1).max(1);
    let per_page = query.per_page.unwrap_or(50).clamp(1, MAX_PER_PAGE);
    let filter = AuditFilter {
        entity_type: Some(entity_type),
        entity_id: Some(entity_id),
        ..AuditFilter::default()
    };
    let (items, total) = c
        .read(move |r| store::audit_page(r, &user, &filter, page, per_page))
        .await?;
    let entity_name = items.iter().find_map(|entry| entry.entity_name.clone());
    let mut reply = twb_core::Page {
        items,
        total,
        page,
        per_page,
    }
    .also_as("audit_logs")?;
    reply["entity_name"] = json!(entity_name);
    Ok(Json(reply))
}
