//! The doors of online payment: the old `/payment-gateways` list and create, the staff bill pay
//! page and checkout start, and the public webhooks of Stripe, PayPal and Mollie.

use std::collections::HashMap;

use serde::{Deserialize, Serialize};
use ts_rs::TS;
use twb_core::axum::body::Bytes;
use twb_core::axum::http::{HeaderMap, StatusCode, header};
use twb_core::axum::response::{Html, IntoResponse, Redirect, Response};
use twb_core::serde_json::{Map, Value, json};
use twb_core::{Ctx, Date, Dec4, Error, Json, ListQuery, Path, Query, Result};
use twb_payments::gateway::PaymentGateway;

use crate::checkout;
use crate::store;

/// The old `create_gateway` accepted input: the common fields plus the provider fields.
#[derive(Debug, Deserialize, TS)]
pub struct GatewayInput {
    pub name: String,
    pub provider: String,
    #[serde(default)]
    pub is_test_mode: bool,
    #[serde(default)]
    #[ts(optional)]
    pub api_key: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub publishable_key: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub webhook_secret: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub client_id: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub client_secret: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub webhook_id: Option<String>,
}

/// The bill as the pay page shows it (old `pay.html`: number, amount due, due date).
#[derive(Debug, Serialize, TS)]
pub struct PayInvoice {
    pub id: i64,
    pub invoice_number: String,
    pub display_number: String,
    pub total_amount: Dec4,
    pub amount_paid: Dec4,
    pub outstanding: Dec4,
    pub overpaid_amount: Dec4,
    pub currency_code: String,
    pub due_date: Date,
    pub status: String,
    pub payment_status: String,
}

/// What `GET /api/v1/invoices/{id}/pay` gives: the bill, the active gateway (none when none)
/// and a plain problem with that gateway, when it cannot safely take payments.
#[derive(Debug, Serialize, TS)]
pub struct PayInfo {
    pub invoice: PayInvoice,
    pub gateway: Option<PaymentGateway>,
    pub problem: Option<String>,
}

/// What `POST /api/v1/invoices/{id}/pay` gives: the old `start_checkout` result.
#[derive(Debug, Serialize, TS)]
pub struct StartCheckoutReply {
    pub success: bool,
    pub url: Option<String>,
    pub gateway: Option<PaymentGateway>,
    pub session_id: Option<String>,
    pub message: Option<String>,
}

fn trimmed(value: Option<String>) -> String {
    value.unwrap_or_default().trim().to_owned()
}

/// `GET /api/v1/payment-gateways` (old `GET /payment-gateways`).
pub async fn list_gateways(
    c: Ctx,
    Query(query): Query<ListQuery>,
) -> Result<Json<twb_core::Page<PaymentGateway>>> {
    let user = c.user()?;
    let page = c.read(move |r| store::gateways(r, &user, &query)).await?;
    Ok(Json(page))
}

/// `POST /api/v1/payment-gateways` (old `POST /payment-gateways/create`).
pub async fn create_gateway(
    c: Ctx,
    Json(input): Json<GatewayInput>,
) -> Result<(StatusCode, Json<Value>)> {
    let user = c.user()?;
    let name = input.name.trim().to_owned();
    if name.is_empty() {
        return Err(Error::field("name", "Enter a name for the gateway."));
    }
    let provider = input.provider.trim().to_lowercase();
    let mut config = Map::new();
    match provider.as_str() {
        "stripe" => {
            let api_key = trimmed(input.api_key);
            if api_key.is_empty() {
                return Err(Error::field("api_key", "Enter the Stripe secret key."));
            }
            config.insert("api_key".to_owned(), json!(api_key));
            config.insert(
                "publishable_key".to_owned(),
                json!(trimmed(input.publishable_key)),
            );
            config.insert(
                "webhook_secret".to_owned(),
                json!(trimmed(input.webhook_secret)),
            );
        }
        "paypal" => {
            let client_id = trimmed(input.client_id);
            let client_secret = trimmed(input.client_secret);
            if client_id.is_empty() {
                return Err(Error::field("client_id", "Enter the PayPal client ID."));
            }
            if client_secret.is_empty() {
                return Err(Error::field(
                    "client_secret",
                    "Enter the PayPal client secret.",
                ));
            }
            let webhook_id = trimmed(input.webhook_id);
            if webhook_id.is_empty() {
                return Err(Error::field(
                    "webhook_id",
                    "Enter the PayPal webhook ID. It is needed so payments are not lost.",
                ));
            }
            config.insert("client_id".to_owned(), json!(client_id));
            config.insert("client_secret".to_owned(), json!(client_secret));
            config.insert("webhook_id".to_owned(), json!(webhook_id));
            config.insert("sandbox".to_owned(), json!(input.is_test_mode));
        }
        "mollie" => {
            let api_key = trimmed(input.api_key);
            if api_key.is_empty() {
                return Err(Error::field("api_key", "Enter the Mollie API key."));
            }
            config.insert("api_key".to_owned(), json!(api_key));
        }
        _ => {
            return Err(Error::field("provider", "Choose stripe, paypal or mollie."));
        }
    }
    let config = Value::Object(config);
    let is_test_mode = input.is_test_mode;
    let provider_for_write = provider.clone();
    let gateway = c
        .write(move |tx| {
            twb_payments::gateway::create_gateway(
                tx,
                &user,
                &name,
                &provider_for_write,
                &config,
                is_test_mode,
            )
        })
        .await?;
    Ok((
        StatusCode::CREATED,
        Json(json!({
            "success": true,
            "message": "Payment gateway created successfully.",
            "gateway": gateway,
        })),
    ))
}

/// Why a gateway cannot safely take money right now, when it is one that needs a webhook to
/// book money the gateway confirms. A PayPal gateway without a webhook ID could lose a payment.
pub fn gateway_problem(r: &twb_core::Reader, gateway: &PaymentGateway) -> Result<Option<String>> {
    if !gateway.provider.trim().eq_ignore_ascii_case("paypal") {
        return Ok(None);
    }
    let config = twb_payments::gateway::gateway_config(r, gateway.id)?;
    let webhook_id = config
        .get("webhook_id")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim();
    if webhook_id.is_empty() {
        return Ok(Some(
            "The PayPal gateway has no webhook ID. Online payments are not available until one is entered."
                .to_owned(),
        ));
    }
    Ok(None)
}

/// `GET /api/v1/invoices/{id}/pay` (old `GET /invoices/<id>/pay`): the bill to pay and the
/// gateway that will take the payment.
pub async fn pay_page(c: Ctx, Path(id): Path<i64>) -> Result<Json<PayInfo>> {
    let user = c.user()?;
    let info = c
        .read(move |r| {
            let invoice = store::invoice_visible(r, &user, id)?;
            let open = twb_bills::calc::open_amount(r, &invoice)?;
            let outstanding = twb_bills::math::owed(invoice.status(), open, invoice.amount_paid);
            let overpaid = twb_bills::math::overpaid(invoice.status(), open, invoice.amount_paid);
            let gateway = checkout::get_checkout_gateway(r, None)?;
            let problem = match &gateway {
                Some(gateway) => gateway_problem(r, gateway)?,
                None => None,
            };
            Ok(PayInfo {
                invoice: PayInvoice {
                    id: invoice.id,
                    invoice_number: invoice.invoice_number.clone(),
                    display_number: invoice.display_number().to_owned(),
                    total_amount: invoice.total_amount,
                    amount_paid: invoice.amount_paid,
                    outstanding,
                    overpaid_amount: overpaid,
                    currency_code: invoice.currency_code.clone(),
                    due_date: invoice.due_date,
                    status: invoice.status.clone(),
                    payment_status: invoice.payment_status.clone(),
                },
                gateway,
                problem,
            })
        })
        .await?;
    Ok(Json(info))
}

/// `POST /api/v1/invoices/{id}/pay` (old `POST /invoices/<id>/pay`): starts the checkout at the
/// active gateway and gives the URL to send the payer to.
pub async fn pay_invoice(c: Ctx, Path(id): Path<i64>) -> Result<Json<StartCheckoutReply>> {
    let user = c.user()?;
    let base = c
        .read(move |r| {
            store::invoice_visible(r, &user, id)?;
            let gateway = checkout::get_checkout_gateway(r, None)?;
            let base: String = r.setting("app_base_url")?;
            Ok((gateway.is_some(), base))
        })
        .await?;
    let (has_gateway, base) = base;
    if !has_gateway {
        return Ok(Json(StartCheckoutReply {
            success: false,
            message: Some("No payment gateway configured".to_owned()),
            url: None,
            gateway: None,
            session_id: None,
        }));
    }
    let base = base.trim().trim_end_matches('/').to_owned();
    if base.is_empty() {
        return Err(Error::invalid(
            "Set the web address of the program in the settings first.",
        ));
    }
    let success_url = format!("{base}/payment-gateways/payment-success/{id}");
    let cancel_url = format!("{base}/invoices/{id}");
    let result = checkout::start_checkout(&c.app, id, None, &success_url, &cancel_url).await?;
    Ok(Json(StartCheckoutReply {
        success: result.success,
        url: result.url,
        gateway: result.gateway,
        session_id: result.session_id,
        message: result.message,
    }))
}

fn escape_html(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}

/// A browser form post gets a plain page, never a JSON reply; an API caller keeps the JSON error.
fn public_error(browser_form: bool, token: &str, error: Error) -> Response {
    if !browser_form {
        return error.into_response();
    }
    let link = escape_html(token);
    Html(format!(
        "<!doctype html><html lang=en><head><meta charset=utf-8>\
<meta name=viewport content=\"width=device-width,initial-scale=1\">\
<meta name=robots content=noindex><title>Payment</title></head><body><main>\
<h1>Payment</h1><p role=alert>{}</p>\
<p><a href=\"/public/bills/{link}\">Back to the invoice</a></p></main></body></html>",
        escape_html(&error.message)
    ))
    .into_response()
}

/// `POST /api/v1/public/bills/{token}/pay`: a client pays a bill through its private link without
/// an account. The token names the one bill; only its open amount is charged. A browser form post
/// is sent on to the gateway by a redirect; an API call (JSON) gets the checkout address.
pub async fn public_pay(
    c: Ctx,
    Path(token): Path<String>,
    Query(query): Query<HashMap<String, String>>,
    headers: HeaderMap,
    body: Bytes,
) -> Result<Response> {
    let accept = headers
        .get(header::ACCEPT)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_ascii_lowercase();
    let content_type = headers
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_ascii_lowercase();
    let browser_form = accept
        .split(',')
        .any(|part| part.trim().split(';').next() == Some("text/html"))
        && !content_type.contains("application/json");
    const NAME: &str = "__public_bill_pay__";
    let ip = c.ip;
    if let Err(error) = c
        .read(move |r| twb_core::auth::check_ip_limit(r, ip, NAME, 60, 60))
        .await
    {
        return Ok(public_error(browser_form, &token, error));
    }
    if let Err(error) = c
        .write(move |tx| twb_core::auth::record_ip_limit(tx, ip, NAME))
        .await
    {
        return Ok(public_error(browser_form, &token, error));
    }
    let mut provider = query
        .get("provider")
        .map(|p| p.trim().to_owned())
        .filter(|p| !p.is_empty());
    if provider.is_none() && !body.is_empty() {
        let text = String::from_utf8_lossy(&body);
        if text.trim_start().starts_with('{') {
            if let Ok(value) = twb_core::serde_json::from_str::<Value>(&text)
                && let Some(found) = value
                    .get("provider")
                    .or_else(|| value.get("gateway"))
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|p| !p.is_empty())
            {
                provider = Some(found.to_owned());
            }
        } else {
            for (key, value) in url::form_urlencoded::parse(body.as_ref()) {
                if key == "provider" && !value.trim().is_empty() {
                    provider = Some(value.trim().to_owned());
                }
            }
        }
    }
    let wanted_token = token.clone();
    let checked = c
        .read(move |r| {
            let inv = twb_bills::send::by_token(r, &wanted_token)?;
            if matches!(
                inv.status.as_str(),
                "paid" | "written_off" | "cancelled" | "draft"
            ) {
                return Err(Error::conflict("This invoice cannot be paid online."));
            }
            if matches!(inv.payment_status.as_str(), "fully_paid" | "overpaid") {
                return Err(Error::conflict("This invoice is already paid."));
            }
            let open = twb_bills::math::owed(
                inv.status(),
                twb_bills::calc::open_amount(r, &inv)?,
                inv.amount_paid,
            );
            if open <= Dec4::ZERO {
                return Err(Error::conflict("This invoice cannot be paid online."));
            }
            let base: String = r.setting("app_base_url")?;
            Ok((inv.id, base.trim().trim_end_matches('/').to_owned()))
        })
        .await;
    let (invoice_id, base) = match checked {
        Ok(found) => found,
        Err(error) => return Ok(public_error(browser_form, &token, error)),
    };
    if base.is_empty() {
        return Ok(public_error(
            browser_form,
            &token,
            Error::invalid("Set the web address of the program in the settings first."),
        ));
    }
    let success_url = format!("{base}/public/bills/{token}/return");
    let cancel_url = format!("{base}/public/bills/{token}");
    let result = match checkout::start_checkout(
        &c.app,
        invoice_id,
        provider.as_deref(),
        &success_url,
        &cancel_url,
    )
    .await
    {
        Ok(result) => result,
        Err(error) => return Ok(public_error(browser_form, &token, error)),
    };
    if browser_form {
        if result.success
            && let Some(url) = result.url.as_deref()
        {
            return Ok(Redirect::to(url).into_response());
        }
        let message = result
            .message
            .unwrap_or_else(|| "The payment could not be started. Please try again.".to_owned());
        return Ok(Html(format!(
            "<!doctype html><html lang=en><head><meta charset=utf-8>\
<meta name=viewport content=\"width=device-width,initial-scale=1\">\
<meta name=robots content=noindex><title>Payment</title></head><body><main>\
<h1>Payment</h1><p role=alert>{}</p>\
<p><a href=\"/public/bills/{}\">Back to the invoice</a></p></main></body></html>",
            escape_html(&message),
            escape_html(&token)
        ))
        .into_response());
    }
    Ok(Json(StartCheckoutReply {
        success: result.success,
        url: result.url,
        gateway: result.gateway,
        session_id: result.session_id,
        message: result.message,
    })
    .into_response())
}

/// `GET /public/bills/{token}/return`: the payer comes back from the gateway. For PayPal the
/// order the gateway names is captured, only after the bill number in the order matches the bill
/// of the private link. Stripe confirms by its signed webhook; nothing is booked here for it.
pub async fn public_return(
    c: Ctx,
    Path(token): Path<String>,
    Query(query): Query<HashMap<String, String>>,
) -> Result<Response> {
    let wanted = token.clone();
    let invoice_id = c
        .read(move |r| twb_bills::send::by_token(r, &wanted).map(|inv| inv.id))
        .await?;
    let order_id = query
        .get("token")
        .map(|t| t.trim().to_owned())
        .filter(|t| !t.is_empty());
    let mut outcome: Option<checkout::WebhookOutcome> = None;
    if let Some(order_id) = order_id {
        let paypal = c
            .read(|r| twb_payments::gateway::active_gateway_with_config(r, "paypal"))
            .await?;
        if let Some((gateway, config)) = paypal {
            outcome = Some(
                checkout::capture_paypal_return(&c.app, &gateway, &config, &order_id, invoice_id)
                    .await?,
            );
        }
    }
    // The notice follows a payment of this checkout that is booked, not the address and not an
    // older payment of the bill: a Stripe return waits for its signed webhook, and an explicitly
    // failed return never claims payment was received.
    let confirmed = outcome.as_ref().is_some_and(|o| o.success);
    let waiting = outcome.as_ref().is_none_or(|o| o.waiting);
    let showing = if confirmed {
        true
    } else if !waiting {
        false
    } else {
        c.read(move |r| {
            let invoice = twb_bills::store::get(r, invoice_id)?;
            twb_bills::view::checkout_payment_booked(r, &invoice)
        })
        .await?
    };
    let target = if showing {
        format!("/public/bills/{token}?paid=1")
    } else if waiting {
        format!("/public/bills/{token}?paid=waiting")
    } else {
        format!("/public/bills/{token}?paid=failed")
    };
    Ok(Redirect::to(&target).into_response())
}

/// `POST /api/v1/payment-gateways/stripe/webhook` (old `POST /payment-gateways/stripe/webhook`).
pub async fn stripe_webhook(
    c: Ctx,
    headers: HeaderMap,
    body: Bytes,
) -> Result<(StatusCode, Json<Value>)> {
    webhook(c, "stripe", headers, body).await
}

/// `POST /api/v1/payment-gateways/paypal/webhook` (old `POST /payment-gateways/paypal/webhook`).
pub async fn paypal_webhook(
    c: Ctx,
    headers: HeaderMap,
    body: Bytes,
) -> Result<(StatusCode, Json<Value>)> {
    webhook(c, "paypal", headers, body).await
}

/// `POST /api/v1/payment-gateways/mollie/webhook` (old `POST /payment-gateways/mollie/webhook`).
pub async fn mollie_webhook(
    c: Ctx,
    headers: HeaderMap,
    body: Bytes,
) -> Result<(StatusCode, Json<Value>)> {
    webhook(c, "mollie", headers, body).await
}

async fn webhook(
    c: Ctx,
    provider: &'static str,
    headers: HeaderMap,
    body: Bytes,
) -> Result<(StatusCode, Json<Value>)> {
    let found = c
        .read(move |r| twb_payments::gateway::active_gateway_with_config(r, provider))
        .await?;
    let Some((gateway, config)) = found else {
        return Ok((
            StatusCode::NOT_FOUND,
            Json(json!({"error": "Gateway not found"})),
        ));
    };
    let now = c.read(|r| Ok(r.now().unix())).await?;
    let outcome =
        checkout::complete_webhook(&c.app, &gateway, &config, &body, &headers, now).await?;
    let status = StatusCode::from_u16(outcome.status).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
    if !outcome.success {
        return Ok((
            status,
            Json(json!({
                "error": outcome.message.unwrap_or_else(|| "Webhook failed".to_owned())
            })),
        ));
    }
    Ok((status, Json(json!({"status": "success"}))))
}
