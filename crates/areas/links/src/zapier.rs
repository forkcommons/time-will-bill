//! Zapier REST hooks, sample/polling doors, choices and actions.
//! Docs read 2026-12-26: `https://docs.zapier.com/integrations/build/cli-hook-trigger` and
//! `https://docs.zapier.com/integrations/build-cli/dynamic-dropdowns`.

use std::time::Duration;

use serde_json::{Map, Value, json};
use twb_core::http;
use twb_core::rusqlite::{OptionalExtension, params};
use twb_core::{
    App, Ctx, Date, Dec4, Error, Event, Instant, Json, Path, Query, Reader, Result, Tx, User,
};

pub const TRIGGERS: &[&str] = &["new_bill", "bill_paid", "new_client", "new_hours"];

/// The source event of a trigger key, as declared by the areas that make them.
pub fn source_events(trigger: &str) -> &'static [&'static str] {
    match trigger {
        "new_bill" => &["invoice.created"],
        "bill_paid" => &["invoice.paid"],
        "new_client" => &["client.created"],
        "new_hours" => &["time_entry.created", "time_entry.stopped"],
        _ => &[],
    }
}

fn trigger_for_event(name: &str) -> Option<&'static str> {
    TRIGGERS
        .iter()
        .copied()
        .find(|trigger| source_events(trigger).contains(&name))
}

fn check_trigger(trigger: &str) -> Result<&'static str> {
    TRIGGERS
        .iter()
        .copied()
        .find(|t| *t == trigger)
        .ok_or_else(|| Error::not_found("There is no such Zapier trigger."))
}

// ---------------------------------------------------------------------------- hooks

/// One active Zapier REST hook.
pub fn subscribe(
    tx: &Tx,
    user: &User,
    trigger: &str,
    url: &str,
    allow_private: bool,
) -> Result<Value> {
    let trigger = check_trigger(trigger)?;
    let url = url.trim();
    if url.is_empty() {
        return Err(Error::field(
            "url",
            "A subscription needs a webhook address.",
        ));
    }
    let parsed = http::check_url(url, allow_private)?;
    let url = parsed.to_string();
    let existing: Option<(i64, Instant)> = tx
        .query_row(
            "SELECT id, created_at FROM zapier_hooks WHERE event = ?1 AND target_url = ?2",
            params![trigger, url],
            |x| Ok((x.get(0)?, x.get(1)?)),
        )
        .optional()?;
    let now = tx.now();
    let (id, created_at) = match existing {
        Some((id, created_at)) => {
            tx.execute(
                "UPDATE zapier_hooks SET user_id = ?2, updated_at = ?3 WHERE id = ?1",
                params![id, user.id, now],
            )?;
            (id, created_at)
        }
        None => {
            tx.execute(
                "INSERT INTO zapier_hooks (user_id, event, target_url, created_at, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?4)",
                params![user.id, trigger, url, now],
            )?;
            (tx.last_insert_rowid(), now)
        }
    };
    Ok(json!({
        "id": id,
        "event": trigger,
        "url": url,
        "created_at": created_at,
    }))
}

/// Removes a hook. Returns the removed row.
pub fn unsubscribe(tx: &Tx, user: &User, id: i64) -> Result<Value> {
    let row: Option<(i64, i64, String, String, Instant)> = tx
        .query_row(
            "SELECT id, user_id, event, target_url, created_at FROM zapier_hooks WHERE id = ?1",
            [id],
            |x| Ok((x.get(0)?, x.get(1)?, x.get(2)?, x.get(3)?, x.get(4)?)),
        )
        .optional()?;
    let Some((id, user_id, event, url, created_at)) = row else {
        return Err(Error::not_found("Subscription not found"));
    };
    if user_id != user.id && !user.is_admin {
        return Err(Error::not_found("Subscription not found"));
    }
    tx.execute("DELETE FROM zapier_hooks WHERE id = ?1", [id])?;
    Ok(json!({"id": id, "event": event, "url": url, "created_at": created_at, "deleted": true}))
}

/// Sends one event payload to every hook of its trigger. Delivery errors are logged and do not
/// fail the event listener, so another hook is not held back.
pub async fn on_event(app: App, event: Event) -> Result<()> {
    let Some(trigger) = trigger_for_event(&event.name) else {
        return Ok(());
    };
    let Some(id) = event.payload.get("id").and_then(Value::as_i64) else {
        return Ok(());
    };
    let trigger = trigger.to_owned();
    let wanted = trigger.clone();
    let hooks: Vec<(i64, i64, String)> = app
        .read(move |r| {
            let mut q = r.prepare(
                "SELECT id, user_id, target_url FROM zapier_hooks WHERE event = ?1 ORDER BY id",
            )?;
            let rows = q.query_map([&wanted], |x| {
                Ok((
                    x.get::<_, i64>(0)?,
                    x.get::<_, i64>(1)?,
                    x.get::<_, String>(2)?,
                ))
            })?;
            Ok(rows.collect::<std::result::Result<Vec<_>, _>>()?)
        })
        .await?;
    for (_hook_id, user_id, url) in hooks {
        let payload = {
            let trigger = trigger.clone();
            app.read(move |r| {
                let Some(user) = User::load(r, user_id)? else {
                    return Ok(None);
                };
                sample_by_id(r, &user, &trigger, id)
            })
            .await?
        };
        let Some(payload) = payload else {
            continue;
        };
        let request = http::Request::post(&url)
            .header("content-type", "application/json")
            .header("x-twb-event", &trigger)
            .json(&payload)?;
        let mut request = request;
        request.timeout = Some(Duration::from_secs(10));
        match app.send(request).await {
            Ok(reply) if (200..300).contains(&reply.status) => {}
            Ok(reply) => {
                tracing::warn!("Zapier hook {url} answered HTTP {}", reply.status);
            }
            Err(e) => tracing::warn!("Zapier hook {url} failed: {}", e.message),
        }
    }
    Ok(())
}

// ---------------------------------------------------------------------------- sample rows

fn bill_json(r: &Reader, user: &User, id: Option<i64>) -> Result<Vec<Value>> {
    let vis = if user.is_admin {
        "1=1".to_owned()
    } else {
        format!("i.created_by = {}", user.id)
    };
    let mut sql = String::from(
        "SELECT i.id, i.invoice_number, i.client_id, i.client_name, i.status, i.issue_date, i.due_date,
                i.currency_code, i.subtotal, i.tax_amount, i.total_amount, i.amount_paid, i.notes,
                i.payment_date, i.payment_reference, i.created_at, i.updated_at
         FROM invoices i WHERE ",
    );
    sql.push_str(&vis);
    if id.is_some() {
        sql.push_str(" AND i.id = ?1");
    }
    sql.push_str(" ORDER BY i.created_at DESC, i.id DESC LIMIT 100");
    let map = |x: &twb_core::rusqlite::Row| -> twb_core::rusqlite::Result<Value> {
        let issue: Date = x.get(5)?;
        let due: Date = x.get(6)?;
        let subtotal: Dec4 = x.get(8)?;
        let tax: Dec4 = x.get(9)?;
        let total: Dec4 = x.get(10)?;
        let paid: Dec4 = x.get(11)?;
        let paid_date: Option<Date> = x.get(13)?;
        Ok(json!({
            "id": x.get::<_, i64>(0)?,
            "invoice_number": x.get::<_, String>(1)?,
            "client_id": x.get::<_, i64>(2)?,
            "client_name": x.get::<_, String>(3)?,
            "status": x.get::<_, String>(4)?,
            "issue_date": issue.to_string(),
            "due_date": due.to_string(),
            "currency_code": x.get::<_, String>(7)?,
            "subtotal": subtotal,
            "tax_amount": tax,
            "total_amount": total,
            "amount_paid": paid,
            "notes": x.get::<_, Option<String>>(12)?,
            "payment_date": paid_date.map(|d| d.to_string()),
            "payment_reference": x.get::<_, Option<String>>(14)?,
            "created_at": x.get::<_, Instant>(15)?.to_string(),
            "updated_at": x.get::<_, Instant>(16)?.to_string(),
        }))
    };
    let mut q = r.prepare(&sql)?;
    let rows = match id {
        Some(id) => q
            .query_map([id], map)?
            .collect::<std::result::Result<Vec<_>, _>>()?,
        None => q
            .query_map([], map)?
            .collect::<std::result::Result<Vec<_>, _>>()?,
    };
    Ok(rows)
}

fn client_json(r: &Reader, user: &User, id: Option<i64>) -> Result<Vec<Value>> {
    let scope = user.scope(r)?;
    let vis = scope.clients("c.id");
    let mut sql = String::from(
        "SELECT c.id, c.name, c.description, c.contact_person, c.email, c.phone, c.address,
                c.street, c.postcode, c.city, c.country, c.vat_id, c.billable, c.status,
                c.default_hourly_rate, c.created_at, c.updated_at
         FROM clients c WHERE ",
    );
    sql.push_str(&vis);
    if id.is_some() {
        sql.push_str(" AND c.id = ?1");
    }
    sql.push_str(" ORDER BY c.created_at DESC, c.id DESC LIMIT 100");
    let map = |x: &twb_core::rusqlite::Row| -> twb_core::rusqlite::Result<Value> {
        Ok(json!({
            "id": x.get::<_, i64>(0)?,
            "name": x.get::<_, String>(1)?,
            "description": x.get::<_, Option<String>>(2)?,
            "contact_person": x.get::<_, Option<String>>(3)?,
            "email": x.get::<_, Option<String>>(4)?,
            "phone": x.get::<_, Option<String>>(5)?,
            "address": x.get::<_, Option<String>>(6)?,
            "street": x.get::<_, Option<String>>(7)?,
            "postcode": x.get::<_, Option<String>>(8)?,
            "city": x.get::<_, Option<String>>(9)?,
            "country": x.get::<_, Option<String>>(10)?,
            "vat_id": x.get::<_, Option<String>>(11)?,
            "billable": x.get::<_, bool>(12)?,
            "status": x.get::<_, String>(13)?,
            "default_hourly_rate": x.get::<_, Option<Dec4>>(14)?,
            "created_at": x.get::<_, Instant>(15)?.to_string(),
            "updated_at": x.get::<_, Instant>(16)?.to_string(),
        }))
    };
    let mut q = r.prepare(&sql)?;
    let rows = match id {
        Some(id) => q
            .query_map([id], map)?
            .collect::<std::result::Result<Vec<_>, _>>()?,
        None => q
            .query_map([], map)?
            .collect::<std::result::Result<Vec<_>, _>>()?,
    };
    Ok(rows)
}

fn hours_json(r: &Reader, user: &User, id: Option<i64>) -> Result<Vec<Value>> {
    let can_all = user.is_admin || user.can("view_all_time_entries");
    let vis = if can_all {
        "1=1".to_owned()
    } else {
        format!("t.user_id = {}", user.id)
    };
    let mut sql = String::from(
        "SELECT t.id, t.user_id, t.project_id, t.client_id, t.task_id, t.work_date, t.start_time,
                t.end_time, t.duration_seconds, coalesce(t.break_seconds, 0), t.notes, t.tags,
                t.source, t.billable, t.billable_rate, t.cost_rate, t.paid, t.invoice_number,
                t.created_at, t.updated_at, u.username, p.name, coalesce(c.name, pc.name), k.name
         FROM time_entries t
         LEFT JOIN users u ON u.id = t.user_id
         LEFT JOIN projects p ON p.id = t.project_id
         LEFT JOIN clients c ON c.id = t.client_id
         LEFT JOIN clients pc ON pc.id = p.client_id
         LEFT JOIN tasks k ON k.id = t.task_id
         WHERE t.end_time IS NOT NULL AND ",
    );
    sql.push_str(&vis);
    if id.is_some() {
        sql.push_str(" AND t.id = ?1");
    }
    sql.push_str(" ORDER BY t.created_at DESC, t.id DESC LIMIT 100");
    let map = |x: &twb_core::rusqlite::Row| -> twb_core::rusqlite::Result<Value> {
        Ok(json!({
            "id": x.get::<_, i64>(0)?,
            "user_id": x.get::<_, i64>(1)?,
            "project_id": x.get::<_, Option<i64>>(2)?,
            "client_id": x.get::<_, Option<i64>>(3)?,
            "task_id": x.get::<_, Option<i64>>(4)?,
            "work_date": x.get::<_, Date>(5)?.to_string(),
            "start_time": x.get::<_, Instant>(6)?.to_string(),
            "end_time": x.get::<_, Instant>(7)?.to_string(),
            "duration_seconds": x.get::<_, Option<i64>>(8)?,
            "break_seconds": x.get::<_, i64>(9)?,
            "notes": x.get::<_, Option<String>>(10)?,
            "tags": x.get::<_, Option<String>>(11)?,
            "source": x.get::<_, String>(12)?,
            "billable": x.get::<_, bool>(13)?,
            "billable_rate": x.get::<_, Option<Dec4>>(14)?,
            "cost_rate": x.get::<_, Option<Dec4>>(15)?,
            "paid": x.get::<_, bool>(16)?,
            "invoice_number": x.get::<_, Option<String>>(17)?,
            "created_at": x.get::<_, Instant>(18)?.to_string(),
            "updated_at": x.get::<_, Instant>(19)?.to_string(),
            "user_name": x.get::<_, Option<String>>(20)?,
            "project_name": x.get::<_, Option<String>>(21)?,
            "client_name": x.get::<_, Option<String>>(22)?,
            "task_name": x.get::<_, Option<String>>(23)?,
        }))
    };
    let mut q = r.prepare(&sql)?;
    let rows = match id {
        Some(id) => q
            .query_map([id], map)?
            .collect::<std::result::Result<Vec<_>, _>>()?,
        None => q
            .query_map([], map)?
            .collect::<std::result::Result<Vec<_>, _>>()?,
    };
    Ok(rows)
}

fn rows_for(r: &Reader, user: &User, trigger: &str, id: Option<i64>) -> Result<Vec<Value>> {
    match trigger {
        "new_bill" => bill_json(r, user, id),
        "bill_paid" => {
            let mut rows = bill_json(r, user, id)?;
            rows.retain(|v| v.get("status").and_then(Value::as_str) == Some("paid"));
            Ok(rows)
        }
        "new_client" => client_json(r, user, id),
        "new_hours" => hours_json(r, user, id),
        _ => Ok(Vec::new()),
    }
}

fn sample_by_id(r: &Reader, user: &User, trigger: &str, id: i64) -> Result<Option<Value>> {
    Ok(rows_for(r, user, trigger, Some(id))?.into_iter().next())
}

/// The newest rows of a trigger, newest first, with `since_id` for polling.
pub fn samples(
    r: &Reader,
    user: &User,
    trigger: &str,
    limit: usize,
    since_id: Option<i64>,
) -> Result<Vec<Value>> {
    let trigger = check_trigger(trigger)?;
    let limit = limit.clamp(1, 100);
    let mut rows = rows_for(r, user, trigger, None)?;
    if let Some(since) = since_id {
        rows.retain(|v| {
            v.get("id")
                .and_then(Value::as_i64)
                .is_some_and(|id| id > since)
        });
    }
    rows.truncate(limit);
    Ok(rows)
}

// ---------------------------------------------------------------------------- doors

#[derive(Debug, Default, serde::Deserialize)]
pub struct PollQuery {
    #[serde(default)]
    since_id: Option<i64>,
    #[serde(default)]
    limit: Option<i64>,
}

/// `GET /api/v1/zapier/test`: checks an API key for the Zapier app.
pub async fn test(c: Ctx) -> Result<Json<Value>> {
    let user = c.user()?;
    Ok(Json(json!({
        "ok": true,
        "success": true,
        "user": {
            "id": user.id,
            "username": user.username,
            "display_name": user.display_name(),
        }
    })))
}

/// `POST /api/v1/zapier/hooks`: the subscribe door of a REST hook trigger.
pub async fn subscribe_door(
    c: Ctx,
    Json(body): Json<Value>,
) -> Result<(twb_core::axum::http::StatusCode, Json<Value>)> {
    let user = c.user()?;
    let event = body
        .get("event")
        .and_then(Value::as_str)
        .map(str::trim)
        .ok_or_else(|| Error::field("event", "Choose a trigger event."))?;
    let url = body
        .get("url")
        .or_else(|| body.get("target_url"))
        .and_then(Value::as_str)
        .map(str::trim)
        .ok_or_else(|| Error::field("url", "A subscription needs a webhook address."))?;
    let allow_private: bool = c
        .read(|r| r.setting("allow_private_addresses"))
        .await
        .unwrap_or(false);
    let event = event.to_owned();
    let url = url.to_owned();
    let hook = c
        .write(move |tx| subscribe(tx, &user, &event, &url, allow_private))
        .await?;
    Ok((twb_core::axum::http::StatusCode::CREATED, Json(hook)))
}

/// `DELETE /api/v1/zapier/hooks/{id}`: the unsubscribe door.
pub async fn unsubscribe_door(c: Ctx, Path(id): Path<i64>) -> Result<Json<Value>> {
    let user = c.user()?;
    let removed = c.write(move |tx| unsubscribe(tx, &user, id)).await?;
    Ok(Json(removed))
}

async fn sample_door(c: Ctx, trigger: &'static str, query: PollQuery) -> Result<Json<Value>> {
    let user = c.user()?;
    let limit = query.limit.unwrap_or(3).clamp(1, 100) as usize;
    let rows = c
        .read(move |r| samples(r, &user, trigger, limit, query.since_id))
        .await?;
    Ok(Json(Value::Array(rows)))
}

async fn poll_door(c: Ctx, trigger: &'static str, query: PollQuery) -> Result<Json<Value>> {
    let user = c.user()?;
    let limit = query.limit.unwrap_or(100).clamp(1, 100) as usize;
    let rows = c
        .read(move |r| samples(r, &user, trigger, limit, query.since_id))
        .await?;
    Ok(Json(Value::Array(rows)))
}

pub async fn sample_new_bill(c: Ctx, Query(q): Query<PollQuery>) -> Result<Json<Value>> {
    sample_door(c, "new_bill", q).await
}
pub async fn poll_new_bill(c: Ctx, Query(q): Query<PollQuery>) -> Result<Json<Value>> {
    poll_door(c, "new_bill", q).await
}
pub async fn sample_bill_paid(c: Ctx, Query(q): Query<PollQuery>) -> Result<Json<Value>> {
    sample_door(c, "bill_paid", q).await
}
pub async fn poll_bill_paid(c: Ctx, Query(q): Query<PollQuery>) -> Result<Json<Value>> {
    poll_door(c, "bill_paid", q).await
}
pub async fn sample_new_client(c: Ctx, Query(q): Query<PollQuery>) -> Result<Json<Value>> {
    sample_door(c, "new_client", q).await
}
pub async fn poll_new_client(c: Ctx, Query(q): Query<PollQuery>) -> Result<Json<Value>> {
    poll_door(c, "new_client", q).await
}
pub async fn sample_new_hours(c: Ctx, Query(q): Query<PollQuery>) -> Result<Json<Value>> {
    sample_door(c, "new_hours", q).await
}
pub async fn poll_new_hours(c: Ctx, Query(q): Query<PollQuery>) -> Result<Json<Value>> {
    poll_door(c, "new_hours", q).await
}

fn choice(id: i64, label: Option<String>) -> Value {
    json!({"id": id.to_string(), "label": label.unwrap_or_default()})
}

fn choices_reply(rows: Vec<Value>) -> Json<Value> {
    Json(json!({"results": rows, "paging_token": null}))
}

/// `GET /api/v1/zapier/choices/clients`: names for a drop-down.
pub async fn choices_clients(c: Ctx) -> Result<Json<Value>> {
    let user = c.user()?;
    let rows = c
        .read(move |r| {
            let scope = user.scope(r)?;
            let vis = scope.clients("c.id");
            let sql = format!(
                "SELECT c.id, c.name FROM clients c WHERE {vis} ORDER BY c.name COLLATE NOCASE, c.id LIMIT 500"
            );
            let mut q = r.prepare(&sql)?;
            let rows = q.query_map([], |x| Ok(choice(x.get::<_, i64>(0)?, x.get::<_, Option<String>>(1)?)))?;
            Ok(rows.collect::<std::result::Result<Vec<_>, _>>()?)
        })
        .await?;
    Ok(choices_reply(rows))
}

/// `GET /api/v1/zapier/choices/projects`.
pub async fn choices_projects(c: Ctx) -> Result<Json<Value>> {
    let user = c.user()?;
    let rows = c
        .read(move |r| {
            let scope = user.scope(r)?;
            let vis = scope.projects("p.id");
            let sql = format!(
                "SELECT p.id, p.name FROM projects p WHERE p.status = 'active' AND {vis} ORDER BY p.name COLLATE NOCASE, p.id LIMIT 500"
            );
            let mut q = r.prepare(&sql)?;
            let rows = q.query_map([], |x| Ok(choice(x.get::<_, i64>(0)?, x.get::<_, Option<String>>(1)?)))?;
            Ok(rows.collect::<std::result::Result<Vec<_>, _>>()?)
        })
        .await?;
    Ok(choices_reply(rows))
}

/// `GET /api/v1/zapier/choices/tasks`.
pub async fn choices_tasks(c: Ctx) -> Result<Json<Value>> {
    let user = c.user()?;
    let rows = c
        .read(move |r| {
            let vis = if user.is_admin {
                "1=1".to_owned()
            } else if user.can("view_all_tasks") {
                user.scope(r)?.projects("t.project_id")
            } else {
                let uid = user.id;
                format!(
                    "(t.created_by = {uid} OR EXISTS (SELECT 1 FROM task_assignees ta WHERE ta.task_id = t.id AND ta.user_id = {uid}))"
                )
            };
            let sql = format!(
                "SELECT t.id, t.name FROM tasks t WHERE {vis} ORDER BY t.name COLLATE NOCASE, t.id LIMIT 500"
            );
            let mut q = r.prepare(&sql)?;
            let rows = q.query_map([], |x| Ok(choice(x.get::<_, i64>(0)?, x.get::<_, Option<String>>(1)?)))?;
            Ok(rows.collect::<std::result::Result<Vec<_>, _>>()?)
        })
        .await?;
    Ok(choices_reply(rows))
}

// ---------------------------------------------------------------------------- actions

fn allowed(body: &Value, allowed: &[&str]) -> Result<Map<String, Value>> {
    let obj = body
        .as_object()
        .ok_or_else(|| Error::invalid("The request body must be an object."))?;
    for key in obj.keys() {
        if !allowed.contains(&key.as_str()) {
            return Err(Error::field(
                format!("unknown_{key}"),
                format!("This action does not have a field called {key}."),
            ));
        }
    }
    Ok(obj.clone())
}

fn opt_text(obj: &Map<String, Value>, key: &str) -> Result<Option<String>> {
    match obj.get(key) {
        None => Ok(None),
        Some(Value::Null) => Ok(None),
        Some(Value::String(text)) => {
            let trimmed = text.trim();
            Ok((!trimmed.is_empty()).then(|| trimmed.to_owned()))
        }
        Some(_) => Err(Error::field(key, format!("{key} must be text."))),
    }
}

fn req_text(obj: &Map<String, Value>, key: &str) -> Result<String> {
    opt_text(obj, key)?.ok_or_else(|| Error::field(key, format!("{key} is required.")))
}

fn opt_id(obj: &Map<String, Value>, key: &str) -> Result<Option<i64>> {
    match obj.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Number(n)) => n
            .as_i64()
            .map(Some)
            .ok_or_else(|| Error::field(key, format!("{key} must be a whole number."))),
        Some(Value::String(text)) if text.trim().is_empty() => Ok(None),
        Some(Value::String(text)) => text
            .trim()
            .parse::<i64>()
            .map(Some)
            .map_err(|_| Error::field(key, format!("{key} must be a whole number."))),
        Some(_) => Err(Error::field(key, format!("{key} must be a whole number."))),
    }
}

fn opt_bool(obj: &Map<String, Value>, key: &str) -> Result<Option<bool>> {
    match obj.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Bool(b)) => Ok(Some(*b)),
        Some(Value::String(text)) => match text.trim().to_ascii_lowercase().as_str() {
            "true" | "1" | "yes" | "on" => Ok(Some(true)),
            "false" | "0" | "no" | "off" | "" => Ok(Some(false)),
            _ => Err(Error::field(key, format!("{key} must be true or false."))),
        },
        Some(_) => Err(Error::field(key, format!("{key} must be true or false."))),
    }
}

fn opt_dec(obj: &Map<String, Value>, key: &str) -> Result<Option<Dec4>> {
    match obj.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Number(n)) => Dec4::parse(&n.to_string()).map(Some),
        Some(Value::String(text)) if text.trim().is_empty() => Ok(None),
        Some(Value::String(text)) => Dec4::parse(text).map(Some),
        Some(_) => Err(Error::field(key, format!("{key} must be a number."))),
    }
}

fn hours_to_seconds(hours: Dec4) -> Result<i64> {
    if hours.is_zero() || hours.is_negative() {
        return Err(Error::field("hours", "hours must be more than zero."));
    }
    let raw = hours.raw() as i128;
    let seconds = (raw * 3600 + 5000) / 10_000;
    i64::try_from(seconds).map_err(|_| Error::field("hours", "hours is too large."))
}

/// `POST /api/v1/zapier/actions/clients`
pub async fn create_client_action(
    c: Ctx,
    Json(body): Json<Value>,
) -> Result<(twb_core::axum::http::StatusCode, Json<Value>)> {
    let user = c.user()?;
    let obj = allowed(
        &body,
        &[
            "name",
            "description",
            "contact_person",
            "email",
            "phone",
            "address",
            "street",
            "postcode",
            "city",
            "country",
            "vat_id",
        ],
    )?;
    if !twb_clients::rules::can_create_client(&user) {
        return Err(Error::forbidden());
    }
    let new = twb_clients::store::NewClient {
        name: req_text(&obj, "name")?,
        description: opt_text(&obj, "description")?,
        contact_person: opt_text(&obj, "contact_person")?,
        email: opt_text(&obj, "email")?,
        phone: opt_text(&obj, "phone")?,
        address: opt_text(&obj, "address")?,
        street: opt_text(&obj, "street")?,
        postcode: opt_text(&obj, "postcode")?,
        city: opt_text(&obj, "city")?,
        country: opt_text(&obj, "country")?,
        vat_id: opt_text(&obj, "vat_id")?,
        leitweg_id: None,
        sdi_codice_destinatario: None,
        pec_email: None,
        codice_fiscale: None,
        provincia: None,
        default_hourly_rate: None,
        billable: opt_bool(&obj, "billable")?,
        prepaid_hours_monthly: None,
        prepaid_reset_day: None,
        custom_fields: None,
    };
    let client = c
        .write(move |tx| twb_clients::store::create(tx, &user, new))
        .await?;
    Ok((
        twb_core::axum::http::StatusCode::CREATED,
        Json(serde_json::to_value(client)?),
    ))
}

/// `POST /api/v1/zapier/actions/tasks`
pub async fn create_task_action(
    c: Ctx,
    Json(body): Json<Value>,
) -> Result<(twb_core::axum::http::StatusCode, Json<Value>)> {
    let user = c.user()?;
    let obj = allowed(
        &body,
        &[
            "project_id",
            "name",
            "description",
            "status",
            "priority",
            "due_date",
            "estimated_hours",
        ],
    )?;
    let project_id = opt_id(&obj, "project_id")?
        .ok_or_else(|| Error::field("project_id", "project_id is required."))?;
    let name = req_text(&obj, "name")?;
    let priority = match opt_text(&obj, "priority")?
        .as_deref()
        .map(str::to_ascii_lowercase)
    {
        None => twb_tasks::rules::Priority::Medium,
        Some(value) => twb_tasks::rules::Priority::parse(&value)?,
    };
    let due_date = match opt_text(&obj, "due_date")? {
        Some(text) => Some(
            Date::parse(&text)
                .map_err(|_| Error::field("due_date", "Enter a date, like 2026-03-04."))?,
        ),
        None => None,
    };
    let new = twb_tasks::store::NewTask {
        name,
        project_id,
        description: opt_text(&obj, "description")?,
        priority,
        status: opt_text(&obj, "status")?,
        estimated_hours: opt_dec(&obj, "estimated_hours")?,
        hourly_rate: None,
        due_date,
        assignee_ids: Vec::new(),
        tags: None,
        color: None,
        milestone_id: None,
        default_billable: twb_tasks::rules::DefaultBillable::Project,
        custom_fields: None,
        created_by: None,
    };
    let task = c
        .write(move |tx| twb_tasks::store::create_task(tx, &user, new))
        .await?;
    Ok((
        twb_core::axum::http::StatusCode::CREATED,
        Json(serde_json::to_value(task)?),
    ))
}

/// `POST /api/v1/zapier/actions/time-entries`
pub async fn create_hours_action(
    c: Ctx,
    Json(body): Json<Value>,
) -> Result<(twb_core::axum::http::StatusCode, Json<Value>)> {
    let user = c.user()?;
    let obj = allowed(
        &body,
        &[
            "date",
            "start_time",
            "hours",
            "duration_minutes",
            "duration_seconds",
            "project_id",
            "client_id",
            "task_id",
            "notes",
            "tags",
            "billable",
        ],
    )?;
    let project_id = opt_id(&obj, "project_id")?;
    let client_id = opt_id(&obj, "client_id")?;
    let task_id = opt_id(&obj, "task_id")?;
    if project_id.is_none() && client_id.is_none() {
        return Err(Error::field(
            "project_id",
            "Choose a project or a client for the hours.",
        ));
    }
    let seconds = if let Some(hours) = opt_dec(&obj, "hours")? {
        hours_to_seconds(hours)?
    } else if let Some(minutes) = opt_id(&obj, "duration_minutes")? {
        if minutes <= 0 {
            return Err(Error::field(
                "duration_minutes",
                "duration_minutes must be more than zero.",
            ));
        }
        minutes * 60
    } else if let Some(seconds) = opt_id(&obj, "duration_seconds")? {
        if seconds <= 0 {
            return Err(Error::field(
                "duration_seconds",
                "duration_seconds must be more than zero.",
            ));
        }
        seconds
    } else {
        return Err(Error::field("hours", "hours is required."));
    };
    let start_raw = opt_text(&obj, "start_time")?;
    let date_raw = opt_text(&obj, "date")?;
    let notes = opt_text(&obj, "notes")?;
    let tags = opt_text(&obj, "tags")?;
    let billable = opt_bool(&obj, "billable")?;
    let entry = c
        .write(move |tx| {
            let owner_id = user.id;
            let tz = twb_time::store::zone_of(tx, owner_id)?;
            let (start, end, duration) = match start_raw.as_deref() {
                Some(text) => {
                    let start = twb_time::store::parse_instant(text, tz)?;
                    let end = start.add_seconds(seconds);
                    (start, Some(end), Some(seconds))
                }
                None => {
                    let day_text = date_raw
                        .as_deref()
                        .ok_or_else(|| Error::field("date", "Enter a date, like 2026-03-04."))?;
                    let day = Date::parse(day_text)
                        .map_err(|_| Error::field("date", "Enter a date, like 2026-03-04."))?;
                    let (start, end) = twb_time::timesheet::place_duration_entry(
                        tx, owner_id, day, seconds, None,
                    )?;
                    (start, Some(end), Some(seconds))
                }
            };
            let mut new = twb_time::store::NewEntry::new(start);
            new.user_id = Some(owner_id);
            new.project_id = project_id;
            new.client_id = client_id;
            new.task_id = task_id;
            new.end_time = end;
            new.duration_seconds = duration;
            new.notes = notes;
            new.tags = tags;
            new.source = "api".to_owned();
            new.billable = billable;
            twb_time::store::save_entry(tx, &user, new)
        })
        .await?;
    Ok((
        twb_core::axum::http::StatusCode::CREATED,
        Json(json!({"id": entry.id, "time_entry": entry})),
    ))
}
