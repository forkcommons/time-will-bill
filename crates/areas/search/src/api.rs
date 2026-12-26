//! The doors of the search area: global search (v1 and the old session door), the old search page
//! entries, the mention list and team chat search.

use serde::Deserialize;
use serde_json::{Value, json};
use twb_core::{Ctx, Json, Page, Query, Result};

use crate::chat;
use crate::rules;
use crate::store;

#[derive(Debug, Default, Deserialize)]
pub struct SearchQuery {
    q: Option<String>,
    limit: Option<String>,
    types: Option<String>,
}

fn limit_of(raw: Option<&str>) -> i64 {
    raw.and_then(|s| s.trim().parse::<i64>().ok())
        .unwrap_or(rules::DEFAULT_LIMIT)
}

async fn search_reply(c: Ctx, q: SearchQuery, short_is_error: bool) -> Result<Json<Value>> {
    let user = c.user()?;
    let query = q.q.unwrap_or_default().trim().to_owned();
    let limit = limit_of(q.limit.as_deref());
    let types = q.types.unwrap_or_default().trim().to_lowercase();
    if query.chars().count() < 2 {
        if short_is_error {
            return Err(
                twb_core::Error::invalid("Query must be at least 2 characters")
                    .with("results", json!([]))
                    .with("partial", false)
                    .with("errors", json!({})),
            );
        }
        return Ok(Json(json!({
            "results": [],
            "query": query,
            "count": 0,
            "partial": false,
            "errors": {},
        })));
    }
    let needle = query.clone();
    let (results, errors) = c
        .read(move |r| store::run_global_search(r, &user, &needle, limit, &types))
        .await?;
    let count = results.len();
    Ok(Json(json!({
        "results": results,
        "query": query,
        "count": count,
        "partial": !errors.is_empty(),
        "errors": errors,
    })))
}

/// GET /api/v1/search — a query shorter than two letters is refused (400).
pub async fn search_v1(c: Ctx, Query(q): Query<SearchQuery>) -> Result<Json<Value>> {
    search_reply(c, q, true).await
}

/// GET /api/search — the old session door: a short query gives an empty list.
pub async fn search_session(c: Ctx, Query(q): Query<SearchQuery>) -> Result<Json<Value>> {
    search_reply(c, q, false).await
}

#[derive(Debug, Default, Deserialize)]
pub struct EntriesQuery {
    q: Option<String>,
    page: Option<String>,
    per_page: Option<String>,
}

/// GET /api/v1/search/entries: the old /search page's time entries of the person.
pub async fn entries(
    c: Ctx,
    Query(q): Query<EntriesQuery>,
) -> Result<Json<Page<store::SearchEntry>>> {
    let user = c.user()?;
    let query = q.q.unwrap_or_default();
    let page = q
        .page
        .as_deref()
        .and_then(|s| s.trim().parse::<u32>().ok())
        .unwrap_or(1)
        .max(1);
    let per_page = q
        .per_page
        .as_deref()
        .and_then(|s| s.trim().parse::<u32>().ok())
        .unwrap_or(20)
        .clamp(1, 100);
    let page_reply = c
        .read(move |r| {
            let (items, total) = store::my_entries(r, user.id, &query, page, per_page)?;
            Ok(Page {
                items,
                total,
                page,
                per_page,
            })
        })
        .await?;
    Ok(Json(page_reply))
}

#[derive(Debug, Default, Deserialize)]
pub struct UsersQuery {
    q: Option<String>,
}

/// GET /api/users/search: active people for @mention autocomplete.
pub async fn users(c: Ctx, Query(q): Query<UsersQuery>) -> Result<Json<Value>> {
    let _ = c.user()?;
    let hits = c
        .read(move |r| store::users_for_mentions(r, q.q.as_deref()))
        .await?;
    Ok(Json(json!({"users": hits})))
}

#[derive(Debug, Default, Deserialize)]
pub struct ChatQuery {
    q: Option<String>,
    channel_id: Option<String>,
    from_user: Option<String>,
    has_file: Option<String>,
    limit: Option<String>,
}

async fn chat_reply(c: Ctx, q: ChatQuery) -> Result<Json<Value>> {
    let user = c.user()?;
    let text = q.q.unwrap_or_default();
    let channel_id = q
        .channel_id
        .as_deref()
        .and_then(|s| s.trim().parse::<i64>().ok());
    let from_user = q
        .from_user
        .as_deref()
        .and_then(|s| s.trim().parse::<i64>().ok());
    let has_file = chat::parse_has_file(q.has_file.as_deref());
    let limit = q
        .limit
        .as_deref()
        .and_then(|s| s.trim().parse::<i64>().ok())
        .unwrap_or(50);
    let results = c
        .read(move |r| chat::search(r, &user, &text, channel_id, from_user, has_file, limit))
        .await?;
    Ok(Json(json!({"results": results})))
}

/// GET /api/chat/search
pub async fn chat_search(c: Ctx, Query(q): Query<ChatQuery>) -> Result<Json<Value>> {
    chat_reply(c, q).await
}

/// GET /api/v1/team-chat/search
pub async fn chat_search_v1(c: Ctx, Query(q): Query<ChatQuery>) -> Result<Json<Value>> {
    chat_reply(c, q).await
}
