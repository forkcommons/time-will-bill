//! The doors of this area.

use serde::{Deserialize, Serialize};
use ts_rs::TS;
use twb_core::axum::http::StatusCode;
use twb_core::rusqlite::{OptionalExtension, params};
use twb_core::serde_json::{Value, json};
use twb_core::{Ctx, Date, Dec4, Error, Json, Path, Query, Reader, Result, User};

use crate::costs::{self, CostEffect};
use crate::lines::{self, Line, LineInput, List};
use crate::projectcosts::{self, CostInput, ProjectCost};
use crate::snapshot::{self, Reach, Repriced};
use crate::{PriceQuery, fx, prepaid};

// ---- access ----

fn project_access(r: &Reader, user: &User, project_id: i64) -> Result<()> {
    let found: Option<i64> = r
        .query_row("SELECT id FROM projects WHERE id = ?1", [project_id], |x| {
            x.get(0)
        })
        .optional()?;
    if found.is_none() || !user.scope(r)?.allows_project(project_id) {
        return Err(Error::not_found("Project not found"));
    }
    Ok(())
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
    Query(which): Query<projectcosts::Which>,
    Query(page): Query<Page>,
) -> Result<Json<CostList>> {
    let user = c.user()?;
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
            project_access(tx, &user, project_id)?;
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
    let cost = c.read(move |r| visible(r, &user, id)).await?;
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
            visible(tx, &user, id)?;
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

#[derive(Debug, Deserialize)]
pub struct Asked {
    user_id: i64,
    project_id: Option<i64>,
    client_id: Option<i64>,
    task_id: Option<i64>,
    date: Option<String>,
}

#[derive(Debug, Serialize, TS)]
pub struct WhyPrice {
    pub hourly_rate: Option<Dec4>,
    pub currency_code: String,
    /// `user_override task project_override project client_list client person none`
    pub source: String,
}

/// Which price an hour would get, and from which rule.
pub async fn why(c: Ctx, Query(asked): Query<Asked>) -> Result<Json<WhyPrice>> {
    let user = c.user()?;
    prices_too(&user)?;
    let date: Option<Date> = lines::parse_optional_date(asked.date.as_deref(), "date")?;
    let reply = c
        .read(move |r| {
            if let Some(id) = asked.project_id {
                project_access(r, &user, id)?;
            }
            if let Some(id) = asked.client_id {
                client_access(r, &user, id)?;
            }
            let price = crate::price_for(
                r,
                &PriceQuery {
                    user_id: asked.user_id,
                    project_id: asked.project_id,
                    client_id: asked.client_id,
                    task_id: asked.task_id,
                    work_date: match date {
                        Some(d) => d,
                        None => r.today()?,
                    },
                },
            )?;
            Ok(WhyPrice {
                hourly_rate: price.rate,
                currency_code: price.currency,
                source: price.source.to_owned(),
            })
        })
        .await?;
    Ok(Json(reply))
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
