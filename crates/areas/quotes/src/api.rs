//! The doors of quotes: the old `/api/v1/quotes` API, the old screen actions with clear
//! `/api/v1/` paths, the quote PDF layout, and the client portal quote pages.

use base64::Engine;
use serde::Deserialize;
use ts_rs::TS;
use twb_core::axum::body::Body;
use twb_core::axum::http::{StatusCode, header};
use twb_core::axum::response::{IntoResponse, Response};
use twb_core::files::{self, Rules};
use twb_core::rusqlite::OptionalExtension;
use twb_core::serde_json::{Value, json};
use twb_core::{Ctx, Dec4, Error, Json, ListQuery, Path, Query, Result, Upload, User};

use crate::rules;
use crate::store::{self, ListFilter, QuoteChange, TemplateInput};

const ATTACHMENT_RULES: Rules = Rules {
    max_bytes: 10 * 1024 * 1024,
    extensions: &[
        "png", "jpg", "jpeg", "gif", "pdf", "doc", "docx", "txt", "xls", "xlsx", "zip", "rar",
    ],
};

fn allow(c: &Ctx, user: &User, permission: &str) -> Result<()> {
    if c.key_id.is_some() || user.is_admin || user.can(permission) {
        Ok(())
    } else {
        Err(Error::forbidden())
    }
}

fn page_info(page: u32, per_page: u32, total: i64) -> Value {
    let pages = if per_page == 0 {
        0
    } else {
        (total + i64::from(per_page) - 1) / i64::from(per_page)
    };
    let has_next = i64::from(page) * i64::from(per_page) < total;
    json!({
        "page": page,
        "per_page": per_page,
        "total": total,
        "pages": pages,
        "has_next": has_next,
        "has_prev": page > 1,
        "next_page": if has_next { Some(page + 1) } else { None },
        "prev_page": if page > 1 { Some(page - 1) } else { None },
    })
}

pub async fn list(
    c: Ctx,
    Query(filter): Query<ListFilter>,
    Query(mut query): Query<ListQuery>,
) -> Result<Json<Value>> {
    let user = c.user()?;
    query.per_page = query.per_page.or(Some(50));
    let analytics_wanted = filter
        .analytics
        .as_deref()
        .is_some_and(|a| a.eq_ignore_ascii_case("true") || a == "1");
    let (page, analytics) = c
        .read(move |r| {
            let page = store::page(r, &user, &filter, &query)?;
            let analytics = if analytics_wanted {
                Some(store::analytics(r, &user)?)
            } else {
                None
            };
            Ok((page, analytics))
        })
        .await?;
    let mut out = page.also_as("quotes")?;
    out["pagination"] = page_info(page.page, page.per_page, page.total);
    if let Some(a) = analytics {
        out["analytics"] = serde_json::to_value(a)?;
    }
    Ok(Json(out))
}

pub async fn create(
    c: Ctx,
    Json(input): Json<store::NewQuote>,
) -> Result<(StatusCode, Json<Value>)> {
    let user = c.user()?;
    allow(&c, &user, "create_quotes")?;
    let quote = c.write(move |tx| store::create(tx, &user, input)).await?;
    Ok((
        StatusCode::CREATED,
        Json(json!({"message": "Quote created successfully", "quote": quote})),
    ))
}

pub async fn get(c: Ctx, Path(id): Path<i64>) -> Result<Json<Value>> {
    let user = c.user()?;
    let (quote, attachments, images, versions) = c
        .read(move |r| {
            let quote = store::visible(r, &user, id)?;
            let attachments = store::attachments_of(r, id)?;
            let images = store::images_of(r, id)?;
            let versions = store::versions_of(r, id)?;
            Ok((quote, attachments, images, versions))
        })
        .await?;
    Ok(Json(json!({
        "quote": quote,
        "attachments": attachments,
        "images": images,
        "versions": versions,
    })))
}

pub async fn update(
    c: Ctx,
    Path(id): Path<i64>,
    Json(change): Json<QuoteChange>,
) -> Result<Json<Value>> {
    let user = c.user()?;
    let quote = c
        .write(move |tx| store::update(tx, &user, id, &change, false))
        .await?;
    Ok(Json(
        json!({"message": "Quote updated successfully", "quote": quote}),
    ))
}

pub async fn edit_screen(
    c: Ctx,
    Path(id): Path<i64>,
    Json(change): Json<QuoteChange>,
) -> Result<Json<Value>> {
    let user = c.user()?;
    let quote = c
        .write(move |tx| store::update(tx, &user, id, &change, true))
        .await?;
    Ok(Json(
        json!({"message": "Quote updated successfully", "quote": quote}),
    ))
}

async fn delete_files(c: &Ctx, paths: Vec<String>) {
    for path in paths {
        if let Err(error) = c.app.files().delete(&path).await {
            tracing::warn!("could not delete quote file {path}: {}", error.message);
        }
    }
}

pub async fn delete_api(c: Ctx, Path(id): Path<i64>) -> Result<Json<Value>> {
    let user = c.user()?;
    let reader = user.clone();
    let paths = c
        .read(move |r| {
            store::visible(r, &reader, id)?;
            let mut q = r.prepare(
                "SELECT file_path FROM quote_attachments WHERE quote_id = ?1
                 UNION ALL SELECT file_path FROM quote_images WHERE quote_id = ?1",
            )?;
            let rows = q.query_map([id], |x| x.get::<_, String>(0))?;
            Ok(rows.collect::<twb_core::rusqlite::Result<Vec<_>>>()?)
        })
        .await?;
    c.write(move |tx| store::delete(tx, &user, id).map(|_| ()))
        .await?;
    delete_files(&c, paths).await;
    Ok(Json(json!({"message": "Quote deleted successfully"})))
}

pub async fn delete_screen(c: Ctx, Path(id): Path<i64>) -> Result<Json<Value>> {
    let user = c.user()?;
    let reader = user.clone();
    let paths = c
        .read(move |r| {
            let quote = store::visible(r, &reader, id)?;
            if quote.status != rules::Status::Draft && quote.status != rules::Status::Rejected {
                return Err(Error::conflict(
                    "Only draft or rejected quotes can be deleted",
                ));
            }
            let mut q = r.prepare(
                "SELECT file_path FROM quote_attachments WHERE quote_id = ?1
                 UNION ALL SELECT file_path FROM quote_images WHERE quote_id = ?1",
            )?;
            let rows = q.query_map([id], |x| x.get::<_, String>(0))?;
            Ok(rows.collect::<twb_core::rusqlite::Result<Vec<_>>>()?)
        })
        .await?;
    c.write(move |tx| {
        let quote = store::visible(tx, &user, id)?;
        if quote.status != rules::Status::Draft && quote.status != rules::Status::Rejected {
            return Err(Error::conflict(
                "Only draft or rejected quotes can be deleted",
            ));
        }
        store::delete(tx, &user, id)?;
        Ok(())
    })
    .await?;
    delete_files(&c, paths).await;
    Ok(Json(json!({"message": "Quote deleted successfully"})))
}

pub async fn send(c: Ctx, Path(id): Path<i64>) -> Result<Json<Value>> {
    let user = c.user()?;
    allow(&c, &user, "edit_quotes")?;
    let (quote, warnings) = c.write(move |tx| store::send(tx, &user, id)).await?;
    Ok(Json(json!({
        "message": "Quote sent successfully",
        "quote": quote,
        "warnings": warnings,
    })))
}

#[derive(Debug, Default, Deserialize, TS)]
pub struct AcceptInput {
    pub project_name: Option<String>,
}

pub async fn accept(
    c: Ctx,
    Path(id): Path<i64>,
    Json(input): Json<AcceptInput>,
) -> Result<Json<Value>> {
    let user = c.user()?;
    allow(&c, &user, "accept_quotes")?;
    let name = input.project_name;
    let (quote, project_id) = c
        .write(move |tx| store::accept(tx, &user, id, name.as_deref()))
        .await?;
    Ok(Json(json!({
        "message": "Quote accepted and project created successfully",
        "quote": quote,
        "project_id": project_id,
    })))
}

pub async fn reject(c: Ctx, Path(id): Path<i64>) -> Result<Json<Value>> {
    let user = c.user()?;
    allow(&c, &user, "edit_quotes")?;
    let quote = c.write(move |tx| store::reject(tx, &user, id)).await?;
    Ok(Json(json!({"message": "Quote rejected", "quote": quote})))
}

pub async fn request_approval(c: Ctx, Path(id): Path<i64>) -> Result<Json<Value>> {
    let user = c.user()?;
    allow(&c, &user, "edit_quotes")?;
    let quote = c
        .write(move |tx| store::request_approval(tx, &user, id))
        .await?;
    Ok(Json(json!({
        "message": "Approval requested successfully",
        "quote": quote,
    })))
}

#[derive(Debug, Default, Deserialize, TS)]
pub struct ApproveInput {
    pub notes: Option<String>,
}

pub async fn approve(
    c: Ctx,
    Path(id): Path<i64>,
    Json(input): Json<ApproveInput>,
) -> Result<Json<Value>> {
    let user = c.user()?;
    allow(&c, &user, "approve_quotes")?;
    let notes = input.notes;
    let quote = c
        .write(move |tx| store::approve(tx, &user, id, notes.as_deref()))
        .await?;
    Ok(Json(json!({
        "message": "Quote approved successfully",
        "quote": quote,
    })))
}

#[derive(Debug, Default, Deserialize, TS)]
pub struct RejectApprovalInput {
    pub reason: Option<String>,
}

pub async fn reject_approval(
    c: Ctx,
    Path(id): Path<i64>,
    Json(input): Json<RejectApprovalInput>,
) -> Result<Json<Value>> {
    let user = c.user()?;
    allow(&c, &user, "approve_quotes")?;
    let reason = input.reason.unwrap_or_default();
    let quote = c
        .write(move |tx| store::reject_approval(tx, &user, id, &reason))
        .await?;
    Ok(Json(json!({
        "message": "Quote approval rejected",
        "quote": quote,
    })))
}

pub async fn duplicate(c: Ctx, Path(id): Path<i64>) -> Result<(StatusCode, Json<Value>)> {
    let user = c.user()?;
    allow(&c, &user, "create_quotes")?;
    let quote = c
        .write(move |tx| {
            let original = store::visible(tx, &user, id)?;
            store::duplicate(tx, &user, &original)
        })
        .await?;
    Ok((
        StatusCode::CREATED,
        Json(json!({"message": "Quote duplicated successfully", "quote": quote})),
    ))
}

pub async fn bulk_action(c: Ctx, Json(body): Json<Value>) -> Result<Json<Value>> {
    let user = c.user()?;
    allow(&c, &user, "edit_quotes")?;
    let action = body
        .get("action")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_owned();
    let ids = json_ids(body.get("quote_ids"));
    if action.is_empty() || ids.is_empty() {
        return Err(Error::invalid(
            "Please select an action and at least one quote",
        ));
    }
    if !["duplicate", "mark_sent", "delete"].contains(&action.as_str()) {
        return Err(Error::invalid("Invalid action"));
    }
    let action_for_tx = action.clone();
    let (success_count, error_count, removed_files) = c
        .write(move |tx| {
            let mut success = 0i64;
            let mut errors = 0i64;
            let mut removed_files: Vec<String> = Vec::new();
            for id in ids {
                let result = match action_for_tx.as_str() {
                    "duplicate" => store::visible(tx, &user, id)
                        .and_then(|q| store::duplicate(tx, &user, &q))
                        .map(|_| ()),
                    "mark_sent" => store::mark_sent_quiet(tx, &user, id).map(|_| ()),
                    _ => store::visible(tx, &user, id).and_then(|q| {
                        if q.status == rules::Status::Draft
                            || q.status == rules::Status::Rejected
                            || q.status == rules::Status::Expired
                        {
                            let mut paths: Vec<String> = {
                                let mut stmt = tx.prepare(
                                    "SELECT file_path FROM quote_attachments WHERE quote_id = ?1
                                     UNION ALL SELECT file_path FROM quote_images WHERE quote_id = ?1",
                                )?;
                                let rows = stmt.query_map([id], |x| x.get::<_, String>(0))?;
                                rows.collect::<twb_core::rusqlite::Result<_>>()?
                            };
                            store::delete(tx, &user, id).map(|_| ())?;
                            removed_files.append(&mut paths);
                            Ok(())
                        } else {
                            Err(Error::conflict("This quote cannot be deleted"))
                        }
                    }),
                };
                match result {
                    Ok(()) => success += 1,
                    Err(_) => errors += 1,
                }
            }
            Ok((success, errors, removed_files))
        })
        .await?;
    delete_files(&c, removed_files).await;
    let message = match action.as_str() {
        "duplicate" => format!("Duplicated {success_count} quote(s)"),
        "mark_sent" => format!("Marked {success_count} quote(s) as sent"),
        _ => format!("Deleted {success_count} quote(s)"),
    };
    Ok(Json(json!({
        "success_count": success_count,
        "error_count": error_count,
        "message": message,
    })))
}

fn json_ids(value: Option<&Value>) -> Vec<i64> {
    match value {
        Some(Value::Array(list)) => list
            .iter()
            .filter_map(|v| match v {
                Value::Number(n) => n.as_i64(),
                Value::String(s) => s.trim().parse::<i64>().ok(),
                _ => None,
            })
            .collect(),
        Some(Value::String(s)) => s
            .split(',')
            .filter_map(|x| x.trim().parse::<i64>().ok())
            .collect(),
        _ => Vec::new(),
    }
}

#[derive(Debug, Deserialize)]
pub struct PdfQuery {
    size: Option<String>,
}

pub async fn pdf(c: Ctx, Path(id): Path<i64>, Query(q): Query<PdfQuery>) -> Result<Response> {
    let user = c.user()?;
    let currency = c
        .read(move |r| {
            let quote = store::visible(r, &user, id)?;
            Ok(quote.currency_code)
        })
        .await?;
    let size = match q.size.filter(|s| rules::valid_page_size(s)) {
        Some(s) => s,
        None => rules::paper_for(&currency).to_owned(),
    };
    let rendered = crate::pdf::render(&c.app, id, &size).await?;
    let name = format!("quote_{}_{}.pdf", rendered.number, size);
    files::download(rendered.bytes, &name)
}

#[derive(Debug, Default, Deserialize, TS)]
pub struct SendEmailInput {
    pub recipient_email: Option<String>,
    pub custom_message: Option<String>,
    /// Old form field; the subject is made by the program.
    pub subject: Option<String>,
}

pub async fn send_email(
    c: Ctx,
    Path(id): Path<i64>,
    Json(input): Json<SendEmailInput>,
) -> Result<Json<Value>> {
    let user = c.user()?;
    allow(&c, &user, "edit_quotes")?;
    let see_prices = user.see_prices();
    let asked_recipient = input
        .recipient_email
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned);
    let (quote, recipient) = c
        .read(move |r| {
            let quote = store::visible(r, &user, id)?;
            let recipient = asked_recipient
                .or_else(|| quote.client_email.clone().filter(|e| !e.trim().is_empty()))
                .ok_or_else(|| {
                    Error::field("recipient_email", "Recipient email address is required")
                })?;
            if !see_prices {
                let wanted = recipient.trim().to_lowercase();
                let own: Option<String> = r
                    .query_row(
                        "SELECT email FROM clients WHERE id = ?1",
                        [quote.client_id],
                        |x| x.get(0),
                    )
                    .optional()?
                    .flatten();
                let saved = own.is_some_and(|email| email.trim().to_lowercase() == wanted)
                    || r.query_row(
                        "SELECT EXISTS(SELECT 1 FROM contacts WHERE client_id = ?1 AND email IS NOT NULL
                         AND twb_lower(trim(email)) = ?2)",
                        twb_core::rusqlite::params![quote.client_id, wanted],
                        |x| x.get::<_, bool>(0),
                    )?;
                if !saved {
                    return Err(Error::new(
                        StatusCode::FORBIDDEN,
                        "forbidden",
                        "You may not see prices, so a quote can only be emailed to an address saved for this client.",
                    ));
                }
            }
            Ok((quote, recipient))
        })
        .await?;
    let rendered = crate::pdf::render(&c.app, id, "A4").await?;
    let custom_message = input
        .custom_message
        .as_deref()
        .map(str::trim)
        .filter(|m| !m.is_empty())
        .map(str::to_owned);
    let quote_for_mail = quote.clone();
    let recipient_for_mail = recipient.clone();
    c.write(move |tx| {
        crate::email::send_quote_email(
            tx,
            &quote_for_mail,
            &recipient_for_mail,
            custom_message.as_deref(),
            rendered.bytes,
        )?;
        tx.event_for(
            "quote.emailed",
            json!({"id": id, "created_by": quote_for_mail.created_by}),
            &twb_core::Audience::new()
                .user(quote_for_mail.created_by)
                .or_can("edit_quotes"),
        )?;
        Ok(())
    })
    .await?;
    Ok(Json(json!({
        "success": true,
        "message": "Quote email sent successfully",
    })))
}

// ---------------------------------------------------------------------------
// Attachments
// ---------------------------------------------------------------------------

/// A field of a form with files. The screens of the kit send the other values as JSON in `data`.
fn upload_field(upload: &Upload, key: &str) -> Option<String> {
    if let Some(value) = upload.fields.get(key) {
        return Some(value.clone());
    }
    let data = upload.fields.get("data")?;
    let value: Value = serde_json::from_str(data).ok()?;
    match value.get(key)? {
        Value::Null => None,
        Value::String(s) => Some(s.clone()),
        other => Some(other.to_string()),
    }
}

fn upload_dec(upload: &Upload, key: &str) -> Result<Option<Dec4>> {
    match upload_field(upload, key)
        .map(|v| v.trim().to_owned())
        .filter(|v| !v.is_empty())
    {
        Some(text) => Dec4::parse(&text)
            .map(Some)
            .map_err(|_| Error::field(key, "Enter a number.")),
        None => Ok(None),
    }
}

fn upload_int(upload: &Upload, key: &str) -> Result<Option<i64>> {
    match upload_field(upload, key)
        .map(|v| v.trim().to_owned())
        .filter(|v| !v.is_empty())
    {
        Some(text) => text
            .parse::<i64>()
            .map(Some)
            .map_err(|_| Error::field(key, "Enter a whole number.")),
        None => Ok(None),
    }
}

pub async fn upload_attachment(
    c: Ctx,
    Path(id): Path<i64>,
    upload: Upload,
) -> Result<(StatusCode, Json<Value>)> {
    let user = c.user()?;
    allow(&c, &user, "edit_quotes")?;
    let reader = user.clone();
    c.read(move |r| store::visible(r, &reader, id)).await?;
    let file = upload
        .files
        .iter()
        .find(|f| f.field == "file")
        .or_else(|| upload.files.first())
        .ok_or_else(|| Error::field("file", "No file provided"))?;
    let name = file.name.clone();
    let bytes = file.bytes.clone();
    if bytes.is_empty() {
        return Err(Error::field("file", "No file selected"));
    }
    let stored = c
        .app
        .files()
        .save("quote_attachments", &name, &bytes, ATTACHMENT_RULES)
        .await?;
    let description = upload_field(&upload, "description");
    let visible = upload_field(&upload, "is_visible_to_client")
        .is_some_and(|v| v.eq_ignore_ascii_case("true") || v == "on" || v == "1");
    let stored_for_db = stored.clone();
    let result = c
        .write(move |tx| {
            let quote = store::visible(tx, &user, id)?;
            let attachment =
                store::attachment_insert(tx, id, &stored_for_db, description, visible, user.id)?;
            if visible && !quote.visible_to_client {
                crate::email::notify_quote_available(tx, &quote)?;
            }
            Ok(attachment)
        })
        .await;
    match result {
        Ok(attachment) => Ok((
            StatusCode::CREATED,
            Json(json!({
                "message": "Attachment uploaded successfully",
                "attachment": attachment,
            })),
        )),
        Err(e) => {
            if let Err(cleanup) = c.app.files().delete(&stored.path).await {
                tracing::warn!(
                    "could not delete the unsaved quote attachment: {}",
                    cleanup.message
                );
            }
            Err(e)
        }
    }
}

pub async fn download_attachment(c: Ctx, Path(attachment_id): Path<i64>) -> Result<Response> {
    let user = c.user().ok();
    let session_client = c.client_id();
    let (attachment, path) = c
        .read(move |r| {
            let (attachment, path) = store::attachment_get(r, attachment_id)?;
            let quote = store::get(r, attachment.quote_id)?;
            let visible = quote.visible_to_client && attachment.is_visible_to_client;
            if let Some(client_id) = session_client {
                // The login of the client itself speaks for its own quote's visible files.
                let portal = twb_core::auth::portal_client_of(
                    r,
                    twb_core::auth::PortalWho::Client(client_id),
                )? == Some(quote.client_id);
                if !portal || !visible {
                    return Err(Error::not_found("Attachment not found"));
                }
                return Ok((attachment, path));
            }
            let Some(user) = user else {
                return Err(Error::unauthorized());
            };
            let office = user.is_admin || quote.created_by == user.id;
            // In only through portal access: the same rule as every portal door, so the client
            // must be active. This is the client's view of the file.
            let portal =
                twb_core::auth::portal_client_of(r, twb_core::auth::PortalWho::Person(user.id))?
                    == Some(quote.client_id)
                    && visible;
            if !office && !portal {
                return Err(Error::not_found("Attachment not found"));
            }
            // The office's view: an attachment of a quote may show prices. Checked here and not
            // on the door, which the client's view passes too.
            if !portal {
                twb_core::Money::Prices.check(&user)?;
            }
            Ok((attachment, path))
        })
        .await?;
    let bytes = c.app.files().read(&path).await?;
    files::download(bytes, &attachment.original_filename)
}

pub async fn delete_attachment(c: Ctx, Path(attachment_id): Path<i64>) -> Result<Json<Value>> {
    let user = c.user()?;
    allow(&c, &user, "edit_quotes")?;
    let (_, path) = c
        .write(move |tx| store::attachment_delete(tx, &user, attachment_id))
        .await?;
    if let Err(error) = c.app.files().delete(&path).await {
        tracing::warn!("could not delete attachment file {path}: {}", error.message);
    }
    Ok(Json(json!({"message": "Attachment deleted successfully"})))
}

// ---------------------------------------------------------------------------
// Decorative images
// ---------------------------------------------------------------------------

pub async fn upload_image(
    c: Ctx,
    Path(id): Path<i64>,
    upload: Upload,
) -> Result<(StatusCode, Json<Value>)> {
    let user = c.user()?;
    allow(&c, &user, "edit_quotes")?;
    let reader = user.clone();
    c.read(move |r| store::visible(r, &reader, id)).await?;
    let file = upload
        .files
        .iter()
        .find(|f| f.field == "file")
        .or_else(|| upload.files.first())
        .ok_or_else(|| Error::field("file", "No file provided"))?;
    let name = file.name.clone();
    let bytes = file.bytes.clone();
    if bytes.is_empty() {
        return Err(Error::field("file", "No file selected"));
    }
    let stored = c
        .app
        .files()
        .save("quote_images", &name, &bytes, Rules::IMAGES)
        .await?;
    let props = store::ImageUpload {
        position_x: upload_dec(&upload, "position_x")?,
        position_y: upload_dec(&upload, "position_y")?,
        width: upload_dec(&upload, "width")?,
        height: upload_dec(&upload, "height")?,
        opacity: upload_dec(&upload, "opacity")?,
        z_index: upload_int(&upload, "z_index")?,
    };
    let stored_for_db = stored.clone();
    let result = c
        .write(move |tx| {
            store::visible(tx, &user, id)?;
            store::image_insert(tx, id, &stored_for_db, &props, user.id)
        })
        .await;
    match result {
        Ok(image) => Ok((
            StatusCode::CREATED,
            Json(json!({"success": true, "image": image})),
        )),
        Err(e) => {
            if let Err(cleanup) = c.app.files().delete(&stored.path).await {
                tracing::warn!(
                    "could not delete the unsaved quote image: {}",
                    cleanup.message
                );
            }
            Err(e)
        }
    }
}

pub async fn update_image(
    c: Ctx,
    Path((id, image_id)): Path<(i64, i64)>,
    Json(change): Json<store::ImageUpload>,
) -> Result<Json<Value>> {
    let user = c.user()?;
    allow(&c, &user, "edit_quotes")?;
    let image = c
        .write(move |tx| {
            store::visible(tx, &user, id)?;
            store::image_update(tx, id, image_id, &change)
        })
        .await?;
    Ok(Json(json!({"success": true, "image": image})))
}

pub async fn delete_image(c: Ctx, Path((id, image_id)): Path<(i64, i64)>) -> Result<Json<Value>> {
    let user = c.user()?;
    allow(&c, &user, "edit_quotes")?;
    let path = c
        .write(move |tx| {
            store::visible(tx, &user, id)?;
            store::image_delete(tx, &user, id, image_id)
        })
        .await?;
    if let Err(error) = c.app.files().delete(&path).await {
        tracing::warn!(
            "could not delete quote image file {path}: {}",
            error.message
        );
    }
    Ok(Json(json!({"success": true})))
}

#[derive(Debug, Deserialize)]
pub struct ImageBase64Query {
    format: Option<String>,
}

pub async fn image_base64(
    c: Ctx,
    Path((id, image_id)): Path<(i64, i64)>,
    Query(q): Query<ImageBase64Query>,
    headers: twb_core::axum::http::HeaderMap,
) -> Result<Response> {
    let user = c.user()?;
    let image = c
        .read(move |r| {
            store::visible(r, &user, id)?;
            store::image_get(r, id, image_id)
        })
        .await?;
    let bytes = c.app.files().read(&image.file_path).await?;
    let mime = image
        .mime_type
        .clone()
        .unwrap_or_else(|| "image/png".to_owned());
    let wants_json = q
        .format
        .as_deref()
        .is_some_and(|f| f.eq_ignore_ascii_case("json"))
        || headers
            .get(header::ACCEPT)
            .and_then(|v| v.to_str().ok())
            .is_some_and(|v| v.contains("application/json"));
    if wants_json {
        let data = base64::engine::general_purpose::STANDARD.encode(&bytes);
        return Ok(Json(json!({
            "success": true,
            "data_uri": format!("data:{mime};base64,{data}"),
            "mime_type": mime,
        }))
        .into_response());
    }
    Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, mime)
        .body(Body::from(bytes))
        .map_err(Error::internal)
}

// ---------------------------------------------------------------------------
// Quote templates
// ---------------------------------------------------------------------------

#[derive(Debug, Deserialize)]
pub struct TemplateQuery {
    /// public | popular | own
    scope: Option<String>,
    limit: Option<i64>,
}

pub async fn template_list(c: Ctx, Query(q): Query<TemplateQuery>) -> Result<Json<Value>> {
    let user = c.user()?;
    let templates = c
        .read(move |r| match q.scope.as_deref() {
            Some("public") => store::public_templates(r),
            Some("popular") => store::popular_templates(r, q.limit.unwrap_or(10)),
            Some("own") => store::templates_for_user(r, &user, false),
            _ => store::templates_for_user(r, &user, true),
        })
        .await?;
    Ok(Json(json!({"templates": templates})))
}

pub async fn template_get(c: Ctx, Path(id): Path<i64>) -> Result<Json<Value>> {
    let user = c.user()?;
    let template = c
        .read(move |r| {
            let template = store::template_get(r, id)?;
            if !template.is_public
                && !user.is_admin
                && template.created_by != user.id
                && !user.can("edit_quotes")
            {
                return Err(Error::not_found("Quote template not found"));
            }
            Ok(template)
        })
        .await?;
    Ok(Json(json!({"template": template})))
}

pub async fn template_create(
    c: Ctx,
    Json(input): Json<TemplateInput>,
) -> Result<(StatusCode, Json<Value>)> {
    let user = c.user()?;
    allow(&c, &user, "create_quotes")?;
    let template = c
        .write(move |tx| store::template_create(tx, &user, input))
        .await?;
    Ok((
        StatusCode::CREATED,
        Json(json!({"message": "Template created successfully", "template": template})),
    ))
}

pub async fn template_update(
    c: Ctx,
    Path(id): Path<i64>,
    Json(input): Json<TemplateInput>,
) -> Result<Json<Value>> {
    let user = c.user()?;
    let template = c
        .write(move |tx| store::template_update(tx, &user, id, input))
        .await?;
    Ok(Json(
        json!({"message": "Template updated successfully", "template": template}),
    ))
}

pub async fn template_delete(c: Ctx, Path(id): Path<i64>) -> Result<Json<Value>> {
    let user = c.user()?;
    c.write(move |tx| store::template_delete(tx, &user, id))
        .await?;
    Ok(Json(json!({"message": "Template deleted successfully"})))
}

#[derive(Debug, Default, Deserialize, TS)]
pub struct SaveTemplateInput {
    pub name: Option<String>,
    pub description: Option<String>,
    pub is_public: Option<bool>,
}

pub async fn save_template_from_quote(
    c: Ctx,
    Path(id): Path<i64>,
    Json(input): Json<SaveTemplateInput>,
) -> Result<(StatusCode, Json<Value>)> {
    let user = c.user()?;
    allow(&c, &user, "create_quotes")?;
    let template = c
        .write(move |tx| {
            let quote = store::visible(tx, &user, id)?;
            store::template_from_quote(
                tx,
                &user,
                &quote,
                input.name,
                input.description,
                input.is_public.unwrap_or(false),
            )
        })
        .await?;
    Ok((
        StatusCode::CREATED,
        Json(json!({"message": "Template saved successfully", "template": template})),
    ))
}

#[derive(Debug, Default, Deserialize, TS)]
pub struct ApplyTemplateInput {
    pub template_id: Option<i64>,
}

pub async fn apply_template(
    c: Ctx,
    Path(id): Path<i64>,
    Json(input): Json<ApplyTemplateInput>,
) -> Result<Json<Value>> {
    let user = c.user()?;
    allow(&c, &user, "edit_quotes")?;
    let template_id = input
        .template_id
        .ok_or_else(|| Error::field("template_id", "Choose a template"))?;
    let quote = c
        .write(move |tx| {
            store::visible(tx, &user, id)?;
            let template = store::template_get(tx, template_id)?;
            store::template_apply(tx, &template, id, true)?;
            store::template_increment_usage(tx, template_id)?;
            store::get(tx, id)
        })
        .await?;
    Ok(Json(json!({"message": "Template applied", "quote": quote})))
}

pub async fn versions(c: Ctx, Path(id): Path<i64>) -> Result<Json<Value>> {
    let user = c.user()?;
    let versions = c
        .read(move |r| {
            store::visible(r, &user, id)?;
            store::versions_of(r, id)
        })
        .await?;
    Ok(Json(json!({"versions": versions})))
}

// ---------------------------------------------------------------------------
// Quote PDF layout (old /admin/quote-pdf-layout)
// ---------------------------------------------------------------------------

#[derive(Debug, Deserialize)]
pub struct LayoutQuery {
    size: Option<String>,
    page_size: Option<String>,
}

pub fn query_page_size(q: &LayoutQuery) -> String {
    rules::page_size(q.size.as_deref().or(q.page_size.as_deref()).unwrap_or("A4")).to_owned()
}

pub async fn layout_get(c: Ctx, Query(q): Query<LayoutQuery>) -> Result<Json<Value>> {
    let _ = c.user()?;
    let size = query_page_size(&q);
    let size_for_tx = size.clone();
    let (template, templates) = c
        .write(move |tx| {
            let template = store::pdf_template_get(tx, &size_for_tx)?;
            let templates = store::pdf_templates_all(tx)?;
            Ok((template, templates))
        })
        .await?;
    Ok(Json(json!({
        "page_size": size,
        "template": template,
        "templates": templates,
        "sizes": rules::PAGE_SIZES.iter().map(|(n, ..)| *n).collect::<Vec<_>>(),
    })))
}

#[derive(Debug, Default, Deserialize, TS)]
pub struct LayoutInput {
    pub page_size: Option<String>,
    pub size: Option<String>,
    pub template_html: Option<String>,
    pub template_css: Option<String>,
    pub design_json: Option<String>,
    /// The JSON as an object or as text.
    #[ts(type = "Record<string, unknown> | null")]
    pub template_json: Option<Value>,
    pub date_format: Option<String>,
}

fn parse_template_json_value(value: &Value) -> Result<Value> {
    match value {
        Value::String(text) if !text.trim().is_empty() => serde_json::from_str(text)
            .map_err(|_| Error::invalid("Invalid template JSON format. Please try again.")),
        Value::String(_) => Ok(Value::Null),
        other => Ok(other.clone()),
    }
}

fn normalised_page(mut value: Value, page_size: &str) -> Result<Value> {
    let Some(object) = value.as_object_mut() else {
        return Err(Error::invalid(
            "Invalid template JSON format. Missing 'page' property.",
        ));
    };
    if !object.contains_key("page") {
        return Err(Error::invalid(
            "Invalid template JSON format. Missing 'page' property.",
        ));
    }
    let (w, h) = rules::page_dimensions_mm(page_size);
    let page = object.entry("page").or_insert_with(|| json!({}));
    let Some(page_obj) = page.as_object_mut() else {
        return Err(Error::invalid(
            "Invalid template JSON format. Missing 'page' property.",
        ));
    };
    page_obj.insert("size".into(), json!(page_size));
    page_obj.insert("width".into(), json!(w));
    page_obj.insert("height".into(), json!(h));
    Ok(value)
}

pub async fn layout_save(c: Ctx, Json(input): Json<LayoutInput>) -> Result<Json<Value>> {
    let user = c.user()?;
    let size = rules::page_size(
        input
            .page_size
            .as_deref()
            .or(input.size.as_deref())
            .unwrap_or("A4"),
    )
    .to_owned();
    let parsed = match input.template_json {
        Some(v) => parse_template_json_value(&v)?,
        None => Value::Null,
    };
    let json_value = if parsed.is_null() {
        rules::default_quote_template(&size)
    } else {
        normalised_page(parsed, &size)?
    };
    let json_text = json_value.to_string();
    let date_format = input
        .date_format
        .filter(|d| !d.trim().is_empty())
        .unwrap_or_else(|| "%d.%m.%Y".to_owned());
    let template_html = input.template_html.unwrap_or_default();
    let template_css = input.template_css.unwrap_or_default();
    let design_json = input.design_json.unwrap_or_default();
    let template = c
        .write(move |tx| {
            let old = store::pdf_template_get(tx, &size)?;
            tx.execute(
                "UPDATE quote_pdf_templates SET template_html = ?1, template_css = ?2, design_json = ?3,
                     template_json = ?4, date_format = ?5, updated_at = ?6 WHERE id = ?7",
                twb_core::rusqlite::params![
                    template_html,
                    template_css,
                    design_json,
                    json_text,
                    date_format,
                    tx.now(),
                    old.id
                ],
            )?;
            tx.log(
                twb_core::Change::updated("quote_pdf_template", old.id, &old.page_size)
                    .before(&old)
                    .after(&size),
            )?;
            let _ = user.id;
            store::pdf_template_find(tx, &size)?
                .ok_or_else(|| Error::internal("quote pdf template missing"))
        })
        .await?;
    Ok(Json(json!({
        "message": "PDF layout updated successfully",
        "template": template,
    })))
}

pub async fn layout_reset(c: Ctx, Query(q): Query<LayoutQuery>) -> Result<Json<Value>> {
    let _ = c.user()?;
    let size = query_page_size(&q);
    let page = size.clone();
    let template = c
        .write(move |tx| {
            let old = store::pdf_template_get(tx, &page)?;
            let default_json = rules::default_quote_template(&page).to_string();
            tx.execute(
                "UPDATE quote_pdf_templates SET template_html = '', template_css = '', design_json = '',
                     template_json = ?1, updated_at = ?2 WHERE id = ?3",
                twb_core::rusqlite::params![default_json, tx.now(), old.id],
            )?;
            tx.log(
                twb_core::Change::updated("quote_pdf_template", old.id, &old.page_size)
                    .describe("reset to defaults")
                    .before(&old)
                    .after(&page),
            )?;
            store::pdf_template_find(tx, &page)?
                .ok_or_else(|| Error::internal("quote pdf template missing"))
        })
        .await?;
    Ok(Json(json!({
        "message": "PDF layout reset to defaults",
        "template": template,
    })))
}

pub async fn layout_export_json(c: Ctx, Path(page_size): Path<String>) -> Result<Response> {
    let _ = c.user()?;
    if !rules::valid_page_size(&page_size) {
        return Err(Error::invalid("Invalid page size"));
    }
    let page_for_read = page_size.clone();
    let text = c
        .read(move |r| {
            let template = store::pdf_template_find(r, &page_for_read)?
                .ok_or_else(|| Error::not_found("Template not found for this page size"))?;
            Ok(template
                .template_json_text
                .unwrap_or_else(|| "{}".to_owned()))
        })
        .await?;
    files::download(
        text.into_bytes(),
        &format!("quote_pdf_template_{page_size}.json"),
    )
}

pub async fn layout_import_json(
    c: Ctx,
    Query(q): Query<LayoutQuery>,
    upload: Upload,
) -> Result<Json<Value>> {
    let _ = c.user()?;
    let file = upload
        .files
        .iter()
        .find(|f| f.field == "json_file")
        .or_else(|| upload.files.first())
        .ok_or_else(|| Error::field("json_file", "No file uploaded"))?;
    if file.bytes.is_empty() {
        return Err(Error::field("json_file", "No file selected"));
    }
    let text =
        String::from_utf8(file.bytes.clone()).map_err(|_| Error::invalid("Invalid JSON file."))?;
    let parsed: Value =
        serde_json::from_str(&text).map_err(|_| Error::invalid("Invalid JSON file."))?;
    if parsed.get("page").is_none() {
        return Err(Error::invalid(
            "Invalid template JSON format. Missing 'page' property.",
        ));
    }
    let from_json = parsed
        .get("page")
        .and_then(|p| p.get("size"))
        .and_then(Value::as_str)
        .filter(|s| rules::valid_page_size(s))
        .map(str::to_owned);
    let size = from_json
        .or_else(|| {
            upload
                .fields
                .get("page_size")
                .cloned()
                .or_else(|| q.page_size.clone())
                .or_else(|| q.size.clone())
        })
        .map(|s| rules::page_size(&s).to_owned())
        .unwrap_or_else(|| "A4".to_owned());
    let json_value = normalised_page(parsed, &size)?;
    let json_text = json_value.to_string();
    let page_for_db = size.clone();
    let template = c
        .write(move |tx| {
            let old = store::pdf_template_get(tx, &page_for_db)?;
            tx.execute(
                "UPDATE quote_pdf_templates SET template_json = ?1, updated_at = ?2 WHERE id = ?3",
                twb_core::rusqlite::params![json_text, tx.now(), old.id],
            )?;
            tx.log(
                twb_core::Change::updated("quote_pdf_template", old.id, &old.page_size)
                    .describe("template imported")
                    .before(&old)
                    .after(&page_for_db),
            )?;
            store::pdf_template_find(tx, &page_for_db)?
                .ok_or_else(|| Error::internal("quote pdf template missing"))
        })
        .await?;
    Ok(Json(json!({
        "message": "Template imported successfully",
        "template": template,
    })))
}

#[derive(Debug, Default, Deserialize, TS)]
pub struct PreviewInput {
    pub page_size: Option<String>,
    pub size: Option<String>,
    pub html: Option<String>,
    pub css: Option<String>,
    #[ts(type = "Record<string, unknown> | null")]
    pub template_json: Option<Value>,
    pub quote_id: Option<i64>,
}

pub async fn layout_preview(c: Ctx, Json(input): Json<PreviewInput>) -> Result<Response> {
    let size = rules::page_size(
        input
            .page_size
            .as_deref()
            .or(input.size.as_deref())
            .unwrap_or("A4"),
    )
    .to_owned();
    let template_text = match &input.template_json {
        Some(Value::String(s)) => Some(s.clone()),
        Some(v) if v.is_object() => Some(v.to_string()),
        _ => None,
    };
    let bytes =
        crate::pdf::preview(&c.app, input.quote_id, template_text.as_deref(), &size).await?;
    Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, "application/pdf")
        .header(
            header::CONTENT_DISPOSITION,
            "inline; filename=\"quote-preview.pdf\"",
        )
        .body(Body::from(bytes))
        .map_err(Error::internal)
}

// ---------------------------------------------------------------------------
// Client portal quotes
// ---------------------------------------------------------------------------

fn portal_client(c: &Ctx) -> Result<i64> {
    c.portal_client_id()
}

pub async fn portal_list(c: Ctx) -> Result<Json<Value>> {
    let client_id = portal_client(&c)?;
    let quotes = c
        .read(move |r| {
            store::of_client(r, client_id)?
                .iter()
                .map(|q| store::portal_view(r, q))
                .collect::<Result<Vec<_>>>()
        })
        .await?;
    Ok(Json(json!({"quotes": quotes})))
}

pub async fn portal_get(c: Ctx, Path(id): Path<i64>) -> Result<Json<Value>> {
    let client_id = portal_client(&c)?;
    let (quote, attachments) = c
        .read(move |r| {
            let quote = store::visible_to_client(r, client_id, id)?;
            let quote = store::portal_view(r, &quote)?;
            let attachments: Vec<_> = store::attachments_of(r, id)?
                .into_iter()
                .filter(|a| a.is_visible_to_client)
                .collect();
            Ok((quote, attachments))
        })
        .await?;
    Ok(Json(json!({"quote": quote, "attachments": attachments})))
}

pub async fn portal_accept(c: Ctx, Path(id): Path<i64>) -> Result<Json<Value>> {
    let client_id = portal_client(&c)?;
    let quote = c
        .write(move |tx| {
            let quote = store::visible_to_client(tx, client_id, id)?;
            let quote = store::client_accept(tx, &quote)?;
            crate::email::client_accepted(tx, &quote, &quote.client_name, "Accepted")?;
            store::portal_view(tx, &quote)
        })
        .await?;
    Ok(Json(json!({
        "message": "Quote accepted successfully. We will contact you shortly.",
        "quote": quote,
    })))
}

#[derive(Debug, Default, Deserialize, TS)]
pub struct SignInput {
    pub signature_data: Option<String>,
    pub signed_by_name: Option<String>,
    pub signed_by_email: Option<String>,
}

pub async fn portal_sign(
    c: Ctx,
    Path(id): Path<i64>,
    Json(input): Json<SignInput>,
) -> Result<Json<Value>> {
    let client_id = portal_client(&c)?;
    let signature = input.signature_data.unwrap_or_default();
    if !signature.trim().starts_with("data:image/png;base64,") {
        return Err(Error::field(
            "signature_data",
            "A signature is required to accept this quote.",
        ));
    }
    let ip = c.ip.map(|ip| ip.to_string());
    let client: (String, Option<String>) = c
        .read(move |r| {
            Ok(r.query_row(
                "SELECT name, email FROM clients WHERE id = ?1",
                [client_id],
                |x| Ok((x.get(0)?, x.get(1)?)),
            )?)
        })
        .await?;
    let (client_name, client_email) = client;
    let name = input
        .signed_by_name
        .filter(|n| !n.trim().is_empty())
        .unwrap_or(client_name.clone());
    let email = input
        .signed_by_email
        .filter(|e| !e.trim().is_empty())
        .or(client_email);
    let quote = c
        .write(move |tx| {
            let quote = store::visible_to_client(tx, client_id, id)?;
            let today = tx.today()?;
            if (quote.status != rules::Status::Draft && quote.status != rules::Status::Sent)
                || rules::is_expired(quote.valid_until, today)
            {
                return Err(Error::conflict("This quote cannot be signed."));
            }
            let quote = store::apply_signature(
                tx,
                id,
                signature.trim(),
                Some(name.as_str()),
                email.as_deref(),
                ip.as_deref(),
            )?;
            crate::email::client_accepted(tx, &quote, &client_name, "Signed")?;
            store::portal_view(tx, &quote)
        })
        .await?;
    Ok(Json(json!({
        "message": "Quote signed and accepted.",
        "quote": quote,
    })))
}

#[derive(Debug, Default, Deserialize, TS)]
pub struct RejectInput {
    pub reason: Option<String>,
}

pub async fn portal_reject(
    c: Ctx,
    Path(id): Path<i64>,
    Json(input): Json<RejectInput>,
) -> Result<Json<Value>> {
    let client_id = portal_client(&c)?;
    let reason = input.reason;
    let quote = c
        .write(move |tx| {
            let quote = store::visible_to_client(tx, client_id, id)?;
            let quote = store::client_reject(tx, &quote, reason.as_deref())?;
            crate::email::client_rejected(tx, &quote, &quote.client_name, reason.as_deref())?;
            store::portal_view(tx, &quote)
        })
        .await?;
    Ok(Json(json!({
        "message": "Quote rejected. We appreciate your feedback.",
        "quote": quote,
    })))
}
