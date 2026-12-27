//! The doors of this area.

use serde::{Deserialize, Serialize};
use ts_rs::TS;
use twb_core::axum::http::StatusCode;
use twb_core::rusqlite::{OptionalExtension, params};
use twb_core::serde_json::{Value, json};
use twb_core::{Ctx, Dec4, Error, Json, Path, Query, Reader, Result, User};

use crate::access::{self, ProjectInfo};
use crate::costs::{self, CostEffect};
use crate::fees::{self, FeeInput};
use crate::goods::{self, GoodInput, Place};
use crate::lines::{self, Line, LineInput, List, RateOverride};
use crate::projectcosts::{self, CostInput, ProjectCost};
use crate::recurring;
use crate::snapshot::{self, Reach, Repriced};
use crate::{fx, prepaid};

// ---- access ----

fn project_access(r: &Reader, user: &User, project_id: i64) -> Result<()> {
    access::project_visible(r, user, project_id).map(|_| ())
}

/// The project, when this person may see it and change its prices.
fn project_editable(r: &Reader, user: &User, project_id: i64) -> Result<ProjectInfo> {
    access::project_editable(r, user, project_id)
}

fn client_access(r: &Reader, user: &User, client_id: i64) -> Result<()> {
    let found: Option<i64> = r
        .query_row("SELECT id FROM clients WHERE id = ?1", [client_id], |x| {
            x.get(0)
        })
        .optional()?;
    if found.is_none() || !user.scope(r)?.allows_client(client_id) {
        return Err(Error::not_found("Client not found"));
    }
    Ok(())
}

/// Prices are changed only by someone who also sees them.
fn prices_too(user: &User) -> Result<()> {
    if user.see_prices() {
        Ok(())
    } else {
        Err(Error::forbidden())
    }
}

// ---- project costs ----

#[derive(Debug, Deserialize)]
pub struct Page {
    page: Option<u32>,
    per_page: Option<u32>,
}

#[derive(Debug, Serialize, TS)]
pub struct Pagination {
    pub page: u32,
    pub per_page: u32,
    pub total: u32,
    pub pages: u32,
    pub has_next: bool,
    pub has_prev: bool,
    pub next_page: Option<u32>,
    pub prev_page: Option<u32>,
}

#[derive(Debug, Serialize, TS)]
pub struct CategoryChoice {
    pub id: i64,
    pub name: String,
    pub is_active: bool,
}

#[derive(Debug, Serialize, TS)]
pub struct CostList {
    pub project_name: String,
    pub costs: Vec<ProjectCost>,
    pub pagination: Pagination,
    /// Over all costs that fit, not only this page.
    pub total_costs: Dec4,
    pub billable_costs: Dec4,
    pub count: u32,
    pub category_breakdown: Vec<projectcosts::CategoryTotal>,
    pub categories: Vec<CategoryChoice>,
    pub currency_code: String,
    pub currencies: Vec<String>,
}

fn categories(r: &Reader) -> Result<Vec<CategoryChoice>> {
    let mut q = r.prepare("SELECT id, name, is_active FROM expense_categories ORDER BY name")?;
    let rows = q.query_map([], |x| {
        Ok(CategoryChoice {
            id: x.get(0)?,
            name: x.get(1)?,
            is_active: x.get(2)?,
        })
    })?;
    Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
}

pub async fn list_costs(
    c: Ctx,
    Path(project_id): Path<i64>,
    Query(mut which): Query<projectcosts::Which>,
    Query(page): Query<Page>,
) -> Result<Json<CostList>> {
    let user = c.user()?;
    // A person without `see_prices` gets only the costs they logged, and totals over those rows.
    if !user.see_prices() {
        if which.user_id.is_some_and(|id| id != user.id) {
            return Err(Error::forbidden());
        }
        which.user_id = Some(user.id);
    }
    let reply = c
        .read(move |r| {
            project_access(r, &user, project_id)?;
            let all = projectcosts::of_project(r, project_id, &which)?;
            let total = all.len() as u32;
            let per_page = page.per_page.unwrap_or(50).clamp(1, 100);
            let number = page.page.unwrap_or(1).max(1);
            let pages = total.div_ceil(per_page);
            let project_name = r.query_row(
                "SELECT name FROM projects WHERE id = ?1",
                [project_id],
                |x| x.get(0),
            )?;
            let currency_code = crate::currency_for(r, Some(project_id), None)?;
            Ok(CostList {
                project_name,
                total_costs: projectcosts::total(&all)?,
                billable_costs: projectcosts::total_billable(&all)?,
                category_breakdown: projectcosts::by_category(&all)?,
                count: total,
                costs: all
                    .into_iter()
                    .skip(((number - 1) as usize).saturating_mul(per_page as usize))
                    .take(per_page as usize)
                    .collect(),
                pagination: Pagination {
                    page: number,
                    per_page,
                    total,
                    pages,
                    has_next: number < pages,
                    has_prev: number > 1,
                    next_page: (number < pages).then(|| number + 1),
                    prev_page: (number > 1).then(|| number - 1),
                },
                categories: categories(r)?,
                currencies: fx::choices(r, &[&currency_code])?,
                currency_code,
            })
        })
        .await?;
    Ok(Json(reply))
}

pub async fn create_cost(
    c: Ctx,
    Path(project_id): Path<i64>,
    Json(input): Json<CostInput>,
) -> Result<(StatusCode, Json<Value>)> {
    let user = c.user()?;
    let cost = c
        .write(move |tx| {
            project_editable(tx, &user, project_id)?;
            projectcosts::create(tx, project_id, user.id, &input)
        })
        .await?;
    Ok((
        StatusCode::CREATED,
        Json(json!({ "message": "Project cost created successfully", "cost": cost })),
    ))
}

/// The cost, when its project may be seen.
fn visible(r: &Reader, user: &User, id: i64) -> Result<ProjectCost> {
    let cost = projectcosts::get(r, id)?;
    project_access(r, user, cost.project_id)
        .map_err(|_| Error::not_found("Project cost not found"))?;
    Ok(cost)
}

pub async fn get_cost(c: Ctx, Path(id): Path<i64>) -> Result<Json<Value>> {
    let user = c.user()?;
    let cost = c
        .read(move |r| {
            let cost = visible(r, &user, id)?;
            // A door with `shows` gives only own rows to a person without `see_prices`.
            if !user.see_prices() && cost.user_id != user.id {
                return Err(Error::not_found("Project cost not found"));
            }
            Ok(cost)
        })
        .await?;
    Ok(Json(json!({ "cost": cost })))
}

pub async fn update_cost(
    c: Ctx,
    Path(id): Path<i64>,
    Json(input): Json<CostInput>,
) -> Result<Json<Value>> {
    let user = c.user()?;
    let cost = c
        .write(move |tx| {
            let cost = visible(tx, &user, id)?;
            if !user.see_prices() && cost.user_id != user.id {
                return Err(Error::forbidden());
            }
            projectcosts::update(tx, &user, id, &input)
        })
        .await?;
    Ok(Json(
        json!({ "message": "Project cost updated successfully", "cost": cost }),
    ))
}

pub async fn delete_cost(c: Ctx, Path(id): Path<i64>) -> Result<Json<Value>> {
    let user = c.user()?;
    c.write(move |tx| {
        visible(tx, &user, id)?;
        projectcosts::delete(tx, &user, id)
    })
    .await?;
    Ok(Json(
        json!({ "message": "Project cost deleted successfully" }),
    ))
}

// ---- recurring costs ----

#[derive(Debug, Default, Deserialize)]
pub struct RecurringQuery {
    page: Option<u32>,
    per_page: Option<u32>,
    is_active: Option<String>,
}

pub async fn list_recurring(
    c: Ctx,
    Path(project_id): Path<i64>,
    Query(which): Query<RecurringQuery>,
) -> Result<Json<Value>> {
    let user = c.user()?;
    let reply = c
        .read(move |r| {
            project_access(r, &user, project_id)?;
            let mut all = recurring::list(r, project_id)?;
            if let Some(active) = which.is_active.as_deref() {
                let wanted = active.trim().eq_ignore_ascii_case("true");
                all.retain(|item| item.is_active == wanted);
            }
            let total = all.len() as u32;
            let per_page = which.per_page.unwrap_or(50).clamp(1, 100);
            let number = which.page.unwrap_or(1).max(1);
            let pages = total.div_ceil(per_page);
            let start = ((number - 1) as usize).saturating_mul(per_page as usize);
            let items: Vec<_> = all
                .into_iter()
                .skip(start)
                .take(per_page as usize)
                .collect();
            let pagination = Pagination {
                page: number,
                per_page,
                total,
                pages,
                has_next: number < pages,
                has_prev: number > 1,
                next_page: (number < pages).then(|| number + 1),
                prev_page: (number > 1).then(|| number - 1),
            };
            Ok(json!({ "recurring_costs": items, "pagination": pagination }))
        })
        .await?;
    Ok(Json(reply))
}

pub async fn create_recurring(
    c: Ctx,
    Path(project_id): Path<i64>,
    Json(body): Json<Value>,
) -> Result<(StatusCode, Json<Value>)> {
    let user = c.user()?;
    let item = c
        .write(move |tx| recurring::create(tx, &user, project_id, &body))
        .await?;
    Ok((
        StatusCode::CREATED,
        Json(json!({
            "message": "Recurring project cost created successfully",
            "recurring_cost": item,
        })),
    ))
}

pub async fn get_recurring(c: Ctx, Path(id): Path<i64>) -> Result<Json<Value>> {
    let user = c.user()?;
    let item = c
        .read(move |r| {
            let Some(item) = recurring::find(r, id)? else {
                return Err(Error::not_found("Recurring cost not found"));
            };
            project_access(r, &user, item.project_id)?;
            Ok(item)
        })
        .await?;
    Ok(Json(json!({ "recurring_cost": item })))
}

pub async fn update_recurring(
    c: Ctx,
    Path(id): Path<i64>,
    Json(body): Json<Value>,
) -> Result<Json<Value>> {
    let user = c.user()?;
    let item = c
        .write(move |tx| recurring::update(tx, &user, id, &body))
        .await?;
    Ok(Json(json!({
        "message": "Recurring project cost updated successfully",
        "recurring_cost": item,
    })))
}

pub async fn delete_recurring(c: Ctx, Path(id): Path<i64>) -> Result<Json<Value>> {
    let user = c.user()?;
    c.write(move |tx| recurring::delete(tx, &user, id)).await?;
    Ok(Json(
        json!({"message": "Recurring cost deleted successfully"}),
    ))
}

pub async fn generate_recurring_now(
    c: Ctx,
    Path((project_id, id)): Path<(i64, i64)>,
) -> Result<Json<Value>> {
    let user = c.user()?;
    let cost_id = c
        .write(move |tx| {
            let Some(item) = recurring::find(tx, id)? else {
                return Err(Error::not_found("Recurring cost not found"));
            };
            if item.project_id != project_id {
                return Err(Error::not_found("Recurring cost not found"));
            }
            recurring::generate_now(tx, &user, id)
        })
        .await?;
    Ok(Json(json!({"success": true, "cost_id": cost_id})))
}

pub async fn recurring_costs_job(app: twb_core::App) -> Result<()> {
    app.write(|tx| {
        recurring::generate_due(tx)?;
        Ok(())
    })
    .await
}

// ---- extra goods ----

pub async fn list_goods(c: Ctx, Path(project_id): Path<i64>) -> Result<Json<Value>> {
    let user = c.user()?;
    let reply = c
        .read(move |r| {
            project_access(r, &user, project_id)?;
            let goods = goods::list(r, Some(project_id), None, false)?;
            let (total_amount, billable_amount) = goods::totals(&goods)?;
            let count = goods.len();
            Ok(json!({
                "goods": goods,
                "total_amount": total_amount,
                "billable_amount": billable_amount,
                "count": count,
            }))
        })
        .await?;
    Ok(Json(reply))
}

pub async fn create_good(
    c: Ctx,
    Path(project_id): Path<i64>,
    Json(input): Json<GoodInput>,
) -> Result<(StatusCode, Json<Value>)> {
    let user = c.user()?;
    let good = c
        .write(move |tx| {
            project_access(tx, &user, project_id)?;
            let currency = crate::currency_for(tx, Some(project_id), None)?;
            let place = Place {
                project_id: Some(project_id),
                invoice_id: None,
                currency_code: currency,
                created_by: user.id,
                stock_item_id: None,
            };
            goods::create(tx, &input, &place)
        })
        .await?;
    Ok((StatusCode::CREATED, Json(json!({ "good": good }))))
}

fn good_in_project(r: &Reader, user: &User, project_id: i64, good_id: i64) -> Result<goods::Good> {
    let good = goods::get(r, good_id).map_err(|_| Error::not_found("Extra good not found"))?;
    if good.project_id != Some(project_id) {
        return Err(Error::not_found("Extra good not found"));
    }
    project_access(r, user, project_id)?;
    if !(user.is_admin || good.created_by == user.id) {
        return Err(Error::forbidden());
    }
    Ok(good)
}

pub async fn update_good(
    c: Ctx,
    Path((project_id, good_id)): Path<(i64, i64)>,
    Json(input): Json<GoodInput>,
) -> Result<Json<Value>> {
    let user = c.user()?;
    let good = c
        .write(move |tx| {
            good_in_project(tx, &user, project_id, good_id)?;
            goods::update(tx, good_id, &input)
        })
        .await?;
    Ok(Json(json!({ "good": good })))
}

pub async fn delete_good(
    c: Ctx,
    Path((project_id, good_id)): Path<(i64, i64)>,
) -> Result<Json<Value>> {
    let user = c.user()?;
    c.write(move |tx| {
        good_in_project(tx, &user, project_id, good_id)?;
        goods::delete(tx, good_id)
    })
    .await?;
    Ok(Json(json!({"message": "Extra good deleted successfully"})))
}

// ---- fixed fees ----

fn fee_project(r: &Reader, user: &User, project_id: i64) -> Result<ProjectInfo> {
    let project = access::project_visible(r, user, project_id)?;
    if !access::can_edit(user, project.created_by) {
        return Err(Error::forbidden());
    }
    if !project.is_fixed_fee {
        return Err(Error::not_found("Fixed fee project not found"));
    }
    Ok(project)
}

fn text_of<'a>(body: &'a Value, key: &str) -> &'a str {
    body.get(key).and_then(|v| v.as_str()).unwrap_or("")
}

fn fee_input(body: &Value, date_key: &str) -> FeeInput {
    FeeInput {
        name: text_of(body, "name").to_owned(),
        fee_date: text_of(body, date_key).to_owned(),
        amount: body.get("amount").cloned().unwrap_or(Value::Null),
    }
}

pub async fn create_fee(
    c: Ctx,
    Path(project_id): Path<i64>,
    Json(body): Json<Value>,
) -> Result<(StatusCode, Json<Value>)> {
    let user = c.user()?;
    let fee = c
        .write(move |tx| {
            fee_project(tx, &user, project_id)?;
            fees::create(tx, project_id, &fee_input(&body, "fee_date"), Some(user.id))
        })
        .await?;
    Ok((
        StatusCode::CREATED,
        Json(json!({"message": "Fee added", "fee": fee})),
    ))
}

pub async fn create_monthly_fees(
    c: Ctx,
    Path(project_id): Path<i64>,
    Json(body): Json<Value>,
) -> Result<(StatusCode, Json<Value>)> {
    let user = c.user()?;
    let fees = c
        .write(move |tx| {
            fee_project(tx, &user, project_id)?;
            if text_of(&body, "first_date").trim().is_empty() {
                return Err(Error::field("first_date", "Choose the first date"));
            }
            let months = body.get("months").and_then(|v| v.as_i64()).ok_or_else(|| {
                Error::field("months", "Enter the number of months, from 1 to 60")
            })?;
            fees::create_monthly(
                tx,
                project_id,
                &fee_input(&body, "first_date"),
                months,
                Some(user.id),
            )
        })
        .await?;
    Ok((
        StatusCode::CREATED,
        Json(json!({"message": "Monthly fees added", "fees": fees})),
    ))
}

pub async fn update_fee(
    c: Ctx,
    Path((project_id, fee_id)): Path<(i64, i64)>,
    Json(body): Json<Value>,
) -> Result<Json<Value>> {
    let user = c.user()?;
    let fee = c
        .write(move |tx| {
            let old = fees::get(tx, fee_id).map_err(|_| Error::not_found("Fee not found"))?;
            if old.project_id != project_id {
                return Err(Error::not_found("Fee not found"));
            }
            fee_project(tx, &user, project_id)?;
            fees::update(tx, fee_id, &fee_input(&body, "fee_date"))
        })
        .await?;
    Ok(Json(json!({"message": "Fee saved", "fee": fee})))
}

pub async fn delete_fee(
    c: Ctx,
    Path((project_id, fee_id)): Path<(i64, i64)>,
) -> Result<Json<Value>> {
    let user = c.user()?;
    c.write(move |tx| {
        let old = fees::get(tx, fee_id).map_err(|_| Error::not_found("Fee not found"))?;
        if old.project_id != project_id {
            return Err(Error::not_found("Fee not found"));
        }
        fee_project(tx, &user, project_id)?;
        fees::delete(tx, fee_id)
    })
    .await?;
    Ok(Json(json!({"message": "Fee deleted"})))
}

// ---- project price lines (`rate_overrides`) ----

fn sent<'de, D, T>(d: D) -> std::result::Result<Option<Option<T>>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: serde::Deserialize<'de>,
{
    Option::<T>::deserialize(d).map(Some)
}

fn opt_id<'de, D>(d: D) -> std::result::Result<Option<i64>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    match Option::<Value>::deserialize(d)? {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Number(n)) => n
            .as_i64()
            .map(Some)
            .ok_or_else(|| serde::de::Error::custom("user_id must be an integer or null")),
        Some(Value::String(text)) if text.trim().is_empty() => Ok(None),
        Some(Value::String(text)) => text
            .trim()
            .parse::<i64>()
            .map(Some)
            .map_err(|_| serde::de::Error::custom("user_id must be an integer or null")),
        Some(_) => Err(serde::de::Error::custom(
            "user_id must be an integer or null",
        )),
    }
}

fn sent_opt_id<'de, D>(d: D) -> std::result::Result<Option<Option<i64>>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    opt_id(d).map(Some)
}

/// A price sent as a number or text; null and an empty text mean "not sent" (the screen of a
/// person who may not see prices leaves a hidden price empty).
fn optional_dec<'de, D>(d: D) -> std::result::Result<Option<Dec4>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    match Option::<Value>::deserialize(d)? {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(s)) if s.trim().is_empty() => Ok(None),
        Some(value) => serde_json::from_value::<Dec4>(value)
            .map(Some)
            .map_err(serde::de::Error::custom),
    }
}

#[derive(Debug, Deserialize, TS)]
pub struct RateOverrideInput {
    #[serde(default, deserialize_with = "opt_id")]
    #[ts(type = "number | null")]
    pub user_id: Option<i64>,
    #[serde(default, deserialize_with = "optional_dec")]
    pub hourly_rate: Option<Dec4>,
    #[serde(default)]
    pub effective_from: Option<String>,
    #[serde(default)]
    pub effective_to: Option<String>,
}

#[derive(Debug, Deserialize, TS)]
pub struct RateOverrideChange {
    #[serde(default, deserialize_with = "sent_opt_id")]
    #[ts(optional, type = "number | null")]
    pub user_id: Option<Option<i64>>,
    #[serde(default, deserialize_with = "optional_dec")]
    pub hourly_rate: Option<Dec4>,
    #[serde(default, deserialize_with = "sent")]
    #[ts(optional)]
    pub effective_from: Option<Option<String>>,
    #[serde(default, deserialize_with = "sent")]
    #[ts(optional)]
    pub effective_to: Option<Option<String>>,
}

fn price_of(rate: Dec4) -> Value {
    Value::String(rate.to_string())
}

pub async fn list_rate_overrides(c: Ctx, Path(project_id): Path<i64>) -> Result<Json<Value>> {
    let user = c.user()?;
    let list = c
        .read(move |r| {
            project_access(r, &user, project_id)?;
            let lines = lines::lines(r, List::Project, Some(project_id))?;
            Ok(lines.into_iter().map(RateOverride::of).collect::<Vec<_>>())
        })
        .await?;
    Ok(Json(json!({ "rate_overrides": list })))
}

pub async fn create_rate_override(
    c: Ctx,
    Path(project_id): Path<i64>,
    Json(input): Json<RateOverrideInput>,
) -> Result<(StatusCode, Json<Value>)> {
    let user = c.user()?;
    let rate = c
        .write(move |tx| {
            project_editable(tx, &user, project_id)?;
            let line = LineInput {
                user_id: Some(input.user_id),
                hourly_rate: input.hourly_rate.map(price_of),
                effective_from: input.effective_from,
                effective_to: input.effective_to,
            };
            let line = lines::add(tx, List::Project, Some(project_id), &line)?;
            Ok(RateOverride::of(line))
        })
        .await?;
    Ok((StatusCode::CREATED, Json(json!({ "rate_override": rate }))))
}

fn project_line(r: &Reader, id: i64) -> Result<Line> {
    lines::line(r, List::Project, id).map_err(|e| {
        if e.status == StatusCode::NOT_FOUND {
            Error::not_found("RateOverride not found")
        } else {
            e
        }
    })
}

pub async fn get_rate_override(c: Ctx, Path(id): Path<i64>) -> Result<Json<Value>> {
    let user = c.user()?;
    let rate = c
        .read(move |r| {
            let line = project_line(r, id)?;
            project_access(r, &user, line.project_id.unwrap_or_default())?;
            Ok(RateOverride::of(line))
        })
        .await?;
    Ok(Json(json!({ "rate_override": rate })))
}

pub async fn update_rate_override(
    c: Ctx,
    Path(id): Path<i64>,
    Json(input): Json<RateOverrideChange>,
) -> Result<Json<Value>> {
    let user = c.user()?;
    let rate = c
        .write(move |tx| {
            let old = project_line(tx, id)?;
            project_editable(tx, &user, old.project_id.unwrap_or_default())?;
            let date = |sent: Option<Option<String>>| match sent {
                None => None,
                Some(None) => Some(String::new()),
                Some(Some(text)) => Some(text),
            };
            let line = LineInput {
                user_id: input.user_id,
                hourly_rate: input.hourly_rate.map(price_of),
                effective_from: date(input.effective_from),
                effective_to: date(input.effective_to),
            };
            let line = lines::update(tx, List::Project, id, &line)?;
            Ok(RateOverride::of(line))
        })
        .await?;
    Ok(Json(json!({ "rate_override": rate })))
}

pub async fn delete_rate_override(c: Ctx, Path(id): Path<i64>) -> Result<Json<Value>> {
    let user = c.user()?;
    c.write(move |tx| {
        let old = project_line(tx, id)?;
        project_editable(tx, &user, old.project_id.unwrap_or_default())?;
        lines::remove(tx, List::Project, id)?;
        Ok(())
    })
    .await?;
    Ok(Json(
        json!({"message": "Rate override deleted successfully"}),
    ))
}

// ---- project reprice ----

pub async fn reprice_project_preview(
    c: Ctx,
    Path(project_id): Path<i64>,
) -> Result<Json<Repriced>> {
    let user = c.user()?;
    let result = c
        .write(move |tx| {
            project_editable(tx, &user, project_id)?;
            let reach = Reach {
                project_id: Some(project_id),
                ..Reach::default()
            };
            snapshot::reprice_unbilled(tx, &reach, true)
        })
        .await?;
    Ok(Json(result))
}

pub async fn reprice_project_apply(c: Ctx, Path(project_id): Path<i64>) -> Result<Json<Repriced>> {
    let user = c.user()?;
    let result = c
        .write(move |tx| {
            project_editable(tx, &user, project_id)?;
            let reach = Reach {
                project_id: Some(project_id),
                ..Reach::default()
            };
            snapshot::reprice_unbilled(tx, &reach, false)
        })
        .await?;
    Ok(Json(result))
}

// ---- cost per person ----

#[derive(Debug, Serialize, TS)]
pub struct Person {
    pub id: i64,
    pub name: String,
}

fn people(r: &Reader) -> Result<Vec<Person>> {
    let mut q = r.prepare(
        "SELECT id, coalesce(nullif(full_name, ''), username) FROM users WHERE is_active = 1 AND portal_only = 0 ORDER BY 2",
    )?;
    let rows = q.query_map([], |x| {
        Ok(Person {
            id: x.get(0)?,
            name: x.get(1)?,
        })
    })?;
    Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
}

/// The clients this person may see, for choosing whose price list to open.
pub async fn list_clients(c: Ctx) -> Result<Json<Value>> {
    let user = c.user()?;
    let clients = c
        .read(move |r| {
            let scope = user.scope(r)?;
            let mut q = r.prepare("SELECT id, name FROM clients ORDER BY name")?;
            let rows = q.query_map([], |x| {
                Ok(Person {
                    id: x.get(0)?,
                    name: x.get(1)?,
                })
            })?;
            let all = rows.collect::<twb_core::rusqlite::Result<Vec<_>>>()?;
            Ok(all
                .into_iter()
                .filter(|c| scope.allows_client(c.id))
                .collect::<Vec<_>>())
        })
        .await?;
    Ok(Json(json!({ "clients": clients })))
}

pub async fn list_people(c: Ctx) -> Result<Json<Value>> {
    let people = c.read(people).await?;
    Ok(Json(json!({ "people": people })))
}

pub async fn cost_rows(c: Ctx, Path(user_id): Path<i64>) -> Result<Json<Value>> {
    let rows = c.read(move |r| costs::rows(r, user_id)).await?;
    Ok(Json(json!({ "cost_rates": rows })))
}

#[derive(Debug, Deserialize, TS)]
pub struct CostChange {
    /// `save` (default) or `delete`.
    #[serde(default)]
    #[ts(optional)]
    pub action: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub row_id: Option<i64>,
    #[serde(default)]
    #[ts(optional, type = "string")]
    pub cost_rate: Option<Value>,
    #[serde(default)]
    #[ts(optional)]
    pub start_date: Option<String>,
}

fn change_cost(
    tx: &twb_core::Tx,
    user_id: i64,
    change: &CostChange,
    dry_run: bool,
) -> Result<CostEffect> {
    match change.action.as_deref().unwrap_or("save") {
        "delete" => {
            let row = change
                .row_id
                .ok_or_else(|| Error::not_found("Cost row not found"))?;
            costs::delete_cost_rate(tx, user_id, row, dry_run)
        }
        "save" => {
            let text = match &change.cost_rate {
                Some(Value::String(s)) => s.clone(),
                Some(Value::Number(n)) => n.to_string(),
                _ => String::new(),
            };
            let rate = costs::parse_cost(&text)?;
            let start = lines::parse_optional_date(change.start_date.as_deref(), "start_date")
                .map_err(|_| Error::field("start_date", "Enter a valid start date."))?;
            costs::set_cost_rate(tx, user_id, rate, start, dry_run)
        }
        _ => Err(Error::field("action", "Unknown action.")),
    }
}

/// How many hours the change would reach. Nothing is saved.
pub async fn preview_cost(
    c: Ctx,
    Path(user_id): Path<i64>,
    Json(change): Json<CostChange>,
) -> Result<Json<CostEffect>> {
    // A dry run writes nothing; the write lock only gives it the same view as the apply.
    let effect = c
        .write(move |tx| change_cost(tx, user_id, &change, true))
        .await?;
    Ok(Json(effect))
}

pub async fn apply_cost(
    c: Ctx,
    Path(user_id): Path<i64>,
    Json(change): Json<CostChange>,
) -> Result<Json<CostEffect>> {
    let effect = c
        .write(move |tx| change_cost(tx, user_id, &change, false))
        .await?;
    Ok(Json(effect))
}

// ---- price lists ----

#[derive(Debug, Serialize, TS)]
pub struct PriceList {
    pub lines: Vec<Line>,
    pub currency_code: String,
    /// The currency set for this client or project; empty = none of its own.
    pub own_currency: Option<String>,
    pub people: Vec<Person>,
    pub currencies: Vec<String>,
    pub name: Option<String>,
    /// The client's one price, used when no line holds.
    pub default_hourly_rate: Option<Dec4>,
}

fn price_list(r: &Reader, list: List, owner: Option<i64>) -> Result<PriceList> {
    let currency_code = match owner {
        Some(id) => crate::currency_for(r, None, Some(id))?,
        None => crate::office_currency(r)?,
    };
    let mut own = None;
    let mut name = None;
    let mut default_hourly_rate = None;
    if let Some(id) = owner {
        own = r
            .query_row(
                "SELECT currency_code FROM price_currencies WHERE client_id = ?1",
                [id],
                |x| x.get(0),
            )
            .optional()?;
        (name, default_hourly_rate) = r.query_row(
            "SELECT name, default_hourly_rate FROM clients WHERE id = ?1",
            [id],
            |x| Ok((x.get(0)?, x.get(1)?)),
        )?;
    }
    Ok(PriceList {
        lines: lines::lines(r, list, owner)?,
        currencies: fx::choices(r, &[&currency_code])?,
        currency_code,
        own_currency: own,
        people: people(r)?,
        name,
        default_hourly_rate,
    })
}

pub async fn person_list(c: Ctx) -> Result<Json<PriceList>> {
    prices_too(&*c.user()?)?;
    Ok(Json(c.read(|r| price_list(r, List::Person, None)).await?))
}

pub async fn client_list(c: Ctx, Path(client_id): Path<i64>) -> Result<Json<PriceList>> {
    let user = c.user()?;
    let reply = c
        .read(move |r| {
            client_access(r, &user, client_id)?;
            prices_too(&user)?;
            price_list(r, List::Client, Some(client_id))
        })
        .await?;
    Ok(Json(reply))
}

/// A new or changed line, and from which day hours already entered get the new price.
#[derive(Debug, Deserialize, TS)]
pub struct PriceChange {
    #[serde(flatten)]
    pub line: LineInput,
    /// Not sent: hours keep their price. A day: unbilled hours from that day get the new price.
    #[serde(default)]
    #[ts(optional)]
    pub apply_from: Option<String>,
}

fn reapply(
    tx: &twb_core::Tx,
    apply_from: Option<&str>,
    client_id: Option<i64>,
    user_id: Option<i64>,
) -> Result<Option<Repriced>> {
    let Some(from) = lines::parse_optional_date(apply_from, "apply_from")? else {
        return Ok(None);
    };
    let reach = Reach {
        client_id,
        user_id,
        from: Some(from),
        ..Reach::default()
    };
    Ok(Some(snapshot::reprice_unbilled(tx, &reach, false)?))
}

fn saved(line: Line, repriced: Option<Repriced>) -> Value {
    json!({ "line": line, "repriced": repriced })
}

pub async fn add_person_line(
    c: Ctx,
    Json(input): Json<PriceChange>,
) -> Result<(StatusCode, Json<Value>)> {
    prices_too(&*c.user()?)?;
    let reply = c
        .write(move |tx| {
            let line = lines::add(tx, List::Person, None, &input.line)?;
            let repriced = reapply(tx, input.apply_from.as_deref(), None, line.user_id)?;
            Ok(saved(line, repriced))
        })
        .await?;
    Ok((StatusCode::CREATED, Json(reply)))
}

pub async fn add_client_line(
    c: Ctx,
    Path(client_id): Path<i64>,
    Json(input): Json<PriceChange>,
) -> Result<(StatusCode, Json<Value>)> {
    let user = c.user()?;
    let reply = c
        .write(move |tx| {
            client_access(tx, &user, client_id)?;
            prices_too(&user)?;
            let line = lines::add(tx, List::Client, Some(client_id), &input.line)?;
            let repriced = reapply(
                tx,
                input.apply_from.as_deref(),
                Some(client_id),
                line.user_id,
            )?;
            Ok(saved(line, repriced))
        })
        .await?;
    Ok((StatusCode::CREATED, Json(reply)))
}

/// A line of the client list, when its client may be seen.
fn client_line(r: &Reader, user: &User, id: i64) -> Result<Line> {
    let line = lines::line(r, List::Client, id)?;
    client_access(r, user, line.client_id.unwrap_or_default())
        .map_err(|_| Error::not_found("Price line not found"))?;
    Ok(line)
}

async fn change_line(c: Ctx, list: List, id: i64, input: PriceChange) -> Result<Json<Value>> {
    let user = c.user()?;
    let reply = c
        .write(move |tx| {
            if list == List::Client {
                client_line(tx, &user, id)?;
            }
            prices_too(&user)?;
            let line = lines::update(tx, list, id, &input.line)?;
            let repriced = reapply(
                tx,
                input.apply_from.as_deref(),
                line.client_id,
                line.user_id,
            )?;
            Ok(saved(line, repriced))
        })
        .await?;
    Ok(Json(reply))
}

async fn remove_line(c: Ctx, list: List, id: i64) -> Result<StatusCode> {
    let user = c.user()?;
    c.write(move |tx| {
        if list == List::Client {
            client_line(tx, &user, id)?;
        }
        prices_too(&user)?;
        lines::remove(tx, list, id)
    })
    .await?;
    Ok(StatusCode::NO_CONTENT)
}

pub async fn change_person_line(
    c: Ctx,
    Path(id): Path<i64>,
    Json(input): Json<PriceChange>,
) -> Result<Json<Value>> {
    change_line(c, List::Person, id, input).await
}

pub async fn change_client_line(
    c: Ctx,
    Path(id): Path<i64>,
    Json(input): Json<PriceChange>,
) -> Result<Json<Value>> {
    change_line(c, List::Client, id, input).await
}

pub async fn remove_person_line(c: Ctx, Path(id): Path<i64>) -> Result<StatusCode> {
    remove_line(c, List::Person, id).await
}

pub async fn remove_client_line(c: Ctx, Path(id): Path<i64>) -> Result<StatusCode> {
    remove_line(c, List::Client, id).await
}

// ---- hours and prices ----

#[derive(Debug, Deserialize, TS)]
pub struct RepriceInput {
    #[serde(default)]
    #[ts(optional)]
    pub project_id: Option<i64>,
    #[serde(default)]
    #[ts(optional)]
    pub client_id: Option<i64>,
    #[serde(default)]
    #[ts(optional)]
    pub user_id: Option<i64>,
    /// Empty = all days.
    #[serde(default)]
    #[ts(optional)]
    pub from: Option<String>,
    /// Only hours that have no price yet.
    #[serde(default)]
    #[ts(as = "Option<bool>", optional)]
    pub only_missing: bool,
    #[serde(default)]
    #[ts(as = "Option<bool>", optional)]
    pub dry_run: bool,
}

/// "Use today's prices for hours not billed yet", and "fill in missing prices".
pub async fn reprice(c: Ctx, Json(input): Json<RepriceInput>) -> Result<Json<Repriced>> {
    let from = lines::parse_optional_date(input.from.as_deref(), "from")?;
    let result = c
        .write(move |tx| {
            if input.only_missing {
                snapshot::fill_missing(tx, input.project_id, input.dry_run)
            } else {
                let reach = Reach {
                    project_id: input.project_id,
                    client_id: input.client_id,
                    user_id: input.user_id,
                    task_id: None,
                    from,
                };
                snapshot::reprice_unbilled(tx, &reach, input.dry_run)
            }
        })
        .await?;
    Ok(Json(result))
}

#[derive(Debug, Serialize, TS)]
pub struct PrepaidState {
    pub client_name: String,
    pub plan_hours: Dec4,
    pub reset_day: u32,
    /// This period and the two before it; empty without a plan.
    pub periods: Vec<prepaid::Period>,
}

pub async fn prepaid_state(c: Ctx, Path(client_id): Path<i64>) -> Result<Json<PrepaidState>> {
    let user = c.user()?;
    let reply = c
        .read(move |r| {
            client_access(r, &user, client_id)?;
            let plan = prepaid::plan(r, client_id)?;
            let now = plan.period_start(r.today()?)?;
            let before = plan.period_start(now.add_days(-1))?;
            let earlier = plan.period_start(before.add_days(-1))?;
            let mut periods = prepaid::summary(r, client_id, &[now, before, earlier])?;
            periods.reverse();
            Ok(PrepaidState {
                client_name: r.query_row(
                    "SELECT name FROM clients WHERE id = ?1",
                    [client_id],
                    |x| x.get(0),
                )?,
                plan_hours: plan.hours,
                reset_day: plan.reset_day,
                periods,
            })
        })
        .await?;
    Ok(Json(reply))
}

// ---- currencies ----

#[derive(Debug, Deserialize, TS)]
pub struct CurrencyChoice {
    /// Empty: no currency of its own.
    pub currency_code: Option<String>,
}

fn set_currency(
    tx: &twb_core::Tx,
    column: &'static str,
    id: i64,
    choice: Option<&str>,
) -> Result<Option<String>> {
    let code = choice
        .map(str::trim)
        .filter(|c| !c.is_empty())
        .map(|c| fx::code(c, "currency_code"))
        .transpose()?;
    let old: Option<String> = tx
        .query_row(
            &format!("SELECT currency_code FROM price_currencies WHERE {column} = ?1"),
            [id],
            |x| x.get(0),
        )
        .optional()?;
    tx.execute(
        &format!("DELETE FROM price_currencies WHERE {column} = ?1"),
        [id],
    )?;
    if let Some(code) = &code {
        tx.execute(
            &format!("INSERT INTO price_currencies ({column}, currency_code) VALUES (?1, ?2)"),
            params![id, code],
        )?;
    }
    tx.log(
        twb_core::Change::updated("price_currency", id, column)
            .before(&old)
            .after(&code),
    )?;
    Ok(code)
}

pub async fn set_client_currency(
    c: Ctx,
    Path(id): Path<i64>,
    Json(choice): Json<CurrencyChoice>,
) -> Result<Json<Value>> {
    let user = c.user()?;
    let code = c
        .write(move |tx| {
            client_access(tx, &user, id)?;
            set_currency(tx, "client_id", id, choice.currency_code.as_deref())
        })
        .await?;
    Ok(Json(json!({ "currency_code": code })))
}

pub async fn set_project_currency(
    c: Ctx,
    Path(id): Path<i64>,
    Json(choice): Json<CurrencyChoice>,
) -> Result<Json<Value>> {
    let user = c.user()?;
    let code = c
        .write(move |tx| {
            project_access(tx, &user, id)?;
            set_currency(tx, "project_id", id, choice.currency_code.as_deref())
        })
        .await?;
    Ok(Json(json!({ "currency_code": code })))
}

#[derive(Debug, Serialize, TS)]
pub struct Currencies {
    pub currencies: Vec<fx::Currency>,
    pub choices: Vec<String>,
}

pub async fn list_currencies(c: Ctx) -> Result<Json<Currencies>> {
    let reply = c
        .read(|r| {
            Ok(Currencies {
                currencies: fx::currencies(r)?,
                choices: fx::choices(r, &[])?,
            })
        })
        .await?;
    Ok(Json(reply))
}

pub async fn create_currency(
    c: Ctx,
    Json(input): Json<fx::CurrencyInput>,
) -> Result<(StatusCode, Json<Value>)> {
    let made = c.write(move |tx| fx::create_currency(tx, &input)).await?;
    Ok((
        StatusCode::CREATED,
        Json(
            json!({ "message": "Currency created successfully", "currency": { "code": made.code } }),
        ),
    ))
}

pub async fn update_currency(
    c: Ctx,
    Path(code): Path<String>,
    Json(input): Json<fx::CurrencyInput>,
) -> Result<Json<Value>> {
    c.write(move |tx| fx::update_currency(tx, &code, &input))
        .await?;
    Ok(Json(json!({ "message": "Currency updated successfully" })))
}

#[derive(Debug, Deserialize)]
pub struct RateWhich {
    base_code: Option<String>,
    quote_code: Option<String>,
    date: Option<String>,
}

pub async fn list_rates(c: Ctx, Query(w): Query<RateWhich>) -> Result<Json<Value>> {
    let rates = c
        .read(move |r| {
            fx::rates(
                r,
                w.base_code.as_deref(),
                w.quote_code.as_deref(),
                w.date.as_deref(),
            )
        })
        .await?;
    Ok(Json(json!({ "exchange_rates": rates })))
}

pub async fn create_rate(
    c: Ctx,
    Json(input): Json<fx::RateInput>,
) -> Result<(StatusCode, Json<Value>)> {
    let made = c.write(move |tx| fx::create_rate(tx, &input)).await?;
    Ok((
        StatusCode::CREATED,
        Json(
            json!({ "message": "Exchange rate created successfully", "exchange_rate": { "id": made.id } }),
        ),
    ))
}

pub async fn update_rate(
    c: Ctx,
    Path(id): Path<i64>,
    Json(input): Json<fx::RateInput>,
) -> Result<Json<Value>> {
    c.write(move |tx| fx::update_rate(tx, id, &input)).await?;
    Ok(Json(
        json!({ "message": "Exchange rate updated successfully" }),
    ))
}

#[derive(Debug, Deserialize, TS)]
pub struct FetchInput {
    /// Empty: the money of the office.
    #[serde(default)]
    #[ts(optional)]
    pub base_code: Option<String>,
}

/// Gets today's rates from the public services.
pub async fn fetch_rates(c: Ctx, Json(input): Json<FetchInput>) -> Result<Json<Value>> {
    let base = match input.base_code.filter(|b| !b.is_empty()) {
        Some(b) => b,
        None => c.read(|r| crate::office_currency(r)).await?,
    };
    let updated = fx::update_all(&c.app, &base).await?;
    Ok(Json(json!({ "updated": updated })))
}
