//! From the registry to HTTP: who may pass each route, hidden prices, and the extractors for handlers.

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::sync::Arc;
use std::time::Duration;

use axum::Router;
use axum::body::{Body, to_bytes};
use axum::extract::{
    ConnectInfo, DefaultBodyLimit, FromRequest, FromRequestParts, MatchedPath, Multipart, State,
};
use axum::http::{HeaderMap, Method, StatusCode, header, request::Parts};
use axum::middleware::{Next, from_fn_with_state};
use axum::response::{IntoResponse, Response};
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::Value;

use crate::app::App;
use crate::auth;
use crate::db::{Actor, Reader, Tx};
use crate::error::{Error, Result};
use crate::modules;
use crate::registry::{IdempotencyStart, Need, Rule};
use crate::time::Date;
use crate::user::User;
use rusqlite::OptionalExtension;

const MAX_BODY: usize = 20 * 1024 * 1024;

/// What stays open to a person who must change the password first (sign-out is an open door).
const BEFORE_NEW_PASSWORD: [&str; 2] = ["/api/v1/me", "/api/v1/auth/change-password"];
/// What stays open to an administrator who must set up the second step of sign-in first.
/// The password change comes first when the person must do both.
const BEFORE_TWO_STEP: [&str; 3] = [
    "/api/v1/me",
    "/api/v1/auth/change-password",
    "/api/v1/profile/2fa",
];

/// What a handler knows about the request. Take it as the first argument.
#[derive(Clone)]
pub struct Ctx {
    pub app: App,
    user: Option<Arc<User>>,
    /// The client of a client session (or of a client API key). `None` for an office person.
    client_id: Option<i64>,
    /// On a client door, the client of an office person with portal access.
    person_client: Option<i64>,
    pub ip: Option<IpAddr>,
    pub user_agent: Option<String>,
    /// The browser runs on this computer (no proxy in between).
    pub local: bool,
    pub https: bool,
    pub path: String,
    /// The number of the API key of this request, when an API key called it.
    pub key_id: Option<i64>,
    /// True when an API key or an OAuth access token called this route (not a browser session).
    pub via_key: bool,
    /// When the browser session of this request started. `None` for an API key.
    pub session_created_at: Option<crate::Instant>,
    /// The reply keys that this door keeps visible to a person without `see_prices`.
    pub shows: &'static [&'static str],
    /// The price and cost keys that this door still takes from a person without `see_prices` or `see_costs`.
    pub takes: &'static [&'static str],
}

impl Ctx {
    /// The signed-in person; 401 on a public route without one.
    pub fn user(&self) -> Result<Arc<User>> {
        self.user.clone().ok_or_else(Error::unauthorized)
    }

    /// The client of a client session or a client API key. `None` for an office person.
    pub fn client_id(&self) -> Option<i64> {
        self.client_id
    }

    /// The client of a client door: a client session, or an office person with portal access.
    /// See [`auth::portal_client_of`]: the middleware asks it before the handler runs.
    pub fn portal_client_id(&self) -> Result<i64> {
        self.client_id
            .or(self.person_client)
            .ok_or_else(Error::forbidden)
    }

    /// The office person behind a client door, when there is one (a client session has no users row).
    pub fn portal_user_id(&self) -> Option<i64> {
        self.user.as_ref().map(|u| u.id)
    }

    /// True when this door shows this reply key to a person without `see_prices`.
    pub fn shows_key(&self, key: &str) -> bool {
        self.shows.contains(&key)
    }

    pub fn actor(&self) -> Actor {
        Actor {
            user_id: self.user.as_ref().map(|u| u.id),
            ip: self.ip,
            user_agent: self.user_agent.clone(),
            path: Some(self.path.clone()),
        }
    }

    pub async fn read<T, F>(&self, f: F) -> Result<T>
    where
        F: FnOnce(&Reader) -> Result<T> + Send + 'static,
        T: Send + 'static,
    {
        self.app.read(f).await
    }

    /// One transaction for the whole action, logged under this person.
    pub async fn write<T, F>(&self, f: F) -> Result<T>
    where
        F: FnOnce(&Tx) -> Result<T> + Send + 'static,
        T: Send + 'static,
    {
        self.app.write_as(self.actor(), f).await
    }

    /// Today where this person is.
    pub async fn today(&self) -> Result<Date> {
        let user = self.user()?;
        self.read(move |r| r.today_for(&user)).await
    }
}

impl<S: Send + Sync> FromRequestParts<S> for Ctx {
    type Rejection = Error;
    async fn from_request_parts(parts: &mut Parts, _: &S) -> Result<Ctx> {
        parts
            .extensions
            .get::<Ctx>()
            .cloned()
            .ok_or_else(|| Error::internal("route outside the registry"))
    }
}

/// The JSON body, or the reply; errors have the usual shape.
pub struct Json<T>(pub T);

impl<T: DeserializeOwned, S: Send + Sync> FromRequest<S> for Json<T> {
    type Rejection = Error;
    async fn from_request(req: axum::extract::Request, state: &S) -> Result<Self> {
        match axum::Json::<T>::from_request(req, state).await {
            Ok(axum::Json(v)) => Ok(Json(v)),
            Err(e) if e.status() == StatusCode::PAYLOAD_TOO_LARGE => Err(Error::new(
                StatusCode::PAYLOAD_TOO_LARGE,
                "too_large",
                "This is too large.",
            )),
            Err(e) => Err(Error::invalid(e.body_text())),
        }
    }
}

impl<T: Serialize> IntoResponse for Json<T> {
    fn into_response(self) -> Response {
        axum::Json(self.0).into_response()
    }
}

/// The query string.
pub struct Query<T>(pub T);

impl<T: DeserializeOwned, S: Send + Sync> FromRequestParts<S> for Query<T> {
    type Rejection = Error;
    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self> {
        match axum::extract::Query::<T>::from_request_parts(parts, state).await {
            Ok(q) => Ok(Query(q.0)),
            Err(e) => Err(Error::invalid(e.body_text())),
        }
    }
}

/// The `{..}` parts of the path. A part that does not fit is "not found".
pub struct Path<T>(pub T);

impl<T: DeserializeOwned + Send, S: Send + Sync> FromRequestParts<S> for Path<T> {
    type Rejection = Error;
    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self> {
        match axum::extract::Path::<T>::from_request_parts(parts, state).await {
            Ok(p) => Ok(Path(p.0)),
            Err(_) => Err(Error::not_found("Not found.")),
        }
    }
}

#[derive(Debug)]
pub struct UploadedFile {
    pub field: String,
    pub name: String,
    pub bytes: Vec<u8>,
}

/// A form with files (`multipart/form-data`). Check and store the files with `app.files()`.
#[derive(Debug, Default)]
pub struct Upload {
    pub fields: BTreeMap<String, String>,
    pub files: Vec<UploadedFile>,
}

impl<S: Send + Sync> FromRequest<S> for Upload {
    type Rejection = Error;
    async fn from_request(req: axum::extract::Request, state: &S) -> Result<Self> {
        let ctx = req.extensions().get::<Ctx>().cloned();
        let bad = |_| Error::invalid("The upload could not be read, or it is too large.");
        let mut form = Multipart::from_request(req, state)
            .await
            .map_err(|e| Error::invalid(e.body_text()))?;
        let mut upload = Upload::default();
        while let Some(field) = form.next_field().await.map_err(bad)? {
            let name = field.name().unwrap_or_default().to_owned();
            match field.file_name().map(str::to_owned) {
                Some(file) => {
                    let bytes = field.bytes().await.map_err(bad)?.to_vec();
                    upload.files.push(UploadedFile {
                        field: name,
                        name: file,
                        bytes,
                    });
                }
                None => {
                    upload.fields.insert(name, field.text().await.map_err(bad)?);
                }
            }
        }
        if let Some(ctx) = ctx
            && let Some(user) = ctx.user.as_ref()
            && (!user.see_prices() || !user.see_costs())
        {
            let registry = ctx.app.registry();
            let hidden = |key: &str| hidden_key(registry, user, key);
            let takes = ctx.takes;
            let mut taken = Vec::new();
            let mut fields = BTreeMap::new();
            for (key, value) in std::mem::take(&mut upload.fields) {
                let leaf = leaf_key(&key);
                if !hidden(leaf) {
                    fields.insert(key, value);
                    continue;
                }
                let present = !value.trim().is_empty();
                if takes.contains(&leaf) {
                    if present {
                        fields.insert(key, value);
                    }
                } else if present {
                    taken.push(HiddenValue {
                        key: leaf.to_owned(),
                        value: Value::String(value),
                    });
                }
            }
            upload.fields = fields;
            let mut files = Vec::new();
            for file in upload.files {
                let leaf = leaf_key(&file.field);
                if hidden(leaf) && !takes.contains(&leaf) {
                    taken.push(HiddenValue {
                        key: leaf.to_owned(),
                        value: Value::String(file.name.clone()),
                    });
                } else {
                    files.push(file);
                }
            }
            upload.files = files;
            let mut refused = Vec::new();
            for item in &taken {
                if !same_as_saved_row(&ctx.app, &item.key, &item.value, &ctx.path).await? {
                    refused.push(item.key.clone());
                }
            }
            if !refused.is_empty() {
                return Err(price_error(&refused));
            }
        }
        Ok(upload)
    }
}

/// The last name of a form field: `nested[amount]` gives `amount`.
fn leaf_key(key: &str) -> &str {
    match key.rfind('[') {
        Some(start) if key.ends_with(']') && start + 1 < key.len() - 1 => {
            &key[start + 1..key.len() - 1]
        }
        _ => key,
    }
}

/// True when this price or cost key must not be taken from this person.
fn hidden_key(registry: &crate::registry::Registry, user: &User, key: &str) -> bool {
    (!user.see_prices() && registry.all_price_keys.contains(key))
        || (!user.see_costs() && registry.all_cost_keys.contains(key))
}

/// A hidden price or cost key that the request carried with a value.
struct HiddenValue {
    key: String,
    value: Value,
}

/// A request body with its hidden price and cost keys taken out, and the values that were taken
/// out of keys the door does not `takes`.
struct CheckedBody {
    bytes: Option<Vec<u8>>,
    taken: Vec<HiddenValue>,
}

fn blank(value: &Value) -> bool {
    value.is_null() || value.as_str().is_some_and(|s| s.trim().is_empty())
}

/// Takes hidden price and cost keys out of a request body, at every depth. A null (or empty text)
/// value is always taken out, so that it leaves the saved value. A value under a key the door
/// `takes` stays. Any other hidden key with a value is taken out and noted in `taken`, for the
/// caller to allow when the value equals what is saved. Gives `None` when no key changed.
fn check_body(
    bytes: &[u8],
    content_type: &str,
    hidden: &impl Fn(&str) -> bool,
    takes: &[&str],
) -> Option<CheckedBody> {
    let json = content_type == "application/json" || content_type.ends_with("+json");
    if json {
        let mut value: Value = serde_json::from_slice(bytes).ok()?;
        let mut taken = Vec::new();
        if !check_keys(&mut value, hidden, takes, &mut taken) {
            return None;
        }
        let bytes = serde_json::to_vec(&value).ok();
        return Some(CheckedBody { bytes, taken });
    }
    if content_type == "application/x-www-form-urlencoded" {
        let pairs: Vec<(String, String)> = url::form_urlencoded::parse(bytes)
            .map(|(k, v)| (k.into_owned(), v.into_owned()))
            .collect();
        let mut changed = false;
        let mut taken = Vec::new();
        let mut out = url::form_urlencoded::Serializer::new(String::new());
        for (key, value) in pairs {
            let leaf = leaf_key(&key);
            if !hidden(leaf) {
                out.append_pair(&key, &value);
                continue;
            }
            changed = true;
            let present = !value.trim().is_empty();
            if takes.contains(&leaf) {
                if present {
                    out.append_pair(&key, &value);
                }
            } else if present {
                taken.push(HiddenValue {
                    key: leaf.to_owned(),
                    value: Value::String(value),
                });
            }
        }
        if !changed {
            return None;
        }
        return Some(CheckedBody {
            bytes: Some(out.finish().into_bytes()),
            taken,
        });
    }
    None
}

/// Removes hidden keys from objects and arrays. True when one changed.
fn check_keys(
    value: &mut Value,
    hidden: &impl Fn(&str) -> bool,
    takes: &[&str],
    taken: &mut Vec<HiddenValue>,
) -> bool {
    match value {
        Value::Object(map) => {
            let mut changed = false;
            let keys: Vec<String> = map.keys().cloned().collect();
            for key in keys {
                if !hidden(&key) {
                    if let Some(child) = map.get_mut(&key) {
                        changed |= check_keys(child, hidden, takes, taken);
                    }
                    continue;
                }
                let mut value = map.remove(&key).unwrap_or(Value::Null);
                changed = true;
                if takes.contains(&key.as_str()) {
                    if !blank(&value) {
                        check_keys(&mut value, hidden, takes, taken);
                        map.insert(key, value);
                    }
                } else if !blank(&value) {
                    taken.push(HiddenValue { key, value });
                }
            }
            changed
        }
        Value::Array(list) => {
            let mut changed = false;
            for child in list {
                changed |= check_keys(child, hidden, takes, taken);
            }
            changed
        }
        _ => false,
    }
}

/// The id of a path that holds exactly one number, such as `/api/v1/tasks/7`.
fn single_id(path: &str) -> Option<i64> {
    let mut found = None;
    for part in path.split('/') {
        if !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit()) {
            if found.is_some() {
                return None;
            }
            found = Some(part.parse::<i64>().ok()?);
        }
    }
    found
}

/// True when this hidden value equals the value saved in the row of this path. Only a path with
/// one number is looked at, and only a table named by a part of the path; else there is no single
/// saved row to compare with.
fn same_as_saved(r: &Reader, key: &str, value: &Value, id: i64, path: &str) -> Result<bool> {
    let named: HashSet<String> = path
        .split('/')
        .filter(|part| !part.is_empty())
        .map(|part| part.replace('-', "_"))
        .collect();
    let tables = twb_schema::tables(r).map_err(Error::internal)?;
    let wanted = serde_json::from_value::<crate::Dec4>(value.clone()).ok();
    for (table, columns) in tables {
        if !named.contains(&table) {
            continue;
        }
        if !columns.iter().any(|c| c == key) || !columns.iter().any(|c| c == "id") {
            continue;
        }
        let sql = format!("SELECT \"{key}\" FROM \"{table}\" WHERE id = ?1");
        let stored: Option<rusqlite::types::Value> =
            r.query_row(&sql, [id], |row| row.get(0)).optional()?;
        let Some(stored) = stored else {
            continue;
        };
        match stored {
            rusqlite::types::Value::Integer(raw) => {
                if wanted.is_some_and(|w| w.raw() == raw) {
                    return Ok(true);
                }
            }
            rusqlite::types::Value::Text(text) => {
                if let Some(w) = wanted
                    && crate::Dec4::parse(text.trim()).is_ok_and(|v| v.raw() == w.raw())
                {
                    return Ok(true);
                }
            }
            _ => {}
        }
    }
    Ok(false)
}

async fn same_as_saved_row(app: &App, key: &str, value: &Value, path: &str) -> Result<bool> {
    let Some(id) = single_id(path) else {
        return Ok(false);
    };
    let (key, value, path) = (key.to_owned(), value.clone(), path.to_owned());
    app.read(move |r| same_as_saved(r, &key, &value, id, &path))
        .await
}

fn price_error(keys: &[String]) -> Error {
    let mut e = Error::new(
        StatusCode::FORBIDDEN,
        "price_not_allowed",
        "You may not set prices.",
    );
    for key in keys {
        e = e.and_field(key.clone(), "You may not set prices.");
    }
    e
}

/// Checks hidden price and cost keys in a request body for a person who may not see them. Keys the
/// door `takes` stay. A null value leaves the saved value. A hidden key the door does not `takes`
/// is refused with 403, unless its value equals the value saved in the row of the path.
async fn check_hidden_body(
    app: &App,
    user: &User,
    takes: &[&str],
    path: &str,
    bytes: &[u8],
    content_type: &str,
) -> Result<Option<Vec<u8>>> {
    let registry = app.registry();
    let hidden = |key: &str| hidden_key(registry, user, key);
    let Some(mut checked) = check_body(bytes, content_type, &hidden, takes) else {
        return Ok(None);
    };
    let mut refused = Vec::new();
    for item in &checked.taken {
        if !same_as_saved_row(app, &item.key, &item.value, path).await? {
            refused.push(item.key.clone());
        }
    }
    if !refused.is_empty() {
        return Err(price_error(&refused));
    }
    if checked.bytes.is_none() {
        return Err(Error::internal("a request body could not be rewritten"));
    }
    Ok(checked.bytes.take())
}

pub(crate) fn hide_keys(
    value: &mut Value,
    price: &HashSet<&'static str>,
    see_prices: bool,
    shows: &[&'static str],
    cost: &HashSet<&'static str>,
    see_costs: bool,
) {
    match value {
        Value::Object(map) => {
            for (key, v) in map.iter_mut() {
                let shown = shows.contains(&key.as_str());
                if (!see_prices && !shown && price.contains(key.as_str()))
                    || (!see_costs && cost.contains(key.as_str()))
                {
                    *v = Value::Null;
                } else {
                    hide_keys(v, price, see_prices, shows, cost, see_costs);
                }
            }
        }
        Value::Array(list) => list
            .iter_mut()
            .for_each(|v| hide_keys(v, price, see_prices, shows, cost, see_costs)),
        _ => {}
    }
}

/// The price filter on a finished reply.
async fn filtered(response: Response, app: &App, user: &User, shows: &[&'static str]) -> Response {
    let json = response
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.contains("json"));
    let attachment = response.headers().contains_key(header::CONTENT_DISPOSITION);
    if !json || attachment || (user.see_prices() && user.see_costs()) {
        return response;
    }
    let (mut parts, body) = response.into_parts();
    let result: Result<Vec<u8>> = async {
        let bytes = to_bytes(body, usize::MAX).await.map_err(Error::internal)?;
        let mut value: Value = serde_json::from_slice(&bytes)?;
        // The `fields` of an error hold texts for people, never prices: keep them as they are.
        let error = parts.status.is_client_error() || parts.status.is_server_error();
        let fields = if error {
            value.as_object_mut().and_then(|m| m.remove("fields"))
        } else {
            None
        };
        hide_keys(
            &mut value,
            &app.registry().all_price_keys,
            user.see_prices(),
            shows,
            &app.registry().all_cost_keys,
            user.see_costs(),
        );
        if let (Some(fields), Some(map)) = (fields, value.as_object_mut()) {
            map.insert("fields".to_owned(), fields);
        }
        Ok(serde_json::to_vec(&value)?)
    }
    .await;
    match result {
        Ok(bytes) => {
            parts.headers.remove(header::CONTENT_LENGTH);
            Response::from_parts(parts, Body::from(bytes))
        }
        Err(e) => e.into_response(),
    }
}

fn header_text<'a>(headers: &'a HeaderMap, name: &str) -> Option<&'a str> {
    headers.get(name).and_then(|v| v.to_str().ok())
}

fn api_key(headers: &HeaderMap) -> Option<String> {
    let bearer = header_text(headers, "authorization").and_then(|v| {
        let mut parts = v.split_whitespace();
        match (parts.next(), parts.next(), parts.next()) {
            (Some(scheme), Some(token), None)
                if scheme.eq_ignore_ascii_case("bearer")
                    || scheme.eq_ignore_ascii_case("token") =>
            {
                Some(token.to_owned())
            }
            _ => None,
        }
    });
    bearer.or_else(|| header_text(headers, "x-api-key").map(str::to_owned))
}

pub(crate) fn cookie(headers: &HeaderMap, name: &str) -> Option<String> {
    headers
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(';'))
        .filter_map(|p| p.trim().split_once('='))
        .find(|(k, _)| *k == name)
        .map(|(_, v)| v.to_owned())
}

/// The host name of a `Host` header, without its port and in small letters.
fn host_only(text: &str) -> String {
    let text = text.trim().to_ascii_lowercase();
    if let Some(rest) = text.strip_prefix('[')
        && let Some((inside, _)) = rest.split_once(']')
    {
        return inside.to_owned();
    }
    match text.rsplit_once(':') {
        Some((host, port)) if !port.is_empty() && port.bytes().all(|b| b.is_ascii_digit()) => {
            host.to_owned()
        }
        _ => text,
    }
}

/// The host name of `app_base_url`, in small letters.
fn base_host(base: &str) -> Option<String> {
    url::Url::parse(base.trim())
        .ok()
        .and_then(|u| u.host_str().map(str::to_ascii_lowercase))
}

/// True when `https` should be on: a secure cookie stays off only for a direct plain http request
/// to another host than `app_base_url` (the office network opened by address).
fn cookie_https(trusted: bool, forwarded_https: bool, base: &str, host: &str) -> bool {
    let base_https = base.trim().to_ascii_lowercase().starts_with("https://");
    let direct_plain = !trusted && !forwarded_https;
    let same_host = base_host(base).is_some_and(|b| b == host_only(host));
    if direct_plain && !same_host {
        false
    } else {
        (trusted && forwarded_https) || base_https
    }
}

/// Asked from this computer itself: the connection, the address in the browser, and no sign of a proxy.
fn is_local(peer: IpAddr, headers: &HeaderMap) -> bool {
    let forwarded = [
        "x-forwarded-for",
        "x-forwarded-host",
        "forwarded",
        "x-real-ip",
        "cf-connecting-ip",
        "via",
    ]
    .iter()
    .any(|h| headers.contains_key(*h));
    let host = header_text(headers, "host").unwrap_or("localhost");
    let host = match host.rsplit_once(':') {
        Some((h, port)) if port.bytes().all(|b| b.is_ascii_digit()) => h,
        _ => host,
    };
    peer.is_loopback() && !forwarded && matches!(host, "localhost" | "127.0.0.1" | "[::1]")
}

struct Door {
    app: App,
    need: Need,
}

enum Who {
    Nobody,
    BadKey,
    Cookie(Box<User>, Option<String>, crate::Instant),
    ClientSession {
        client_id: i64,
        touch: Option<String>,
    },
    Key(Box<auth::KeyUser>),
}

async fn pass(door: &Door, mut request: axum::extract::Request, next: Next) -> Result<Response> {
    let app = door.app.clone();
    let need = door.need;
    if !need.before_setup && !app.has_user().await? {
        return Err(Error::new(
            // 401, so that the screens go to sign-in, which goes on to the setup.
            StatusCode::UNAUTHORIZED,
            "setup_required",
            "The first setup is not done yet.",
        ));
    }
    let headers = request.headers();
    let peer = request
        .extensions()
        .get::<ConnectInfo<SocketAddr>>()
        .map_or(IpAddr::V4(Ipv4Addr::LOCALHOST), |c| c.0.ip().to_canonical());
    let local = is_local(peer, headers);
    let key = api_key(headers);
    let session = cookie(headers, auth::SESSION_COOKIE);
    // Every line of the header: each proxy may add one of its own.
    let forwarded_for = headers
        .get_all("x-forwarded-for")
        .iter()
        .map(|v| v.to_str().unwrap_or("?"))
        .collect::<Vec<_>>()
        .join(",");
    let forwarded_https =
        header_text(headers, "x-forwarded-proto").is_some_and(|v| v.trim() == "https");
    let user_agent =
        header_text(headers, "user-agent").map(|v| v.chars().take(300).collect::<String>());
    let has_csrf_header = headers.contains_key(auth::CSRF_HEADER);
    let host_header = header_text(headers, "host").unwrap_or("").to_owned();
    let idempotency_header = header_text(headers, "idempotency-key").map(str::to_owned);

    let is_forwarded = ["x-forwarded-for", "x-real-ip", "forwarded"]
        .iter()
        .any(|h| headers.contains_key(*h));
    let proxy_app = app.clone();
    let extra = app.extra_proxies().to_vec();
    let public = matches!(need.rule, Rule::Public(_));
    let (ip, https, who, disabled, must_change, limits, must_setup_2fa) = app
        .read(move |r| {
            let setting: String = r.setting("trusted_proxies")?;
            let proxies: Vec<&str> = setting
                .split([',', ' '])
                .chain(extra.iter().map(String::as_str))
                .filter(|s| !s.is_empty())
                .collect();
            let trusted = App::is_proxy(peer, &proxies);
            if is_forwarded && !trusted {
                proxy_app.note_unknown_proxy(peer);
            }
            let mut ip = peer;
            if trusted {
                // The address nearest to us that is not itself a proxy.
                for hop in forwarded_for.rsplit(',') {
                    let Ok(address) = hop.trim().parse::<IpAddr>() else {
                        break;
                    };
                    ip = address.to_canonical();
                    if !App::is_proxy(ip, &proxies) {
                        break;
                    }
                }
            }
            let who = match (&key, &session) {
                (Some(k), _) => match auth::key_user(r, k, Some(ip))? {
                    Some(u) => Who::Key(Box::new(u)),
                    None => Who::BadKey,
                },
                (None, Some(token)) => match auth::session_user(r, token)? {
                    Some(auth::SessionWho::User {
                        user,
                        touch,
                        created,
                    }) => Who::Cookie(user, touch.then(|| token.clone()), created),
                    Some(auth::SessionWho::Client { client_id, touch }) => Who::ClientSession {
                        client_id,
                        touch: touch.then(|| token.clone()),
                    },
                    None => Who::Nobody,
                },
                _ => Who::Nobody,
            };
            let disabled: String = r.setting("disabled_module_ids")?;
            let disabled: BTreeSet<String> = serde_json::from_str(&disabled).unwrap_or_default();
            // An https web address means a proxy in front, also one that is not listed. A browser
            // on the office network that opens the plain address directly gets a cookie without
            // `Secure`, or the browser would not keep it.
            let address: String = r.setting("app_base_url")?;
            let https = cookie_https(trusted, forwarded_https, &address, &host_header);
            let person = match &who {
                Who::Cookie(user, _, _) => Some(user.id),
                Who::Key(key) => key.user.as_ref().map(|u| u.id),
                _ => None,
            };
            let must_change = match person {
                Some(id) => r.query_row(
                    "SELECT password_change_required FROM users WHERE id = ?1",
                    [id],
                    |x| x.get(0),
                )?,
                None => false,
            };
            let must_setup_2fa = match person {
                Some(id) => {
                    let (enabled, secret, confirmed): (
                        bool,
                        Option<String>,
                        Option<crate::Instant>,
                    ) = r.query_row(
                        "SELECT two_factor_enabled, two_factor_secret, two_factor_confirmed_at
                             FROM users WHERE id = ?1",
                        [id],
                        |x| Ok((x.get(0)?, x.get(1)?, x.get(2)?)),
                    )?;
                    // A person whose second step was lost in a restore must set it up again,
                    // whatever the office rule says.
                    let reset_needed = enabled
                        && (confirmed.is_none()
                            || secret.as_deref() == Some(crate::TWO_FACTOR_RESET_MARKER));
                    if reset_needed {
                        true
                    } else {
                        let required = r.registry().settings.contains_key("require_2fa_for_admins")
                            && r.setting::<bool>("require_2fa_for_admins")?;
                        let admin = match &who {
                            Who::Cookie(u, _, _) => u.is_admin,
                            Who::Key(k) => k.user.as_ref().is_some_and(|u| u.is_admin),
                            _ => false,
                        };
                        required && admin && !enabled
                    }
                }
                None => false,
            };
            let limits = auth::api_rate_limits(r);
            Ok((
                ip,
                https,
                who,
                disabled,
                must_change,
                limits,
                must_setup_2fa,
            ))
        })
        .await?;

    let session_created_at = match &who {
        Who::Cookie(_, _, created) => Some(*created),
        _ => None,
    };
    let (user, key_id, client_id, via_key): (Option<Arc<User>>, Option<i64>, Option<i64>, bool) =
        match who {
            Who::Nobody => (None, None, None, false),
            // A public route may have its own kind of key.
            Who::BadKey if public => (None, None, None, false),
            Who::BadKey => {
                return Err(Error::new(
                    StatusCode::UNAUTHORIZED,
                    "invalid_token",
                    "This API key is not valid.",
                ));
            }
            Who::ClientSession { client_id, touch } => {
                let change = !matches!(
                    *request.method(),
                    Method::GET | Method::HEAD | Method::OPTIONS
                );
                if change && !has_csrf_header {
                    return Err(Error::new(
                        StatusCode::FORBIDDEN,
                        "missing_header",
                        "Reload the page and try again.",
                    ));
                }
                if let Some(token) = touch {
                    app.write(move |tx| auth::touch_session(tx, &token, None))
                        .await?;
                }
                (None, None, Some(client_id), false)
            }
            Who::Cookie(user, touch, _) => {
                let change = !matches!(
                    *request.method(),
                    Method::GET | Method::HEAD | Method::OPTIONS
                );
                if change && !has_csrf_header {
                    return Err(Error::new(
                        StatusCode::FORBIDDEN,
                        "missing_header",
                        "Reload the page and try again.",
                    ));
                }
                if let Some(token) = touch {
                    let id = user.id;
                    app.write(move |tx| auth::touch_session(tx, &token, Some(id)))
                        .await?;
                }
                (Some(Arc::from(user)), None, None, false)
            }
            // A key of the client portal is a client identity, the same as a client session.
            Who::Key(key) if key.client_id.is_some() => {
                if !public && need.client {
                    if !need.takes_keys() {
                        app.agent_access().record_rejected("forbidden");
                        return Err(Error::new(
                            StatusCode::FORBIDDEN,
                            "forbidden",
                            "API keys cannot be used here.",
                        ));
                    }
                    if !need.accepts_scope(&key.scopes) {
                        app.agent_access().record_rejected("forbidden");
                        let wanted = need.scopes().join(", ");
                        return Err(Error::new(
                            StatusCode::FORBIDDEN,
                            "forbidden",
                            format!("This API key needs the scope {wanted}."),
                        ));
                    }
                }
                // The rate limit and the usage count hold on every door, also on a public one.
                if let Some(id) = key.key_id {
                    let now = app.now();
                    let (per_minute, per_hour) = limits;
                    if let Err(e) = app.limit().take(id, now, per_minute, per_hour) {
                        app.agent_access().record_rejected("rate_limited");
                        return Err(e);
                    }
                    app.write(move |tx| {
                        tx.execute(
                            "UPDATE api_tokens SET last_used_at = ?1, usage_count = usage_count + 1 WHERE id = ?2",
                            (now, id),
                        )?;
                        Ok(())
                    })
                    .await?;
                }
                (None, key.key_id, key.client_id, true)
            }
            // On an open door a key is a person only when the door takes keys and this one has the scope.
            Who::Key(key) if public && !need.accepts_scope(&key.scopes) => {
                (None, None, None, false)
            }
            Who::Key(key) => {
                if !need.takes_keys() {
                    app.agent_access().record_rejected("forbidden");
                    return Err(Error::new(
                        StatusCode::FORBIDDEN,
                        "forbidden",
                        "API keys cannot be used here.",
                    ));
                }
                if !need.accepts_scope(&key.scopes) {
                    app.agent_access().record_rejected("forbidden");
                    let wanted = need.scopes().join(", ");
                    return Err(Error::new(
                        StatusCode::FORBIDDEN,
                        "forbidden",
                        format!("This API key needs the scope {wanted}."),
                    ));
                }
                let now = app.now();
                if let Some(id) = key.key_id {
                    let (per_minute, per_hour) = limits;
                    if let Err(e) = app.limit().take(id, now, per_minute, per_hour) {
                        app.agent_access().record_rejected("rate_limited");
                        return Err(e);
                    }
                    app.write(move |tx| {
                        tx.execute(
                            "UPDATE api_tokens SET last_used_at = ?1, usage_count = usage_count + 1 WHERE id = ?2",
                            (now, id),
                        )?;
                        Ok(())
                    })
                    .await?;
                }
                let user = key.user.ok_or_else(Error::unauthorized)?;
                (Some(Arc::new(user)), key.key_id, None, true)
            }
        };

    // Closed unless opened: a client session or a client key gets 403 on every door that does not
    // say `Need::client()` (or mark itself open to clients, as sign-out does). One place for all.
    if client_id.is_some() && !need.client {
        return Err(Error::forbidden());
    }

    // Such a person is nobody on an open door, and has only two other doors.
    // A door read without the session: a signed-in visitor is nobody on it, so the reply is the
    // same as for a visitor who is not signed in. A client session was already closed above.
    let user = user.filter(|_| !need.no_session && !(must_change && public));
    if must_change && !public && !BEFORE_NEW_PASSWORD.contains(&request.uri().path()) {
        return Err(Error::new(
            StatusCode::FORBIDDEN,
            "password_change_required",
            "Change your password first.",
        ));
    }
    if must_setup_2fa && !public && !BEFORE_TWO_STEP.contains(&request.uri().path()) {
        return Err(Error::new(
            StatusCode::FORBIDDEN,
            "two_factor_setup_required",
            "Set up two-step sign-in first.",
        ));
    }

    if !public {
        if client_id.is_some() {
            // A client identity only passes the client doors; it never passes a permission door.
            if !matches!(need.rule, Rule::SignedIn | Rule::Client) {
                return Err(Error::forbidden());
            }
        } else {
            let user = user.as_ref().ok_or_else(Error::unauthorized)?;
            match need.rule {
                Rule::Public(_) | Rule::SignedIn | Rule::Client => {}
                Rule::Admin if user.is_admin => {}
                Rule::Permission(p) if user.can(p) => {}
                Rule::AnyPermission(list) if user.can_any(list) => {}
                Rule::AdminOrPermission(p) if user.is_admin || user.can(p) => {}
                _ => return Err(Error::forbidden()),
            }
        }
    }
    if let Some(id) = need.module {
        // Also for open doors: without a person, the module must be on for everybody.
        let who = match user.as_deref() {
            Some(u) => modules::Who {
                is_admin: u.is_admin,
                is_super_admin: u.is_super_admin,
                hidden_by_role: &u.hidden_modules_by_role,
            },
            None => modules::Who {
                is_admin: false,
                is_super_admin: false,
                hidden_by_role: &[],
            },
        };
        if !modules::is_enabled(id, &disabled, &who) {
            let name = modules::module(id).map_or(id, |m| m.name);
            return Err(Error::new(
                StatusCode::FORBIDDEN,
                "module_disabled",
                format!("Module '{name}' is disabled."),
            ));
        }
    }

    // A person who may not see a price or cost must not set it. A null value leaves the saved
    // value. Only the keys the door `takes` keep a value; any other hidden key with a value that
    // is not what is saved is refused before the handler reads the body.
    if let Some(person) = &user
        && !matches!(
            *request.method(),
            Method::GET | Method::HEAD | Method::OPTIONS
        )
        && (!person.see_prices() || !person.see_costs())
    {
        let content_type = header_text(request.headers(), "content-type")
            .unwrap_or("")
            .split(';')
            .next()
            .unwrap_or("")
            .trim()
            .to_ascii_lowercase();
        let json_or_form = content_type == "application/json"
            || content_type.ends_with("+json")
            || content_type == "application/x-www-form-urlencoded";
        // A streamed body that is an upload is left to its handler and to the `Upload` extractor;
        // JSON and form bodies are small and are checked here too.
        if !need.streamed_body || json_or_form {
            let path = request.uri().path().to_owned();
            let (parts, body) = request.into_parts();
            let body_cap = if need.streamed_body {
                MAX_BODY
            } else {
                need.max_body.unwrap_or(MAX_BODY)
            };
            let bytes = to_bytes(body, body_cap)
                .await
                .map_err(Error::internal)?
                .to_vec();
            let changed =
                check_hidden_body(&app, person, need.takes, &path, &bytes, &content_type).await?;
            request = match changed {
                Some(changed) => {
                    let mut parts = parts;
                    parts.headers.remove(header::CONTENT_LENGTH);
                    axum::extract::Request::from_parts(parts, Body::from(changed))
                }
                None => axum::extract::Request::from_parts(parts, Body::from(bytes)),
            };
        }
    }

    // The one rule for files with money inside (`Need::file_money`). After the body check, so a
    // hidden price key that was sent gets its own reply; before anything is done for the door.
    if let (Some(money), Some(person)) = (need.file_money, &user)
        && !need.file_money_in_handler
    {
        money.check(person)?;
    }

    // A door that asks for it replays the saved reply of an API key when the same `Idempotency-Key`
    // comes back with the same method, path and body.
    let hooks = app.registry().api_hooks;
    let mut idem = match (need.idempotency, key_id, hooks) {
        (Some(scope), Some(id), Some(h)) => {
            (h.idempotency_key)(idempotency_header.as_deref()).map(|key| {
                (
                    scope,
                    id,
                    key,
                    h,
                    String::new(),
                    String::new(),
                    String::new(),
                )
            })
        }
        _ => None,
    };
    if idem.is_some() {
        let method = request.method().as_str().to_owned();
        let path = request.uri().path().to_owned();
        let (parts, body) = request.into_parts();
        let body_cap = if need.streamed_body {
            MAX_BODY
        } else {
            need.max_body.unwrap_or(MAX_BODY)
        };
        let bytes = to_bytes(body, body_cap)
            .await
            .map_err(Error::internal)?
            .to_vec();
        let hash = sha256_hex(&bytes);
        request = axum::extract::Request::from_parts(parts, Body::from(bytes));
        if let Some(slot) = idem.as_mut() {
            slot.4 = method;
            slot.5 = path;
            slot.6 = hash;
        }
    }
    if let Some((scope, id, key, hooks, method, path, body_hash)) = idem.clone() {
        let start = app
            .write(move |tx| {
                (hooks.idempotency_begin)(tx, id, scope, &key, &method, &path, &body_hash)
            })
            .await?;
        match start {
            IdempotencyStart::Replay(status, body) => {
                let code = StatusCode::from_u16(status).unwrap_or(StatusCode::OK);
                let reply = (
                    code,
                    [(header::CONTENT_TYPE, "application/json")],
                    Body::from(body.to_string()),
                )
                    .into_response();
                // The rights of now decide what money this replay shows.
                return match user {
                    Some(user) => Ok(filtered(reply, &app, &user, need.shows).await),
                    None => Ok(reply),
                };
            }
            IdempotencyStart::Conflict => {
                return Err(Error::new(
                    StatusCode::CONFLICT,
                    "idempotency_in_progress",
                    "A request with this Idempotency-Key is still running. Try again in a moment.",
                ));
            }
            IdempotencyStart::Mismatch => {
                return Err(Error::new(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "idempotency_mismatch",
                    "This Idempotency-Key was used with a different request.",
                ));
            }
            IdempotencyStart::Proceed => {}
        }
    }

    // A client door and an office person: which client, asked at every request.
    let person_client = match &user {
        Some(person) if matches!(need.rule, Rule::Client) => {
            Some(person_client(&app, person.id).await?)
        }
        _ => None,
    };

    let ctx = Ctx {
        app: app.clone(),
        user: user.clone(),
        client_id,
        person_client,
        ip: Some(ip),
        user_agent,
        local,
        https,
        path: request.uri().path().to_owned(),
        key_id,
        via_key,
        session_created_at,
        shows: need.shows,
        takes: need.takes,
    };
    let audit_method = request.method().as_str().to_owned();
    let audit_path = request.uri().path().to_owned();
    request.extensions_mut().insert(ctx);
    let mut response = next.run(request).await;
    if via_key && audit_path.starts_with("/api/v1/") {
        let status_code = response.status().as_u16();
        if status_code == 429 {
            app.agent_access().record_rejected("rate_limited");
        } else {
            let token_name: String = if let Some(id) = key_id {
                app.read(move |r| {
                    Ok(
                        r.query_row("SELECT name FROM api_tokens WHERE id = ?1", [id], |row| {
                            row.get::<_, String>(0)
                        })
                        .unwrap_or_else(|_| "api_key".to_owned()),
                    )
                })
                .await
                .unwrap_or_else(|_| "api_key".to_owned())
            } else {
                "oauth_token".to_owned()
            };
            let clean_path: String = audit_path
                .chars()
                .filter(|ch| ch.is_ascii_graphic() || *ch == ' ')
                .take(128)
                .collect();
            app.agent_access()
                .record_audit(crate::agent_access::AgentAuditEntry {
                    timestamp: app.now().to_string(),
                    token_id: key_id
                        .map(|id| id.to_string())
                        .unwrap_or_else(|| "oauth".to_owned()),
                    token_name,
                    method: audit_method,
                    path_or_tool: clean_path,
                    outcome: if status_code < 400 {
                        "ok".to_owned()
                    } else {
                        "error".to_owned()
                    },
                    status_code,
                })
                .await;
        }
    }
    if let Some((scope, id, key, hooks, _, _, _)) = idem.clone() {
        let json = response
            .headers()
            .get(header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .is_some_and(|v| v.contains("json"));
        if response.status().is_success() && json {
            let (mut parts, body) = response.into_parts();
            let bytes = to_bytes(body, usize::MAX).await.map_err(Error::internal)?;
            let saved = if let Ok(value) = serde_json::from_slice::<Value>(&bytes) {
                let status = parts.status.as_u16();
                let reply_key = key.clone();
                app.write(move |tx| {
                    (hooks.idempotency_finish)(tx, id, scope, &reply_key, status, &value)
                })
                .await
            } else {
                Ok(())
            };
            if let Err(e) = saved {
                tracing::warn!("the idempotency reply was not kept: {e}");
                let abort_key = key.clone();
                let _ = app
                    .write(move |tx| (hooks.idempotency_abort)(tx, id, scope, &abort_key))
                    .await;
            }
            parts.headers.remove(header::CONTENT_LENGTH);
            response = Response::from_parts(parts, Body::from(bytes));
        } else {
            // Errors are not kept: free the key for a new try.
            let abort_key = key.clone();
            let _ = app
                .write(move |tx| (hooks.idempotency_abort)(tx, id, scope, &abort_key))
                .await;
        }
    }
    Ok(match user {
        Some(user) => filtered(response, &app, &user, need.shows).await,
        None => response,
    })
}

fn sha256_hex(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

async fn guard(
    State(door): State<Arc<Door>>,
    request: axum::extract::Request,
    next: Next,
) -> Response {
    match pass(&door, request, next).await {
        Ok(r) => r,
        Err(e) => e.into_response(),
    }
}

/// CORS for `/api/v1`: answers of preflight and of every other call. The rules come from the area
/// `apikeys`; without them no other site may read.
async fn cors(State(app): State<App>, request: axum::extract::Request, next: Next) -> Response {
    let path = request.uri().path().to_owned();
    if !path.starts_with("/api/v1/") {
        return next.run(request).await;
    }
    let Some(hooks) = app.registry().api_hooks else {
        return next.run(request).await;
    };
    let headers = request.headers();
    let host = header_text(headers, "host").unwrap_or("").to_owned();
    let forwarded_proto = header_text(headers, "x-forwarded-proto").map(str::to_owned);
    let forwarded_host = header_text(headers, "x-forwarded-host").map(str::to_owned);
    let scheme = forwarded_proto
        .as_deref()
        .and_then(|p| p.split(',').next())
        .map(str::trim)
        .filter(|p| !p.is_empty())
        .unwrap_or("http")
        .to_owned();
    let origin = header_text(headers, "origin").map(str::to_owned);
    let base = app.base_url();
    let setting = app
        .read(|r| {
            Ok(
                if r.registry().settings.contains_key("cors_allowed_origins") {
                    r.setting::<String>("cors_allowed_origins")?
                } else {
                    String::new()
                },
            )
        })
        .await
        .unwrap_or_default();
    let allowed = (hooks.cors_allowed_origins)(&setting, &base);
    if request.method() == Method::OPTIONS {
        let headers = (hooks.cors_preflight)(
            origin.as_deref(),
            &allowed,
            &scheme,
            &host,
            forwarded_proto.as_deref(),
            forwarded_host.as_deref(),
        );
        let mut response = StatusCode::NO_CONTENT.into_response();
        if let Some(list) = headers {
            for (name, value) in list {
                if let (Ok(name), Ok(value)) = (
                    header::HeaderName::from_bytes(name.as_bytes()),
                    header::HeaderValue::from_str(&value),
                ) {
                    response.headers_mut().insert(name, value);
                }
            }
        }
        return response;
    }
    let origin_for_check = origin.as_deref();
    let permitted = (hooks.cors_origin_allowed)(
        origin_for_check,
        &allowed,
        &scheme,
        &host,
        forwarded_proto.as_deref(),
        forwarded_host.as_deref(),
    );
    let mut response = next.run(request).await;
    // The answer depends on the Origin header, also when no other site is allowed.
    append_vary(response.headers_mut(), "Origin");
    if permitted
        && let Some(origin) = origin
        && let Ok(value) = header::HeaderValue::from_str(&origin)
    {
        let h = response.headers_mut();
        h.insert(header::ACCESS_CONTROL_ALLOW_ORIGIN, value);
        h.insert(
            header::ACCESS_CONTROL_ALLOW_METHODS,
            header::HeaderValue::from_static("GET, POST, PUT, PATCH, DELETE, OPTIONS"),
        );
        h.insert(
            header::ACCESS_CONTROL_ALLOW_HEADERS,
            header::HeaderValue::from_static(
                "Authorization, Content-Type, Accept, X-Request-ID, Idempotency-Key",
            ),
        );
    }
    response
}

/// Adds `value` to `Vary` when it is not there yet; other values stay.
fn append_vary(headers: &mut HeaderMap, value: &'static str) {
    let present = headers.get_all(header::VARY).iter().any(|v| {
        v.to_str().is_ok_and(|text| {
            text.split(',')
                .any(|part| part.trim().eq_ignore_ascii_case(value))
        })
    });
    if !present {
        headers.append(header::VARY, header::HeaderValue::from_static(value));
    }
}

/// The client of an office person on a client door; 403 when the portal is closed to them.
async fn person_client(app: &App, user_id: i64) -> Result<i64> {
    app.read(move |r| {
        if let Some(id) = auth::portal_client_of(r, auth::PortalWho::Person(user_id))? {
            return Ok(id);
        }
        let inactive: bool = r.query_row(
            "SELECT EXISTS (SELECT 1 FROM users u JOIN clients c ON c.id = u.client_id
                 WHERE u.id = ?1 AND u.client_portal_enabled = 1 AND c.status <> 'active')",
            [user_id],
            |x| x.get(0),
        )?;
        Err(if inactive {
            Error::new(
                StatusCode::FORBIDDEN,
                "inactive_client",
                "Your client account is inactive.",
            )
        } else {
            Error::forbidden()
        })
    })
    .await
}

/// Runs the hooks of the registry and the core slow-request log after every request. The hooks
/// that work run in a task of their own, so a slow or failing hook never holds up or changes the
/// reply. With no hook and no limit on slow requests, the cost is one check.
/// True while this session still speaks for this client. A live stream of the client portal asks
/// this again before it sends anything.
pub fn client_session_still(r: &Reader, token: &str, client_id: i64) -> Result<bool> {
    Ok(match auth::session_user(r, token)? {
        Some(auth::SessionWho::Client { client_id: id, .. }) => id == client_id,
        Some(auth::SessionWho::User { user, .. }) => {
            auth::portal_client_of(r, auth::PortalWho::Person(user.id))? == Some(client_id)
        }
        None => false,
    })
}

/// The live stream of one client of the client portal (`/api/v1/client-portal/live`). It tells
/// only what belongs to that client's area with a client door and an audience of that client.
pub async fn client_live(app: &App, token: String, client_id: i64) -> Response {
    use axum::response::sse::{Event as SseEvent, KeepAlive, Sse};
    use std::convert::Infallible;

    let (send, receive) =
        tokio::sync::mpsc::channel::<std::result::Result<SseEvent, Infallible>>(64);
    let mut signals = app.live();
    let mut stop = app.stopped();
    let app = app.clone();
    tokio::spawn(async move {
        let mut again = tokio::time::interval(Duration::from_secs(5));
        loop {
            let (signal, lagged) = tokio::select! {
                m = signals.recv() => match m {
                    Ok(signal) => (Some(signal), false),
                    Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => (None, true),
                    Err(tokio::sync::broadcast::error::RecvError::Closed) => return,
                },
                _ = again.tick() => (None, false),
                _ = stop.wait_for(|s| *s) => return,
                _ = send.closed() => return,
            };
            let (token, asked) = (token.clone(), signal.clone());
            let told = app
                .read(move |r| {
                    if !client_session_still(r, &token, client_id)? {
                        return Ok(None);
                    }
                    Ok(match asked {
                        Some(crate::events::Signal::Event { message, audience }) => Some(
                            crate::events::client_may_hear(r, client_id, &message, &audience)?,
                        ),
                        _ => Some(false),
                    })
                })
                .await;
            let Ok(Some(told)) = told else {
                return;
            };
            let text = match signal {
                Some(crate::events::Signal::Event { message, .. }) if told => {
                    serde_json::to_string(&message).unwrap_or_default()
                }
                _ if lagged => r#"{"event":"reload","data":null}"#.to_owned(),
                _ => continue,
            };
            if send.send(Ok(SseEvent::default().data(text))).await.is_err() {
                return;
            }
        }
    });
    Sse::new(tokio_stream::wrappers::ReceiverStream::new(receive))
        .keep_alive(KeepAlive::default())
        .into_response()
}

pub async fn request_hooks(
    State(app): State<App>,
    request: axum::extract::Request,
    next: Next,
) -> Response {
    let hooks = app.registry().hooks.as_ref();
    let has_hooks = hooks.is_some_and(|h| {
        h.after_request.is_some() || h.server_error.is_some() || h.reply_headers.is_some()
    });
    let instance = app.instance_id();
    let limit = crate::perf::slow_request_ms(instance);
    if !has_hooks && limit == 0 {
        return next.run(request).await;
    }
    let started = std::time::Instant::now();
    let method = request.method().as_str().to_owned();
    // The pattern of the route, never the path that was asked for.
    let route = request
        .extensions()
        .get::<MatchedPath>()
        .map(|m| m.as_str().to_owned())
        .unwrap_or_else(|| "unmatched".to_owned());
    let (mut response, query_count) =
        crate::perf::scoped(instance, limit > 0, next.run(request)).await;
    let duration = started.elapsed().as_secs_f64();
    let info = crate::hooks::RequestInfo {
        method,
        route,
        status: response.status().as_u16(),
        duration_seconds: duration,
    };
    if let Some(hooks) = hooks {
        if let Some(headers_hook) = hooks.reply_headers {
            let app_for_hook = app.clone();
            match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                headers_hook(&app_for_hook, &info)
            })) {
                Ok(headers) => {
                    for (name, value) in headers {
                        let parsed = (
                            header::HeaderName::from_bytes(name.as_bytes()),
                            header::HeaderValue::from_str(&value),
                        );
                        if let (Ok(name), Ok(value)) = parsed {
                            response.headers_mut().insert(name, value);
                        }
                    }
                }
                Err(_) => tracing::warn!("reply headers hook failed"),
            }
        }
        if let Some(hook) = hooks.after_request {
            let app_for_hook = app.clone();
            let info_for_hook = info.clone();
            match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                hook(&app_for_hook, info_for_hook)
            })) {
                Ok(fut) => app.spawn_hook("after request", fut),
                Err(_) => tracing::warn!("after request hook failed"),
            }
        }
        if info.status >= 500
            && let Some(hook) = hooks.server_error
        {
            let error = response
                .extensions()
                .get::<crate::hooks::ServerError>()
                .cloned()
                .unwrap_or_else(|| crate::hooks::ServerError {
                    status: info.status,
                    code: "server_error".to_owned(),
                    message: "An unhandled server error.".to_owned(),
                });
            let app_for_hook = app.clone();
            let info_for_hook = info.clone();
            match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                hook(&app_for_hook, info_for_hook, error)
            })) {
                Ok(fut) => app.spawn_hook("server error", fut),
                Err(_) => tracing::warn!("server error hook failed"),
            }
        }
    }
    let duration_ms = duration * 1000.0;
    if limit > 0 && duration_ms >= limit as f64 {
        match query_count {
            Some(count) => tracing::warn!(
                "slow_request method={} route={} duration_ms={duration_ms:.0} status={} query_count={count}",
                info.method,
                info.route,
                info.status
            ),
            None => tracing::warn!(
                "slow_request method={} route={} duration_ms={duration_ms:.0} status={}",
                info.method,
                info.route,
                info.status
            ),
        }
    }
    response
}

pub(crate) fn router(app: &App) -> Router {
    let mut router: Router<App> = Router::new();
    for (route, _) in &app.registry().routes {
        let door = Arc::new(Door {
            app: app.clone(),
            need: route.need,
        });
        let limit = if route.need.streamed_body {
            DefaultBodyLimit::disable()
        } else {
            DefaultBodyLimit::max(route.need.max_body.unwrap_or(MAX_BODY))
        };
        router = router.route(
            route.path,
            route
                .handler
                .clone()
                .route_layer(from_fn_with_state(door, guard))
                .layer(limit),
        );
    }
    router
        .route(
            "/api/{*rest}",
            axum::routing::any(|| async { Error::not_found("There is nothing at this address.") })
                .layer(DefaultBodyLimit::max(MAX_BODY)),
        )
        .layer(from_fn_with_state(app.clone(), cors))
        .with_state(app.clone())
        .layer(from_fn_with_state(app.clone(), request_hooks))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_secure_flag_stays_off_only_for_a_plain_office_network_address() {
        let base = "https://office.example.com";
        assert!(cookie_https(false, false, base, "office.example.com"));
        assert!(!cookie_https(false, false, base, "192.168.1.10:8088"));
        assert!(!cookie_https(false, false, base, "192.168.1.10"));
        // Through a proxy that says https, or with another base, the flag stays.
        assert!(cookie_https(true, true, base, "192.168.1.10:8088"));
        assert!(cookie_https(true, false, base, "192.168.1.10:8088"));
        // No base at all: a direct plain request is not secure.
        assert!(!cookie_https(false, false, "", "127.0.0.1:8088"));
        assert_eq!(host_only("[::1]:8088"), "::1");
        assert_eq!(host_only("Office.Example.com:443"), "office.example.com");
    }

    #[test]
    fn only_a_direct_browser_on_this_computer_is_local() {
        let lo: IpAddr = "127.0.0.1".parse().unwrap();
        let mut h = HeaderMap::new();
        h.insert("host", "127.0.0.1:8088".parse().unwrap());
        assert!(is_local(lo, &h));
        assert!(!is_local("192.0.2.1".parse().unwrap(), &h));
        h.insert("x-forwarded-for", "192.0.2.1".parse().unwrap());
        assert!(!is_local(lo, &h));
        let mut h = HeaderMap::new();
        h.insert("host", "office.example.com".parse().unwrap());
        assert!(!is_local(lo, &h));
    }

    #[test]
    fn a_door_may_keep_the_price_keys_it_names_visible() {
        let price: HashSet<&'static str> = ["amount", "tax_amount", "total_amount", "other_price"]
            .into_iter()
            .collect();
        let cost = HashSet::new();
        let mut value = serde_json::json!({
            "amount": 10, "tax_amount": 2, "total_amount": 12, "other_price": 5,
            "nested": {"amount": 3}
        });
        hide_keys(
            &mut value,
            &price,
            false,
            &["amount", "tax_amount", "total_amount"],
            &cost,
            false,
        );
        assert_eq!(value["amount"], serde_json::json!(10));
        assert_eq!(value["tax_amount"], serde_json::json!(2));
        assert_eq!(value["total_amount"], serde_json::json!(12));
        assert_eq!(value["other_price"], Value::Null);
        assert_eq!(value["nested"]["amount"], serde_json::json!(3));
        // Without the door's list, the same keys are hidden again.
        hide_keys(&mut value, &price, false, &[], &cost, false);
        assert_eq!(value["amount"], Value::Null);
        assert_eq!(value["total_amount"], Value::Null);
    }
}
