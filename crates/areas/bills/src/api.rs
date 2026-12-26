//! The doors of bills. A bill of another person is "not found".

use serde::Deserialize;
use ts_rs::TS;
use twb_core::axum::http::StatusCode;
use twb_core::axum::http::header;
use twb_core::axum::response::IntoResponse;
use twb_core::axum::response::Response;
use twb_core::serde_json::{Value, json};
use twb_core::table::ExportFormat;
use twb_core::{Ctx, Date, Dec4, Error, Json, ListQuery, Path, Query, Result, Tx, User, files};

use crate::create::{NewBill, NewLine};
use crate::draft::{self, HeaderChange, ItemInput, LineChange};
use crate::manage::{self, FromWork};
use crate::status::{self, StatusChange};
use crate::store::{self, Invoice};
use crate::view::{self, Detail, ListFilter};
use crate::{approve, hours, send, sent};

/// One write on a bill the person may see; the reply is the whole bill.
async fn change<F>(c: &Ctx, id: i64, act: F) -> Result<Json<Value>>
where
    F: FnOnce(&Tx, &User) -> Result<Vec<String>> + Send + 'static,
{
    let user = c.user()?;
    let detail = c
        .write(move |tx| {
            store::visible(tx, &user, id)?;
            let warnings = act(tx, &user)?;
            let mut detail = view::detail(tx, id)?;
            detail.warnings = warnings;
            Ok(detail)
        })
        .await?;
    reply(&detail)
}

fn reply(detail: &Detail) -> Result<Json<Value>> {
    Ok(Json(json!({
        "invoice": detail,
        "warnings": detail.warnings,
    })))
}

async fn show(c: &Ctx, id: i64) -> Result<Json<Value>> {
    let user = c.user()?;
    let detail = c
        .read(move |r| {
            store::visible(r, &user, id)?;
            view::detail(r, id)
        })
        .await?;
    reply(&detail)
}

async fn made(c: &Ctx, id: i64, warnings: Vec<String>) -> Result<(StatusCode, Json<Value>)> {
    let mut detail = c.read(move |r| view::detail(r, id)).await?;
    detail.warnings = warnings;
    Ok((StatusCode::CREATED, reply(&detail)?))
}

pub async fn list(
    c: Ctx,
    Query(filter): Query<ListFilter>,
    Query(mut query): Query<ListQuery>,
) -> Result<Json<Value>> {
    let user = c.user()?;
    query.per_page = query.per_page.or(Some(50));
    let (page, summary) = c
        .read(move |r| {
            Ok((
                view::page(r, &user, &query, &filter)?,
                view::summary(r, &user)?,
            ))
        })
        .await?;
    let mut out = page.also_as("invoices")?;
    let pages = if page.total == 0 {
        0
    } else {
        (page.total + i64::from(page.per_page) - 1) / i64::from(page.per_page)
    };
    out["pagination"] = json!({
        "page": page.page,
        "per_page": page.per_page,
        "total": page.total,
        "pages": pages,
        "has_next": i64::from(page.page) < pages,
        "has_prev": page.page > 1,
        "next_page": (i64::from(page.page) < pages).then(|| page.page + 1),
        "prev_page": (page.page > 1).then(|| page.page - 1),
    });
    out["summary"] = json!(summary);
    Ok(Json(out))
}

#[derive(Debug, Default, Deserialize, TS)]
#[serde(default)]
pub struct CreateRequest {
    pub client_id: Option<i64>,
    pub project_id: Option<i64>,
    pub client_name: Option<String>,
    pub client_email: Option<String>,
    pub client_address: Option<String>,
    pub issue_date: Option<Date>,
    pub due_date: Option<Date>,
    pub invoice_number: Option<String>,
    pub number_set_now: bool,
    pub printed_number: Option<String>,
    pub currency_code: Option<String>,
    pub buyer_reference: Option<String>,
    pub notes: Option<String>,
    pub terms: Option<String>,
    pub tax_rate: Option<Dec4>,
    pub tax2_rate: Option<Dec4>,
    pub tax2_compound: bool,
    pub discount_percent: Option<Dec4>,
    pub discount_amount: Option<Dec4>,
    pub billing_entity_id: Option<i64>,
    pub payment_account_id: Option<i64>,
    pub client_entity_id: Option<i64>,
    pub lines: Vec<NewLine>,
}

pub async fn create(c: Ctx, Json(body): Json<CreateRequest>) -> Result<(StatusCode, Json<Value>)> {
    let user = c.user()?;
    let client_id = body
        .client_id
        .ok_or_else(|| Error::field("client_id", "client_id is required"))?;
    let invoice = c
        .write(move |tx| {
            crate::create_bill(
                tx,
                &user,
                NewBill {
                    client_id,
                    project_id: body.project_id,
                    client_name: body.client_name,
                    client_email: body.client_email,
                    client_address: body.client_address,
                    issue_date: body.issue_date,
                    due_date: body.due_date,
                    invoice_number: body.invoice_number,
                    number_set_now: body.number_set_now,
                    printed_number: body.printed_number,
                    currency_code: body.currency_code,
                    buyer_reference: body.buyer_reference,
                    notes: body.notes,
                    terms: body.terms,
                    tax_rate: body.tax_rate,
                    tax2_rate: body.tax2_rate,
                    tax2_compound: body.tax2_compound,
                    discount_percent: body.discount_percent,
                    discount_amount: body.discount_amount,
                    billing_entity_id: body.billing_entity_id,
                    payment_account_id: body.payment_account_id,
                    client_entity_id: body.client_entity_id,
                    lines: body.lines,
                    ..Default::default()
                },
            )
        })
        .await?;
    made(&c, invoice.id, Vec::new()).await
}

pub async fn get(c: Ctx, Path(id): Path<i64>) -> Result<Json<Value>> {
    show(&c, id).await
}

pub async fn update(
    c: Ctx,
    Path(id): Path<i64>,
    Json(body): Json<HeaderChange>,
) -> Result<Json<Value>> {
    change(&c, id, move |tx, user| {
        draft::update_header(tx, user, id, &body)?;
        Ok(Vec::new())
    })
    .await
}

/// `DELETE` cancels, as the old door: the bill stays in the books.
pub async fn cancel_door(c: Ctx, Path(id): Path<i64>) -> Result<Json<Value>> {
    change(&c, id, move |tx, _| {
        status::set(
            tx,
            id,
            &StatusChange {
                new_status: "cancelled".into(),
                ..Default::default()
            },
        )?;
        Ok(Vec::new())
    })
    .await
}

pub async fn delete_draft(c: Ctx, Path(id): Path<i64>) -> Result<Json<Value>> {
    let user = c.user()?;
    let warning = c
        .write(move |tx| {
            store::visible(tx, &user, id)?;
            status::delete(tx, id)
        })
        .await?;
    Ok(Json(json!({ "deleted": true, "warning": warning })))
}

#[derive(Debug, Default, Deserialize, TS)]
#[serde(default)]
pub struct FromEntriesRequest {
    pub project_id: Option<i64>,
    pub time_entry_ids: Vec<i64>,
    pub issue_date: Option<Date>,
    pub due_date: Option<Date>,
    pub hours_layout: Option<String>,
    pub line_template: Option<String>,
}

pub async fn from_time_entries(
    c: Ctx,
    Json(body): Json<FromEntriesRequest>,
) -> Result<(StatusCode, Json<Value>)> {
    let user = c.user()?;
    let project = body
        .project_id
        .ok_or_else(|| Error::field("project_id", "project_id is required"))?;
    let out = c
        .write(move |tx| {
            manage::from_entries(
                tx,
                &user,
                project,
                &body.time_entry_ids,
                body.issue_date,
                body.due_date,
                body.hours_layout.as_deref(),
                body.line_template.as_deref(),
            )
        })
        .await?;
    made(&c, out.invoice.id, out.warnings).await
}

pub async fn from_work(c: Ctx, Json(body): Json<FromWork>) -> Result<(StatusCode, Json<Value>)> {
    let user = c.user()?;
    let out = c
        .write(move |tx| manage::from_work(tx, &user, &body))
        .await?;
    made(&c, out.invoice.id, out.warnings).await
}

/// `POST /api/v1/clients/{id}/invoice-unbilled`, the button on the client page.
pub async fn client_invoice_unbilled(c: Ctx, Path(id): Path<i64>) -> Result<Json<Value>> {
    let user = c.user()?;
    let out = c
        .write(move |tx| {
            twb_clients::store::visible_client(tx, &user, id)?;
            manage::client_unbilled(tx, &user, id)
        })
        .await?;
    let items = c
        .read({
            let id = out.invoice.id;
            move |r| Ok(crate::store::items(r, id)?.len())
        })
        .await?;
    Ok(Json(json!({
        "invoice_id": out.invoice.id,
        "invoice_number": out.invoice.invoice_number,
        "total": out.invoice.total_amount,
        "item_count": items,
        "warnings": out.warnings,
    })))
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct PaperQuery {
    pub size: Option<String>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct NumberQuery {
    pub billing_entity_id: Option<i64>,
    pub client_id: Option<i64>,
    pub client_entity_id: Option<i64>,
    pub issue_date: Option<Date>,
    pub period: Option<Date>,
    pub number: String,
    pub printed: String,
}

/// The Number row of the new bill, for a From that numbers by series.
pub async fn number_preview(c: Ctx, Query(q): Query<NumberQuery>) -> Result<Json<Value>> {
    let user = c.user()?;
    let preview = c
        .read(move |r| {
            if let Some(client) = q.client_id {
                twb_clients::store::visible_client(r, &user, client)?;
            }
            twb_entities::numbering::number_preview_payload(
                r,
                q.billing_entity_id,
                q.client_id,
                q.client_entity_id,
                q.issue_date,
                q.period,
                None,
                &q.number,
                &q.printed,
            )
        })
        .await?;
    Ok(Json(preview))
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct FormQuery {
    pub client_id: Option<i64>,
    pub invoice_id: Option<i64>,
    pub issue_date: Option<Date>,
}

/// What the new-bill form and the draft page choose from: the client's projects, From and Pay to
/// (our legal entities and their accounts) and Bill to (the client's legal entities).
pub async fn form_context(c: Ctx, Query(q): Query<FormQuery>) -> Result<Json<Value>> {
    let user = c.user()?;
    let out = c
        .read(move |r| {
            let invoice = match q.invoice_id {
                Some(id) => Some(store::visible(r, &user, id)?),
                None => None,
            };
            let client = invoice.as_ref().map(|i| i.client_id).or(q.client_id);
            let mut projects = Vec::new();
            if let Some(client) = client {
                twb_clients::store::visible_client(r, &user, client)?;
                for id in hours::client_project_ids(r, &user, client)? {
                    let name: String =
                        r.query_row("SELECT name FROM projects WHERE id = ?1", [id], |x| {
                            x.get(0)
                        })?;
                    projects.push((id, client, name));
                }
            }
            let pairs: Vec<(i64, i64)> = projects.iter().map(|(p, c, _)| (*p, *c)).collect();
            let seller = twb_entities::forms::form_context(r, &pairs, q.issue_date, None)?;
            let bill_to = twb_entities::api::bill_to_context(
                r,
                &pairs,
                invoice
                    .as_ref()
                    .map(|i| (i.project_id, i.client_id, i.client_entity_id)),
                client,
            )?;
            let projects: Vec<Value> = projects
                .into_iter()
                .map(|(id, _, name)| json!({ "id": id, "name": name }))
                .collect();
            Ok(json!({ "projects": projects, "seller": seller, "bill_to": bill_to }))
        })
        .await?;
    Ok(Json(out))
}

#[derive(Debug, Default, Deserialize, TS)]
#[serde(default)]
pub struct OptionsQuery {
    pub client_id: i64,
    /// Comma separated; empty: every project of the client.
    pub project_ids: Option<String>,
    pub from: Option<Date>,
    pub to: Option<Date>,
}

fn id_list(text: Option<&str>) -> Result<Vec<i64>> {
    text.unwrap_or("")
        .split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| s.parse().map_err(|_| Error::invalid("Invalid id.")))
        .collect()
}

pub async fn work_options(c: Ctx, Query(q): Query<OptionsQuery>) -> Result<Json<Value>> {
    let user = c.user()?;
    let choice = FromWork {
        client_id: q.client_id,
        project_ids: id_list(q.project_ids.as_deref())?,
        from: q.from,
        to: q.to,
        ..Default::default()
    };
    let options = c.read(move |r| manage::options(r, &user, &choice)).await?;
    Ok(Json(json!(options)))
}

#[derive(Debug, Default, Deserialize, TS)]
#[serde(default)]
pub struct GenerateRequest {
    pub time_entry_ids: Vec<i64>,
    /// Left out: yes. The time lines there are replaced.
    pub replace_existing: Option<bool>,
    pub hours_layout: Option<String>,
    pub line_template: Option<String>,
}

pub async fn generate_from_time(
    c: Ctx,
    Path(id): Path<i64>,
    Json(body): Json<GenerateRequest>,
) -> Result<Json<Value>> {
    change(&c, id, move |tx, user| {
        if body.time_entry_ids.is_empty() {
            return Err(Error::field("time_entry_ids", "time_entry_ids is required"));
        }
        if body.replace_existing.unwrap_or(true) {
            let lines: Vec<i64> = store::items(tx, id)?
                .into_iter()
                .filter(|i| i.kind == "time")
                .map(|i| i.id)
                .collect();
            for line in lines {
                draft::delete_line(tx, id, line)?;
            }
        }
        let added = hours::add_entries(
            tx,
            user,
            id,
            &body.time_entry_ids,
            body.hours_layout.as_deref(),
            body.line_template.as_deref(),
            false,
        )?;
        crate::recalculate(tx, id)?;
        Ok(added.warnings)
    })
    .await
}

#[derive(Debug, Default, Deserialize, TS)]
#[serde(default)]
pub struct ItemsRequest {
    pub items: Option<Vec<ItemInput>>,
}

pub async fn set_items(
    c: Ctx,
    Path(id): Path<i64>,
    Json(body): Json<ItemsRequest>,
) -> Result<Json<Value>> {
    let items = body
        .items
        .ok_or_else(|| Error::field("items", "items must be a list"))?;
    change(&c, id, move |tx, user| {
        draft::set_items(tx, user, id, &items)?;
        Ok(Vec::new())
    })
    .await
}

pub async fn add_line(
    c: Ctx,
    Path(id): Path<i64>,
    Json(body): Json<NewLine>,
) -> Result<Json<Value>> {
    change(&c, id, move |tx, _| {
        draft::add_line(tx, id, &body)?;
        Ok(Vec::new())
    })
    .await
}

pub async fn update_line(
    c: Ctx,
    Path((id, line)): Path<(i64, i64)>,
    Json(body): Json<LineChange>,
) -> Result<Json<Value>> {
    change(&c, id, move |tx, _| {
        draft::update_line(tx, id, line, &body)?;
        Ok(Vec::new())
    })
    .await
}

pub async fn delete_line(c: Ctx, Path((id, line)): Path<(i64, i64)>) -> Result<Json<Value>> {
    change(&c, id, move |tx, _| {
        draft::delete_line(tx, id, line)?;
        Ok(Vec::new())
    })
    .await
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct RemoveEntryQuery {
    pub non_billable: bool,
}

pub async fn remove_entry(
    c: Ctx,
    Path((id, line, entry)): Path<(i64, i64, i64)>,
    Query(q): Query<RemoveEntryQuery>,
) -> Result<Json<Value>> {
    change(&c, id, move |tx, _| {
        hours::remove_entry(tx, id, line, entry, q.non_billable)?;
        crate::recalculate(tx, id)?;
        Ok(Vec::new())
    })
    .await
}

#[derive(Debug, Default, Deserialize, TS)]
#[serde(default)]
pub struct RegroupRequest {
    pub hours_layout: Option<String>,
    pub line_template: Option<String>,
    /// Lines changed by hand stay.
    pub keep_edited: bool,
}

#[derive(Debug, Deserialize)]
pub struct RegroupCosts {
    pub costs_layout: String,
    /// Lines changed by hand stay.
    #[serde(default)]
    pub keep_edited: bool,
}

pub async fn regroup_costs(
    c: Ctx,
    Path(id): Path<i64>,
    Json(body): Json<RegroupCosts>,
) -> Result<Json<Value>> {
    change(&c, id, move |tx, user| {
        draft::regroup_costs(tx, user, id, &body.costs_layout, body.keep_edited)?;
        Ok(Vec::new())
    })
    .await
}

pub async fn regroup(
    c: Ctx,
    Path(id): Path<i64>,
    Json(body): Json<RegroupRequest>,
) -> Result<Json<Value>> {
    change(&c, id, move |tx, user| {
        let out = hours::regroup(
            tx,
            user,
            id,
            body.hours_layout.as_deref(),
            body.line_template.as_deref(),
            body.keep_edited,
        )?;
        crate::recalculate(tx, id)?;
        Ok(out.warnings)
    })
    .await
}

pub async fn apply_template(
    c: Ctx,
    Path(id): Path<i64>,
    Json(body): Json<RegroupRequest>,
) -> Result<Json<Value>> {
    change(&c, id, move |tx, _| {
        hours::apply_template(tx, id, body.line_template.as_deref(), body.keep_edited)?;
        crate::recalculate(tx, id)?;
        Ok(Vec::new())
    })
    .await
}

pub async fn addable(c: Ctx, Path(id): Path<i64>) -> Result<Json<Value>> {
    let user = c.user()?;
    let out = c
        .read(move |r| {
            store::visible(r, &user, id)?;
            draft::addable(r, &user, id)
        })
        .await?;
    Ok(Json(json!(out)))
}

#[derive(Debug, Default, Deserialize, TS)]
#[serde(default)]
pub struct AddRequest {
    pub time_entry_ids: Vec<i64>,
    pub cost_ids: Vec<i64>,
    pub fee_ids: Vec<i64>,
    pub expense_ids: Vec<i64>,
    pub good_ids: Vec<i64>,
    pub hours_layout: Option<String>,
    pub line_template: Option<String>,
    pub costs_layout: Option<String>,
}

pub async fn add(c: Ctx, Path(id): Path<i64>, Json(body): Json<AddRequest>) -> Result<Json<Value>> {
    change(&c, id, move |tx, user| {
        let mut warnings = Vec::new();
        if !body.time_entry_ids.is_empty() {
            warnings = hours::add_entries(
                tx,
                user,
                id,
                &body.time_entry_ids,
                body.hours_layout.as_deref(),
                body.line_template.as_deref(),
                true,
            )?
            .warnings;
        }
        if !body.cost_ids.is_empty() {
            draft::add_costs(tx, user, id, &body.cost_ids, body.costs_layout.as_deref())?;
        }
        if !body.fee_ids.is_empty() {
            draft::add_fees(tx, user, id, &body.fee_ids)?;
        }
        if !body.expense_ids.is_empty() {
            draft::add_expenses(tx, user, id, &body.expense_ids)?;
        }
        if !body.good_ids.is_empty() {
            draft::add_goods(tx, user, id, &body.good_ids)?;
        }
        crate::recalculate(tx, id)?;
        Ok(warnings)
    })
    .await
}

pub async fn new_good(
    c: Ctx,
    Path(id): Path<i64>,
    Json(body): Json<twb_prices::goods::GoodInput>,
) -> Result<Json<Value>> {
    change(&c, id, move |tx, user| {
        draft::new_good(tx, user, id, &body)?;
        Ok(Vec::new())
    })
    .await
}

pub async fn remove_cost(c: Ctx, Path((id, cost)): Path<(i64, i64)>) -> Result<Json<Value>> {
    change(&c, id, move |tx, _| {
        draft::remove_costs(tx, id, &[cost])?;
        Ok(Vec::new())
    })
    .await
}

pub async fn remove_expense(c: Ctx, Path((id, expense)): Path<(i64, i64)>) -> Result<Json<Value>> {
    change(&c, id, move |tx, _| {
        draft::remove_expense(tx, id, expense)?;
        Ok(Vec::new())
    })
    .await
}

pub async fn remove_good(c: Ctx, Path((id, good)): Path<(i64, i64)>) -> Result<Json<Value>> {
    change(&c, id, move |tx, _| {
        draft::remove_good(tx, id, good)?;
        Ok(Vec::new())
    })
    .await
}

pub async fn set_status(
    c: Ctx,
    Path(id): Path<i64>,
    Json(body): Json<StatusChange>,
) -> Result<Json<Value>> {
    change(&c, id, move |tx, _| {
        status::set(tx, id, &body)?;
        Ok(Vec::new())
    })
    .await
}

#[derive(Debug, Default, Deserialize, TS)]
#[serde(default)]
pub struct ReasonRequest {
    pub reason: String,
    /// For a write-off; empty: today.
    pub date: Option<Date>,
}

pub async fn write_off(
    c: Ctx,
    Path(id): Path<i64>,
    Json(body): Json<ReasonRequest>,
) -> Result<Json<Value>> {
    change(&c, id, move |tx, _| {
        status::write_off(tx, id, body.date, &body.reason)?;
        Ok(Vec::new())
    })
    .await
}

pub async fn undo_write_off(c: Ctx, Path(id): Path<i64>) -> Result<Json<Value>> {
    change(&c, id, move |tx, _| {
        status::undo_write_off(tx, id)?;
        Ok(Vec::new())
    })
    .await
}

pub async fn cancel(
    c: Ctx,
    Path(id): Path<i64>,
    Json(body): Json<ReasonRequest>,
) -> Result<Json<Value>> {
    change(&c, id, move |tx, _| {
        manage::cancel(tx, id, &body.reason)?;
        Ok(Vec::new())
    })
    .await
}

async fn copy_of<F>(c: &Ctx, id: i64, act: F) -> Result<(StatusCode, Json<Value>)>
where
    F: FnOnce(&Tx, &User) -> Result<Invoice> + Send + 'static,
{
    let user = c.user()?;
    let new = c
        .write(move |tx| {
            store::visible(tx, &user, id)?;
            act(tx, &user)
        })
        .await?;
    made(c, new.id, Vec::new()).await
}

pub async fn reissue(
    c: Ctx,
    Path(id): Path<i64>,
    Json(body): Json<ReasonRequest>,
) -> Result<(StatusCode, Json<Value>)> {
    copy_of(&c, id, move |tx, user| {
        manage::reissue(tx, user, id, &body.reason)
    })
    .await
}

pub async fn duplicate(c: Ctx, Path(id): Path<i64>) -> Result<(StatusCode, Json<Value>)> {
    copy_of(&c, id, move |tx, user| manage::duplicate(tx, user, id)).await
}

async fn mine(c: &Ctx, id: i64) -> Result<()> {
    let user = c.user()?;
    c.read(move |r| store::visible(r, &user, id).map(|_| ()))
        .await
}

pub async fn pdf(c: Ctx, Path(id): Path<i64>, Query(query): Query<PaperQuery>) -> Result<Response> {
    mine(&c, id).await?;
    let size = query.size.unwrap_or_default();
    let out = crate::pdf::render_on(&c.app, id, false, &size).await?;
    files::download(out.bytes, &format!("{}.pdf", out.number))
}

pub async fn sent_copy(c: Ctx, Path((id, copy)): Path<(i64, i64)>) -> Result<Response> {
    mine(&c, id).await?;
    let bytes = c.read(move |r| sent::file(r, id, copy)).await?;
    files::download(bytes, &format!("invoice-{id}-sent-{copy}.pdf"))
}

pub async fn send_email(
    c: Ctx,
    Path(id): Path<i64>,
    Json(body): Json<send::SendRequest>,
) -> Result<Json<Value>> {
    mine(&c, id).await?;
    let out = send::send(&c, id, body).await?;
    Ok(Json(json!({
        "success": true,
        "message": "Invoice email sent successfully",
        "invoice_email_id": out.invoice_email_id,
        "not_attached": out.not_attached,
    })))
}

pub async fn email_history(c: Ctx, Path(id): Path<i64>) -> Result<Json<Value>> {
    mine(&c, id).await?;
    let emails = c.read(move |r| send::history(r, id)).await?;
    Ok(Json(json!({ "emails": emails })))
}

pub async fn resend_email(c: Ctx, Path((id, mail)): Path<(i64, i64)>) -> Result<Json<Value>> {
    mine(&c, id).await?;
    let (to, subject) = c.read(move |r| send::mail_of(r, id, mail)).await?;
    send_email(
        c,
        Path(id),
        Json(send::SendRequest {
            recipient_email: Some(to),
            subject: Some(subject),
            ..Default::default()
        }),
    )
    .await
}

pub async fn link(c: Ctx, Path(id): Path<i64>) -> Result<Json<Value>> {
    mine(&c, id).await?;
    let link = c.read(move |r| send::active_link(r, id)).await?;
    Ok(Json(json!({ "link": link })))
}

pub async fn make_link(c: Ctx, Path(id): Path<i64>) -> Result<Json<Value>> {
    mine(&c, id).await?;
    let link = c.write(move |tx| send::make_link(tx, id)).await?;
    Ok(Json(json!({ "link": link })))
}

pub async fn revoke_link(c: Ctx, Path(id): Path<i64>) -> Result<Json<Value>> {
    mine(&c, id).await?;
    c.write(move |tx| send::revoke_link(tx, id)).await?;
    Ok(Json(json!({ "link": Value::Null })))
}

#[derive(Debug, Default, Deserialize, TS)]
#[serde(default)]
pub struct ApprovalRequest {
    pub approver_ids: Vec<i64>,
    pub approvers: Vec<i64>,
}

pub async fn request_approval(
    c: Ctx,
    Path(id): Path<i64>,
    Json(body): Json<ApprovalRequest>,
) -> Result<(StatusCode, Json<Value>)> {
    let user = c.user()?;
    let ids = if body.approver_ids.is_empty() {
        body.approvers
    } else {
        body.approver_ids
    };
    let approval = c
        .write(move |tx| {
            store::visible(tx, &user, id)?;
            approve::request(tx, &user, id, &ids)
        })
        .await?;
    Ok((StatusCode::CREATED, Json(json!({ "approval": approval }))))
}

/// The people who can be asked to approve.
pub async fn approvers(c: Ctx) -> Result<Json<Value>> {
    let people: Vec<Value> = c
        .read(|r| {
            let mut q = r.prepare(
                "SELECT id, coalesce(nullif(trim(full_name), ''), username) FROM users
                 WHERE is_active = 1 AND portal_only = 0 ORDER BY 2",
            )?;
            let rows = q.query_map([], |x| {
                Ok(json!({ "id": x.get::<_, i64>(0)?, "name": x.get::<_, String>(1)? }))
            })?;
            Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
        })
        .await?;
    Ok(Json(json!({ "approvers": people })))
}

pub async fn approvals(c: Ctx) -> Result<Json<Value>> {
    let user = c.user()?;
    let found = c.read(move |r| approve::pending_for(r, &user)).await?;
    Ok(Json(json!({ "approvals": found })))
}

pub async fn approval(c: Ctx, Path(id): Path<i64>) -> Result<Json<Value>> {
    let user = c.user()?;
    let found = c.read(move |r| approve::get(r, &user, id)).await?;
    Ok(Json(json!({ "approval": found })))
}

#[derive(Debug, Default, Deserialize, TS)]
#[serde(default)]
pub struct DecisionRequest {
    pub comments: Option<String>,
    pub reason: Option<String>,
}

pub async fn approve_approval(
    c: Ctx,
    Path(id): Path<i64>,
    Json(body): Json<DecisionRequest>,
) -> Result<Json<Value>> {
    let user = c.user()?;
    let found = c
        .write(move |tx| approve::approve(tx, &user, id, body.comments))
        .await?;
    Ok(Json(json!({ "approval": found })))
}

pub async fn reject_approval(
    c: Ctx,
    Path(id): Path<i64>,
    Json(body): Json<DecisionRequest>,
) -> Result<Json<Value>> {
    let user = c.user()?;
    let reason = body.reason.unwrap_or_default();
    let found = c
        .write(move |tx| approve::reject(tx, &user, id, &reason))
        .await?;
    Ok(Json(json!({ "approval": found })))
}

#[derive(Debug, Default, Deserialize, TS)]
#[serde(default)]
pub struct BulkRequest {
    pub invoice_ids: Vec<i64>,
    pub status: String,
}

pub async fn bulk_delete(c: Ctx, Json(body): Json<BulkRequest>) -> Result<Json<Value>> {
    let user = c.user()?;
    let out = c
        .write(move |tx| manage::bulk_delete(tx, &user, &body.invoice_ids))
        .await?;
    Ok(Json(json!(out)))
}

pub async fn bulk_status(c: Ctx, Json(body): Json<BulkRequest>) -> Result<Json<Value>> {
    let user = c.user()?;
    let out = c
        .write(move |tx| manage::bulk_status(tx, &user, &body.invoice_ids, &body.status))
        .await?;
    Ok(Json(json!(out)))
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct IdsQuery {
    pub ids: Option<String>,
}

pub async fn assign_preview(c: Ctx, Query(q): Query<IdsQuery>) -> Result<Json<Value>> {
    let user = c.user()?;
    let ids = id_list(q.ids.as_deref())?;
    let out = c
        .read(move |r| manage::assign_preview(r, &user, &ids))
        .await?;
    Ok(Json(out.into_iter().next().unwrap_or(Value::Null)))
}

pub async fn assign_series(c: Ctx, Json(body): Json<BulkRequest>) -> Result<Json<Value>> {
    let user = c.user()?;
    let out = c
        .write(move |tx| manage::assign_series(tx, &user, &body.invoice_ids))
        .await?;
    Ok(Json(json!(out)))
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct ExportQuery {
    /// `csv` (default) or `xlsx`.
    pub format: Option<String>,
}

fn format_of(q: &ExportQuery) -> Result<ExportFormat> {
    match q.format.as_deref() {
        None | Some("") | Some("csv") => Ok(ExportFormat::Csv),
        Some("xlsx") => Ok(ExportFormat::Xlsx),
        Some("json") => Ok(ExportFormat::Json),
        Some(_) => Err(Error::field("format", "Choose csv, xlsx or json.")),
    }
}

pub async fn export(
    c: Ctx,
    Query(filter): Query<ListFilter>,
    Query(q): Query<ExportQuery>,
) -> Result<Response> {
    let user = c.user()?;
    let format = format_of(&q)?;
    let reader = user.clone();
    let table = c.read(move |r| view::table(r, &reader, &filter)).await?;
    table.download(&user, format, "invoices", ',')
}

pub async fn export_one(
    c: Ctx,
    Path(id): Path<i64>,
    Query(q): Query<ExportQuery>,
) -> Result<Response> {
    let user = c.user()?;
    let format = format_of(&q)?;
    let reader = user.clone();
    let table = c
        .read(move |r| {
            store::visible(r, &reader, id)?;
            view::lines_table(r, id)
        })
        .await?;
    let name = format!("invoice_{id}");
    table.download(&user, format, &name, ',')
}

pub async fn public_bill(c: Ctx, Path(token): Path<String>) -> Result<Json<Value>> {
    let bill = c.read(move |r| view::public(r, &token)).await?;
    Ok(Json(json!({ "invoice": bill })))
}

/// The private link as a page.
pub async fn public_bill_page(c: Ctx, Path(token): Path<String>) -> Result<Response> {
    let address = token.clone();
    let page = c
        .read(move |r| {
            let decimals = send::by_token(r, &token)?.decimals();
            let bill = view::public(r, &token)?;
            Ok(crate::public_page::html(&bill, decimals, &address))
        })
        .await?;
    Ok((
        [
            (header::CONTENT_TYPE, "text/html; charset=utf-8"),
            (header::CACHE_CONTROL, "no-store"),
        ],
        page,
    )
        .into_response())
}

pub async fn public_bill_css() -> Response {
    (
        [(header::CONTENT_TYPE, "text/css; charset=utf-8")],
        crate::public_page::CSS,
    )
        .into_response()
}

pub async fn public_pdf(c: Ctx, Path(token): Path<String>) -> Result<Response> {
    let id = c
        .read(move |r| send::by_token(r, &token).map(|i| i.id))
        .await?;
    let out = crate::pdf::render(&c.app, id, false).await?;
    // Receipts and supplier bills are what the client is billed for, so they go along, as by mail.
    files::download(out.bytes, &format!("{}.pdf", out.number))
}
