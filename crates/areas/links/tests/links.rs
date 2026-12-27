//! Tests of the links area through the real doors, with a stand-in server for every outside service.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use base64::Engine;
use hmac::{Hmac, Mac};
use rsa::pkcs8::DecodePrivateKey;
use rsa::traits::PublicKeyParts;
use rsa::{PrivateKey, sha2::Sha256 as RsaSha256};
use sha2::Sha256;
use twb_core::axum::Router;
use twb_core::axum::body::Body;
use twb_core::axum::extract::{Request, State};
use twb_core::axum::http::StatusCode;
use twb_core::axum::response::Response;
use twb_core::serde_json::{Value, json};
use twb_core::testing::TestApp;

const INTEGRATIONS: &str = "/api/v1/integrations";

async fn app() -> TestApp {
    TestApp::new(vec![
        twb_settings::area(),
        twb_clients::area(),
        twb_projects::area(),
        twb_tasks::area(),
        twb_time::area(),
        twb_links::area(),
    ])
    .await
}

async fn set_setting(app: &TestApp, key: &str, value: &str) {
    let key = key.to_owned();
    let value = value.to_owned();
    app.write(move |tx| tx.set_setting(&key, &value)).await;
}

// ---------------------------------------------------------------------------- stand-in server

#[derive(Debug, Clone)]
struct Call {
    method: String,
    path: String,
    query: String,
    auth: Option<String>,
    realm_header: Option<String>,
    xero_tenant: Option<String>,
    gusto_version: Option<String>,
    body: String,
}

impl Call {
    fn form(&self) -> HashMap<String, String> {
        url::form_urlencoded::parse(self.body.as_bytes())
            .into_owned()
            .collect()
    }
    fn json(&self) -> Value {
        serde_json::from_str(&self.body).unwrap_or(Value::Null)
    }
}

#[derive(Default)]
struct Mock {
    calls: Vec<Call>,
    fail_quickbooks_invoice: bool,
    fail_gusto: bool,
    fail_adp: bool,
    slack_post_fails: bool,
    aw_events_empty: bool,
    rate_once: bool,
    teams_jwk: Option<Value>,
    teams_jwk2: Option<Value>,
    teams_keys_calls: u32,
    teams_keys_fail: bool,
    teams_second_key: bool,
    slow_ms: u64,
    cut_off: bool,
    down: bool,
}

impl Mock {
    fn count(&self, method: &str, path_part: &str) -> usize {
        self.calls
            .iter()
            .filter(|c| c.method == method && c.path.contains(path_part))
            .count()
    }
    fn last(&self, method: &str, path_part: &str) -> Option<Call> {
        self.calls
            .iter()
            .rev()
            .find(|c| c.method == method && c.path.contains(path_part))
            .cloned()
    }
}

fn header_of(request: &Request, name: &str) -> Option<String> {
    request
        .headers()
        .get(name)
        .and_then(|v| v.to_str().ok())
        .map(str::to_owned)
}

async fn stand_in(app: &TestApp, mock: Arc<Mutex<Mock>>) {
    let router = Router::new().fallback(handler).with_state(mock);
    let _ = app.stand_in(router).await;
}

async fn handler(State(state): State<Arc<Mutex<Mock>>>, request: Request) -> Response {
    let method = request.method().as_str().to_owned();
    let path = request.uri().path().to_owned();
    let query = request.uri().query().unwrap_or("").to_owned();
    let auth = header_of(&request, "authorization");
    let realm_header = header_of(&request, "realmid");
    let xero_tenant = header_of(&request, "xero-tenant-id");
    let gusto_version = header_of(&request, "x-gusto-api-version");
    let (_parts, body) = request.into_parts();
    let bytes = twb_core::axum::body::to_bytes(body, usize::MAX)
        .await
        .unwrap_or_default();
    let call = Call {
        method,
        path,
        query,
        auth,
        realm_header,
        xero_tenant,
        gusto_version,
        body: String::from_utf8_lossy(&bytes).into_owned(),
    };
    let (slow_ms, down, cut_off) = {
        let m = state.lock().expect("mock");
        (m.slow_ms, m.down, m.cut_off)
    };
    if slow_ms > 0 {
        tokio::time::sleep(std::time::Duration::from_millis(slow_ms)).await;
    }
    let mut m = state.lock().expect("mock");
    m.calls.push(call.clone());
    if down {
        return json_reply(503, json!({"error": "service is down"}));
    }
    if cut_off {
        return Response::builder()
            .status(StatusCode::OK)
            .header("content-type", "application/json")
            .body(Body::from("{\"Invoice\":"))
            .expect("response");
    }
    dispatch(&mut m, &call)
}

fn json_reply(status: u16, value: Value) -> Response {
    Response::builder()
        .status(StatusCode::from_u16(status).expect("status"))
        .header("content-type", "application/json")
        .body(Body::from(value.to_string()))
        .expect("response")
}

fn token_reply(call: &Call) -> Response {
    let form = call.form();
    let refresh = form.get("grant_type").map(String::as_str) == Some("refresh_token");
    let access = if refresh {
        "refreshed-access"
    } else {
        "test-access"
    };
    let mut value = json!({
        "access_token": access,
        "refresh_token": if refresh { "new-refresh" } else { "test-refresh" },
        "expires_in": 3600,
        "token_type": "Bearer",
        "scope": "read write",
        "realmId": "REALM1",
        "ok": true,
        "team": {"id": "TEAM1", "name": "Test Team"},
        "authed_user": {"id": "U1"},
        "company_uuid": "COMP1",
        "uuid": "GUSTO-BATCH-1",
    });
    if call.path.contains("oauth.v2.access") && refresh {
        value["access_token"] = json!("refreshed-slack");
    }
    json_reply(200, value)
}

fn query_map(text: &str) -> HashMap<String, String> {
    url::form_urlencoded::parse(text.as_bytes())
        .into_owned()
        .collect()
}

fn created_invoices(mock: &Arc<Mutex<Mock>>) -> usize {
    mock.lock()
        .expect("mock")
        .calls
        .iter()
        .filter(|c| {
            c.method == "POST"
                && c.path.contains("/v3/company/REALM1/invoice")
                && c.json().get("CustomerRef").is_some()
        })
        .count()
}

// ---------------------------------------------------------------------------- strict stand-in checks

#[derive(Clone, Copy)]
enum Ty {
    Str,
    Num,
    Int,
    Bool,
    Arr,
    Obj,
}

fn ty_name(t: Ty) -> &'static str {
    match t {
        Ty::Str => "text",
        Ty::Num => "number",
        Ty::Int => "whole number",
        Ty::Bool => "true or false",
        Ty::Arr => "array",
        Ty::Obj => "object",
    }
}

fn type_ok(v: &Value, t: Ty) -> bool {
    match t {
        Ty::Str => v.is_string(),
        Ty::Num => v.is_number(),
        Ty::Int => v.as_i64().is_some(),
        Ty::Bool => v.is_boolean(),
        Ty::Arr => v.is_array(),
        Ty::Obj => v.is_object(),
    }
}

fn check_obj(
    value: &Value,
    name: &str,
    required: &[&str],
    allowed: &[(&str, Ty)],
) -> Result<(), String> {
    let Some(obj) = value.as_object() else {
        return Err(format!("{name} must be an object"));
    };
    for key in required {
        if !obj.contains_key(*key) {
            return Err(format!("missing field {key} in {name}"));
        }
    }
    for (key, v) in obj {
        let Some((_, t)) = allowed.iter().find(|(a, _)| *a == key.as_str()) else {
            return Err(format!("unknown field {key} in {name}"));
        };
        if v.is_null() {
            if required.contains(&key.as_str()) {
                return Err(format!("field {key} in {name} must be {}", ty_name(*t)));
            }
            continue;
        }
        if !type_ok(v, *t) {
            return Err(format!("field {key} in {name} must be {}", ty_name(*t)));
        }
    }
    Ok(())
}

fn as_obj<'a>(v: &'a Value, name: &str) -> Result<&'a serde_json::Map<String, Value>, String> {
    v.as_object()
        .ok_or_else(|| format!("{name} must be an object"))
}

fn as_items<'a>(v: &'a Value, name: &str) -> Result<&'a Vec<Value>, String> {
    v.as_array()
        .ok_or_else(|| format!("{name} must be an array"))
}

fn check_query_allowed(
    c: &Call,
    allowed: &[&str],
    required: &[&str],
) -> Result<HashMap<String, String>, String> {
    let params = query_map(&c.query);
    for key in params.keys() {
        if !allowed.contains(&key.as_str()) {
            return Err(format!("unknown query field {key} for {}", c.path));
        }
    }
    for key in required {
        if !params.contains_key(*key) {
            return Err(format!("missing query field {key} for {}", c.path));
        }
    }
    Ok(params)
}

fn query_int(
    params: &HashMap<String, String>,
    key: &str,
    min: i64,
    max: i64,
) -> Result<(), String> {
    let Some(raw) = params.get(key) else {
        return Ok(());
    };
    let n: i64 = raw
        .parse()
        .map_err(|_| format!("query field {key} must be a whole number"))?;
    if n < min || n > max {
        return Err(format!("query field {key} must be between {min} and {max}"));
    }
    Ok(())
}

fn body_json(c: &Call) -> Result<Value, String> {
    if c.body.trim().is_empty() {
        return Err(format!("{} needs a JSON body", c.path));
    }
    serde_json::from_str(&c.body).map_err(|_| format!("{} body is not JSON", c.path))
}

fn auth_bearer(c: &Call) -> Result<(), String> {
    match c.auth.as_deref() {
        Some(a) if a.starts_with("Bearer ") && a.len() > 7 => Ok(()),
        Some(_) => Err("Authorization must be a Bearer token".to_owned()),
        None => Err("missing Authorization header".to_owned()),
    }
}

fn auth_token_or_bearer(c: &Call) -> Result<(), String> {
    match c.auth.as_deref() {
        Some(a)
            if (a.starts_with("token ") && a.len() > 6)
                || (a.starts_with("Bearer ") && a.len() > 7) =>
        {
            Ok(())
        }
        Some(_) => Err("Authorization must be a token or Bearer header".to_owned()),
        None => Err("missing Authorization header".to_owned()),
    }
}

fn auth_basic(c: &Call) -> Result<(), String> {
    match c.auth.as_deref() {
        Some(a) if a.starts_with("Basic ") && a.len() > 6 => Ok(()),
        _ => Err("missing Basic Authorization header".to_owned()),
    }
}

fn validate_form(c: &Call, allowed: &[&str]) -> Result<HashMap<String, String>, String> {
    let form = c.form();
    for key in form.keys() {
        if !allowed.contains(&key.as_str()) {
            return Err(format!("unknown form field {key}"));
        }
    }
    if !form.contains_key("grant_type")
        && !form.contains_key("code")
        && !form.contains_key("refresh_token")
    {
        return Err("the token request needs grant_type, code or refresh_token".to_owned());
    }
    Ok(form)
}

fn validate(c: &Call) -> Result<(), String> {
    let (method, path) = (c.method.as_str(), c.path.as_str());
    if method == "POST"
        && (path.ends_with("/oauth2/v1/tokens/bearer")
            || path.ends_with("/connect/token")
            || path == "/oauth/token"
            || path == "/token"
            || path.ends_with("/oauth2/v2.0/token")
            || path.ends_with("/auth/oauth/v2/token")
            || path == "/api/oauth.v2.access"
            || path == "/login/oauth/access_token"
            || path == "/api/1.0/oauth_token"
            || path == "/plugins/servlet/oauth/token"
            || path.ends_with("/oauth/v2/token"))
    {
        let (allowed, basic, secret_body) =
            if path.ends_with("/oauth2/v1/tokens/bearer") || path.ends_with("/connect/token") {
                (
                    &["grant_type", "code", "redirect_uri", "refresh_token"][..],
                    true,
                    false,
                )
            } else if path == "/api/oauth.v2.access" || path == "/login/oauth/access_token" {
                (
                    &[
                        "grant_type",
                        "code",
                        "redirect_uri",
                        "refresh_token",
                        "client_id",
                        "client_secret",
                    ][..],
                    false,
                    false,
                )
            } else {
                (
                    &[
                        "grant_type",
                        "code",
                        "redirect_uri",
                        "refresh_token",
                        "client_id",
                        "client_secret",
                        "scope",
                        "code_verifier",
                    ][..],
                    false,
                    true,
                )
            };
        let form = validate_form(c, allowed)?;
        if basic {
            auth_basic(c)?;
        }
        let grant = form.get("grant_type").map(String::as_str).unwrap_or("");
        if grant == "authorization_code" || grant.is_empty() {
            if !form.contains_key("code") {
                return Err("token exchange needs code".to_owned());
            }
            if !form.contains_key("redirect_uri") {
                return Err("token exchange needs redirect_uri".to_owned());
            }
        }
        if grant == "refresh_token" && !form.contains_key("refresh_token") {
            return Err("refresh needs refresh_token".to_owned());
        }
        if secret_body && !form.contains_key("client_id") {
            return Err("token exchange needs client_id".to_owned());
        }
        return Ok(());
    }
    // Bot Framework keys
    if path == "/v1/.well-known/openidconfiguration" || path == "/v1/.well-known/keys" {
        return if method == "GET" {
            Ok(())
        } else {
            Err("Bot Framework key documents are GET".to_owned())
        };
    }
    if path.starts_with("/zapier-hook") {
        let value = body_json(c)?;
        let obj = as_obj(&value, "Zapier payload")?;
        if !obj
            .get("id")
            .and_then(Value::as_i64)
            .is_some_and(|id| id > 0)
        {
            return Err("Zapier payload needs a numeric id".to_owned());
        }
        return Ok(());
    }
    // QuickBooks
    if path.starts_with("/v3/company/") {
        auth_bearer(c)?;
        let realm = path.split('/').nth(3).unwrap_or("");
        if c.realm_header.as_deref() != Some(realm) {
            return Err("QuickBooks calls need the realmId header of the company".to_owned());
        }
        if path.contains("/companyinfo/") {
            return if method == "GET" {
                Ok(())
            } else {
                Err("companyinfo is GET".to_owned())
            };
        }
        if path.ends_with("/query") {
            if method != "GET" {
                return Err("QuickBooks query is GET".to_owned());
            }
            let params = check_query_allowed(c, &["query", "minorversion"], &["query"])?;
            if params.get("query").is_none_or(|q| q.trim().is_empty()) {
                return Err("query needs a query".to_owned());
            }
            return Ok(());
        }
        if path.ends_with("/invoice") && method == "POST" {
            let v = body_json(c)?;
            let obj = as_obj(&v, "QuickBooks invoice")?;
            if obj.contains_key("Id") {
                return check_obj(
                    &v,
                    "QuickBooks invoice update",
                    &["Id", "SyncToken", "sparse", "DueDate"],
                    &[
                        ("Id", Ty::Str),
                        ("SyncToken", Ty::Str),
                        ("sparse", Ty::Bool),
                        ("DueDate", Ty::Str),
                        ("CustomerMemo", Ty::Obj),
                    ],
                );
            }
            check_obj(
                &v,
                "QuickBooks invoice",
                &["CustomerRef", "Line", "TxnDate", "DueDate"],
                &[
                    ("CustomerRef", Ty::Obj),
                    ("Line", Ty::Arr),
                    ("TxnDate", Ty::Str),
                    ("DueDate", Ty::Str),
                    ("CustomerMemo", Ty::Obj),
                ],
            )?;
            let cust = as_obj(&obj["CustomerRef"], "CustomerRef")?;
            check_obj(
                &obj["CustomerRef"],
                "CustomerRef",
                &["value"],
                &[("value", Ty::Str)],
            )?;
            if cust
                .get("value")
                .and_then(Value::as_str)
                .is_none_or(str::is_empty)
            {
                return Err("CustomerRef.value must not be empty".to_owned());
            }
            for line in as_items(&obj["Line"], "Line")? {
                check_obj(
                    line,
                    "Line",
                    &["Amount", "DetailType", "SalesItemLineDetail"],
                    &[
                        ("Amount", Ty::Num),
                        ("DetailType", Ty::Str),
                        ("SalesItemLineDetail", Ty::Obj),
                    ],
                )?;
                let detail = as_obj(&line["SalesItemLineDetail"], "SalesItemLineDetail")?;
                check_obj(
                    &line["SalesItemLineDetail"],
                    "SalesItemLineDetail",
                    &["Qty", "UnitPrice", "ItemRef"],
                    &[
                        ("Qty", Ty::Num),
                        ("UnitPrice", Ty::Num),
                        ("ItemRef", Ty::Obj),
                    ],
                )?;
                check_obj(
                    &detail["ItemRef"],
                    "ItemRef",
                    &[],
                    &[("value", Ty::Str), ("name", Ty::Str)],
                )?;
            }
            if let Some(memo) = obj.get("CustomerMemo") {
                check_obj(memo, "CustomerMemo", &["value"], &[("value", Ty::Str)])?;
            }
            return Ok(());
        }
        if path.ends_with("/purchase") && method == "POST" {
            let v = body_json(c)?;
            let obj = as_obj(&v, "QuickBooks purchase")?;
            check_obj(
                &v,
                "QuickBooks purchase",
                &["PaymentType", "AccountRef", "Line", "TxnDate"],
                &[
                    ("PaymentType", Ty::Str),
                    ("AccountRef", Ty::Obj),
                    ("Line", Ty::Arr),
                    ("TxnDate", Ty::Str),
                    ("EntityRef", Ty::Obj),
                ],
            )?;
            check_obj(
                &obj["AccountRef"],
                "AccountRef",
                &["value"],
                &[("value", Ty::Str)],
            )?;
            if let Some(entity) = obj.get("EntityRef") {
                check_obj(entity, "EntityRef", &["name"], &[("name", Ty::Str)])?;
            }
            for line in as_items(&obj["Line"], "Line")? {
                check_obj(
                    line,
                    "Line",
                    &["Amount", "DetailType", "AccountBasedExpenseLineDetail"],
                    &[
                        ("Amount", Ty::Num),
                        ("DetailType", Ty::Str),
                        ("AccountBasedExpenseLineDetail", Ty::Obj),
                        ("Description", Ty::Str),
                    ],
                )?;
                let detail = as_obj(
                    &line["AccountBasedExpenseLineDetail"],
                    "AccountBasedExpenseLineDetail",
                )?;
                check_obj(
                    &line["AccountBasedExpenseLineDetail"],
                    "AccountBasedExpenseLineDetail",
                    &["AccountRef"],
                    &[("AccountRef", Ty::Obj)],
                )?;
                check_obj(
                    &detail["AccountRef"],
                    "AccountRef",
                    &["value"],
                    &[("value", Ty::Str)],
                )?;
            }
            return Ok(());
        }
        if path.ends_with("/payment") && method == "POST" {
            let v = body_json(c)?;
            let obj = as_obj(&v, "QuickBooks payment")?;
            check_obj(
                &v,
                "QuickBooks payment",
                &["CustomerRef", "TotalAmt", "Line"],
                &[
                    ("CustomerRef", Ty::Obj),
                    ("TotalAmt", Ty::Num),
                    ("Line", Ty::Arr),
                ],
            )?;
            check_obj(
                &obj["CustomerRef"],
                "CustomerRef",
                &["value"],
                &[("value", Ty::Str)],
            )?;
            for line in as_items(&obj["Line"], "Line")? {
                check_obj(
                    line,
                    "Line",
                    &["Amount", "LinkedTxn"],
                    &[("Amount", Ty::Num), ("LinkedTxn", Ty::Arr)],
                )?;
                for txn in as_items(&line["LinkedTxn"], "LinkedTxn")? {
                    check_obj(
                        txn,
                        "LinkedTxn",
                        &["TxnId", "TxnType"],
                        &[("TxnId", Ty::Str), ("TxnType", Ty::Str)],
                    )?;
                }
            }
            return Ok(());
        }
        if path.ends_with("/timeactivity") && method == "POST" {
            let v = body_json(c)?;
            let obj = as_obj(&v, "QuickBooks timeactivity")?;
            check_obj(
                &v,
                "QuickBooks timeactivity",
                &["NameOf", "EmployeeRef", "TxnDate", "Hours", "Minutes"],
                &[
                    ("NameOf", Ty::Str),
                    ("EmployeeRef", Ty::Obj),
                    ("TxnDate", Ty::Str),
                    ("Hours", Ty::Int),
                    ("Minutes", Ty::Int),
                    ("Description", Ty::Str),
                    ("ItemRef", Ty::Obj),
                ],
            )?;
            check_obj(
                &obj["EmployeeRef"],
                "EmployeeRef",
                &["value"],
                &[("value", Ty::Str)],
            )?;
            if let Some(item) = obj.get("ItemRef") {
                check_obj(item, "ItemRef", &["value"], &[("value", Ty::Str)])?;
            }
            return Ok(());
        }
        return Err(format!("wrong method {method} for {path}"));
    }
    // Xero
    if path.starts_with("/api.xro/2.0/") || path.starts_with("/projects.xro/2.0/") {
        auth_bearer(c)?;
        if c.xero_tenant.as_deref().is_none_or(|t| t.trim().is_empty()) {
            return Err("Xero calls need Xero-tenant-id".to_owned());
        }
        if path == "/api.xro/2.0/Organisation" || path == "/api.xro/2.0/Users" {
            return if method == "GET" {
                Ok(())
            } else {
                Err("Xero list is GET".to_owned())
            };
        }
        if path == "/api.xro/2.0/Invoices" && method == "POST" {
            let v = body_json(c)?;
            let obj = as_obj(&v, "Xero invoices")?;
            check_obj(&v, "Xero invoices", &["Invoices"], &[("Invoices", Ty::Arr)])?;
            let list = as_items(&obj["Invoices"], "Invoices")?;
            if list.is_empty() {
                return Err("Invoices must not be empty".to_owned());
            }
            for inv in list {
                check_obj(
                    inv,
                    "Invoice",
                    &["Type", "Contact", "LineItems"],
                    &[
                        ("Type", Ty::Str),
                        ("Date", Ty::Str),
                        ("DueDate", Ty::Str),
                        ("Contact", Ty::Obj),
                        ("LineItems", Ty::Arr),
                    ],
                )?;
                if inv["Type"].as_str() != Some("ACCREC") {
                    return Err("Invoice Type must be ACCREC".to_owned());
                }
                let contact = as_obj(&inv["Contact"], "Contact")?;
                check_obj(
                    &inv["Contact"],
                    "Contact",
                    &[],
                    &[("ContactID", Ty::Str), ("Name", Ty::Str)],
                )?;
                if !contact.contains_key("ContactID") && !contact.contains_key("Name") {
                    return Err("Contact needs ContactID or Name".to_owned());
                }
                for line in as_items(&inv["LineItems"], "LineItems")? {
                    check_obj(
                        line,
                        "LineItem",
                        &["Description", "Quantity", "UnitAmount"],
                        &[
                            ("Description", Ty::Str),
                            ("Quantity", Ty::Num),
                            ("UnitAmount", Ty::Num),
                            ("LineAmount", Ty::Num),
                            ("ItemCode", Ty::Str),
                            ("AccountCode", Ty::Str),
                        ],
                    )?;
                }
            }
            return Ok(());
        }
        if path == "/api.xro/2.0/Receipts" && method == "PUT" {
            let v = body_json(c)?;
            let obj = as_obj(&v, "Xero receipts")?;
            check_obj(&v, "Xero receipts", &["Receipts"], &[("Receipts", Ty::Arr)])?;
            for receipt in as_items(&obj["Receipts"], "Receipts")? {
                check_obj(
                    receipt,
                    "Receipt",
                    &["Date", "Contact", "LineItems", "User"],
                    &[
                        ("Date", Ty::Str),
                        ("Contact", Ty::Obj),
                        ("LineItems", Ty::Arr),
                        ("User", Ty::Obj),
                    ],
                )?;
                check_obj(
                    &receipt["Contact"],
                    "Contact",
                    &[],
                    &[("ContactID", Ty::Str), ("Name", Ty::Str)],
                )?;
                check_obj(
                    &receipt["User"],
                    "User",
                    &["UserID"],
                    &[("UserID", Ty::Str)],
                )?;
                for line in as_items(&receipt["LineItems"], "LineItems")? {
                    check_obj(
                        line,
                        "Receipt LineItem",
                        &["Description", "Quantity", "UnitAmount", "AccountCode"],
                        &[
                            ("Description", Ty::Str),
                            ("Quantity", Ty::Num),
                            ("UnitAmount", Ty::Num),
                            ("LineAmount", Ty::Num),
                            ("AccountCode", Ty::Str),
                        ],
                    )?;
                }
            }
            return Ok(());
        }
        if path == "/api.xro/2.0/ExpenseClaims" {
            if method != "PUT" {
                return Err("Xero creates expense claims with PUT /ExpenseClaims".to_owned());
            }
            let v = body_json(c)?;
            let obj = as_obj(&v, "Xero expense claims")?;
            check_obj(
                &v,
                "Xero expense claims",
                &["ExpenseClaims"],
                &[("ExpenseClaims", Ty::Arr)],
            )?;
            for claim in as_items(&obj["ExpenseClaims"], "ExpenseClaims")? {
                check_obj(
                    claim,
                    "ExpenseClaim",
                    &["Status", "User", "Receipts"],
                    &[
                        ("Status", Ty::Str),
                        ("User", Ty::Obj),
                        ("Receipts", Ty::Arr),
                    ],
                )?;
                check_obj(&claim["User"], "User", &["UserID"], &[("UserID", Ty::Str)])?;
                for receipt in as_items(&claim["Receipts"], "Receipts")? {
                    check_obj(
                        receipt,
                        "Receipt reference",
                        &["ReceiptID"],
                        &[("ReceiptID", Ty::Str)],
                    )?;
                }
            }
            return Ok(());
        }
        if path.starts_with("/projects.xro/2.0/Projects/") && path.ends_with("/Time") {
            if method != "POST" {
                return Err("Xero project time is POST".to_owned());
            }
            let v = body_json(c)?;
            let obj = as_obj(&v, "Xero time entry")?;
            check_obj(
                &v,
                "Xero time entry",
                &["userId", "dateUtc", "duration"],
                &[
                    ("userId", Ty::Str),
                    ("taskId", Ty::Str),
                    ("dateUtc", Ty::Str),
                    ("duration", Ty::Int),
                    ("description", Ty::Str),
                ],
            )?;
            if obj["userId"].as_str().is_none_or(str::is_empty) {
                return Err("Xero time entry needs userId".to_owned());
            }
            return Ok(());
        }
        return Err(format!("wrong Xero call {method} {path}"));
    }
    // Sage
    if path.starts_with("/v3.1/") {
        auth_bearer(c)?;
        if path == "/v3.1/businesses" {
            return if method == "GET" {
                Ok(())
            } else {
                Err("businesses is GET".to_owned())
            };
        }
        if path == "/v3.1/ledger_accounts" && method == "GET" {
            let params = check_query_allowed(
                c,
                &[
                    "visible_in",
                    "items_per_page",
                    "page",
                    "updated_or_created_since",
                    "not_visible_in",
                ],
                &[],
            )?;
            query_int(&params, "items_per_page", 25, 500)?;
            query_int(&params, "page", 1, 1_000_000)?;
            if let Some(visible) = params.get("visible_in")
                && ![
                    "banking",
                    "sales",
                    "expenses",
                    "other_payments",
                    "other_receipts",
                    "journals",
                    "reporting",
                ]
                .contains(&visible.as_str())
            {
                return Err("ledger_accounts visible_in is not a Sage area".to_owned());
            }
            return Ok(());
        }
        if path == "/v3.1/contacts" {
            if method == "GET" {
                let params = check_query_allowed(
                    c,
                    &[
                        "search",
                        "contact_type_id",
                        "items_per_page",
                        "page",
                        "email",
                        "filter_inactive_contacts",
                    ],
                    &[],
                )?;
                query_int(&params, "items_per_page", 25, 500)?;
                return Ok(());
            }
            if method == "POST" {
                let v = body_json(c)?;
                let obj = as_obj(&v, "Sage contact")?;
                check_obj(&v, "Sage contact", &["contact"], &[("contact", Ty::Obj)])?;
                check_obj(
                    &obj["contact"],
                    "contact",
                    &["name", "contact_type_ids"],
                    &[
                        ("name", Ty::Str),
                        ("contact_type_ids", Ty::Arr),
                        ("reference", Ty::Str),
                        ("notes", Ty::Str),
                        ("email", Ty::Str),
                        ("locale", Ty::Str),
                    ],
                )?;
                let types = as_items(&obj["contact"]["contact_type_ids"], "contact_type_ids")?;
                if types.is_empty() || !types.iter().all(|x| x.is_string()) {
                    return Err("contact_type_ids must be a list of text".to_owned());
                }
                return Ok(());
            }
            return Err("contacts is GET or POST".to_owned());
        }
        if path == "/v3.1/sales_invoices" && method == "POST" {
            let v = body_json(c)?;
            let obj = as_obj(&v, "Sage sales invoice")?;
            check_obj(
                &v,
                "Sage sales invoice",
                &["sales_invoice"],
                &[("sales_invoice", Ty::Obj)],
            )?;
            let inv = &obj["sales_invoice"];
            check_obj(
                inv,
                "sales_invoice",
                &["contact_id", "date", "invoice_lines"],
                &[
                    ("contact_id", Ty::Str),
                    ("date", Ty::Str),
                    ("due_date", Ty::Str),
                    ("reference", Ty::Str),
                    ("notes", Ty::Str),
                    ("invoice_lines", Ty::Arr),
                    ("contact_name", Ty::Str),
                ],
            )?;
            let lines = as_items(&inv["invoice_lines"], "invoice_lines")?;
            if lines.is_empty() {
                return Err("sales_invoice invoice_lines must not be empty".to_owned());
            }
            for line in lines {
                check_obj(
                    line,
                    "invoice_line",
                    &["description", "ledger_account_id", "unit_price"],
                    &[
                        ("description", Ty::Str),
                        ("ledger_account_id", Ty::Str),
                        ("unit_price", Ty::Num),
                        ("quantity", Ty::Num),
                        ("tax_rate_id", Ty::Str),
                        ("tax_amount", Ty::Num),
                    ],
                )?;
            }
            return Ok(());
        }
        return Err(format!("wrong Sage call {method} {path}"));
    }
    // Gusto
    if path.starts_with("/v1/companies/") {
        auth_bearer(c)?;
        if c.gusto_version
            .as_deref()
            .is_none_or(|v| v.trim().is_empty())
        {
            return Err("Gusto calls need X-Gusto-API-Version".to_owned());
        }
        if method == "GET" && path.split('/').count() == 4 {
            return Ok(());
        }
        if method == "POST" && path.ends_with("/payrolls") {
            let v = body_json(c)?;
            let obj = as_obj(&v, "Gusto payroll")?;
            check_obj(
                &v,
                "Gusto payroll",
                &["off_cycle", "off_cycle_reason", "start_date", "end_date"],
                &[
                    ("off_cycle", Ty::Bool),
                    ("off_cycle_reason", Ty::Str),
                    ("start_date", Ty::Str),
                    ("end_date", Ty::Str),
                    ("pay_schedule_uuid", Ty::Str),
                    ("employee_uuids", Ty::Arr),
                    ("check_date", Ty::Str),
                    ("withholding_pay_period", Ty::Str),
                    ("skip_regular_deductions", Ty::Bool),
                    ("fixed_withholding_rate", Ty::Bool),
                    ("is_check_only_payroll", Ty::Bool),
                ],
            )?;
            if obj["off_cycle"].as_bool() != Some(true) {
                return Err("off_cycle must be true".to_owned());
            }
            let reasons = [
                "Bonus",
                "Correction",
                "Dismissed employee",
                "Transition from old pay schedule",
                "Adhoc",
            ];
            if !obj["off_cycle_reason"]
                .as_str()
                .is_some_and(|r| reasons.contains(&r))
            {
                return Err("off_cycle_reason is not a Gusto reason".to_owned());
            }
            for id in as_items(&obj["employee_uuids"], "employee_uuids")? {
                if !id.is_string() {
                    return Err("employee_uuids must be text".to_owned());
                }
            }
            return Ok(());
        }
        if method == "PUT" && path.contains("/payrolls/") {
            let v = body_json(c)?;
            let obj = as_obj(&v, "Gusto payroll update")?;
            check_obj(
                &v,
                "Gusto payroll update",
                &["employee_compensations"],
                &[("employee_compensations", Ty::Arr)],
            )?;
            for comp in as_items(&obj["employee_compensations"], "employee_compensations")? {
                check_obj(
                    comp,
                    "employee_compensation",
                    &["employee_uuid", "job_uuid", "hourly_compensations"],
                    &[
                        ("version", Ty::Str),
                        ("employee_uuid", Ty::Str),
                        ("job_uuid", Ty::Str),
                        ("excluded", Ty::Bool),
                        ("payment_method", Ty::Str),
                        ("memo", Ty::Str),
                        ("fixed_compensations", Ty::Arr),
                        ("hourly_compensations", Ty::Arr),
                        ("paid_time_off", Ty::Arr),
                    ],
                )?;
                for hourly in as_items(&comp["hourly_compensations"], "hourly_compensations")? {
                    check_obj(
                        hourly,
                        "hourly_compensation",
                        &["name", "hours", "job_uuid"],
                        &[("name", Ty::Str), ("hours", Ty::Str), ("job_uuid", Ty::Str)],
                    )?;
                }
            }
            return Ok(());
        }
        return Err(format!("wrong Gusto call {method} {path}"));
    }
    // ADP
    if path.contains("/hr/v2/workers") {
        auth_bearer(c)?;
        if method != "GET" {
            return Err("workers is GET".to_owned());
        }
        let params = check_query_allowed(c, &["$top", "$skip", "$select", "$filter"], &[])?;
        query_int(&params, "$top", 1, 1000)?;
        return Ok(());
    }
    if path.contains("/events/payroll/v1/pay-data-input.add") {
        auth_bearer(c)?;
        if method != "POST" {
            return Err("pay-data-input.add is POST".to_owned());
        }
        let v = body_json(c)?;
        let obj = as_obj(&v, "ADP pay data input")?;
        check_obj(
            &v,
            "ADP pay data input",
            &["events"],
            &[("events", Ty::Arr)],
        )?;
        let events = as_items(&obj["events"], "events")?;
        if events.is_empty() {
            return Err("events must not be empty".to_owned());
        }
        for event in events {
            check_obj(event, "event", &["data"], &[("data", Ty::Obj)])?;
            let data = as_obj(&event["data"], "data")?;
            check_obj(
                &event["data"],
                "data",
                &["eventContext", "transform"],
                &[("eventContext", Ty::Obj), ("transform", Ty::Obj)],
            )?;
            check_obj(
                &data["eventContext"],
                "eventContext",
                &["payrollGroupCode", "payrollProcessingJobID"],
                &[
                    ("payrollGroupCode", Ty::Obj),
                    ("payrollProcessingJobID", Ty::Str),
                    ("payrollWeekNumber", Ty::Str),
                    ("payrollRunNumber", Ty::Str),
                ],
            )?;
            check_obj(
                &data["eventContext"]["payrollGroupCode"],
                "payrollGroupCode",
                &["codeValue"],
                &[("codeValue", Ty::Str)],
            )?;
            check_obj(
                &data["transform"],
                "transform",
                &["payDataInput"],
                &[("payDataInput", Ty::Obj)],
            )?;
            let pay = as_obj(&data["transform"]["payDataInput"], "payDataInput")?;
            check_obj(
                &data["transform"]["payDataInput"],
                "payDataInput",
                &["payeePayInputs"],
                &[("payeePayInputs", Ty::Arr)],
            )?;
            for payee in as_items(&pay["payeePayInputs"], "payeePayInputs")? {
                check_obj(
                    payee,
                    "payeePayInput",
                    &["associateOID", "payNumber", "payrollProfilePayInputs"],
                    &[
                        ("associateOID", Ty::Str),
                        ("payNumber", Ty::Str),
                        ("payrollProfilePayInputs", Ty::Arr),
                    ],
                )?;
                for profile in
                    as_items(&payee["payrollProfilePayInputs"], "payrollProfilePayInputs")?
                {
                    check_obj(
                        profile,
                        "payrollProfilePayInput",
                        &["payrollFileNumber", "payInputs"],
                        &[("payrollFileNumber", Ty::Str), ("payInputs", Ty::Arr)],
                    )?;
                    for input in as_items(&profile["payInputs"], "payInputs")? {
                        check_obj(
                            input,
                            "payInput",
                            &["earningInputs"],
                            &[
                                ("payAllocation", Ty::Obj),
                                ("earningInputs", Ty::Arr),
                                ("deductionInputs", Ty::Arr),
                                ("reimbursementInputs", Ty::Arr),
                                ("memoInputs", Ty::Arr),
                            ],
                        )?;
                        if let Some(alloc) = input.get("payAllocation") {
                            check_obj(
                                alloc,
                                "payAllocation",
                                &["allocationID", "allocationTypeCode"],
                                &[("allocationID", Ty::Str), ("allocationTypeCode", Ty::Obj)],
                            )?;
                            check_obj(
                                &alloc["allocationTypeCode"],
                                "allocationTypeCode",
                                &["codeValue"],
                                &[("codeValue", Ty::Str)],
                            )?;
                        }
                        for earning in as_items(&input["earningInputs"], "earningInputs")? {
                            check_obj(
                                earning,
                                "earningInput",
                                &["numberOfHours"],
                                &[
                                    ("earningCode", Ty::Obj),
                                    ("modifierCode", Ty::Obj),
                                    ("rateCode", Ty::Obj),
                                    ("rate", Ty::Obj),
                                    ("numberOfHours", Ty::Num),
                                    ("earningsAmount", Ty::Num),
                                    ("configurationTags", Ty::Arr),
                                ],
                            )?;
                            if let Some(code) = earning.get("earningCode") {
                                check_obj(
                                    code,
                                    "earningCode",
                                    &["codeValue"],
                                    &[("codeValue", Ty::Str)],
                                )?;
                            }
                            if let Some(code) = earning.get("modifierCode") {
                                check_obj(
                                    code,
                                    "modifierCode",
                                    &["codeValue"],
                                    &[("codeValue", Ty::Str)],
                                )?;
                            }
                        }
                    }
                }
            }
        }
        return Ok(());
    }
    if path.contains("/events/payroll/") {
        return Err(format!("{path} is not the documented add door"));
    }
    // Jira
    if path.starts_with("/rest/api/3/") {
        auth_bearer(c)?;
        if path == "/rest/api/3/myself" {
            return if method == "GET" {
                Ok(())
            } else {
                Err("myself is GET".to_owned())
            };
        }
        if path == "/rest/api/3/search" {
            if method != "GET" {
                return Err("Jira search is GET".to_owned());
            }
            let params =
                check_query_allowed(c, &["jql", "maxResults", "fields", "startAt"], &["jql"])?;
            query_int(&params, "maxResults", 1, 100)?;
            query_int(&params, "startAt", 0, 1_000_000)?;
            return Ok(());
        }
        if path.starts_with("/rest/api/3/issue/") {
            if method != "GET" {
                return Err("Jira issue read is GET".to_owned());
            }
            let key = path.trim_start_matches("/rest/api/3/issue/");
            let mut parts = key.splitn(2, '-');
            let ok = matches!((parts.next(), parts.next()), (Some(p), Some(n)) if !p.is_empty() && !n.is_empty() && n.chars().all(|ch| ch.is_ascii_digit()));
            if !ok {
                return Err("Jira issue key must look like PROJ-1".to_owned());
            }
            return Ok(());
        }
    }
    // Asana
    if path.starts_with("/api/1.0/") {
        auth_bearer(c)?;
        if method != "GET" {
            return Err("Asana reads are GET".to_owned());
        }
        if path == "/api/1.0/users/me" {
            return Ok(());
        }
        if path == "/api/1.0/projects" {
            let params = check_query_allowed(
                c,
                &["workspace", "opt_fields", "limit", "offset"],
                &["workspace"],
            )?;
            if params.get("workspace").is_none_or(|w| w.trim().is_empty()) {
                return Err("Asana projects need workspace".to_owned());
            }
            query_int(&params, "limit", 1, 100)?;
            query_int(&params, "offset", 0, 1_000_000)?;
            return Ok(());
        }
        if path.ends_with("/tasks") || path.starts_with("/api/1.0/tasks/") {
            let params = check_query_allowed(c, &["opt_fields", "limit", "offset"], &[])?;
            query_int(&params, "limit", 1, 100)?;
            query_int(&params, "offset", 0, 1_000_000)?;
            return Ok(());
        }
        return Err(format!("unknown Asana call {path}"));
    }
    // Trello
    if path.starts_with("/1/") {
        let params =
            check_query_allowed(c, &["key", "token", "filter", "fields"], &["key", "token"])?;
        for key in ["key", "token"] {
            if params.get(key).is_none_or(|v| v.trim().is_empty()) {
                return Err(format!("Trello calls need {key}"));
            }
        }
        if method == "POST" || method == "PUT" {
            if !(path == "/1/cards" || path.starts_with("/1/cards/")) {
                return Err(format!("Trello does not take a body at {path}"));
            }
            let v = body_json(c)?;
            check_obj(
                &v,
                "Trello card",
                &["name", "desc", "idList"],
                &[("name", Ty::Str), ("desc", Ty::Str), ("idList", Ty::Str)],
            )?;
        }
        return Ok(());
    }
    // GitHub
    if path == "/user" || path == "/user/repos" || path.starts_with("/repos/") {
        auth_token_or_bearer(c)?;
        if method != "GET" {
            return Err("GitHub reads are GET".to_owned());
        }
        if path == "/user/repos" {
            check_query_allowed(c, &["per_page", "page", "type", "sort", "direction"], &[])?;
        }
        if path.starts_with("/repos/") && path.ends_with("/issues") {
            let params =
                check_query_allowed(c, &["state", "per_page", "page", "labels", "assignee"], &[])?;
            query_int(&params, "per_page", 1, 100)?;
            if let Some(state) = params.get("state")
                && !["open", "closed", "all"].contains(&state.as_str())
            {
                return Err("GitHub issue state is not open, closed or all".to_owned());
            }
        }
        return Ok(());
    }
    // GitLab
    if path.starts_with("/api/v4/") {
        auth_bearer(c)?;
        if method != "GET" {
            return Err("GitLab reads are GET".to_owned());
        }
        if path == "/api/v4/projects" {
            let params = check_query_allowed(c, &["membership", "per_page", "page"], &[])?;
            query_int(&params, "per_page", 1, 100)?;
            if let Some(m) = params.get("membership")
                && !["true", "false"].contains(&m.as_str())
            {
                return Err("membership must be true or false".to_owned());
            }
            return Ok(());
        }
        if path.ends_with("/issues") {
            let params = check_query_allowed(c, &["state", "per_page", "page"], &[])?;
            query_int(&params, "per_page", 1, 100)?;
            if let Some(state) = params.get("state")
                && !["opened", "closed", "all"].contains(&state.as_str())
            {
                return Err("GitLab issue state is not opened, closed or all".to_owned());
            }
            return Ok(());
        }
        return Ok(());
    }
    // Gmail
    if path.starts_with("/gmail/v1/") {
        auth_bearer(c)?;
        if method != "GET" {
            return Err("Gmail reads are GET".to_owned());
        }
        if path == "/gmail/v1/users/me/profile" {
            return Ok(());
        }
        if path == "/gmail/v1/users/me/threads" {
            let params = check_query_allowed(
                c,
                &[
                    "maxResults",
                    "pageToken",
                    "q",
                    "labelIds",
                    "includeSpamTrash",
                ],
                &[],
            )?;
            query_int(&params, "maxResults", 1, 500)?;
            return Ok(());
        }
        if path.starts_with("/gmail/v1/users/me/threads/") {
            let params = check_query_allowed(c, &["format", "metadataHeaders"], &[])?;
            if let Some(format) = params.get("format")
                && !["full", "metadata", "minimal"].contains(&format.as_str())
            {
                return Err("Gmail format is not full, metadata or minimal".to_owned());
            }
            return Ok(());
        }
        return Err(format!("unknown Gmail call {path}"));
    }
    // Microsoft Graph
    if path.starts_with("/v1.0/") {
        auth_bearer(c)?;
        if method != "GET" {
            return Err("Graph reads are GET".to_owned());
        }
        if path == "/v1.0/me" || path == "/v1.0/me/joinedTeams" {
            check_query_allowed(c, &[], &[])?;
            return Ok(());
        }
        if path == "/v1.0/me/messages" {
            let params = check_query_allowed(
                c,
                &["$top", "$orderby", "$select", "$filter", "$skiptoken"],
                &[],
            )?;
            query_int(&params, "$top", 1, 1000)?;
            return Ok(());
        }
        return Err(format!("unknown Graph call {path}"));
    }
    // Linear
    if path == "/graphql" {
        if c.auth.as_deref().is_none_or(|a| a.trim().is_empty()) {
            return Err("Linear needs an API key".to_owned());
        }
        if method != "POST" {
            return Err("Linear GraphQL is POST".to_owned());
        }
        let v = body_json(c)?;
        let obj = as_obj(&v, "Linear request")?;
        check_obj(
            &v,
            "Linear request",
            &["query"],
            &[
                ("query", Ty::Str),
                ("variables", Ty::Obj),
                ("operationName", Ty::Str),
            ],
        )?;
        if obj["query"].as_str().is_none_or(|q| q.trim().is_empty()) {
            return Err("Linear query must not be empty".to_owned());
        }
        return Ok(());
    }
    // Slack
    if path.starts_with("/api/")
        && !path.starts_with("/api/0/")
        && !path.starts_with("/api/1.0/")
        && !path.contains("oauth")
    {
        auth_bearer(c)?;
        if path == "/api/auth.test" {
            return if method == "POST" {
                Ok(())
            } else {
                Err("auth.test is POST".to_owned())
            };
        }
        if path == "/api/chat.postMessage" {
            if method != "POST" {
                return Err("chat.postMessage is POST".to_owned());
            }
            let v = body_json(c)?;
            let obj = as_obj(&v, "Slack message")?;
            check_obj(
                &v,
                "Slack message",
                &["channel", "text"],
                &[("channel", Ty::Str), ("text", Ty::Str)],
            )?;
            if obj["channel"].as_str().is_none_or(|s| s.trim().is_empty())
                || obj["text"].as_str().is_none_or(|s| s.trim().is_empty())
            {
                return Err("Slack message needs channel and text".to_owned());
            }
            return Ok(());
        }
        if method == "GET" && (path == "/api/conversations.list" || path == "/api/users.list") {
            let params =
                check_query_allowed(c, &["types", "exclude_archived", "limit", "cursor"], &[])?;
            if let Some(v) = params.get("exclude_archived")
                && !["true", "false"].contains(&v.as_str())
            {
                return Err("exclude_archived must be true or false".to_owned());
            }
            return Ok(());
        }
        return Err(format!("wrong Slack call {method} {path}"));
    }
    // ActivityWatch
    if path.starts_with("/api/0/") {
        if method != "GET" {
            return Err("ActivityWatch reads are GET".to_owned());
        }
        if path == "/api/0/buckets/" {
            return Ok(());
        }
        if path.ends_with("/events") {
            let params = check_query_allowed(c, &["start", "end", "limit"], &[])?;
            query_int(&params, "limit", 1, 5000)?;
            for key in ["start", "end"] {
                if let Some(v) = params.get(key)
                    && !v.ends_with('Z')
                {
                    return Err(format!(
                        "ActivityWatch {key} must be an ISO time ending in Z"
                    ));
                }
            }
            return Ok(());
        }
        return Err(format!("unknown ActivityWatch call {path}"));
    }
    Ok(())
}

fn dispatch(m: &mut Mock, c: &Call) -> Response {
    if let Err(message) = validate(c) {
        return json_reply(400, json!({"error": message}));
    }
    let (method, path) = (c.method.as_str(), c.path.as_str());
    // Token endpoints
    if method == "POST"
        && (path.ends_with("/oauth2/v1/tokens/bearer")
            || path.ends_with("/connect/token")
            || path == "/oauth/token"
            || path == "/token"
            || path.ends_with("/oauth2/v2.0/token")
            || path.ends_with("/auth/oauth/v2/token")
            || path == "/api/oauth.v2.access"
            || path == "/login/oauth/access_token"
            || path == "/api/1.0/oauth_token"
            || path == "/plugins/servlet/oauth/token"
            || path == "/oauth/token")
    {
        return token_reply(c);
    }
    // QuickBooks
    if path.contains("/v3/company/") {
        if path.contains("/companyinfo/") {
            if m.rate_once {
                m.rate_once = false;
                return Response::builder()
                    .status(StatusCode::from_u16(429).expect("status"))
                    .header("content-type", "application/json")
                    .header("retry-after", "0")
                    .body(Body::from(
                        json!({"fault": {"error": [{"detail": "throttled"}]}}).to_string(),
                    ))
                    .expect("response");
            }
            return json_reply(200, json!({"CompanyInfo": {"CompanyName": "Acme Books"}}));
        }
        if path.contains("/query") {
            let params = query_map(&c.query);
            let q = params.get("query").cloned().unwrap_or_default();
            if q.contains("FROM Customer") {
                return json_reply(
                    200,
                    json!({"QueryResponse": {"Customer": [{"Id": "CUST1"}]}}),
                );
            }
            if q.contains("FROM Item") {
                return json_reply(200, json!({"QueryResponse": {"Item": [{"Id": "ITEM1"}]}}));
            }
            if q.contains("FROM Account") {
                return json_reply(200, json!({"QueryResponse": {"Account": [{"Id": "ACC1"}]}}));
            }
            if q.contains("FROM Invoice") {
                return json_reply(
                    200,
                    json!({"QueryResponse": {"Invoice": [{"Id": "QBINV1", "SyncToken": "0"}]}}),
                );
            }
        }
        if method == "POST" && path.ends_with("/invoice") {
            if m.fail_quickbooks_invoice {
                return json_reply(
                    400,
                    json!({"fault": {"error": [{"detail": "Bad invoice"}]}}),
                );
            }
            return json_reply(200, json!({"Invoice": {"Id": "QBINV1"}}));
        }
        if method == "POST" && path.ends_with("/purchase") {
            return json_reply(200, json!({"Purchase": {"Id": "QBPUR1"}}));
        }
        if method == "POST" && path.ends_with("/payment") {
            return json_reply(200, json!({"Payment": {"Id": "QBPAY1"}}));
        }
        if method == "POST" && path.ends_with("/timeactivity") {
            return json_reply(200, json!({"TimeActivity": {"Id": "QBTIME1"}}));
        }
    }
    // Xero
    if path.contains("/api.xro/2.0/Organisation") {
        return json_reply(200, json!({"Organisations": [{"Name": "Acme Xero"}]}));
    }
    if path == "/connections" {
        return json_reply(
            200,
            json!([{"tenantId": "TENANT1", "tenantName": "Acme Xero"}]),
        );
    }
    if path.contains("/api.xro/2.0/Users") && method == "GET" {
        return json_reply(200, json!({"Users": [{"UserID": "XUSER1"}]}));
    }
    if path.contains("/api.xro/2.0/Invoices") && method == "POST" {
        return json_reply(200, json!({"Invoices": [{"InvoiceID": "XINV1"}]}));
    }
    if path.contains("/api.xro/2.0/Receipts") && method == "PUT" {
        return json_reply(200, json!({"Receipts": [{"ReceiptID": "XREC1"}]}));
    }
    if path.contains("/api.xro/2.0/ExpenseClaims") && method == "PUT" {
        return json_reply(200, json!({"ExpenseClaims": [{"ExpenseClaimID": "XEXP1"}]}));
    }
    if path.contains("/projects.xro/2.0/Projects/") && path.ends_with("/Time") && method == "POST" {
        return json_reply(200, json!({"timeEntryId": "XTIME1"}));
    }
    // Sage
    if path.contains("/v3.1/sales_invoices") && method == "POST" {
        return json_reply(201, json!({"id": "1"}));
    }
    if path.contains("/v3.1/businesses") {
        return json_reply(200, json!({"businesses": []}));
    }
    if path.contains("/v3.1/ledger_accounts") && method == "GET" {
        return json_reply(
            200,
            json!({"$items": [{"id": "LEDGER1", "displayed_as": "Sales"}]}),
        );
    }
    if path == "/v3.1/contacts" && method == "GET" {
        return json_reply(200, json!({"$items": []}));
    }
    if path == "/v3.1/contacts" && method == "POST" {
        return json_reply(201, json!({"id": "CONTACT1"}));
    }
    // Jira
    if path.contains("/rest/api/3/myself") {
        return json_reply(200, json!({"displayName": "Jira User"}));
    }
    if path.contains("/rest/api/3/search") {
        return json_reply(
            200,
            json!({"issues": [{
                "id": "10001",
                "key": "PROJ-1",
                "fields": {
                    "summary": "Fix login",
                    "description": {"content": [{"content": [{"text": "Details"}]}]},
                    "status": {"name": "In Progress"},
                    "project": {"key": "PROJ"}
                }
            }]}),
        );
    }
    if path.contains("/rest/api/3/issue/PROJ-1") {
        return json_reply(
            200,
            json!({
                "id": "10001",
                "key": "PROJ-1",
                "fields": {
                    "summary": "Fix login updated",
                    "description": {"content": [{"content": [{"text": "Details"}]}]},
                    "status": {"name": "Done"},
                    "project": {"key": "PROJ"}
                }
            }),
        );
    }
    // Asana
    if path == "/api/1.0/users/me" {
        return json_reply(200, json!({"data": {"gid": "AU1", "name": "Asana User"}}));
    }
    if path == "/api/1.0/projects" {
        return json_reply(
            200,
            json!({"data": [{"gid": "AP1", "name": "Asana Project", "notes": "notes", "archived": false}]}),
        );
    }
    if path == "/api/1.0/projects/AP1/tasks" {
        return json_reply(200, json!({"data": [{"gid": "AT1"}]}));
    }
    if path == "/api/1.0/tasks/AT1" {
        return json_reply(
            200,
            json!({"data": {"gid": "AT1", "name": "Asana Task", "notes": "n", "completed": false}}),
        );
    }
    // Trello
    if path == "/1/members/me" {
        return json_reply(
            200,
            json!({"id": "M1", "username": "trello", "fullName": "Trello User"}),
        );
    }
    if path == "/1/members/me/boards" {
        return json_reply(
            200,
            json!([{"id": "B1", "name": "Trello Board", "desc": "d"}]),
        );
    }
    if path == "/1/boards/B1/cards" {
        return json_reply(
            200,
            json!([{"id": "CARD1", "name": "Card one", "desc": "d", "idList": "L1"}]),
        );
    }
    if path == "/1/lists/L1" {
        return json_reply(200, json!({"id": "L1", "name": "Done"}));
    }
    if path.starts_with("/1/cards") && method == "PUT" {
        return json_reply(200, json!({"id": "CARD1"}));
    }
    if path == "/1/cards" && method == "POST" {
        return json_reply(200, json!({"id": "CARD2"}));
    }
    // GitHub
    if path == "/user" {
        return json_reply(200, json!({"login": "ghuser", "name": "GH User"}));
    }
    if path == "/user/repos" {
        return json_reply(200, json!([{"owner": {"login": "octo"}, "name": "repo1"}]));
    }
    if path.contains("/repos/") && path.ends_with("/issues") {
        return json_reply(
            200,
            json!([
                {"number": 1, "id": 101, "title": "Issue one", "body": "body", "state": "open", "html_url": "https://github.example.test/1", "labels": [{"name": "bug"}]},
                {"number": 2, "id": 102, "title": "PR", "pull_request": {"url": "x"}, "state": "open", "labels": []}
            ]),
        );
    }
    // GitLab
    if path == "/api/v4/user" {
        return json_reply(200, json!({"id": 1, "username": "gluser"}));
    }
    if path == "/api/v4/projects" {
        return json_reply(
            200,
            json!([{"id": 10, "path_with_namespace": "grp/proj", "name": "Proj", "description": "d"}]),
        );
    }
    if path == "/api/v4/projects/10" {
        return json_reply(
            200,
            json!({"id": 10, "path_with_namespace": "grp/proj", "name": "Proj", "description": "d"}),
        );
    }
    if path == "/api/v4/projects/10/issues" {
        return json_reply(
            200,
            json!([{"id": 100, "iid": 1, "title": "GL issue", "description": "desc", "state": "opened", "web_url": "https://gitlab.example.test/grp/proj/-/issues/1"}]),
        );
    }
    // Gmail
    if path == "/gmail/v1/users/me/profile" {
        return json_reply(200, json!({"emailAddress": "me@example.test"}));
    }
    if path == "/gmail/v1/users/me/threads" {
        return json_reply(200, json!({"threads": [{"id": "T1"}]}));
    }
    if path == "/gmail/v1/users/me/threads/T1" {
        return json_reply(
            200,
            json!({"messages": [{
                "id": "M1",
                "snippet": "Hello",
                "payload": {"headers": [
                    {"name": "From", "value": "Client <client@example.test>"},
                    {"name": "To", "value": "me@example.test"},
                    {"name": "Subject", "value": "Hello there"},
                    {"name": "Date", "value": "Wed, 04 Mar 2026 09:00:00 +0000"}
                ]}
            }]}),
        );
    }
    // Microsoft Graph
    if path == "/v1.0/me" {
        return json_reply(
            200,
            json!({"id": "u1", "displayName": "Graph User", "mail": "me@example.test"}),
        );
    }
    if path == "/v1.0/me/messages" {
        return json_reply(
            200,
            json!({"value": [{
                "id": "m1",
                "conversationId": "c1",
                "subject": "Outlook hi",
                "bodyPreview": "Preview",
                "from": {"emailAddress": {"address": "client2@example.test"}},
                "toRecipients": [{"emailAddress": {"address": "me@example.test"}}],
                "receivedDateTime": "2026-03-04T09:00:00Z",
                "body": {"contentType": "text", "content": "Body"}
            }]}),
        );
    }
    if path == "/v1.0/me/joinedTeams" {
        return json_reply(200, json!({"value": [{"id": "team1"}]}));
    }
    // Linear
    if path == "/graphql" && method == "POST" {
        let body = c.json();
        if body["query"].as_str().unwrap_or("").contains("viewer") {
            return json_reply(
                200,
                json!({"data": {"viewer": {"id": "U1", "name": "Lin User"}}}),
            );
        }
        return json_reply(
            200,
            json!({"data": {"issues": {"pageInfo": {"hasNextPage": false, "endCursor": null}, "nodes": [{
                "id": "LIN1", "identifier": "LIN-1", "title": "Linear issue", "url": "https://linear.app/x",
                "team": {"key": "ENG", "name": "Engineering"}, "state": {"name": "Done"}
            }]}}}),
        );
    }
    // Gusto
    if path.contains("/v1/companies/") && path.ends_with("/payrolls") && method == "POST" {
        if m.fail_gusto {
            return json_reply(500, json!({"error": "boom"}));
        }
        return json_reply(200, json!({"uuid": "GUSTO-BATCH-1"}));
    }
    if path.contains("/v1/companies/") && path.contains("/payrolls/") && method == "PUT" {
        if m.fail_gusto {
            return json_reply(500, json!({"error": "boom"}));
        }
        return json_reply(200, json!({"uuid": "GUSTO-BATCH-1"}));
    }
    if path.contains("/v1/companies/") && method == "GET" {
        return json_reply(200, json!({"name": "Gusto Co"}));
    }
    // ADP
    if path.contains("/hr/v2/workers") {
        return json_reply(200, json!({"workers": []}));
    }
    if path.contains("/events/payroll/v1/pay-data-input.add") && method == "POST" {
        if m.fail_adp {
            return json_reply(500, json!({"error": "boom"}));
        }
        return json_reply(200, json!({"events": [{"eventID": "ADP-BATCH-1"}]}));
    }
    // Slack
    if path == "/api/auth.test" {
        return json_reply(200, json!({"ok": true, "user": "bot", "team": "Test Team"}));
    }
    if path == "/api/chat.postMessage" {
        if m.slack_post_fails {
            return json_reply(200, json!({"ok": false, "error": "channel_not_found"}));
        }
        return json_reply(200, json!({"ok": true, "channel": "C1", "ts": "1"}));
    }
    if path == "/api/conversations.list" {
        return json_reply(
            200,
            json!({"ok": true, "channels": [{"id": "C1", "name": "general", "is_private": false}]}),
        );
    }
    if path == "/api/users.list" {
        return json_reply(
            200,
            json!({"ok": true, "members": [{"id": "U1", "name": "slackuser", "real_name": "Slack User", "deleted": false, "profile": {"email": "slack@example.test"}}]}),
        );
    }
    // ActivityWatch
    if path == "/api/0/buckets/" {
        return json_reply(
            200,
            json!({"aw-watcher-window_host": {}, "aw-watcher-web_host": {}}),
        );
    }
    if path.starts_with("/api/0/buckets/") && path.ends_with("/events") {
        if m.aw_events_empty {
            return json_reply(200, json!([]));
        }
        if path.contains("window") {
            return json_reply(
                200,
                json!([{"timestamp": "2026-03-04T09:00:00Z", "duration": 600, "data": {"app": "VS Code", "title": "main.rs"}}]),
            );
        }
        return json_reply(
            200,
            json!([{"timestamp": "2026-03-04T09:20:00Z", "duration": 300, "data": {"url": "https://docs.example.test", "title": "Docs"}}]),
        );
    }
    // Bot Framework OpenID metadata and signing keys.
    if path == "/v1/.well-known/openidconfiguration" {
        if m.teams_keys_fail {
            return json_reply(500, json!({"error": "keys down"}));
        }
        return json_reply(
            200,
            json!({
                "issuer": "https://api.botframework.com",
                "jwks_uri": "https://login.botframework.com/v1/.well-known/keys",
                "id_token_signing_alg_values_supported": ["RS256"]
            }),
        );
    }
    if path == "/v1/.well-known/keys" {
        m.teams_keys_calls += 1;
        if m.teams_keys_fail {
            return json_reply(500, json!({"error": "keys down"}));
        }
        let mut keys = Vec::new();
        if let Some(jwk) = &m.teams_jwk {
            keys.push(jwk.clone());
        }
        if m.teams_second_key
            && let Some(jwk) = &m.teams_jwk2
        {
            keys.push(jwk.clone());
        }
        return json_reply(200, json!({"keys": keys}));
    }
    if path == "/v1/.well-known/openidconfig" {
        return json_reply(200, json!({}));
    }
    if path.starts_with("/zapier-hook") && method == "POST" {
        return json_reply(200, json!({"ok": true}));
    }
    json_reply(
        404,
        json!({"error": format!("no stand-in for {method} {path}")}),
    )
}

// ---------------------------------------------------------------------------- sign helpers

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn hmac_hex(secret: &str, data: &[u8]) -> String {
    let mut mac = Hmac::<Sha256>::new_from_slice(secret.as_bytes()).expect("hmac");
    mac.update(data);
    hex(&mac.finalize().into_bytes())
}

fn b64url(bytes: &[u8]) -> String {
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(bytes)
}

fn jwt_part(value: &Value) -> String {
    b64url(value.to_string().as_bytes())
}

fn test_key() -> Arc<PrivateKey> {
    let path =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../sso/tests/data/test_key.pem");
    let pem = std::fs::read_to_string(path).expect("test key");
    Arc::new(PrivateKey::from_pkcs8_pem(&pem).expect("private key"))
}

fn public_jwk(key: &PrivateKey, kid: &str) -> Value {
    let public = key.to_public_key();
    let n_full = public.n().to_be_bytes();
    let start = n_full
        .iter()
        .position(|b| *b != 0)
        .unwrap_or(n_full.len() - 1);
    let e_full = public.e().to_be_bytes();
    let e_start = e_full
        .iter()
        .position(|b| *b != 0)
        .unwrap_or(e_full.len() - 1);
    json!({
        "kty": "RSA",
        "kid": kid,
        "use": "sig",
        "alg": "RS256",
        "n": b64url(&n_full[start..]),
        "e": b64url(&e_full[e_start..]),
    })
}

fn teams_token(key: &PrivateKey, kid: &str, claims: &Value, alg: &str) -> String {
    let header = json!({"alg": alg, "kid": kid, "typ": "JWT"});
    let input = format!("{}.{}", jwt_part(&header), jwt_part(claims));
    if alg != "RS256" {
        return format!("{input}.{}", b64url(b"not-a-signature"));
    }
    let signature = key
        .pkcs1v15_sign::<RsaSha256>(input.as_bytes())
        .expect("sign");
    format!("{input}.{}", b64url(&signature))
}

// ---------------------------------------------------------------------------- test data helpers

async fn make_client(app: &TestApp, admin_id: i64, name: &str, email: &str) -> i64 {
    let now = "2026-03-01T08:00:00Z";
    let name = name.to_owned();
    let email = email.to_owned();
    app.write(move |tx| {
        tx.execute(
            "INSERT INTO clients (name, email, created_by, created_at, updated_at) VALUES (?1, ?2, ?3, ?4, ?4)",
            twb_core::rusqlite::params![name, email, admin_id, now],
        )?;
        Ok(tx.last_insert_rowid())
    })
    .await
}

async fn make_project(app: &TestApp, admin_id: i64, client_id: i64, name: &str) -> i64 {
    let name = name.to_owned();
    app.write(move |tx| {
        tx.execute(
            "INSERT INTO projects (name, client_id, created_by, created_at, updated_at) VALUES (?1, ?2, ?3, ?4, ?4)",
            twb_core::rusqlite::params![name, client_id, admin_id, "2026-03-01T08:00:00Z"],
        )?;
        Ok(tx.last_insert_rowid())
    })
    .await
}

async fn make_invoice(
    app: &TestApp,
    admin_id: i64,
    client_id: i64,
    number: &str,
    amount: &str,
) -> i64 {
    let number = number.to_owned();
    let amount = amount.to_owned();
    app.write(move |tx| {
        let now = "2026-03-01T08:00:00Z";
        tx.execute(
            "INSERT INTO invoices (invoice_number, client_name, client_id, issue_date, due_date, status, subtotal,
                 tax_rate, tax_amount, total_amount, created_by, created_at, updated_at)
             VALUES (?1, 'Client One', ?2, '2026-03-01', '2026-03-31', 'sent', 1000000, 0, 0, ?3, ?4, ?5, ?5)",
            twb_core::rusqlite::params![number, client_id, amount.parse::<i64>().unwrap_or(1000000), admin_id, now],
        )?;
        let id = tx.last_insert_rowid();
        tx.execute(
            "INSERT INTO invoice_items (invoice_id, description, quantity, unit_price, total_amount, created_at)
             VALUES (?1, 'Service', 10000, 1000000, 1000000, '2026-03-01T08:00:00Z')",
            [id],
        )?;
        Ok(id)
    })
    .await
}

async fn make_expense(app: &TestApp, admin_id: i64, amount: i64) -> i64 {
    app.write(move |tx| {
        tx.execute(
            "INSERT INTO expenses (user_id, title, category, amount, vendor, expense_date, status, created_at, updated_at)
             VALUES (?1, 'Lunch', 'Meals', ?2, 'Cafe', '2026-03-02', 'approved', '2026-03-02T08:00:00Z', '2026-03-02T08:00:00Z')",
            twb_core::rusqlite::params![admin_id, amount],
        )?;
        Ok(tx.last_insert_rowid())
    })
    .await
}

async fn make_time_entry(
    app: &TestApp,
    user_id: i64,
    project_id: Option<i64>,
    seconds: i64,
) -> i64 {
    app.write(move |tx| {
        tx.execute(
            "INSERT INTO time_entries (user_id, project_id, work_date, start_time, end_time, duration_seconds,
                 source, billable, created_at, updated_at)
             VALUES (?1, ?2, '2026-03-03', '2026-03-03T09:00:00Z', '2026-03-03T11:00:00Z', ?3, 'manual', 1,
                 '2026-03-03T09:00:00Z', '2026-03-03T09:00:00Z')",
            twb_core::rusqlite::params![user_id, project_id, seconds],
        )?;
        Ok(tx.last_insert_rowid())
    })
    .await
}

async fn set_credentials(
    app: &TestApp,
    integration_id: i64,
    access: &str,
    refresh: Option<&str>,
    expires_at: Option<&str>,
) {
    let access = access.to_owned();
    let refresh = refresh.map(str::to_owned);
    let expires_at = expires_at.map(|s| twb_core::Instant::parse(s).expect("instant"));
    app.write(move |tx| {
        twb_links::store::save_credentials(
            tx,
            integration_id,
            twb_links::store::NewCredentials {
                access_token: Some(access),
                refresh_token: refresh,
                expires_at,
                token_type: Some("Bearer".to_owned()),
                scope: None,
                extra_data: Some(json!({})),
            },
        )
    })
    .await;
}

// ---------------------------------------------------------------------------- tests

#[tokio::test]
async fn a_429_with_retry_after_is_tried_again() {
    let app = app().await;
    let mock = Arc::new(Mutex::new(Mock {
        rate_once: true,
        ..Mock::default()
    }));
    stand_in(&app, mock.clone()).await;
    let boss = app.admin().await;
    boss.post(
        &format!("{INTEGRATIONS}/quickbooks/manage"),
        json!({"action": "update_credentials", "quickbooks_client_id": "qb-client", "quickbooks_client_secret": "qb-secret"}),
    )
    .await;
    let id = app
        .write(|tx| {
            let row = twb_links::store::ensure(tx, "quickbooks", "QuickBooks Online", None, true)?;
            twb_links::store::save_config(tx, row.id, &json!({"realm_id": "REALM1"}))?;
            Ok(row.id)
        })
        .await;
    set_credentials(&app, id, "qb-access", None, None).await;
    let reply = boss
        .post(&format!("{INTEGRATIONS}/{id}/test"), json!({}))
        .await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    assert_eq!(reply.json["success"], true, "{}", reply.json);
    {
        let calls = mock.lock().expect("mock");
        assert!(
            calls.count("GET", "companyinfo") >= 2,
            "the 429 was not retried: {:?}",
            calls
                .calls
                .iter()
                .map(|c| format!("{} {} {}", c.method, c.path, c.query))
                .collect::<Vec<_>>()
        );
    }
}

#[tokio::test]
async fn provider_list_names_all_links_and_admin_views_need_admin() {
    let app = app().await;
    let ann = app.member().await;
    let boss = app.admin().await;
    let reply = ann.get("/api/v1/integrations/providers").await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    let providers: Vec<String> = reply.json["providers"]
        .as_array()
        .expect("list")
        .iter()
        .map(|p| p["provider"].as_str().unwrap_or("").to_owned())
        .collect();
    for expected in [
        "quickbooks",
        "xero",
        "sage",
        "datev",
        "dexxter",
        "gusto",
        "adp",
        "slack",
        "jira",
        "asana",
        "trello",
        "github",
        "gitlab",
        "gmail",
        "linear",
        "microsoft_teams",
        "activitywatch",
    ] {
        assert!(
            providers.contains(&expected.to_owned()),
            "missing {expected}"
        );
    }
    assert_eq!(ann.get(&format!("{INTEGRATIONS}/health")).await.status, 403);
    assert_eq!(
        ann.get(&format!("{INTEGRATIONS}/sync-errors")).await.status,
        403
    );
    assert_eq!(
        boss.get(&format!("{INTEGRATIONS}/health")).await.status,
        200
    );
    assert_eq!(
        boss.get(&format!("{INTEGRATIONS}/sync-errors"))
            .await
            .status,
        200
    );
    let list = ann.get(INTEGRATIONS).await;
    assert_eq!(list.status, 200);
    assert!(list.json["providers"].as_array().is_some());
}

#[tokio::test]
async fn credentials_are_sealed_and_secrets_never_returned() {
    let app = app().await;
    let boss = app.admin().await;
    let reply = boss
        .post(
            &format!("{INTEGRATIONS}/quickbooks/manage"),
            json!({
                "action": "update_credentials",
                "quickbooks_client_id": "qb-client",
                "quickbooks_client_secret": "qb-secret-123",
            }),
        )
        .await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    assert_eq!(reply.json["success"], true);
    let raw: String = app
        .read(|r| {
            Ok(r.query_row(
                "SELECT quickbooks_client_secret FROM settings ORDER BY id LIMIT 1",
                [],
                |x| x.get::<_, String>(0),
            )?)
        })
        .await;
    assert!(
        raw.starts_with("sealed:v1:"),
        "secret stored in the clear: {raw}"
    );
    assert!(!raw.contains("qb-secret-123"));
    let manage = boss.get(&format!("{INTEGRATIONS}/quickbooks/manage")).await;
    assert_eq!(manage.status, 200, "{}", manage.json);
    assert_eq!(manage.json["credentials"]["client_id"], "qb-client");
    assert_eq!(manage.json["credentials"]["secret_set"], true);
    assert!(!manage.json.to_string().contains("qb-secret-123"));

    // A stored integration token is sealed too and omitted from replies.
    let id = app
        .write(|tx| {
            let row = twb_links::store::ensure(tx, "quickbooks", "QuickBooks Online", None, true)?;
            Ok(row.id)
        })
        .await;
    set_credentials(
        &app,
        id,
        "access-plain-999",
        Some("refresh-plain-999"),
        None,
    )
    .await;
    let raw_access: String = app
        .read(move |r| {
            Ok(r.query_row(
                "SELECT access_token FROM integration_credentials WHERE integration_id = ?1",
                [id],
                |x| x.get::<_, String>(0),
            )?)
        })
        .await;
    assert!(raw_access.starts_with("sealed:v1:"));
    let detail = boss.get(&format!("{INTEGRATIONS}/{id}")).await;
    assert_eq!(detail.status, 200);
    assert!(!detail.json.to_string().contains("access-plain-999"));
    assert_eq!(detail.json["credentials"]["has_access_token"], true);
}

#[tokio::test]
async fn oauth_connect_checks_state_and_saves_quickbooks_tokens() {
    let app = app().await;
    let mock = Arc::new(Mutex::new(Mock::default()));
    stand_in(&app, mock.clone()).await;
    set_setting(&app, "app_base_url", "https://office.example.test").await;
    let boss = app.admin().await;
    let reply = boss
        .post(
            &format!("{INTEGRATIONS}/quickbooks/manage"),
            json!({
                "action": "update_credentials",
                "quickbooks_client_id": "qb-client",
                "quickbooks_client_secret": "qb-secret",
            }),
        )
        .await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    let connect = boss
        .get(&format!("{INTEGRATIONS}/quickbooks/connect"))
        .await;
    assert_eq!(connect.status, 200, "{}", connect.json);
    let url = connect.json["authorization_url"].as_str().expect("url");
    assert!(url.starts_with("https://appcenter.intuit.com/connect/oauth2?"));
    assert!(url.contains("client_id=qb-client"));
    let state = connect.json["state"].as_str().expect("state").to_owned();
    assert_eq!(
        connect.json["redirect_uri"],
        "https://office.example.test/api/v1/integrations/quickbooks/callback"
    );
    // Wrong state does not exchange the code.
    let bad = boss
        .get(&format!(
            "{INTEGRATIONS}/quickbooks/callback?code=abc&state=wrong"
        ))
        .await;
    assert_eq!(bad.status, 302);
    assert!(
        bad.headers
            .get("location")
            .and_then(|v| v.to_str().ok())
            .unwrap_or("")
            .contains("error=")
    );
    assert_eq!(mock.lock().expect("mock").count("POST", "tokens/bearer"), 0);
    // Correct state connects.
    let good = boss
        .get(&format!(
            "{INTEGRATIONS}/quickbooks/callback?code=abc&state={state}&realmId=REALM1"
        ))
        .await;
    assert_eq!(good.status, 302);
    assert!(
        good.headers
            .get("location")
            .and_then(|v| v.to_str().ok())
            .unwrap_or("")
            .contains("connected=quickbooks")
    );
    let list = boss.get(INTEGRATIONS).await;
    let row = list.json["integrations"]
        .as_array()
        .expect("list")
        .iter()
        .find(|i| i["provider"] == "quickbooks")
        .cloned()
        .expect("row");
    assert_eq!(row["config"]["realm_id"], "REALM1");
    assert_eq!(row["is_active"], true);
    let id = row["id"].as_i64().expect("id");
    let info = boss.get(&format!("{INTEGRATIONS}/{id}")).await;
    assert!(
        info.json["events"]
            .as_array()
            .expect("events")
            .iter()
            .any(|e| e["event_type"] == "oauth_callback" && e["status"] == "success")
    );
    assert!(mock.lock().expect("mock").count("GET", "companyinfo") >= 1);
}

#[tokio::test]
async fn expired_access_token_is_refreshed_and_the_new_one_is_saved_sealed() {
    let app = app().await;
    let mock = Arc::new(Mutex::new(Mock::default()));
    stand_in(&app, mock.clone()).await;
    set_setting(&app, "app_base_url", "https://office.example.test").await;
    let boss = app.admin().await;
    boss.post(
        &format!("{INTEGRATIONS}/quickbooks/manage"),
        json!({"action": "update_credentials", "quickbooks_client_id": "qb-client", "quickbooks_client_secret": "qb-secret"}),
    )
    .await;
    let id = app
        .write(|tx| {
            let row = twb_links::store::ensure(tx, "quickbooks", "QuickBooks Online", None, true)?;
            let mut cfg = row.config.clone();
            if let Some(map) = cfg.as_object_mut() {
                map.insert("realm_id".into(), json!("REALM1"));
            }
            twb_links::store::save_config(tx, row.id, &cfg)?;
            Ok(row.id)
        })
        .await;
    set_credentials(
        &app,
        id,
        "old-access",
        Some("old-refresh"),
        Some("2026-03-04T09:50:00Z"),
    )
    .await;
    let test = boss
        .post(&format!("{INTEGRATIONS}/{id}/test"), json!({}))
        .await;
    assert_eq!(test.status, 200, "{}", test.json);
    assert_eq!(test.json["success"], true, "{}", test.json);
    let refresh_call = mock
        .lock()
        .expect("mock")
        .calls
        .iter()
        .find(|c| c.path.contains("tokens/bearer"))
        .cloned()
        .expect("refresh call");
    assert_eq!(
        refresh_call.form().get("grant_type").map(String::as_str),
        Some("refresh_token")
    );
    assert_eq!(
        refresh_call.form().get("refresh_token").map(String::as_str),
        Some("old-refresh")
    );
    let raw: String = app
        .read(move |r| {
            Ok(r.query_row(
                "SELECT access_token FROM integration_credentials WHERE integration_id = ?1",
                [id],
                |x| x.get::<_, String>(0),
            )?)
        })
        .await;
    assert!(raw.starts_with("sealed:v1:"));
    let opened = app
        .read(move |r| twb_links::store::credentials(r, id))
        .await
        .expect("some");
    assert_eq!(opened.access_token.as_deref(), Some("refreshed-access"));
    assert_eq!(opened.refresh_token.as_deref(), Some("new-refresh"));
}

#[tokio::test]
async fn quickbooks_sync_exports_invoice_expense_and_payment_once() {
    let app = app().await;
    let mock = Arc::new(Mutex::new(Mock::default()));
    stand_in(&app, mock.clone()).await;
    let boss = app.admin().await;
    let boss_id = boss.user_id;
    let client = make_client(&app, boss_id, "Client One", "client@example.test").await;
    let invoice = make_invoice(&app, boss_id, client, "INV-1", "1210000").await;
    make_expense(&app, boss_id, 500000).await;
    let id = app
        .write(|tx| {
            let row = twb_links::store::ensure(tx, "quickbooks", "QuickBooks Online", None, true)?;
            let cfg = json!({"realm_id": "REALM1", "sync_invoices": true, "sync_expenses": true, "sync_approved_expenses_only": true, "auto_sync": false});
            twb_links::store::save_config(tx, row.id, &cfg)?;
            Ok(row.id)
        })
        .await;
    set_credentials(&app, id, "qb-access", Some("qb-refresh"), None).await;
    let reply = boss
        .post(&format!("{INTEGRATIONS}/{id}/sync"), json!({}))
        .await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    assert_eq!(reply.json["success"], true, "{}", reply.json);
    assert_eq!(reply.json["synced_count"], 2, "{}", reply.json);
    {
        let calls = mock.lock().expect("mock");
        let invoice_post = calls
            .last("POST", "/v3/company/REALM1/invoice")
            .expect("invoice post");
        assert_eq!(invoice_post.auth.as_deref(), Some("Bearer qb-access"));
        let body = invoice_post.json();
        assert_eq!(body["CustomerRef"]["value"], "CUST1");
        assert_eq!(
            body["Line"][0]["SalesItemLineDetail"]["ItemRef"]["value"],
            "ITEM1"
        );
        assert!(body["Line"][0]["Amount"].is_number());
        let purchase = calls
            .last("POST", "/v3/company/REALM1/purchase")
            .expect("purchase post");
        assert_eq!(purchase.json()["AccountRef"]["value"], "ACC1");
        assert_eq!(calls.count("POST", "/v3/company/REALM1/payment"), 0);
    }
    // An approved paid invoice makes a payment; a second sync skips both.
    app.write(move |tx| {
        tx.execute(
            "UPDATE invoices SET status = 'paid' WHERE id = ?1",
            [invoice],
        )?;
        Ok(())
    })
    .await;
    let second = boss
        .post(&format!("{INTEGRATIONS}/{id}/sync"), json!({}))
        .await;
    assert_eq!(second.status, 200, "{}", second.json);
    {
        let calls = mock.lock().expect("mock");
        assert_eq!(calls.count("POST", "/v3/company/REALM1/purchase"), 1);
        assert_eq!(calls.count("POST", "/v3/company/REALM1/payment"), 1);
    }
}

#[tokio::test]
async fn xero_sync_creates_invoice_and_expense_and_skips_again() {
    let app = app().await;
    let mock = Arc::new(Mutex::new(Mock::default()));
    stand_in(&app, mock.clone()).await;
    let boss = app.admin().await;
    let boss_id = boss.user_id;
    let client = make_client(&app, boss_id, "Client One", "client@example.test").await;
    make_invoice(&app, boss_id, client, "INV-1", "1000000").await;
    let id = app
        .write(|tx| {
            let row = twb_links::store::ensure(tx, "xero", "Xero", None, true)?;
            twb_links::store::save_config(
                tx,
                row.id,
                &json!({"tenant_id": "TENANT1", "sync_invoices": true, "sync_expenses": false}),
            )?;
            Ok(row.id)
        })
        .await;
    set_credentials(&app, id, "xero-access", None, None).await;
    let reply = boss
        .post(&format!("{INTEGRATIONS}/{id}/sync"), json!({}))
        .await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    assert_eq!(reply.json["synced_count"], 1, "{}", reply.json);
    {
        let calls = mock.lock().expect("mock");
        let post = calls
            .last("POST", "/api.xro/2.0/Invoices")
            .expect("xero post");
        assert_eq!(post.form().get("x"), None);
        assert_eq!(post.json()["Invoices"][0]["Type"], "ACCREC");
        assert_eq!(post.json()["Invoices"][0]["Contact"]["Name"], "Client One");
        let headers_ok = calls
            .calls
            .iter()
            .any(|c| c.path.contains("/api.xro/2.0/Invoices"));
        assert!(headers_ok);
    }
    let second = boss
        .post(&format!("{INTEGRATIONS}/{id}/sync"), json!({}))
        .await;
    assert_eq!(second.json["synced_count"], 0, "{}", second.json);
}

#[tokio::test]
async fn sync_errors_resolve_retry_and_are_admin_only() {
    let app = app().await;
    let mock = Arc::new(Mutex::new(Mock::default()));
    stand_in(&app, mock.clone()).await;
    let ann = app.member().await;
    let boss = app.admin().await;
    let error_id = app
        .write(|tx| {
            twb_links::store::record_sync_error(tx, "quickbooks", "invoice", Some(7), "boom")
        })
        .await;
    let list = boss.get(&format!("{INTEGRATIONS}/sync-errors")).await;
    assert_eq!(list.status, 200);
    assert_eq!(list.json["errors"][0]["error_message"], "boom");
    assert_eq!(
        ann.post(
            &format!("{INTEGRATIONS}/sync-errors/{error_id}/resolve"),
            json!({})
        )
        .await
        .status,
        403
    );
    let resolved = boss
        .post(
            &format!("{INTEGRATIONS}/sync-errors/{error_id}/resolve"),
            json!({}),
        )
        .await;
    assert_eq!(resolved.status, 200, "{}", resolved.json);
    assert_eq!(
        boss.get(&format!("{INTEGRATIONS}/sync-errors")).await.json["errors"]
            .as_array()
            .expect("list")
            .len(),
        0
    );
    // Retry without an active integration says so.
    let second = app
        .write(|tx| {
            twb_links::store::record_sync_error(tx, "quickbooks", "invoice", Some(8), "boom2")
        })
        .await;
    let retry = boss
        .post(
            &format!("{INTEGRATIONS}/sync-errors/{second}/retry"),
            json!({}),
        )
        .await;
    assert_eq!(retry.status, 200, "{}", retry.json);
    assert_eq!(retry.json["success"], false);
    // With an active integration, the retry syncs and resolves.
    let id = app
        .write(|tx| {
            let row = twb_links::store::ensure(tx, "quickbooks", "QuickBooks Online", None, true)?;
            twb_links::store::save_config(tx, row.id, &json!({"realm_id": "REALM1"}))?;
            Ok(row.id)
        })
        .await;
    set_credentials(&app, id, "qb-access", None, None).await;
    let retry = boss
        .post(
            &format!("{INTEGRATIONS}/sync-errors/{second}/retry"),
            json!({}),
        )
        .await;
    assert_eq!(retry.status, 200, "{}", retry.json);
    assert_eq!(retry.json["success"], true, "{}", retry.json);
}

#[tokio::test]
async fn reset_and_delete_clear_data_and_global_rows_are_admin_only() {
    let app = app().await;
    let ann = app.member().await;
    let boss = app.admin().await;
    let id = app
        .write(|tx| {
            let row = twb_links::store::ensure(tx, "slack", "Slack", None, true)?;
            twb_links::store::save_config(tx, row.id, &json!({"channel_id": "C1"}))?;
            Ok(row.id)
        })
        .await;
    set_credentials(&app, id, "slack-token", None, None).await;
    assert_eq!(
        ann.post(&format!("{INTEGRATIONS}/{id}/reset"), json!({}))
            .await
            .status,
        403
    );
    assert_eq!(
        ann.post(&format!("{INTEGRATIONS}/{id}/delete"), json!({}))
            .await
            .status,
        403
    );
    assert_eq!(
        ann.delete(&format!("{INTEGRATIONS}/{id}")).await.status,
        403
    );
    let reset = boss
        .post(&format!("{INTEGRATIONS}/{id}/reset"), json!({}))
        .await;
    assert_eq!(reset.status, 200, "{}", reset.json);
    assert_eq!(reset.json["integration"]["is_active"], false);
    assert_eq!(reset.json["integration"]["has_credentials"], false);
    assert!(
        reset.json["integration"]["config"]
            .as_object()
            .map(|m| m.is_empty())
            .unwrap_or(false)
    );
    let delete = boss.delete(&format!("{INTEGRATIONS}/{id}")).await;
    assert_eq!(delete.status, 200, "{}", delete.json);
    assert_eq!(boss.get(&format!("{INTEGRATIONS}/{id}")).await.status, 404);
}

#[tokio::test]
async fn github_connector_config_webhook_timer_and_sync() {
    let app = app().await;
    let mock = Arc::new(Mutex::new(Mock::default()));
    stand_in(&app, mock.clone()).await;
    let ann = app.member().await;
    let ann_id = ann.user_id;
    let project = make_project(
        &app,
        ann_id,
        make_client(&app, ann_id, "Internal", "i@example.test").await,
        "Site",
    )
    .await;
    app.write(move |tx| {
        tx.execute(
            "UPDATE users SET github_username = 'octocat' WHERE id = ?1",
            [ann_id],
        )?;
        Ok(())
    })
    .await;
    let save = ann
        .post(
            "/api/integrations/github/config",
            json!({
                "github_token": "ghp_secret",
                "webhook_secret": "hook-secret",
                "repo_owner": "octo",
                "repo_name": "repo1",
                "default_project_id": project,
                "auto_start_timer": true,
                "label_filter": "bug",
            }),
        )
        .await;
    assert_eq!(save.status, 200, "{}", save.json);
    assert_eq!(save.json["is_active"], true);
    let status = ann.get("/api/integrations/github/status").await;
    assert_eq!(status.status, 200, "{}", status.json);
    assert_eq!(status.json["connected"], true);
    assert_eq!(status.json["has_webhook_secret"], true);
    assert_eq!(status.json["repo_owner"], "octo");
    assert!(!status.json.to_string().contains("ghp_secret"));
    // Test with the stand-in user endpoint.
    let test = ann.post("/api/integrations/github/test", json!({})).await;
    assert_eq!(test.status, 200, "{}", test.json);
    assert_eq!(test.json["success"], true, "{}", test.json);
    // Wrong signature is refused.
    let body = json!({"action": "opened", "issue": {"number": 7, "title": "Fix it", "body": "details", "labels": [{"name": "bug"}]}});
    let raw = body.to_string();
    let wrong = ann
        .clone()
        .with_header("X-GitHub-Event", "issues")
        .with_header("X-Hub-Signature-256", "sha256=deadbeef")
        .send(
            twb_core::axum::http::Method::POST,
            "/api/integrations/github/webhook",
            "application/json",
            raw.clone().into_bytes(),
        )
        .await;
    assert_eq!(wrong.status, 401, "{}", wrong.json);
    // Valid signature creates a task.
    let signature = format!("sha256={}", hmac_hex("hook-secret", raw.as_bytes()));
    let opened = ann
        .clone()
        .with_header("X-GitHub-Event", "issues")
        .with_header("X-Hub-Signature-256", signature.clone())
        .send(
            twb_core::axum::http::Method::POST,
            "/api/integrations/github/webhook",
            "application/json",
            raw.clone().into_bytes(),
        )
        .await;
    assert_eq!(opened.status, 200, "{}", opened.json);
    assert_eq!(opened.json["ok"], true, "{}", opened.json);
    let task_id = opened.json["task_id"].as_i64().expect("task");
    let priority: String = app
        .read(move |r| {
            Ok(
                r.query_row("SELECT priority FROM tasks WHERE id = ?1", [task_id], |x| {
                    x.get(0)
                })?,
            )
        })
        .await;
    assert_eq!(priority, "high");
    // Assigned starts a timer for the linked user.
    let assigned = json!({
        "action": "assigned",
        "issue": {"number": 8, "title": "Timer task"},
        "assignee": {"login": "OctoCat"},
    });
    let raw_assigned = assigned.to_string();
    let signature = format!(
        "sha256={}",
        hmac_hex("hook-secret", raw_assigned.as_bytes())
    );
    let reply = ann
        .clone()
        .with_header("X-GitHub-Event", "issues")
        .with_header("X-Hub-Signature-256", signature.clone())
        .send(
            twb_core::axum::http::Method::POST,
            "/api/integrations/github/webhook",
            "application/json",
            raw_assigned.into_bytes(),
        )
        .await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    assert_eq!(reply.json["ok"], true, "{}", reply.json);
    let active: i64 = app
        .read(move |r| {
            Ok(r.query_row(
                "SELECT count(*) FROM time_entries WHERE user_id = ?1 AND end_time IS NULL",
                [ann_id],
                |x| x.get(0),
            )?)
        })
        .await;
    assert_eq!(active, 1);
    // Closed marks the task done.
    let closed = json!({"action": "closed", "issue": {"number": 7}});
    let raw_closed = closed.to_string();
    let signature = format!("sha256={}", hmac_hex("hook-secret", raw_closed.as_bytes()));
    let reply = ann
        .clone()
        .with_header("X-GitHub-Event", "issues")
        .with_header("X-Hub-Signature-256", signature)
        .send(
            twb_core::axum::http::Method::POST,
            "/api/integrations/github/webhook",
            "application/json",
            raw_closed.into_bytes(),
        )
        .await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    let status_done: String = app
        .read(move |r| {
            Ok(
                r.query_row("SELECT status FROM tasks WHERE id = ?1", [task_id], |x| {
                    x.get(0)
                })?,
            )
        })
        .await;
    assert_eq!(status_done, "done");
    // Sync imports issues with the label filter and skips pull requests.
    let sync = ann.post("/api/integrations/github/sync", json!({})).await;
    assert_eq!(sync.status, 200, "{}", sync.json);
    assert_eq!(sync.json["ok"], true, "{}", sync.json);
    assert_eq!(sync.json["synced"], 1, "{}", sync.json);
    assert_eq!(sync.json["skipped"], 1, "{}", sync.json);
}

#[tokio::test]
async fn slack_bot_signature_slash_commands_test_and_timer_notice() {
    let app = app().await;
    let mock = Arc::new(Mutex::new(Mock::default()));
    stand_in(&app, mock.clone()).await;
    let ann = app.member().await;
    let ann_id = ann.user_id;
    let client = make_client(&app, ann_id, "Internal", "i@example.test").await;
    make_project(&app, ann_id, client, "Alpha").await;
    let save = ann
        .post(
            "/api/integrations/slack/config",
            json!({
                "bot_token": "xoxb-secret",
                "signing_secret": "sign-secret",
                "channel_id": "C1",
                "notify_on_start": true,
                "daily_summary": false,
                "linked_slack_user_id": "U9",
            }),
        )
        .await;
    assert_eq!(save.status, 200, "{}", save.json);
    assert_eq!(save.json["is_active"], true);
    let status = ann.get("/api/integrations/slack/status").await;
    assert_eq!(status.status, 200, "{}", status.json);
    assert_eq!(status.json["connected"], true);
    assert_eq!(status.json["has_signing_secret"], true);
    assert!(
        status.json["events_url"]
            .as_str()
            .unwrap_or("")
            .ends_with("/api/integrations/slack/events")
    );
    // Slash command with valid signature.
    let body = "command=%2Ftt&user_id=U9&channel_id=C1&text=status";
    let timestamp = "1772618400"; // 2026-03-04T10:00:00Z
    let base = format!("v0:{timestamp}:{body}");
    let signature = format!("v0={}", hmac_hex("sign-secret", base.as_bytes()));
    let reply = ann
        .clone()
        .with_header("X-Slack-Signature", signature.clone())
        .with_header("X-Slack-Request-Timestamp", timestamp)
        .send(
            twb_core::axum::http::Method::POST,
            "/api/integrations/slack/events",
            "application/x-www-form-urlencoded",
            body.as_bytes().to_vec(),
        )
        .await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    assert_eq!(reply.json["response_type"], "ephemeral");
    assert_eq!(reply.json["text"], "No active timer.");
    // Wrong signature is refused.
    let bad = ann
        .clone()
        .with_header("X-Slack-Signature", "v0=bad")
        .with_header("X-Slack-Request-Timestamp", timestamp)
        .send(
            twb_core::axum::http::Method::POST,
            "/api/integrations/slack/events",
            "application/x-www-form-urlencoded",
            body.as_bytes().to_vec(),
        )
        .await;
    assert_eq!(bad.status, 401);
    // URL verification challenge.
    let challenge_body = json!({"type": "url_verification", "challenge": "abc123"}).to_string();
    let base = format!("v0:{timestamp}:{challenge_body}");
    let signature = format!("v0={}", hmac_hex("sign-secret", base.as_bytes()));
    let challenge = ann
        .clone()
        .with_header("X-Slack-Signature", signature)
        .with_header("X-Slack-Request-Timestamp", timestamp)
        .send(
            twb_core::axum::http::Method::POST,
            "/api/integrations/slack/events",
            "application/json",
            challenge_body.into_bytes(),
        )
        .await;
    assert_eq!(challenge.status, 200, "{}", challenge.json);
    assert_eq!(challenge.json["challenge"], "abc123");
    // Test message goes to chat.postMessage.
    let test = ann.post("/api/integrations/slack/test", json!({})).await;
    assert_eq!(test.status, 200, "{}", test.json);
    assert_eq!(test.json["ok"], true, "{}", test.json);
    assert_eq!(
        mock.lock().expect("mock").count("POST", "chat.postMessage"),
        1
    );
    // Starting a timer through the time door notifies the channel.
    let timer = ann
        .post("/api/v1/timer/start", json!({"project_id": 1}))
        .await;
    assert_eq!(timer.status, 201, "{}", timer.json);
    let calls = mock.lock().expect("mock");
    assert_eq!(calls.count("POST", "chat.postMessage"), 2);
    let last = calls.last("POST", "chat.postMessage").expect("post");
    assert!(
        last.json()["text"]
            .as_str()
            .unwrap_or("")
            .contains("started a timer")
    );
}

#[tokio::test]
async fn teams_bot_checks_auth_replies_and_rate_limits() {
    let app = app().await;
    let key = test_key();
    let mock = Arc::new(Mutex::new(Mock {
        teams_jwk: Some(public_jwk(&key, "a")),
        teams_jwk2: Some(public_jwk(&key, "b")),
        ..Mock::default()
    }));
    stand_in(&app, mock.clone()).await;
    set_setting(&app, "microsoft_teams_client_id", "BOT-APP-ID").await;
    let ann = app.member().await;
    let unauthenticated = app.anonymous();
    let no_auth = unauthenticated
        .post(
            "/api/integrations/teams/bot/messages",
            json!({"type": "message", "text": "status"}),
        )
        .await;
    assert_eq!(no_auth.status, 401, "{}", no_auth.json);
    let now = 1_772_618_400i64; // 2026-03-04T10:00:00Z
    let service_url = "https://smba.trafficmanager.net/teams/";
    let claims = json!({
        "iss": "https://api.botframework.com",
        "aud": "BOT-APP-ID",
        "exp": now + 3600,
        "nbf": now - 60,
        "serviceUrl": service_url,
        "channelId": "msteams",
    });
    let auth = format!("Bearer {}", teams_token(&key, "a", &claims, "RS256"));
    let activity = json!({
        "type": "message",
        "id": "a1",
        "conversation": {"id": "conv-1"},
        "from": {"email": "member1@example.test"},
        "serviceUrl": service_url,
        "text": "<at>Time Will Bill</at> /tt status",
    });
    let reply = unauthenticated
        .clone()
        .with_header("Authorization", auth.clone())
        .post("/api/integrations/teams/bot/messages", activity.clone())
        .await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    let text = reply.json["text"].as_str().unwrap_or("");
    assert!(
        text.contains("No active timer") || text.contains("Available commands"),
        "{text}"
    );
    // The key document is cached: a second valid call does not fetch it again.
    let second = unauthenticated
        .clone()
        .with_header("Authorization", auth.clone())
        .post("/api/integrations/teams/bot/messages", activity.clone())
        .await;
    assert_eq!(second.status, 200, "{}", second.json);
    assert_eq!(mock.lock().expect("mock").teams_keys_calls, 1);
    // A new key id makes the cache fetch the key document again (key rotation).
    mock.lock().expect("mock").teams_second_key = true;
    let rotated = format!("Bearer {}", teams_token(&key, "b", &claims, "RS256"));
    let with_new = unauthenticated
        .clone()
        .with_header("Authorization", rotated)
        .post("/api/integrations/teams/bot/messages", activity.clone())
        .await;
    assert_eq!(with_new.status, 200, "{}", with_new.json);
    assert_eq!(mock.lock().expect("mock").teams_keys_calls, 2);
    // Bad tokens are refused.
    let claim_with = |key_name: &str, value: Value| {
        let mut obj = claims.as_object().expect("object").clone();
        obj.insert(key_name.to_owned(), value);
        Value::Object(obj)
    };
    let bad_cases = vec![
        ("Bearer token-1".to_owned(), activity.clone()),
        (
            format!("Bearer {}", teams_token(&key, "a", &claims, "none")),
            activity.clone(),
        ),
        (
            format!(
                "Bearer {}",
                teams_token(
                    &key,
                    "a",
                    &claim_with("iss", json!("https://other.test")),
                    "RS256"
                )
            ),
            activity.clone(),
        ),
        (
            format!(
                "Bearer {}",
                teams_token(&key, "a", &claim_with("aud", json!("OTHER")), "RS256")
            ),
            activity.clone(),
        ),
        (
            format!(
                "Bearer {}",
                teams_token(&key, "a", &claim_with("exp", json!(now - 1000)), "RS256")
            ),
            activity.clone(),
        ),
        (
            format!(
                "Bearer {}",
                teams_token(&key, "a", &claim_with("nbf", json!(now + 1000)), "RS256")
            ),
            activity.clone(),
        ),
        (
            format!(
                "Bearer {}",
                teams_token(
                    &key,
                    "a",
                    &claim_with("serviceUrl", json!("https://evil.test/")),
                    "RS256"
                )
            ),
            activity.clone(),
        ),
        (
            format!("Bearer {}", teams_token(&key, "z", &claims, "RS256")),
            activity.clone(),
        ),
    ];
    for (auth, act) in bad_cases {
        let refused = unauthenticated
            .clone()
            .with_header("Authorization", auth)
            .post("/api/integrations/teams/bot/messages", act)
            .await;
        assert_eq!(refused.status, 401, "{}", refused.json);
    }
    // An activity without serviceUrl or a tampered signature is refused too.
    let no_url = json!({
        "type": "message",
        "id": "a1",
        "conversation": {"id": "conv-1"},
        "text": "status",
    });
    assert_eq!(
        unauthenticated
            .clone()
            .with_header("Authorization", auth.clone())
            .post("/api/integrations/teams/bot/messages", no_url)
            .await
            .status,
        401
    );
    let mut tampered = auth.clone();
    tampered.push('x');
    assert_eq!(
        unauthenticated
            .clone()
            .with_header("Authorization", tampered)
            .post("/api/integrations/teams/bot/messages", activity.clone())
            .await
            .status,
        401
    );
    // Rate limit after twenty messages in the same conversation.
    let mut last = 200;
    for _ in 0..21 {
        last = unauthenticated
            .clone()
            .with_header("Authorization", auth.clone())
            .post("/api/integrations/teams/bot/messages", activity.clone())
            .await
            .status;
    }
    assert_eq!(last, 429);
    let _ = ann;
}

#[tokio::test]
async fn teams_bot_refuses_when_keys_cannot_be_read() {
    let app = app().await;
    let key = test_key();
    let mock = Arc::new(Mutex::new(Mock {
        teams_jwk: Some(public_jwk(&key, "a")),
        teams_keys_fail: true,
        ..Mock::default()
    }));
    stand_in(&app, mock.clone()).await;
    set_setting(&app, "microsoft_teams_client_id", "BOT-APP-ID").await;
    let now = 1_772_618_400i64;
    let service_url = "https://smba.trafficmanager.net/teams/";
    let claims = json!({
        "iss": "https://api.botframework.com",
        "aud": "BOT-APP-ID",
        "exp": now + 3600,
        "nbf": now - 60,
        "serviceUrl": service_url,
    });
    let auth = format!("Bearer {}", teams_token(&key, "a", &claims, "RS256"));
    let activity = json!({
        "type": "message",
        "id": "a1",
        "conversation": {"id": "conv-1"},
        "serviceUrl": service_url,
        "text": "/tt status",
    });
    let refused = app
        .anonymous()
        .with_header("Authorization", auth)
        .post("/api/integrations/teams/bot/messages", activity)
        .await;
    assert_eq!(refused.status, 401, "{}", refused.json);
}

#[tokio::test]
async fn jira_sync_and_webhook_update_one_task() {
    let app = app().await;
    let mock = Arc::new(Mutex::new(Mock::default()));
    stand_in(&app, mock.clone()).await;
    let boss = app.admin().await;
    boss.post(
        &format!("{INTEGRATIONS}/jira/manage"),
        json!({"action": "update_credentials", "jira_client_id": "jira-client", "jira_client_secret": "jira-secret"}),
    )
    .await;
    let id = app
        .write(|tx| {
            let row = twb_links::store::ensure(tx, "jira", "Jira", None, true)?;
            twb_links::store::save_config(
                tx,
                row.id,
                &json!({"jira_url": "https://jira.example.test", "auto_sync": true, "webhook_secret": "jira-hook"}),
            )?;
            Ok(row.id)
        })
        .await;
    set_credentials(&app, id, "jira-access", None, None).await;
    let sync = boss
        .post(&format!("{INTEGRATIONS}/{id}/sync"), json!({}))
        .await;
    assert_eq!(sync.status, 200, "{}", sync.json);
    assert_eq!(sync.json["synced_count"], 1, "{}", sync.json);
    let tasks: i64 = app
        .read(|r| Ok(r.query_row("SELECT count(*) FROM tasks", [], |x| x.get::<_, i64>(0))?))
        .await;
    assert_eq!(tasks, 1);
    let project_ref: String = app
        .read(|r| {
            Ok(r.query_row(
                "SELECT custom_fields FROM projects ORDER BY id LIMIT 1",
                [],
                |x| x.get::<_, String>(0),
            )?)
        })
        .await;
    assert!(project_ref.contains("\"source\":\"jira\""));
    // Webhook with a valid signature updates the same task (auto_sync runs sync_issue).
    let body =
        json!({"webhookEvent": "jira:issue_updated", "issue": {"key": "PROJ-1"}}).to_string();
    let signature = hmac_hex("jira-hook", body.as_bytes());
    let reply = app
        .anonymous()
        .with_header("X-Hub-Signature-256", format!("sha256={signature}"))
        .send(
            twb_core::axum::http::Method::POST,
            &format!("{INTEGRATIONS}/jira/webhook"),
            "application/json",
            body.clone().into_bytes(),
        )
        .await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    assert_eq!(reply.json["success"], true, "{}", reply.json);
    let tasks_after: i64 = app
        .read(|r| Ok(r.query_row("SELECT count(*) FROM tasks", [], |x| x.get::<_, i64>(0))?))
        .await;
    assert_eq!(tasks_after, 1);
    let status: String = app
        .read(|r| {
            Ok(r.query_row("SELECT status FROM tasks LIMIT 1", [], |x| {
                x.get::<_, String>(0)
            })?)
        })
        .await;
    assert_eq!(status, "done");
    // Wrong signature does not run.
    let reply = app
        .anonymous()
        .with_header("X-Hub-Signature-256", "sha256=bad")
        .send(
            twb_core::axum::http::Method::POST,
            &format!("{INTEGRATIONS}/jira/webhook"),
            "application/json",
            body.into_bytes(),
        )
        .await;
    assert_eq!(reply.json["success"], false, "{}", reply.json);
}

#[tokio::test]
async fn activitywatch_setup_sync_review_inbox_and_rules() {
    let app = app().await;
    let mock = Arc::new(Mutex::new(Mock::default()));
    stand_in(&app, mock.clone()).await;
    set_setting(&app, "allow_private_addresses", "true").await;
    let ann = app.member().await;
    let ann_id = ann.user_id;
    let client = make_client(&app, ann_id, "Internal", "i@example.test").await;
    let project = make_project(&app, ann_id, client, "Coding").await;
    let setup = ann
        .post(
            &format!("{INTEGRATIONS}/activitywatch/setup"),
            json!({
                "server_url": "http://127.0.0.1:5600",
                "default_project_id": project,
                "lookback_days": 7,
                "min_duration_seconds": 30,
                "review_mode": false,
            }),
        )
        .await;
    assert_eq!(setup.status, 200, "{}", setup.json);
    assert_eq!(setup.json["test"]["success"], true, "{}", setup.json);
    let integration_id = setup.json["integration"]["id"].as_i64().expect("id");
    let buckets = ann.get("/api/integrations/activitywatch/buckets").await;
    assert_eq!(buckets.status, 200, "{}", buckets.json);
    assert_eq!(
        buckets.json["buckets"].as_array().expect("buckets").len(),
        2
    );
    // A rule maps the editor to the project and non-billable.
    let rule = ann
        .post(
            &format!("{INTEGRATIONS}/activitywatch/rules"),
            json!({"name": "Editor", "pattern_type": "app", "pattern_value": "VS Code", "project_id": project, "billable": false}),
        )
        .await;
    assert_eq!(rule.status, 201, "{}", rule.json);
    let empty = ann
        .post(
            &format!("{INTEGRATIONS}/activitywatch/rules"),
            json!({"name": "Bad", "pattern_type": "app", "pattern_value": ""}),
        )
        .await;
    assert_eq!(empty.status, 400);
    let sync = ann
        .post(&format!("{INTEGRATIONS}/{integration_id}/sync"), json!({}))
        .await;
    assert_eq!(sync.status, 200, "{}", sync.json);
    assert_eq!(sync.json["imported"], 2, "{}", sync.json);
    let entries: Vec<(i64, Option<i64>, bool)> = app
        .read(move |r| {
            let mut q = r.prepare("SELECT cast(duration_seconds as integer), project_id, billable FROM time_entries ORDER BY start_time")?;
            let rows = q.query_map([], |x| Ok((x.get(0)?, x.get(1)?, x.get(2)?)))?;
            Ok(rows.collect::<std::result::Result<Vec<_>, _>>()?)
        })
        .await;
    assert_eq!(entries.len(), 2);
    assert_eq!(entries[0].1, Some(project));
    assert!(!entries[0].2);
    // A second sync does not import the same events again.
    let again = ann
        .post(&format!("{INTEGRATIONS}/{integration_id}/sync"), json!({}))
        .await;
    assert_eq!(again.json["imported"], 0, "{}", again.json);
    // Review mode queues events; the inbox approves or discards them.
    let mut cfg: Value = app
        .read(move |r| twb_links::store::find_opened(r, integration_id))
        .await
        .expect("some")
        .config;
    if let Some(map) = cfg.as_object_mut() {
        map.insert("review_mode".into(), json!(true));
    }
    app.write(move |tx| twb_links::store::save_config(tx, integration_id, &cfg))
        .await;
    app.write(|tx| {
        tx.execute("DELETE FROM integration_external_event_links", [])?;
        tx.execute("DELETE FROM time_entries", [])?;
        Ok(())
    })
    .await;
    let queued = ann
        .post(&format!("{INTEGRATIONS}/{integration_id}/sync"), json!({}))
        .await;
    assert_eq!(queued.json["imported"], 2, "{}", queued.json);
    let inbox = ann
        .get(&format!("{INTEGRATIONS}/activitywatch/inbox"))
        .await;
    assert_eq!(inbox.status, 200, "{}", inbox.json);
    let items = inbox.json["items"].as_array().expect("items").clone();
    assert_eq!(items.len(), 2);
    let first = items[0]["id"].as_i64().expect("id");
    let second = items[1]["id"].as_i64().expect("id");
    let approve = ann
        .post(
            &format!("{INTEGRATIONS}/activitywatch/inbox/{first}/approve"),
            json!({}),
        )
        .await;
    assert_eq!(approve.status, 200, "{}", approve.json);
    let discard = ann
        .post(
            &format!("{INTEGRATIONS}/activitywatch/inbox/{second}/discard"),
            json!({}),
        )
        .await;
    assert_eq!(discard.status, 200, "{}", discard.json);
    let entries_after: i64 = app
        .read(|r| {
            Ok(r.query_row("SELECT count(*) FROM time_entries", [], |x| {
                x.get::<_, i64>(0)
            })?)
        })
        .await;
    assert_eq!(entries_after, 1);
    // Rule delete needs the owner.
    let rule_id = rule.json["rule"]["id"].as_i64().expect("rule id");
    let bob = app.member().await;
    assert_eq!(
        bob.post(
            &format!("{INTEGRATIONS}/activitywatch/rules/{rule_id}/delete"),
            json!({})
        )
        .await
        .status,
        404
    );
    assert_eq!(
        ann.post(
            &format!("{INTEGRATIONS}/activitywatch/rules/{rule_id}/delete"),
            json!({})
        )
        .await
        .status,
        200
    );
}

#[tokio::test]
async fn payroll_templates_seed_builtin_and_are_admin_only() {
    let app = app().await;
    let ann = app.member().await;
    let boss = app.admin().await;
    let list = ann.get("/api/v1/payroll-templates").await;
    assert_eq!(list.status, 200, "{}", list.json);
    let templates = list.json["templates"].as_array().expect("templates");
    assert!(templates.iter().any(|t| t["name"] == "Generic Payroll"
        && t["is_builtin"] == true
        && t["is_default"] == true));
    assert_eq!(
        ann.post("/api/v1/payroll-templates", json!({"name": "Mine"}))
            .await
            .status,
        403
    );
    let created = boss
        .post(
            "/api/v1/payroll-templates",
            json!({"name": "Monthly", "columns": "user_id, hours, amount", "grouping": "project", "format": "xlsx", "delimiter": ";", "is_default": false}),
        )
        .await;
    assert_eq!(created.status, 201, "{}", created.json);
    let template_id = created.json["template"]["id"].as_i64().expect("id");
    assert_eq!(created.json["template"]["columns"][2], "amount");
    let edit = boss
        .put(
            &format!("/api/v1/payroll-templates/{template_id}"),
            json!({"name": "Monthly 2", "is_default": true}),
        )
        .await;
    assert_eq!(edit.status, 200, "{}", edit.json);
    assert_eq!(edit.json["template"]["name"], "Monthly 2");
    let builtin_id = templates
        .iter()
        .find(|t| t["name"] == "Generic Payroll")
        .and_then(|t| t["id"].as_i64())
        .expect("builtin");
    let no = boss
        .post(
            &format!("/api/v1/payroll-templates/{builtin_id}/delete"),
            json!({}),
        )
        .await;
    assert_eq!(no.status, 409, "{}", no.json);
    let deleted = boss
        .post(
            &format!("/api/v1/payroll-templates/{template_id}/delete"),
            json!({}),
        )
        .await;
    assert_eq!(deleted.status, 200, "{}", deleted.json);
    let list = boss.get("/api/v1/payroll-templates").await;
    let templates = list.json["templates"].as_array().expect("templates");
    assert!(
        templates
            .iter()
            .any(|t| t["name"] == "Generic Payroll" && t["is_default"] == true)
    );
}

#[tokio::test]
async fn payroll_settings_are_saved_from_named_form_fields() {
    let app = app().await;
    let boss = app.admin().await;
    let manage = boss.get(&format!("{INTEGRATIONS}/gusto/manage")).await;
    assert_eq!(manage.status, 200, "{}", manage.json);
    let users = manage.json["users"]
        .as_array()
        .expect("people for the mapping");
    assert!(
        users.iter().any(|u| u["id"].as_i64() == Some(boss.user_id)),
        "{users:?}"
    );
    // The screen sends the mapping built from its named fields as an object.
    let saved = boss
        .post(
            &format!("{INTEGRATIONS}/gusto/manage"),
            json!({
                "action": "update_config",
                "company_uuid": "COMP1",
                "employee_mapping": {"2": {"employee_uuid": "E-1", "job_uuid": "J-1"}},
            }),
        )
        .await;
    assert_eq!(saved.status, 200, "{}", saved.json);
    let after = boss.get(&format!("{INTEGRATIONS}/gusto/manage")).await;
    let config = &after.json["integration"]["config"];
    assert_eq!(config["company_uuid"], "COMP1");
    assert_eq!(
        config["employee_mapping"],
        json!({"2": {"employee_uuid": "E-1", "job_uuid": "J-1"}})
    );
    // A clear mapping is kept as an empty object.
    let cleared = boss
        .post(
            &format!("{INTEGRATIONS}/gusto/manage"),
            json!({"action": "update_config", "employee_mapping": {}}),
        )
        .await;
    assert_eq!(cleared.status, 200, "{}", cleared.json);
    let after = boss.get(&format!("{INTEGRATIONS}/gusto/manage")).await;
    assert_eq!(
        after.json["integration"]["config"]["employee_mapping"],
        json!({})
    );
}

#[tokio::test]
async fn payroll_push_posts_hours_and_writes_a_log() {
    let app = app().await;
    let mock = Arc::new(Mutex::new(Mock::default()));
    stand_in(&app, mock.clone()).await;
    let boss = app.admin().await;
    let boss_id = boss.user_id;
    let client = make_client(&app, boss_id, "Internal", "i@example.test").await;
    let project = make_project(&app, boss_id, client, "P").await;
    make_time_entry(&app, boss_id, Some(project), 7200).await;
    let gusto = app
        .write(move |tx| {
            let row = twb_links::store::ensure(tx, "gusto", "Gusto", None, true)?;
            let mapping =
                json!({boss_id.to_string(): {"employee_uuid": "EMP1", "job_uuid": "JOB1"}});
            twb_links::store::save_config(
                tx,
                row.id,
                &json!({"company_uuid": "COMP1", "employee_mapping": mapping}),
            )?;
            Ok(row.id)
        })
        .await;
    set_credentials(&app, gusto, "gusto-access", None, None).await;
    let push = boss
        .post(
            "/api/v1/payroll-sync",
            json!({"provider": "gusto", "start_date": "2026-03-01", "end_date": "2026-03-07"}),
        )
        .await;
    assert_eq!(push.status, 200, "{}", push.json);
    assert_eq!(push.json["success"], true, "{}", push.json);
    assert_eq!(push.json["synced"], 1, "{}", push.json);
    assert_eq!(push.json["log"]["external_batch_id"], "GUSTO-BATCH-1");
    assert_eq!(push.json["log"]["hours_total"], 2);
    let call = mock
        .lock()
        .expect("mock")
        .last("POST", "/payrolls")
        .expect("payrolls");
    assert_eq!(call.json()["off_cycle"], true);
    assert_eq!(call.json()["employee_uuids"][0], "EMP1");
    let update = mock
        .lock()
        .expect("mock")
        .last("PUT", "/payrolls/GUSTO-BATCH-1")
        .expect("payroll update");
    assert_eq!(
        update.json()["employee_compensations"][0]["hourly_compensations"][0]["hours"],
        "2"
    );
    // A failed push is logged as failed. A repeat of the same period needs a clear yes.
    mock.lock().expect("mock").fail_gusto = true;
    let failed = boss
        .post(
            "/api/v1/payroll-sync",
            json!({"provider": "gusto", "start_date": "2026-03-01", "end_date": "2026-03-07", "confirm": true}),
        )
        .await;
    assert_eq!(failed.status, 200, "{}", failed.json);
    assert_eq!(failed.json["success"], false, "{}", failed.json);
    assert_eq!(failed.json["log"]["status"], "failed");
    // ADP push.
    let adp = app
        .write(move |tx| {
            let row = twb_links::store::ensure(tx, "adp", "ADP Workforce Now", None, true)?;
            let mapping =
                json!({boss_id.to_string(): {"associate_oid": "OID1", "payroll_file_number": "003001"}});
            twb_links::store::save_config(
                tx,
                row.id,
                &json!({
                    "payroll_group_code": "G1",
                    "payroll_processing_job_id": "JOB123",
                    "employee_mapping": mapping,
                }),
            )?;
            Ok(row.id)
        })
        .await;
    set_credentials(&app, adp, "adp-access", None, None).await;
    let push = boss
        .post(
            "/api/v1/payroll-sync",
            json!({"provider": "adp", "start_date": "2026-03-01", "end_date": "2026-03-07"}),
        )
        .await;
    assert_eq!(push.status, 200, "{}", push.json);
    assert_eq!(push.json["success"], true, "{}", push.json);
    assert_eq!(push.json["log"]["external_batch_id"], "ADP-BATCH-1");
    let adp_call = mock
        .lock()
        .expect("mock")
        .last("POST", "/pay-data-input.add")
        .expect("adp add");
    assert_eq!(
        adp_call.json()["events"][0]["data"]["eventContext"]["payrollProcessingJobID"],
        "JOB123"
    );
    // Bad input and permissions.
    assert_eq!(
        boss.post(
            "/api/v1/payroll-sync",
            json!({"provider": "nope", "start_date": "2026-03-01", "end_date": "2026-03-07"})
        )
        .await
        .status,
        400
    );
    assert_eq!(
        app.member()
            .await
            .post(
                "/api/v1/payroll-sync",
                json!({"provider": "gusto", "start_date": "2026-03-01", "end_date": "2026-03-07"})
            )
            .await
            .status,
        403
    );
}

#[tokio::test]
async fn gmail_sync_matches_crm_and_stores_threads_once() {
    let app = app().await;
    let mock = Arc::new(Mutex::new(Mock::default()));
    stand_in(&app, mock.clone()).await;
    let boss = app.admin().await;
    let boss_id = boss.user_id;
    let client = make_client(&app, boss_id, "Client One", "client@example.test").await;
    app.write(move |tx| {
        tx.execute(
            "INSERT INTO contacts (client_id, first_name, last_name, email, created_by, created_at, updated_at)
             VALUES (?1, 'Jane', '', 'client@example.test', ?2, '2026-03-01T08:00:00Z', '2026-03-01T08:00:00Z')",
            twb_core::rusqlite::params![client, boss_id],
        )?;
        tx.execute(
            "INSERT INTO deals (client_id, contact_id, name, status, created_by, created_at, updated_at)
             VALUES (?1, (SELECT id FROM contacts LIMIT 1), 'Deal', 'open', ?2, '2026-03-01T08:00:00Z', '2026-03-01T08:00:00Z')",
            twb_core::rusqlite::params![client, boss_id],
        )?;
        Ok(())
    })
    .await;
    let id = app
        .write(|tx| {
            let row = twb_links::store::ensure(tx, "gmail", "Gmail", None, true)?;
            twb_links::store::save_config(tx, row.id, &json!({"auto_sync": true}))?;
            Ok(row.id)
        })
        .await;
    set_credentials(&app, id, "gmail-access", None, None).await;
    let sync = boss
        .post(&format!("{INTEGRATIONS}/{id}/sync"), json!({}))
        .await;
    assert_eq!(sync.status, 200, "{}", sync.json);
    assert_eq!(sync.json["success"], true, "{}", sync.json);
    assert_eq!(sync.json["synced_count"], 1, "{}", sync.json);
    let (client_id, deal_id): (Option<i64>, Option<i64>) = app
        .read(|r| {
            Ok(r.query_row(
                "SELECT client_id, deal_id FROM email_threads LIMIT 1",
                [],
                |x| Ok((x.get(0)?, x.get(1)?)),
            )?)
        })
        .await;
    assert_eq!(client_id, Some(client));
    assert!(deal_id.is_some());
    let messages: i64 = app
        .read(|r| {
            Ok(r.query_row("SELECT count(*) FROM email_messages", [], |x| {
                x.get::<_, i64>(0)
            })?)
        })
        .await;
    assert_eq!(messages, 1);
    let again = boss
        .post(&format!("{INTEGRATIONS}/{id}/sync"), json!({}))
        .await;
    assert_eq!(again.json["success"], true, "{}", again.json);
    let messages_after: i64 = app
        .read(|r| {
            Ok(r.query_row("SELECT count(*) FROM email_messages", [], |x| {
                x.get::<_, i64>(0)
            })?)
        })
        .await;
    assert_eq!(messages_after, 1);
}

#[tokio::test]
async fn outlook_sync_matches_crm_and_stores_threads_once() {
    let app = app().await;
    let mock = Arc::new(Mutex::new(Mock::default()));
    stand_in(&app, mock.clone()).await;
    let boss = app.admin().await;
    let boss_id = boss.user_id;
    let client = make_client(&app, boss_id, "Client Two", "client2@example.test").await;
    app.write(move |tx| {
        tx.execute(
            "INSERT INTO contacts (client_id, first_name, last_name, email, created_by, created_at, updated_at)
             VALUES (?1, 'Jane', '', 'client2@example.test', ?2, '2026-03-01T08:00:00Z', '2026-03-01T08:00:00Z')",
            twb_core::rusqlite::params![client, boss_id],
        )?;
        tx.execute(
            "INSERT INTO deals (client_id, contact_id, name, status, created_by, created_at, updated_at)
             VALUES (?1, (SELECT id FROM contacts LIMIT 1), 'Deal', 'open', ?2, '2026-03-01T08:00:00Z', '2026-03-01T08:00:00Z')",
            twb_core::rusqlite::params![client, boss_id],
        )?;
        Ok(())
    })
    .await;
    let id = app
        .write(|tx| {
            let row = twb_links::store::ensure(tx, "outlook_email", "Outlook Email", None, true)?;
            twb_links::store::save_config(tx, row.id, &json!({"auto_sync": true}))?;
            Ok(row.id)
        })
        .await;
    set_credentials(&app, id, "outlook-access", None, None).await;
    let sync = boss
        .post(&format!("{INTEGRATIONS}/{id}/sync"), json!({}))
        .await;
    assert_eq!(sync.status, 200, "{}", sync.json);
    assert_eq!(sync.json["success"], true, "{}", sync.json);
    assert_eq!(sync.json["synced_count"], 1, "{}", sync.json);
    let (provider, subject, client_id, deal_id): (String, String, Option<i64>, Option<i64>) = app
        .read(|r| {
            Ok(r.query_row(
                "SELECT provider, subject, client_id, deal_id FROM email_threads LIMIT 1",
                [],
                |x| Ok((x.get(0)?, x.get(1)?, x.get(2)?, x.get(3)?)),
            )?)
        })
        .await;
    assert_eq!(provider, "outlook");
    assert_eq!(subject, "Outlook hi");
    assert_eq!(client_id, Some(client));
    assert!(deal_id.is_some(), "the single open deal of the client");
    let messages: i64 = app
        .read(|r| {
            Ok(r.query_row("SELECT count(*) FROM email_messages", [], |x| {
                x.get::<_, i64>(0)
            })?)
        })
        .await;
    assert_eq!(messages, 1);
    let again = boss
        .post(&format!("{INTEGRATIONS}/{id}/sync"), json!({}))
        .await;
    assert_eq!(again.json["success"], true, "{}", again.json);
    let messages_after: i64 = app
        .read(|r| {
            Ok(r.query_row("SELECT count(*) FROM email_messages", [], |x| {
                x.get::<_, i64>(0)
            })?)
        })
        .await;
    assert_eq!(messages_after, 1);
}

#[tokio::test]
async fn dexxter_and_datev_exports_are_built_and_downloadable() {
    let app = app().await;
    set_setting(&app, "company_name", "Test Office").await;
    set_setting(&app, "company_tax_id", "BE123456789").await;
    let boss = app.admin().await;
    let boss_id = boss.user_id;
    let client = make_client(&app, boss_id, "Client One", "client@example.test").await;
    app.write(move |tx| {
        tx.execute(
            "UPDATE clients SET vat_id = 'BE0999999999' WHERE id = ?1",
            [client],
        )?;
        Ok(())
    })
    .await;
    make_invoice(&app, boss_id, client, "INV-2026-1", "1210000").await;
    let dexxter = app
        .write(|tx| {
            let row = twb_links::store::ensure(tx, "dexxter", "Dexxter", None, true)?;
            twb_links::store::save_config(
                tx,
                row.id,
                &json!({"include_ubl": true, "include_previously_exported": false}),
            )?;
            twb_links::store::save_credentials(
                tx,
                row.id,
                twb_links::store::NewCredentials {
                    access_token: Some("dexxter-file-export".into()),
                    token_type: Some("none".into()),
                    ..Default::default()
                },
            )?;
            Ok(row.id)
        })
        .await;
    let sync = boss
        .post(&format!("{INTEGRATIONS}/{dexxter}/sync"), json!({}))
        .await;
    assert_eq!(sync.status, 200, "{}", sync.json);
    assert_eq!(sync.json["success"], true, "{}", sync.json);
    assert_eq!(sync.json["synced_count"], 1, "{}", sync.json);
    let filename = sync.json["filename"].as_str().expect("filename");
    assert!(filename.ends_with(".zip"));
    let download = boss
        .get(&format!("{INTEGRATIONS}/{dexxter}/export/download"))
        .await;
    assert_eq!(download.status, 200);
    assert!(download.body.starts_with(b"PK\x03\x04"), "not a zip");
    let zip_text = String::from_utf8_lossy(&download.body);
    assert!(zip_text.contains("manifest.csv"));
    assert!(zip_text.contains("INV-2026-1"));
    // A second sync has nothing new.
    let again = boss
        .post(&format!("{INTEGRATIONS}/{dexxter}/sync"), json!({}))
        .await;
    assert_eq!(again.json["synced_count"], 0, "{}", again.json);
    // DATEV builds the EXTF CSV.
    let datev = app
        .write(|tx| {
            let row = twb_links::store::ensure(tx, "datev", "DATEV", None, true)?;
            twb_links::store::save_config(
                tx,
                row.id,
                &json!({"consultant_number": "12345", "client_number": "67890", "account_revenue": "8400", "account_receivable": "10000"}),
            )?;
            Ok(row.id)
        })
        .await;
    let sync = boss
        .post(&format!("{INTEGRATIONS}/{datev}/sync"), json!({}))
        .await;
    assert_eq!(sync.status, 200, "{}", sync.json);
    assert_eq!(sync.json["synced_count"], 1, "{}", sync.json);
    let download = boss
        .get(&format!("{INTEGRATIONS}/{datev}/export/download"))
        .await;
    assert_eq!(download.status, 200);
    let text = download.text();
    assert!(text.contains("EXTF"));
    assert!(text.contains("Buchungsstapel"));
    assert!(text.contains("121,00"));
    assert!(text.contains("INV-2026-1"));
}

#[tokio::test]
async fn webhooks_reject_unknown_or_signature_mismatch_and_log_good_ones() {
    let app = app().await;
    let boss = app.admin().await;
    let anonymous = app.anonymous();
    let unknown = anonymous
        .post(&format!("{INTEGRATIONS}/nope/webhook"), json!({}))
        .await;
    assert_eq!(unknown.status, 404, "{}", unknown.json);
    let none = anonymous
        .post(&format!("{INTEGRATIONS}/github/webhook"), json!({}))
        .await;
    assert_eq!(none.status, 404);
    let id = app
        .write(|tx| {
            let row = twb_links::store::ensure(tx, "github", "GitHub", None, true)?;
            twb_links::store::save_config(tx, row.id, &json!({"webhook_secret": "gh-secret"}))?;
            twb_links::store::set_active(tx, row.id, true, None)?;
            Ok(row.id)
        })
        .await;
    let body = json!({"action": "opened", "issue": {"number": 3}, "repository": {"full_name": "octo/repo"}}).to_string();
    let signature = format!("sha256={}", hmac_hex("gh-secret", body.as_bytes()));
    let good = anonymous
        .clone()
        .with_header("X-Hub-Signature-256", signature)
        .with_header("X-GitHub-Event", "issues")
        .send(
            twb_core::axum::http::Method::POST,
            &format!("{INTEGRATIONS}/github/webhook"),
            "application/json",
            body.clone().into_bytes(),
        )
        .await;
    assert_eq!(good.status, 200, "{}", good.json);
    assert_eq!(good.json["success"], true, "{}", good.json);
    let events: i64 = app
        .read(move |r| {
            Ok(r.query_row(
                "SELECT count(*) FROM integration_events WHERE integration_id = ?1 AND event_type = 'webhook_received'",
                [id],
                |x| x.get(0),
            )?)
        })
        .await;
    assert_eq!(events, 1);
    let bad = anonymous
        .clone()
        .with_header("X-Hub-Signature-256", "sha256=bad")
        .with_header("X-GitHub-Event", "issues")
        .send(
            twb_core::axum::http::Method::POST,
            &format!("{INTEGRATIONS}/github/webhook"),
            "application/json",
            body.into_bytes(),
        )
        .await;
    assert_eq!(bad.status, 500, "{}", bad.json);
    assert_eq!(bad.json["success"], false);
    let _ = boss;
}

#[tokio::test]
async fn linear_gitlab_and_trello_sync_create_tasks() {
    let app = app().await;
    let mock = Arc::new(Mutex::new(Mock::default()));
    stand_in(&app, mock.clone()).await;
    let boss = app.admin().await;
    let linear = app
        .write(|tx| {
            let row = twb_links::store::ensure(tx, "linear", "Linear", None, true)?;
            twb_links::store::save_config(tx, row.id, &json!({"auto_sync": false}))?;
            twb_links::store::save_credentials(
                tx,
                row.id,
                twb_links::store::NewCredentials {
                    access_token: Some("lin_api_key".into()),
                    token_type: Some("Bearer".into()),
                    scope: Some("read".into()),
                    extra_data: Some(json!({"auth_type": "api_key"})),
                    ..Default::default()
                },
            )?;
            Ok(row.id)
        })
        .await;
    let sync = boss
        .post(&format!("{INTEGRATIONS}/{linear}/sync"), json!({}))
        .await;
    assert_eq!(sync.status, 200, "{}", sync.json);
    assert_eq!(sync.json["synced_count"], 1, "{}", sync.json);
    let title: String = app
        .read(|r| Ok(r.query_row("SELECT t.name FROM tasks t JOIN integration_object_links l ON l.entity_id = t.id AND l.entity_type = 'task' WHERE l.provider = 'linear' LIMIT 1", [], |x| x.get::<_, String>(0))?))
        .await;
    assert_eq!(title, "LIN-1: Linear issue");

    boss.post(
        &format!("{INTEGRATIONS}/gitlab/manage"),
        json!({"action": "update_credentials", "gitlab_client_id": "gl-client", "gitlab_client_secret": "gl-secret", "gitlab_instance_url": "https://gitlab.com"}),
    )
    .await;
    let gitlab = app
        .write(|tx| {
            let row = twb_links::store::ensure(tx, "gitlab", "GitLab", None, true)?;
            twb_links::store::save_config(
                tx,
                row.id,
                &json!({"instance_url": "https://gitlab.example.test"}),
            )?;
            Ok(row.id)
        })
        .await;
    set_credentials(&app, gitlab, "gl-access", None, None).await;
    let sync = boss
        .post(&format!("{INTEGRATIONS}/{gitlab}/sync"), json!({}))
        .await;
    assert_eq!(sync.status, 200, "{}", sync.json);
    assert_eq!(sync.json["synced_count"], 1, "{}", sync.json);
    let title: String = app
        .read(|r| Ok(r.query_row("SELECT t.name FROM tasks t JOIN integration_object_links l ON l.entity_id = t.id AND l.entity_type = 'task' WHERE l.provider = 'gitlab' LIMIT 1", [], |x| x.get::<_, String>(0))?))
        .await;
    assert_eq!(title, "#1: GL issue");

    boss.post(
        &format!("{INTEGRATIONS}/trello/manage"),
        json!({"action": "update_credentials", "trello_api_key": "tr-key", "trello_api_secret": "tr-secret"}),
    )
    .await;
    let trello = app
        .write(|tx| {
            let row = twb_links::store::ensure(tx, "trello", "Trello", None, true)?;
            Ok(row.id)
        })
        .await;
    set_credentials(&app, trello, "tr-token", None, None).await;
    let sync = boss
        .post(&format!("{INTEGRATIONS}/{trello}/sync"), json!({}))
        .await;
    assert_eq!(sync.status, 200, "{}", sync.json);
    assert_eq!(sync.json["synced_count"], 1, "{}", sync.json);
    let status: String = app
        .read(|r| Ok(r.query_row("SELECT t.status FROM tasks t JOIN integration_object_links l ON l.entity_id = t.id AND l.entity_type = 'task' WHERE l.provider = 'trello' LIMIT 1", [], |x| x.get::<_, String>(0))?))
        .await;
    assert_eq!(status, "done");
}

#[tokio::test]
async fn asana_and_slack_oauth_sync_work() {
    let app = app().await;
    let mock = Arc::new(Mutex::new(Mock::default()));
    stand_in(&app, mock.clone()).await;
    let boss = app.admin().await;
    boss.post(
        &format!("{INTEGRATIONS}/asana/manage"),
        json!({"action": "update_credentials", "asana_client_id": "as-client", "asana_client_secret": "as-secret"}),
    )
    .await;
    let asana = app
        .write(|tx| {
            let row = twb_links::store::ensure(tx, "asana", "Asana", None, true)?;
            twb_links::store::save_config(tx, row.id, &json!({"workspace_gid": "W1"}))?;
            Ok(row.id)
        })
        .await;
    set_credentials(&app, asana, "as-access", None, None).await;
    let test = boss
        .post(&format!("{INTEGRATIONS}/{asana}/test"), json!({}))
        .await;
    assert_eq!(test.json["success"], true, "{}", test.json);
    let sync = boss
        .post(&format!("{INTEGRATIONS}/{asana}/sync"), json!({}))
        .await;
    assert_eq!(sync.status, 200, "{}", sync.json);
    assert_eq!(sync.json["synced_count"], 1, "{}", sync.json);

    boss.post(
        &format!("{INTEGRATIONS}/slack/manage"),
        json!({"action": "update_credentials", "slack_client_id": "sl-client", "slack_client_secret": "sl-secret"}),
    )
    .await;
    let slack = app
        .write(|tx| {
            let row = twb_links::store::ensure(tx, "slack", "Slack", None, true)?;
            Ok(row.id)
        })
        .await;
    set_credentials(&app, slack, "sl-access", None, None).await;
    let sync = boss
        .post(&format!("{INTEGRATIONS}/{slack}/sync"), json!({}))
        .await;
    assert_eq!(sync.status, 200, "{}", sync.json);
    assert_eq!(sync.json["synced_count"], 2, "{}", sync.json);
    let cfg = app
        .read(move |r| twb_links::store::find_opened(r, slack))
        .await
        .expect("some");
    assert!(
        cfg.config["channels"]
            .as_array()
            .map(|a| a.len())
            .unwrap_or(0)
            == 1
    );
    assert!(cfg.config["users"].as_array().map(|a| a.len()).unwrap_or(0) == 1);
}

#[tokio::test]
async fn sage_test_and_sync_post_sales_invoices() {
    let app = app().await;
    let mock = Arc::new(Mutex::new(Mock::default()));
    stand_in(&app, mock.clone()).await;
    let boss = app.admin().await;
    let boss_id = boss.user_id;
    let client = make_client(&app, boss_id, "Client One", "client@example.test").await;
    make_invoice(&app, boss_id, client, "INV-9", "500000").await;
    boss.post(
        &format!("{INTEGRATIONS}/sage/manage"),
        json!({"action": "update_credentials", "sage_client_id": "sg-client", "sage_client_secret": "sg-secret"}),
    )
    .await;
    let sage = app
        .write(|tx| {
            let row = twb_links::store::ensure(tx, "sage", "Sage Business Cloud", None, true)?;
            Ok(row.id)
        })
        .await;
    set_credentials(&app, sage, "sg-access", None, None).await;
    let test = boss
        .post(&format!("{INTEGRATIONS}/{sage}/test"), json!({}))
        .await;
    assert_eq!(test.json["success"], true, "{}", test.json);
    let sync = boss
        .post(&format!("{INTEGRATIONS}/{sage}/sync"), json!({}))
        .await;
    assert_eq!(sync.status, 200, "{}", sync.json);
    assert_eq!(sync.json["synced_count"], 1, "{}", sync.json);
    let call = mock
        .lock()
        .expect("mock")
        .last("POST", "/v3.1/sales_invoices")
        .expect("sage");
    assert_eq!(call.json()["sales_invoice"]["reference"], "INV-9");
}

#[tokio::test]
async fn disabled_module_hides_the_integrations_doors() {
    let app = app().await;
    let boss = app.admin().await;
    app.write(|tx| tx.set_setting("disabled_module_ids", "[\"integrations\"]"))
        .await;
    let reply = boss.get(INTEGRATIONS).await;
    assert_eq!(reply.status, 403, "{}", reply.json);
}

// ---------------------------------------------------------------------------- billing app helpers

async fn billing_app() -> TestApp {
    TestApp::new(vec![
        twb_settings::area(),
        twb_users::area(),
        twb_taxes::area(),
        twb_entities::area(),
        twb_approvals::area(),
        twb_clients::area(),
        twb_prices::area(),
        twb_expenses::area(),
        twb_stock::area(),
        twb_bills::area(),
        twb_projects::area(),
        twb_tasks::area(),
        twb_time::area(),
        twb_links::area(),
    ])
    .await
}

async fn make_bill_through_api(boss: &twb_core::testing::Client, client_id: i64) -> i64 {
    let reply = boss
        .post(
            "/api/v1/invoices",
            json!({
                "client_id": client_id,
                "tax_rate": "0",
                "lines": [{"description": "Design", "quantity": "1", "unit_price": "100"}],
            }),
        )
        .await;
    assert_eq!(reply.status, 201, "{}", reply.json);
    reply.json["invoice"]["id"].as_i64().expect("bill id")
}

// ---------------------------------------------------------------------------- Zapier

#[tokio::test]
async fn zapier_hooks_samples_polling_choices_actions_and_prices() {
    let app = billing_app().await;
    let mock = Arc::new(Mutex::new(Mock::default()));
    stand_in(&app, mock.clone()).await;
    let boss = app.admin().await;
    let member = app.member().await;
    let member_id = member.user_id;
    let client = make_client(&app, member_id, "Client One", "client@example.test").await;
    let project = make_project(&app, member_id, client, "Project One").await;
    let first_invoice = make_invoice(&app, member_id, client, "INV-1", "1000000").await;
    let second_invoice = make_invoice(&app, member_id, client, "INV-2", "2000000").await;
    make_time_entry(&app, member_id, Some(project), 7200).await;
    app.write(move |tx| {
        tx.execute(
            "INSERT INTO tasks (project_id, name, description, status, priority, created_by, created_at, updated_at)
             VALUES (?1, 'Member Task', '', 'todo', 'medium', ?2, '2026-03-01T08:00:00Z', '2026-03-01T08:00:00Z')",
            twb_core::rusqlite::params![project, member_id],
        )?;
        Ok(())
    })
    .await;

    let admin_key = app
        .api_key(
            &boss,
            &[
                "read:invoices",
                "read:clients",
                "write:clients",
                "read:time_entries",
                "write:time_entries",
                "read:projects",
                "read:tasks",
                "write:tasks",
            ],
        )
        .await;
    let member_key = app
        .api_key(
            &member,
            &["read:invoices", "read:clients", "read:time_entries"],
        )
        .await;
    assert_eq!(app.anonymous().get("/api/v1/zapier/test").await.status, 401);
    let test = admin_key.get("/api/v1/zapier/test").await;
    assert_eq!(test.status, 200, "{}", test.json);
    assert_eq!(test.json["ok"], true);
    assert_eq!(test.json["user"]["id"], boss.user_id);

    // Subscribe, duplicate subscribe and unsubscribe.
    let hook_url = "https://hooks.zapier.example.test/zapier-hook/abc";
    let hook = admin_key
        .post(
            "/api/v1/zapier/hooks",
            json!({"event": "new_bill", "url": hook_url}),
        )
        .await;
    assert_eq!(hook.status, 201, "{}", hook.json);
    let hook_id = hook.json["id"].as_i64().expect("hook id");
    let again = admin_key
        .post(
            "/api/v1/zapier/hooks",
            json!({"event": "new_bill", "url": hook_url}),
        )
        .await;
    assert_eq!(again.json["id"], hook_id);
    let bad_event = admin_key
        .post(
            "/api/v1/zapier/hooks",
            json!({"event": "nope", "url": hook_url}),
        )
        .await;
    assert_eq!(bad_event.status, 404);

    // A new bill event is posted to the hook once.
    let bill_id = second_invoice;
    app.write(move |tx| {
        tx.event(
            "invoice.created",
            json!({"id": bill_id, "invoice_id": bill_id, "status": "sent"}),
        )
    })
    .await;
    let _ = admin_key.get("/api/v1/zapier/test").await;
    {
        let calls = mock.lock().expect("mock");
        let delivered = calls
            .calls
            .iter()
            .filter(|c| c.method == "POST" && c.path == "/zapier-hook/abc")
            .collect::<Vec<_>>();
        assert_eq!(delivered.len(), 1, "{:?}", calls.calls.len());
        assert_eq!(delivered[0].json()["id"], bill_id);
        assert_eq!(delivered[0].json()["invoice_number"], "INV-2");
    }

    // Sample lists are newest first and have an id on every row.
    let sample = admin_key
        .get("/api/v1/zapier/triggers/new_bill/sample")
        .await;
    assert_eq!(sample.status, 200, "{}", sample.json);
    let rows = sample.json.as_array().expect("array");
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0]["id"], second_invoice);
    assert_eq!(rows[1]["id"], first_invoice);
    assert!(rows[0]["total_amount"].is_number());

    // Prices are hidden from a key whose owner may not see prices.
    let member_sample = member_key
        .get("/api/v1/zapier/triggers/new_bill/sample")
        .await;
    assert_eq!(member_sample.status, 200, "{}", member_sample.json);
    assert!(member_sample.json[0]["total_amount"].is_null());
    let hours_sample = member_key
        .get("/api/v1/zapier/triggers/new_hours/sample")
        .await;
    assert_eq!(hours_sample.status, 200, "{}", hours_sample.json);
    assert!(hours_sample.json[0]["billable_rate"].is_null());
    let clients_sample = member_key
        .get("/api/v1/zapier/triggers/new_client/sample")
        .await;
    assert_eq!(clients_sample.status, 200, "{}", clients_sample.json);
    assert!(clients_sample.json[0]["default_hourly_rate"].is_null());

    // Polling door with since_id returns only newer rows.
    let poll = admin_key
        .get(&format!(
            "/api/v1/zapier/triggers/new_bill/poll?since_id={first_invoice}"
        ))
        .await;
    assert_eq!(poll.status, 200, "{}", poll.json);
    assert_eq!(poll.json.as_array().map(Vec::len), Some(1));
    assert_eq!(poll.json[0]["id"], second_invoice);

    // Drop-down names.
    let choices = admin_key.get("/api/v1/zapier/choices/projects").await;
    assert_eq!(choices.status, 200, "{}", choices.json);
    assert_eq!(choices.json["paging_token"], Value::Null);
    assert_eq!(choices.json["results"][0]["label"], "Project One");
    assert!(choices.json["results"][0]["id"].is_string());
    let task_choices = admin_key.get("/api/v1/zapier/choices/tasks").await;
    assert_eq!(task_choices.status, 200, "{}", task_choices.json);
    assert_eq!(task_choices.json["results"][0]["label"], "Member Task");

    // Actions: create client, task and hours.
    let new_client = admin_key
        .post(
            "/api/v1/zapier/actions/clients",
            json!({"name": "Zap Client", "email": "zap@example.test", "city": "Ghent"}),
        )
        .await;
    assert_eq!(new_client.status, 201, "{}", new_client.json);
    assert!(new_client.json["id"].is_number());
    assert_eq!(
        admin_key
            .post(
                "/api/v1/zapier/actions/clients",
                json!({"name": "Bad", "unknown_field": true}),
            )
            .await
            .status,
        400
    );
    assert_eq!(
        admin_key
            .post("/api/v1/zapier/actions/clients", json!({"name": 5}))
            .await
            .status,
        400
    );
    let new_task = admin_key
        .post(
            "/api/v1/zapier/actions/tasks",
            json!({"project_id": project, "name": "Zap Task", "priority": "high"}),
        )
        .await;
    assert_eq!(new_task.status, 201, "{}", new_task.json);
    assert!(new_task.json["id"].is_number());
    assert_eq!(
        member_key
            .post(
                "/api/v1/zapier/actions/tasks",
                json!({"project_id": project, "name": "No scope"}),
            )
            .await
            .status,
        403
    );
    let new_hours = admin_key
        .post(
            "/api/v1/zapier/actions/time-entries",
            json!({"project_id": project, "date": "2026-03-04", "hours": 2, "notes": "from zap"}),
        )
        .await;
    assert_eq!(new_hours.status, 201, "{}", new_hours.json);
    let hours_id = new_hours.json["id"].as_i64().expect("hours id");
    let (duration, source): (i64, String) = app
        .read(move |r| {
            Ok(r.query_row(
                "SELECT duration_seconds, source FROM time_entries WHERE id = ?1",
                [hours_id],
                |x| Ok((x.get(0)?, x.get(1)?)),
            )?)
        })
        .await;
    assert_eq!(duration, 7200);
    assert_eq!(source, "api");
    assert_eq!(
        admin_key
            .post(
                "/api/v1/zapier/actions/time-entries",
                json!({"project_id": project, "date": "2026-03-04", "hours": "many"}),
            )
            .await
            .status,
        400
    );

    // Unsubscribe: only the owner, and no more deliveries after it.
    assert_eq!(
        member_key
            .delete(&format!("/api/v1/zapier/hooks/{hook_id}"))
            .await
            .status,
        404
    );
    let removed = admin_key
        .delete(&format!("/api/v1/zapier/hooks/{hook_id}"))
        .await;
    assert_eq!(removed.status, 200, "{}", removed.json);
    assert_eq!(removed.json["deleted"], true);
    app.write(move |tx| {
        tx.event(
            "invoice.created",
            json!({"id": first_invoice, "invoice_id": first_invoice, "status": "sent"}),
        )
    })
    .await;
    let _ = admin_key.get("/api/v1/zapier/test").await;
    assert_eq!(
        mock.lock()
            .expect("mock")
            .calls
            .iter()
            .filter(|c| c.method == "POST" && c.path == "/zapier-hook/abc")
            .count(),
        1
    );
}

// ---------------------------------------------------------------------------- jobs, listeners and slow services

#[tokio::test]
async fn sync_integrations_job_runs_twice_without_duplicates() {
    let app = app().await;
    let mock = Arc::new(Mutex::new(Mock::default()));
    stand_in(&app, mock.clone()).await;
    let boss = app.admin().await;
    let client = make_client(&app, boss.user_id, "Client One", "client@example.test").await;
    make_invoice(&app, boss.user_id, client, "INV-1", "1000000").await;
    let id = app
        .write(|tx| {
            let row = twb_links::store::ensure(tx, "quickbooks", "QuickBooks Online", None, true)?;
            let cfg = json!({
                "realm_id": "REALM1",
                "sync_direction": "timetracker_to_quickbooks",
                "sync_items": ["invoices"],
                "sync_invoices": true,
                "auto_sync": true,
                "sync_interval": "1",
            });
            twb_links::store::save_config(tx, row.id, &cfg)?;
            twb_links::store::set_active(tx, row.id, true, None)?;
            Ok(row.id)
        })
        .await;
    set_credentials(&app, id, "qb-access", None, None).await;
    let _ = boss;
    app.run_job("sync_integrations").await;
    app.run_job("sync_integrations").await;
    assert_eq!(created_invoices(&mock), 1);
    // After the interval the sync runs again, but the linked invoice is not made twice.
    app.set_now("2026-03-04T10:02:00Z");
    app.run_job("sync_integrations").await;
    assert_eq!(created_invoices(&mock), 1);
}

#[tokio::test]
async fn post_slack_daily_summaries_posts_once_for_a_day() {
    let app = app().await;
    let mock = Arc::new(Mutex::new(Mock::default()));
    stand_in(&app, mock.clone()).await;
    let boss = app.admin().await;
    let user_id = boss.user_id;
    app.write(move |tx| {
        let row = twb_links::store::ensure(
            tx,
            "slack_connector",
            "Slack notifications",
            Some(user_id),
            false,
        )?;
        twb_links::slack::save_config(
            tx,
            &row,
            &json!({
                "bot_token": "xoxb-test",
                "channel_id": "C1",
                "daily_summary": true,
                "daily_summary_time": "10:00",
            }),
        )?;
        twb_links::store::set_active(tx, row.id, true, None)?;
        Ok(())
    })
    .await;
    app.run_job("post_slack_daily_summaries").await;
    app.run_job("post_slack_daily_summaries").await;
    assert_eq!(
        mock.lock()
            .expect("mock")
            .count("POST", "/api/chat.postMessage"),
        1
    );
    app.set_now("2026-03-05T10:00:00Z");
    app.run_job("post_slack_daily_summaries").await;
    assert_eq!(
        mock.lock()
            .expect("mock")
            .count("POST", "/api/chat.postMessage"),
        2
    );
}

#[tokio::test]
async fn sync_email_threads_job_runs_twice_without_duplicates() {
    let app = app().await;
    let mock = Arc::new(Mutex::new(Mock::default()));
    stand_in(&app, mock.clone()).await;
    let boss = app.admin().await;
    let client = make_client(&app, boss.user_id, "Client One", "client@example.test").await;
    app.write(move |tx| {
        tx.execute(
            "INSERT INTO contacts (client_id, first_name, last_name, email, created_by, created_at, updated_at)
             VALUES (?1, 'Jane', '', 'client@example.test', ?2, '2026-03-01T08:00:00Z', '2026-03-01T08:00:00Z')",
            twb_core::rusqlite::params![client, boss.user_id],
        )?;
        Ok(())
    })
    .await;
    let id = app
        .write(|tx| {
            let row = twb_links::store::ensure(tx, "gmail", "Gmail", None, true)?;
            twb_links::store::save_config(tx, row.id, &json!({"auto_sync": true}))?;
            twb_links::store::set_active(tx, row.id, true, None)?;
            Ok(row.id)
        })
        .await;
    set_credentials(&app, id, "gmail-access", None, None).await;
    let _ = boss;
    app.run_job("sync_email_threads").await;
    app.run_job("sync_email_threads").await;
    let (threads, messages): (i64, i64) = app
        .read(|r| {
            Ok(r.query_row(
                "SELECT (SELECT count(*) FROM email_threads), (SELECT count(*) FROM email_messages)",
                [],
                |x| Ok((x.get(0)?, x.get(1)?)),
            )?)
        })
        .await;
    assert_eq!(threads, 1);
    assert_eq!(messages, 1);
}

#[tokio::test]
async fn billing_listeners_send_once_when_events_repeat() {
    let app = billing_app().await;
    let mock = Arc::new(Mutex::new(Mock::default()));
    stand_in(&app, mock.clone()).await;
    let boss = app.admin().await;
    let client = make_client(&app, boss.user_id, "Client One", "client@example.test").await;
    let id = app
        .write(|tx| {
            let row = twb_links::store::ensure(tx, "quickbooks", "QuickBooks Online", None, true)?;
            let cfg = json!({
                "realm_id": "REALM1",
                "sync_direction": "timetracker_to_quickbooks",
                "sync_items": ["invoices", "expenses"],
                "sync_invoices": true,
                "sync_expenses": true,
                "sync_approved_expenses_only": true,
                "auto_sync": true,
            });
            twb_links::store::save_config(tx, row.id, &cfg)?;
            twb_links::store::set_active(tx, row.id, true, None)?;
            Ok(row.id)
        })
        .await;
    set_credentials(&app, id, "qb-access", None, None).await;
    let expense = make_expense(&app, boss.user_id, 500000).await;
    app.write(move |tx| {
        tx.event(
            "expense.approved",
            json!({"id": expense, "expense_id": expense}),
        )
    })
    .await;
    let _ = boss.get(INTEGRATIONS).await;
    assert_eq!(
        mock.lock()
            .expect("mock")
            .count("POST", "/v3/company/REALM1/purchase"),
        1
    );
    app.write(move |tx| {
        tx.event(
            "expense.approved",
            json!({"id": expense, "expense_id": expense}),
        )
    })
    .await;
    let _ = boss.get(INTEGRATIONS).await;
    assert_eq!(
        mock.lock()
            .expect("mock")
            .count("POST", "/v3/company/REALM1/purchase"),
        1
    );
    let invoice = make_invoice(&app, boss.user_id, client, "INV-L1", "1000000").await;
    app.write(move |tx| {
        tx.event(
            "invoice.sent",
            json!({"id": invoice, "invoice_id": invoice}),
        )
    })
    .await;
    let _ = boss.get(INTEGRATIONS).await;
    assert_eq!(created_invoices(&mock), 1);
    app.write(move |tx| {
        tx.event(
            "invoice.sent",
            json!({"id": invoice, "invoice_id": invoice}),
        )
    })
    .await;
    let _ = boss.get(INTEGRATIONS).await;
    assert_eq!(created_invoices(&mock), 1);
}

#[tokio::test]
async fn slow_cut_off_or_down_service_never_holds_up_saving_a_bill() {
    let app = billing_app().await;
    let mock = Arc::new(Mutex::new(Mock::default()));
    stand_in(&app, mock.clone()).await;
    let boss = app.admin().await;
    let client = make_client(&app, boss.user_id, "Client One", "client@example.test").await;
    let id = app
        .write(|tx| {
            let row = twb_links::store::ensure(tx, "quickbooks", "QuickBooks Online", None, true)?;
            let cfg = json!({
                "realm_id": "REALM1",
                "sync_direction": "timetracker_to_quickbooks",
                "sync_items": ["invoices"],
                "sync_invoices": true,
                "auto_sync": true,
            });
            twb_links::store::save_config(tx, row.id, &cfg)?;
            twb_links::store::set_active(tx, row.id, true, None)?;
            Ok(row.id)
        })
        .await;
    set_credentials(&app, id, "qb-access", None, None).await;
    // Slow service: the status is saved before the outside call has an answer.
    let bill = make_bill_through_api(&boss, client).await;
    mock.lock().expect("mock").slow_ms = 700;
    let sender = boss.clone();
    let path = format!("/api/v1/invoices/{bill}/status");
    let task = tokio::spawn(async move { sender.post(&path, json!({"new_status": "sent"})).await });
    let mut saved = false;
    for _ in 0..15 {
        tokio::time::sleep(std::time::Duration::from_millis(40)).await;
        let status: String = app
            .read(move |r| {
                Ok(
                    r.query_row("SELECT status FROM invoices WHERE id = ?1", [bill], |x| {
                        x.get(0)
                    })?,
                )
            })
            .await;
        if status == "sent" {
            saved = true;
            break;
        }
    }
    assert!(saved, "the bill was not saved while the service was slow");
    let reply = task.await.expect("task");
    assert_eq!(reply.status, 200, "{}", reply.json);
    // Cut-off reply.
    mock.lock().expect("mock").slow_ms = 0;
    mock.lock().expect("mock").cut_off = true;
    let bill2 = make_bill_through_api(&boss, client).await;
    let reply = boss
        .post(
            &format!("/api/v1/invoices/{bill2}/status"),
            json!({"new_status": "sent"}),
        )
        .await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    let status: String = app
        .read(move |r| {
            Ok(
                r.query_row("SELECT status FROM invoices WHERE id = ?1", [bill2], |x| {
                    x.get(0)
                })?,
            )
        })
        .await;
    assert_eq!(status, "sent");
    // Down service.
    mock.lock().expect("mock").cut_off = false;
    mock.lock().expect("mock").down = true;
    let bill3 = make_bill_through_api(&boss, client).await;
    let reply = boss
        .post(
            &format!("/api/v1/invoices/{bill3}/status"),
            json!({"new_status": "sent"}),
        )
        .await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    let status: String = app
        .read(move |r| {
            Ok(
                r.query_row("SELECT status FROM invoices WHERE id = ?1", [bill3], |x| {
                    x.get(0)
                })?,
            )
        })
        .await;
    assert_eq!(status, "sent");
}

// ---------------------------------------------------------------------------- strict stand-in refusal

fn vcall(method: &str, path: &str, query: &str, auth: &str, body: Value) -> Call {
    let realm_header = if path.starts_with("/v3/company/") {
        Some(path.split('/').nth(3).unwrap_or("").to_owned())
    } else {
        None
    };
    let xero_tenant = if path.starts_with("/api.xro/") || path.starts_with("/projects.xro/") {
        Some("TENANT1".to_owned())
    } else {
        None
    };
    let gusto_version = if path.starts_with("/v1/companies/") {
        Some("2026-06-15".to_owned())
    } else {
        None
    };
    Call {
        method: method.to_owned(),
        path: path.to_owned(),
        query: query.to_owned(),
        auth: if auth.is_empty() {
            None
        } else {
            Some(auth.to_owned())
        },
        realm_header,
        xero_tenant,
        gusto_version,
        body: if body.is_null() {
            String::new()
        } else {
            body.to_string()
        },
    }
}

#[test]
fn stand_ins_refuse_wrong_field_names_and_types_for_each_service() {
    let bearer = "Bearer token";
    let cases: Vec<(&str, Call, Call, Call)> = vec![
        (
            "quickbooks",
            vcall(
                "POST",
                "/v3/company/REALM1/invoice",
                "",
                bearer,
                json!({
                    "CustomerRef": {"value": "CUST1"},
                    "Line": [{"Amount": 10, "DetailType": "SalesItemLineDetail", "SalesItemLineDetail": {"Qty": 1, "UnitPrice": 10, "ItemRef": {"value": "ITEM1"}}}],
                    "TxnDate": "2026-03-01", "DueDate": "2026-03-31"
                }),
            ),
            vcall(
                "POST",
                "/v3/company/REALM1/invoice",
                "",
                bearer,
                json!({
                    "CustomerRef": {"value": "CUST1"}, "Line": [], "TxnDate": "2026-03-01", "DueDate": "2026-03-31", "NoSuchField": 1
                }),
            ),
            vcall(
                "POST",
                "/v3/company/REALM1/invoice",
                "",
                bearer,
                json!({
                    "CustomerRef": {"value": "CUST1"}, "Line": [], "TxnDate": 5, "DueDate": "2026-03-31"
                }),
            ),
        ),
        (
            "xero",
            vcall(
                "PUT",
                "/api.xro/2.0/Receipts",
                "",
                bearer,
                json!({
                    "Receipts": [{
                        "Date": "2026-03-01", "Contact": {"Name": "Cafe"},
                        "LineItems": [{"Description": "Lunch", "Quantity": 1, "UnitAmount": 10, "LineAmount": 10, "AccountCode": "200"}],
                        "User": {"UserID": "XUSER1"}
                    }]
                }),
            ),
            vcall(
                "PUT",
                "/api.xro/2.0/Receipts",
                "",
                bearer,
                json!({
                    "Receipts": [{"Date": "2026-03-01", "Contact": {"Name": "Cafe"}, "LineItems": [], "User": {"UserID": "XUSER1"}, "Extra": true}]
                }),
            ),
            vcall(
                "PUT",
                "/api.xro/2.0/ExpenseClaims",
                "",
                bearer,
                json!({
                    "ExpenseClaims": [{"Status": "SUBMITTED", "User": {"UserID": "XUSER1"}, "Receipts": [{"ReceiptID": 5}]}]
                }),
            ),
        ),
        (
            "sage",
            vcall(
                "POST",
                "/v3.1/sales_invoices",
                "",
                bearer,
                json!({
                    "sales_invoice": {
                        "contact_id": "CONTACT1", "date": "2026-03-01",
                        "invoice_lines": [{"description": "Work", "ledger_account_id": "LEDGER1", "unit_price": 10, "quantity": 1}]
                    }
                }),
            ),
            vcall(
                "POST",
                "/v3.1/sales_invoices",
                "",
                bearer,
                json!({
                    "sales_invoice": {"contact_name": "Client", "date": "2026-03-01", "invoice_lines": []}
                }),
            ),
            vcall(
                "POST",
                "/v3.1/sales_invoices",
                "",
                bearer,
                json!({
                    "sales_invoice": {
                        "contact_id": "CONTACT1", "date": "2026-03-01",
                        "invoice_lines": [{"description": "Work", "ledger_account_id": "LEDGER1", "unit_price": "ten"}]
                    }
                }),
            ),
        ),
        (
            "gusto",
            vcall(
                "POST",
                "/v1/companies/COMP1/payrolls",
                "",
                bearer,
                json!({
                    "off_cycle": true, "off_cycle_reason": "Correction",
                    "start_date": "2026-03-01", "end_date": "2026-03-07", "employee_uuids": ["EMP1"]
                }),
            ),
            vcall(
                "POST",
                "/v1/companies/COMP1/payrolls",
                "",
                bearer,
                json!({
                    "off_cycle": true, "off_cycle_reason": "Correction",
                    "start_date": "2026-03-01", "end_date": "2026-03-07", "employee_compensations": []
                }),
            ),
            vcall(
                "PUT",
                "/v1/companies/COMP1/payrolls/G1",
                "",
                bearer,
                json!({
                    "employee_compensations": [{"employee_uuid": "EMP1", "job_uuid": "JOB1",
                        "hourly_compensations": [{"name": "Regular Hours", "hours": 2, "job_uuid": "JOB1"}]}]
                }),
            ),
        ),
        (
            "adp",
            vcall(
                "POST",
                "/events/payroll/v1/pay-data-input.add",
                "",
                bearer,
                json!({
                    "events": [{"data": {
                        "eventContext": {"payrollGroupCode": {"codeValue": "G1"}, "payrollProcessingJobID": "JOB1"},
                        "transform": {"payDataInput": {"payeePayInputs": [{
                            "associateOID": "OID1", "payNumber": "1",
                            "payrollProfilePayInputs": [{"payrollFileNumber": "003001", "payInputs": [{
                                "earningInputs": [{"numberOfHours": 2}]
                            }]}]
                        }]}}
                    }}]
                }),
            ),
            vcall(
                "POST",
                "/events/payroll/v1/pay-data-input.add",
                "",
                bearer,
                json!({
                    "events": [{"data": {"eventContext": {"payrollGroupCode": "G1"}, "transform": {"payDataInput": {"payrollPeriodStartDate": "2026-03-01", "workers": []}}}}]
                }),
            ),
            vcall(
                "POST",
                "/events/payroll/v1/pay-data-input.add",
                "",
                bearer,
                json!({
                    "events": [{"data": {
                        "eventContext": {"payrollGroupCode": {"codeValue": "G1"}, "payrollProcessingJobID": "JOB1"},
                        "transform": {"payDataInput": {"payeePayInputs": [{
                            "associateOID": "OID1", "payNumber": "1",
                            "payrollProfilePayInputs": [{"payrollFileNumber": "003001", "payInputs": [{
                                "earningInputs": [{"numberOfHours": "two"}]
                            }]}]
                        }]}}
                    }}]
                }),
            ),
        ),
        (
            "slack",
            vcall(
                "POST",
                "/api/chat.postMessage",
                "",
                bearer,
                json!({"channel": "C1", "text": "Hello"}),
            ),
            vcall(
                "POST",
                "/api/chat.postMessage",
                "",
                bearer,
                json!({"channel": "C1", "message": "Hello"}),
            ),
            vcall(
                "POST",
                "/api/chat.postMessage",
                "",
                bearer,
                json!({"channel": "C1", "text": 5}),
            ),
        ),
        (
            "jira",
            vcall(
                "GET",
                "/rest/api/3/search",
                "jql=project%3DPROJ&maxResults=100&fields=summary",
                bearer,
                Value::Null,
            ),
            vcall(
                "GET",
                "/rest/api/3/search",
                "query=project%3DPROJ",
                bearer,
                Value::Null,
            ),
            vcall(
                "GET",
                "/rest/api/3/search",
                "jql=project%3DPROJ&maxResults=many",
                bearer,
                Value::Null,
            ),
        ),
        (
            "asana",
            vcall(
                "GET",
                "/api/1.0/projects",
                "workspace=W1&opt_fields=name%2Cnotes",
                bearer,
                Value::Null,
            ),
            vcall(
                "GET",
                "/api/1.0/projects",
                "workspace=W1&fields=name",
                bearer,
                Value::Null,
            ),
            vcall(
                "GET",
                "/api/1.0/projects",
                "workspace=W1&limit=ten",
                bearer,
                Value::Null,
            ),
        ),
        (
            "trello",
            vcall(
                "POST",
                "/1/cards",
                "key=K&token=T",
                "",
                json!({"name": "Card", "desc": "", "idList": "L1"}),
            ),
            vcall(
                "POST",
                "/1/cards",
                "key=K&token=T",
                "",
                json!({"name": "Card", "desc": ""}),
            ),
            vcall(
                "POST",
                "/1/cards",
                "key=K&token=T",
                "",
                json!({"name": 5, "desc": "", "idList": "L1"}),
            ),
        ),
        (
            "github",
            vcall(
                "GET",
                "/repos/octo/repo1/issues",
                "state=open&per_page=100",
                "token ghp_test",
                Value::Null,
            ),
            vcall(
                "GET",
                "/repos/octo/repo1/issues",
                "status=open",
                "token ghp_test",
                Value::Null,
            ),
            vcall(
                "GET",
                "/repos/octo/repo1/issues",
                "state=open&per_page=500",
                "token ghp_test",
                Value::Null,
            ),
        ),
        (
            "gitlab",
            vcall(
                "GET",
                "/api/v4/projects/10/issues",
                "state=opened&per_page=100",
                bearer,
                Value::Null,
            ),
            vcall(
                "GET",
                "/api/v4/projects/10/issues",
                "state=bad",
                bearer,
                Value::Null,
            ),
            vcall(
                "GET",
                "/api/v4/projects/10/issues",
                "state=opened&per_page=200",
                bearer,
                Value::Null,
            ),
        ),
        (
            "gmail",
            vcall(
                "GET",
                "/gmail/v1/users/me/threads/T1",
                "format=metadata&metadataHeaders=From",
                bearer,
                Value::Null,
            ),
            vcall(
                "GET",
                "/gmail/v1/users/me/threads/T1",
                "format=raw",
                bearer,
                Value::Null,
            ),
            vcall(
                "GET",
                "/gmail/v1/users/me/threads",
                "maxResults=many",
                bearer,
                Value::Null,
            ),
        ),
        (
            "outlook_email",
            vcall(
                "GET",
                "/v1.0/me/messages",
                "%24top=25&%24select=id%2Csubject",
                bearer,
                Value::Null,
            ),
            vcall("GET", "/v1.0/me/messages", "%24bad=25", bearer, Value::Null),
            vcall(
                "GET",
                "/v1.0/me/messages",
                "%24top=many",
                bearer,
                Value::Null,
            ),
        ),
        (
            "linear",
            vcall(
                "POST",
                "/graphql",
                "",
                "lin_key",
                json!({"query": "{ viewer { id } }", "variables": {}}),
            ),
            vcall(
                "POST",
                "/graphql",
                "",
                "lin_key",
                json!({"query": "{ viewer { id } }", "extra": 1}),
            ),
            vcall("POST", "/graphql", "", "lin_key", json!({"query": 5})),
        ),
        (
            "microsoft_teams",
            vcall(
                "GET",
                "/v1/.well-known/openidconfiguration",
                "",
                "",
                Value::Null,
            ),
            vcall(
                "POST",
                "/v1/.well-known/openidconfiguration",
                "",
                "",
                json!({}),
            ),
            vcall(
                "GET",
                "/v1.0/me/joinedTeams",
                "%24top=1",
                bearer,
                Value::Null,
            ),
        ),
        (
            "activitywatch",
            vcall(
                "GET",
                "/api/0/buckets/aw-watcher-window_host/events",
                "start=2026-03-01T00%3A00%3A00Z&end=2026-03-02T00%3A00%3A00Z&limit=5000",
                "",
                Value::Null,
            ),
            vcall(
                "GET",
                "/api/0/buckets/aw-watcher-window_host/events",
                "start=2026-03-01&unknown=1",
                "",
                Value::Null,
            ),
            vcall(
                "GET",
                "/api/0/buckets/aw-watcher-window_host/events",
                "limit=many",
                "",
                Value::Null,
            ),
        ),
        (
            "zapier_hook",
            vcall(
                "POST",
                "/zapier-hook/abc",
                "",
                "",
                json!({"id": 1, "invoice_number": "INV-1"}),
            ),
            vcall(
                "POST",
                "/zapier-hook/abc",
                "",
                "",
                json!({"invoice_number": "INV-1"}),
            ),
            vcall("POST", "/zapier-hook/abc", "", "", json!({"id": "one"})),
        ),
    ];
    for (service, valid, wrong_name, wrong_type) in cases {
        assert!(
            validate(&valid).is_ok(),
            "{service} valid call was refused: {:?}",
            validate(&valid)
        );
        assert!(
            validate(&wrong_name).is_err(),
            "{service} accepted a wrong field name"
        );
        assert!(
            validate(&wrong_type).is_err(),
            "{service} accepted a wrong field type"
        );
    }
}
