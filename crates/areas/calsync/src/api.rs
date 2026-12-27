//! The doors of calendar sync: connections, OAuth, sync, test and proposed hours.

use serde::{Deserialize, Serialize};
use ts_rs::TS;
use twb_core::axum::body::Body;
use twb_core::axum::http::{HeaderMap, StatusCode};
use twb_core::axum::response::Response;
use twb_core::serde_json::{Value, json};
use twb_core::{Ctx, Error, Json, ListQuery, Page, Path, Query, Result, Upload};

use crate::rules::{Provider, SyncSettings};
use crate::store::{self, Proposal, ProposalStatus, SyncEvent};
use crate::{google, outlook, rules, sync};

const ICS_RULES: twb_core::files::Rules = twb_core::files::Rules {
    max_bytes: 5 * 1024 * 1024,
    extensions: &["ics"],
};

#[derive(Debug, Serialize, TS)]
pub struct IntegrationDetail {
    pub integration: store::Integration,
    pub sync_events: Vec<SyncEvent>,
}

#[derive(Debug, Serialize, TS)]
pub struct ChoiceItem {
    pub id: i64,
    pub name: String,
}

#[derive(Debug, Serialize, TS)]
pub struct Choices {
    pub projects: Vec<ChoiceItem>,
}

// ---------------------------------------------------------------- connections

#[derive(Debug, Deserialize)]
pub struct ProviderWhich {
    provider: Option<String>,
}

pub async fn list(
    c: Ctx,
    Query(which): Query<ProviderWhich>,
    Query(query): Query<ListQuery>,
) -> Result<Json<Page<store::Integration>>> {
    let user = c.user()?;
    let provider = match which
        .provider
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        Some(text) => Some(
            Provider::parse(text)
                .ok_or_else(|| Error::field("provider", "Choose a calendar provider."))?,
        ),
        None => None,
    };
    let page = c
        .read(move |r| store::page(r, &user, provider, &query))
        .await?;
    Ok(Json(page))
}

pub async fn choices(c: Ctx) -> Result<Json<Choices>> {
    let user = c.user()?;
    let projects = c
        .read(move |r| {
            let scope = user.scope(r)?;
            let sql = format!(
                "SELECT id, name FROM projects WHERE status = 'active' AND {} ORDER BY name, id",
                scope.projects("id")
            );
            let mut q = r.prepare(&sql)?;
            let rows = q.query_map([], |row| {
                Ok(ChoiceItem {
                    id: row.get(0)?,
                    name: row.get(1)?,
                })
            })?;
            Ok(rows.collect::<twb_core::rusqlite::Result<Vec<_>>>()?)
        })
        .await?;
    Ok(Json(Choices { projects }))
}

pub async fn get(c: Ctx, Path(id): Path<i64>) -> Result<Json<IntegrationDetail>> {
    let user = c.user()?;
    let detail = c
        .read(move |r| {
            let stored = store::get_owned(r, &user, id)?;
            let events = store::recent_sync_events(r, id, 50)?;
            Ok(IntegrationDetail {
                integration: stored.integration,
                sync_events: events,
            })
        })
        .await?;
    Ok(Json(detail))
}

fn text_field(input: &Value, key: &str) -> String {
    input
        .get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .unwrap_or("")
        .to_owned()
}

fn bool_field(input: &Value, key: &str) -> Option<bool> {
    match input.get(key) {
        Some(Value::Bool(b)) => Some(*b),
        Some(Value::String(s)) => match s.trim().to_ascii_lowercase().as_str() {
            "true" | "1" | "on" | "yes" => Some(true),
            "false" | "0" | "off" | "no" => Some(false),
            _ => None,
        },
        Some(Value::Number(n)) => Some(n.as_i64().unwrap_or(0) != 0),
        _ => None,
    }
}

async fn check_active_project(c: &Ctx, project_id: Option<i64>) -> Result<()> {
    let Some(pid) = project_id else {
        return Ok(());
    };
    let found: bool = c
        .read(move |r| {
            Ok(r.query_row(
                "SELECT EXISTS (SELECT 1 FROM projects WHERE id = ?1 AND status = 'active')",
                [pid],
                |x| x.get(0),
            )?)
        })
        .await?;
    if found {
        Ok(())
    } else {
        Err(Error::field(
            "default_project_id",
            "Selected project not found or is not active.",
        ))
    }
}

async fn allow_private(c: &Ctx) -> Result<bool> {
    c.read(|r| r.setting("allow_private_addresses")).await
}

pub async fn save_caldav(c: Ctx, Json(input): Json<Value>) -> Result<Json<Value>> {
    let user = c.user()?;
    let allow_private = allow_private(&c).await?;
    let existing = {
        let user = user.clone();
        c.read(move |r| store::find_by_provider(r, user.id, Provider::Caldav))
            .await?
    };
    let old = existing
        .as_ref()
        .map(|e| e.integration.sync_settings.clone())
        .unwrap_or_else(|| SyncSettings::default_for(Provider::Caldav));
    let mut settings = rules::apply_settings(Provider::Caldav, &old, &input, allow_private)?;
    let username = text_field(&input, "username");
    if !username.is_empty() {
        settings.username = Some(username);
    }
    if settings.username.as_deref().unwrap_or("").trim().is_empty() {
        return Err(Error::field("username", "Username is required."));
    }
    let password = text_field(&input, "password");
    let existing_has = existing
        .as_ref()
        .is_some_and(|e| e.integration.has_credentials);
    if password.is_empty() && !existing_has {
        return Err(Error::field(
            "password",
            "Password is required for new setup.",
        ));
    }
    check_active_project(&c, settings.default_project_id).await?;
    let secrets = store::Secrets {
        access: if password.is_empty() {
            None
        } else {
            Some(password)
        },
        ..Default::default()
    };
    let active = Some(existing_has || secrets.access.is_some());
    let saved = c
        .write(move |tx| {
            store::save_for_provider(tx, user.id, Provider::Caldav, &settings, &secrets, active)
        })
        .await?;
    Ok(Json(json!({ "integration": saved })))
}

pub async fn save_ics_feed(c: Ctx, Json(input): Json<Value>) -> Result<Json<Value>> {
    let user = c.user()?;
    let allow_private = allow_private(&c).await?;
    let existing = {
        let user = user.clone();
        c.read(move |r| store::find_by_provider(r, user.id, Provider::IcsFeed))
            .await?
    };
    let old = existing
        .as_ref()
        .map(|e| e.integration.sync_settings.clone())
        .unwrap_or_else(|| SyncSettings::default_for(Provider::IcsFeed));
    let settings = rules::apply_settings(Provider::IcsFeed, &old, &input, allow_private)?;
    check_active_project(&c, settings.default_project_id).await?;
    let saved = c
        .write(move |tx| {
            store::save_for_provider(
                tx,
                user.id,
                Provider::IcsFeed,
                &settings,
                &store::Secrets::default(),
                Some(true),
            )
        })
        .await?;
    Ok(Json(json!({ "integration": saved })))
}

pub async fn save_ics_file(c: Ctx, upload: Upload) -> Result<Json<Value>> {
    let user = c.user()?;
    let allow_private = allow_private(&c).await?;
    let input: Value = match upload.fields.get("data") {
        Some(text) => {
            serde_json::from_str(text).map_err(|_| Error::invalid("The form could not be read."))?
        }
        None => {
            let mut map = serde_json::Map::new();
            for (key, value) in &upload.fields {
                if key == "file" {
                    continue;
                }
                map.insert(key.clone(), json!(value));
            }
            Value::Object(map)
        }
    };
    let existing = {
        let user = user.clone();
        c.read(move |r| store::find_by_provider(r, user.id, Provider::IcsFile))
            .await?
    };
    let old = existing
        .as_ref()
        .map(|e| e.integration.sync_settings.clone())
        .unwrap_or_else(|| SyncSettings::default_for(Provider::IcsFile));
    let mut settings = rules::apply_settings(Provider::IcsFile, &old, &input, allow_private)?;
    check_active_project(&c, settings.default_project_id).await?;
    if let Some(file) = upload
        .files
        .iter()
        .find(|f| f.field == "file" || f.name.to_ascii_lowercase().ends_with(".ics"))
    {
        let stored = c
            .app
            .files()
            .save("calsync", &file.name, &file.bytes, ICS_RULES)
            .await?;
        settings.file_name = Some(stored.name.clone());
        settings.file_path = Some(stored.path.clone());
    }
    if settings
        .file_path
        .as_deref()
        .map(str::trim)
        .unwrap_or("")
        .is_empty()
    {
        return Err(Error::field("file", "Choose an ICS file."));
    }
    let saved = c
        .write(move |tx| {
            store::save_for_provider(
                tx,
                user.id,
                Provider::IcsFile,
                &settings,
                &store::Secrets::default(),
                Some(true),
            )
        })
        .await?;
    Ok(Json(json!({ "integration": saved })))
}

pub async fn update(c: Ctx, Path(id): Path<i64>, Json(input): Json<Value>) -> Result<Json<Value>> {
    let user = c.user()?;
    let allow_private = allow_private(&c).await?;
    let stored = {
        let user = user.clone();
        c.read(move |r| store::get_owned(r, &user, id)).await?
    };
    let provider = stored.integration.provider;
    let old = stored.integration.sync_settings.clone();
    let mut settings = rules::apply_settings(provider, &old, &input, allow_private)?;
    let mut secrets = store::Secrets::default();
    if provider == Provider::Caldav {
        let username = text_field(&input, "username");
        if !username.is_empty() {
            settings.username = Some(username);
        }
        let password = text_field(&input, "password");
        if !password.is_empty() {
            secrets.access = Some(password);
        }
        if settings.username.as_deref().unwrap_or("").trim().is_empty() {
            return Err(Error::field("username", "Username is required."));
        }
        if !stored.integration.has_credentials && secrets.access.is_none() {
            return Err(Error::field(
                "password",
                "Password is required for new setup.",
            ));
        }
    }
    check_active_project(&c, settings.default_project_id).await?;
    let active_change = bool_field(&input, "is_active");
    let saved = c
        .write(move |tx| store::update_by_id(tx, &user, id, &settings, &secrets, active_change))
        .await?;
    Ok(Json(json!({ "integration": saved })))
}

async fn delete_impl(c: &Ctx, id: i64) -> Result<Json<Value>> {
    let user = c.user()?;
    let stored = {
        let user = user.clone();
        c.read(move |r| store::get_owned(r, &user, id)).await?
    };
    if stored.integration.provider == Provider::Google {
        let sealed_access = stored.sealed_access.clone();
        let sealed_refresh = stored.sealed_refresh.clone();
        let (access, refresh) = c
            .read(move |r| {
                Ok((
                    store::open_secret(r, &sealed_access)?,
                    store::open_secret(r, &sealed_refresh)?,
                ))
            })
            .await?;
        let token = if refresh.is_empty() { access } else { refresh };
        if !token.is_empty() {
            google::revoke(&c.app, &token).await;
        }
    }
    c.write(move |tx| store::delete(tx, &user, id)).await?;
    Ok(Json(json!({ "ok": true })))
}

pub async fn delete(c: Ctx, Path(id): Path<i64>) -> Result<Json<Value>> {
    delete_impl(&c, id).await
}

pub async fn disconnect(c: Ctx, Path(id): Path<i64>) -> Result<Json<Value>> {
    delete_impl(&c, id).await
}

pub async fn test(c: Ctx, Path(id): Path<i64>) -> Result<Json<sync::TestResult>> {
    let user = c.user()?;
    c.read(move |r| store::get_owned(r, &user, id).map(|_| ()))
        .await?;
    let result = sync::test_integration(&c.app, id).await?;
    Ok(Json(result))
}

pub async fn sync_now(c: Ctx, Path(id): Path<i64>) -> Result<Json<sync::SyncResult>> {
    let user = c.user()?;
    c.read(move |r| store::get_owned(r, &user, id).map(|_| ()))
        .await?;
    let result = sync::sync_integration(&c.app, id).await?;
    Ok(Json(result))
}

// ---------------------------------------------------------------- OAuth

async fn callback_base(c: &Ctx, headers: &HeaderMap) -> Result<String> {
    let setting: String = c.read(|r| r.setting("app_base_url")).await?;
    let base = if !setting.trim().is_empty() {
        setting.trim().trim_end_matches('/').to_owned()
    } else {
        let host = headers
            .get("host")
            .and_then(|h| h.to_str().ok())
            .filter(|h| !h.trim().is_empty())
            .unwrap_or("localhost");
        format!("{}://{}", if c.https { "https" } else { "http" }, host)
    };
    Ok(base)
}

pub async fn google_connect(c: Ctx, headers: HeaderMap) -> Result<Json<Value>> {
    let user = c.user()?;
    let (client_id, client_secret) = sync::google_creds(&c.app).await?;
    if client_id.is_empty() || client_secret.is_empty() {
        return Err(Error::invalid(
            "Google Calendar OAuth credentials are not configured. Ask an administrator to add them in the settings.",
        ));
    }
    let redirect_uri = format!(
        "{}/api/v1/calendar-integrations/google/callback",
        callback_base(&c, &headers).await?
    );
    let state = twb_core::auth::random_token();
    c.write({
        let state = state.clone();
        move |tx| store::new_oauth_state(tx, user.id, Provider::Google, &state, None)
    })
    .await?;
    let url = google::authorization_url(&client_id, &redirect_uri, &state);
    Ok(Json(json!({ "authorization_url": url, "state": state })))
}

pub async fn outlook_connect(c: Ctx, headers: HeaderMap) -> Result<Json<Value>> {
    let user = c.user()?;
    let (client_id, client_secret, tenant) = sync::outlook_creds(&c.app).await?;
    if client_id.is_empty() || client_secret.is_empty() {
        return Err(Error::invalid(
            "Outlook Calendar OAuth credentials are not configured. Ask an administrator to add them in the settings.",
        ));
    }
    let redirect_uri = format!(
        "{}/api/v1/calendar-integrations/outlook/callback",
        callback_base(&c, &headers).await?
    );
    let state = twb_core::auth::random_token();
    // PKCE (S256), as the Microsoft identity platform authorization code flow documents.
    let verifier = twb_core::auth::random_token();
    let challenge = crate::net::pkce_challenge(&verifier);
    c.write({
        let state = state.clone();
        let verifier = verifier.clone();
        move |tx| store::new_oauth_state(tx, user.id, Provider::Outlook, &state, Some(&verifier))
    })
    .await?;
    let url = outlook::authorization_url(&client_id, &tenant, &redirect_uri, &state, &challenge);
    Ok(Json(json!({ "authorization_url": url, "state": state })))
}

fn redirect_found(location: &str) -> Result<Response> {
    Response::builder()
        .status(StatusCode::FOUND)
        .header("location", location)
        .body(Body::empty())
        .map_err(Error::internal)
}

#[derive(Debug, Deserialize)]
pub struct OAuthCallback {
    pub state: Option<String>,
    pub code: Option<String>,
    pub error: Option<String>,
}

pub async fn google_callback(
    c: Ctx,
    Query(query): Query<OAuthCallback>,
    headers: HeaderMap,
) -> Result<Response> {
    let user = c.user()?;
    let uid = user.id;
    let state = query.state.unwrap_or_default();
    let taken = if state.is_empty() {
        None
    } else {
        c.write({
            let state = state.clone();
            move |tx| store::take_oauth_state(tx, uid, Provider::Google, &state)
        })
        .await?
    };
    if taken.is_none() {
        return Err(Error::invalid(
            "The sign-in attempt is not valid or it took too long. Please try to connect again.",
        ));
    }
    if query.error.is_some() {
        return redirect_found("/calendar/integrations?error=google_denied");
    }
    let Some(code) = query.code.filter(|c| !c.trim().is_empty()) else {
        return Err(Error::invalid(
            "The sign-in is missing its code. Please try to connect again.",
        ));
    };
    let (client_id, client_secret) = sync::google_creds(&c.app).await?;
    if client_id.is_empty() || client_secret.is_empty() {
        return Err(Error::invalid(
            "Google Calendar OAuth credentials are not configured.",
        ));
    }
    let redirect_uri = format!(
        "{}/api/v1/calendar-integrations/google/callback",
        callback_base(&c, &headers).await?
    );
    let tokens =
        google::exchange_code(&c.app, &client_id, &client_secret, &code, &redirect_uri).await?;
    c.write(move |tx| {
        let existing = store::find_by_provider(tx, uid, Provider::Google)?;
        let mut settings = existing
            .as_ref()
            .map(|e| e.integration.sync_settings.clone())
            .unwrap_or_else(|| SyncSettings::default_for(Provider::Google));
        if let Some(email) = tokens.email.clone() {
            settings.email = Some(email);
        }
        let secrets = store::Secrets {
            access: Some(tokens.access_token),
            refresh: tokens.refresh_token,
            expires_at: Some(tokens.expires_at),
            replace_tokens: false,
            reset_sync: true,
        };
        store::save_for_provider(tx, uid, Provider::Google, &settings, &secrets, Some(true))?;
        Ok(())
    })
    .await?;
    redirect_found("/calendar/integrations?connected=google")
}

pub async fn outlook_callback(
    c: Ctx,
    Query(query): Query<OAuthCallback>,
    headers: HeaderMap,
) -> Result<Response> {
    let user = c.user()?;
    let uid = user.id;
    let state = query.state.unwrap_or_default();
    let taken = if state.is_empty() {
        None
    } else {
        c.write({
            let state = state.clone();
            move |tx| store::take_oauth_state(tx, uid, Provider::Outlook, &state)
        })
        .await?
    };
    let Some(taken) = taken else {
        return Err(Error::invalid(
            "The sign-in attempt is not valid or it took too long. Please try to connect again.",
        ));
    };
    if query.error.is_some() {
        return redirect_found("/calendar/integrations?error=outlook_denied");
    }
    let Some(code) = query.code.filter(|c| !c.trim().is_empty()) else {
        return Err(Error::invalid(
            "The sign-in is missing its code. Please try to connect again.",
        ));
    };
    let Some(code_verifier) = taken.code_verifier else {
        return Err(Error::invalid(
            "The sign-in attempt is missing its key. Please try to connect again.",
        ));
    };
    let (client_id, client_secret, tenant) = sync::outlook_creds(&c.app).await?;
    if client_id.is_empty() || client_secret.is_empty() {
        return Err(Error::invalid(
            "Outlook Calendar OAuth credentials are not configured.",
        ));
    }
    let redirect_uri = format!(
        "{}/api/v1/calendar-integrations/outlook/callback",
        callback_base(&c, &headers).await?
    );
    let tokens = outlook::exchange_code(
        &c.app,
        &client_id,
        &client_secret,
        &tenant,
        &code,
        &redirect_uri,
        &code_verifier,
    )
    .await?;
    c.write(move |tx| {
        let existing = store::find_by_provider(tx, uid, Provider::Outlook)?;
        let mut settings = existing
            .as_ref()
            .map(|e| e.integration.sync_settings.clone())
            .unwrap_or_else(|| SyncSettings::default_for(Provider::Outlook));
        if let Some(email) = tokens.email.clone() {
            settings.email = Some(email);
        }
        let secrets = store::Secrets {
            access: Some(tokens.access_token),
            refresh: tokens.refresh_token,
            expires_at: Some(tokens.expires_at),
            replace_tokens: false,
            reset_sync: true,
        };
        store::save_for_provider(tx, uid, Provider::Outlook, &settings, &secrets, Some(true))?;
        Ok(())
    })
    .await?;
    redirect_found("/calendar/integrations?connected=outlook")
}

// ---------------------------------------------------------------- server certificate

async fn caldav_address_of(c: &Ctx, id: i64) -> Result<(store::StoredIntegration, String, String)> {
    let stored = c
        .read(move |r| store::find(r, id))
        .await?
        .ok_or_else(|| Error::not_found("Calendar integration not found"))?;
    if stored.integration.provider != Provider::Caldav {
        return Err(Error::field(
            "provider",
            "This calendar connection is not CalDAV.",
        ));
    }
    let url = stored
        .integration
        .sync_settings
        .server_url
        .clone()
        .or_else(|| stored.integration.sync_settings.calendar_url.clone())
        .ok_or_else(|| Error::field("server_url", "The CalDAV address is not set."))?;
    let address = rules::address_key(&url)
        .ok_or_else(|| Error::field("server_url", "The CalDAV address cannot be read."))?;
    Ok((stored, url, address))
}

/// `GET /api/v1/calendar-integrations/{id}/certificate`: the certificate the CalDAV server shows now.
pub async fn certificate_preview(c: Ctx, Path(id): Path<i64>) -> Result<Json<Value>> {
    c.user()?;
    let (stored, url, address) = caldav_address_of(&c, id).await?;
    let probe = twb_core::http::probe_certificate(&c.app, &url).await?;
    let settings = &stored.integration.sync_settings;
    let trusted_same = settings
        .trusted_cert_address
        .as_deref()
        .is_some_and(|saved| saved.eq_ignore_ascii_case(&address));
    Ok(Json(json!({
        "address": address,
        "fingerprint": probe.fingerprint,
        "trusted_fingerprint": if trusted_same {
            settings
                .trusted_cert_fingerprint
                .as_deref()
                .map(twb_core::http::display_fingerprint)
        } else {
            None
        },
    })))
}

/// `POST /api/v1/calendar-integrations/{id}/trust-certificate`: an administrator says yes to the
/// certificate shown now. Exactly that certificate is kept for this server address.
pub async fn trust_certificate(
    c: Ctx,
    Path(id): Path<i64>,
    Json(input): Json<Value>,
) -> Result<Json<Value>> {
    c.user()?;
    let given = input
        .get("fingerprint")
        .and_then(Value::as_str)
        .and_then(twb_core::http::normalize_fingerprint)
        .ok_or_else(|| {
            Error::field(
                "fingerprint",
                "Type the SHA-256 fingerprint shown for the server.",
            )
        })?;
    let (_, url, address) = caldav_address_of(&c, id).await?;
    let probe = twb_core::http::probe_certificate(&c.app, &url).await?;
    if probe.sha256 != given {
        return Err(Error::field(
            "fingerprint",
            "The server shows a different certificate fingerprint now. Check it and try again.",
        ));
    }
    let saved = c
        .write({
            let given = given.clone();
            let address = address.clone();
            move |tx| store::trust_certificate(tx, id, &given, &address)
        })
        .await?;
    Ok(Json(json!({
        "integration": saved,
        "address": address,
        "fingerprint": twb_core::http::display_fingerprint(&given),
    })))
}

// ---------------------------------------------------------------- proposals

#[derive(Debug, Deserialize)]
pub struct ProposalWhich {
    status: Option<String>,
    integration_id: Option<String>,
}

pub async fn list_proposals(
    c: Ctx,
    Query(which): Query<ProposalWhich>,
    Query(query): Query<ListQuery>,
) -> Result<Json<Page<Proposal>>> {
    let user = c.user()?;
    let status = match which
        .status
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        Some(text) => Some(ProposalStatus::parse(text)?),
        None => None,
    };
    let integration_id = match which
        .integration_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        Some(text) => Some(
            text.parse::<i64>()
                .map_err(|_| Error::field("integration_id", "Choose a calendar connection."))?,
        ),
        None => None,
    };
    let page = c
        .read(move |r| store::proposals_page(r, &user, status, integration_id, &query))
        .await?;
    Ok(Json(page))
}

fn project_id_from(body: &Value) -> Result<Option<i64>> {
    match body.get("project_id") {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Number(n)) => n
            .as_i64()
            .map(Some)
            .ok_or_else(|| Error::field("project_id", "Invalid project selected.")),
        Some(Value::String(s)) if s.trim().is_empty() => Ok(None),
        Some(Value::String(s)) => s
            .trim()
            .parse::<i64>()
            .map(Some)
            .map_err(|_| Error::field("project_id", "Invalid project selected.")),
        _ => Err(Error::field("project_id", "Invalid project selected.")),
    }
}

pub async fn accept_proposal(
    c: Ctx,
    Path(id): Path<i64>,
    Json(body): Json<Value>,
) -> Result<Json<store::AcceptedProposal>> {
    let user = c.user()?;
    let project_id = project_id_from(&body)?;
    let done = c
        .write(move |tx| store::accept_proposal(tx, &user, id, project_id))
        .await?;
    Ok(Json(done))
}

fn integration_id_from(body: &Value) -> Result<Option<i64>> {
    match body.get("integration_id") {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Number(n)) => n
            .as_i64()
            .map(Some)
            .ok_or_else(|| Error::field("integration_id", "Choose a calendar connection.")),
        Some(Value::String(s)) if s.trim().is_empty() => Ok(None),
        Some(Value::String(s)) => s
            .trim()
            .parse::<i64>()
            .map(Some)
            .map_err(|_| Error::field("integration_id", "Choose a calendar connection.")),
        _ => Err(Error::field(
            "integration_id",
            "Choose a calendar connection.",
        )),
    }
}

pub async fn accept_all(c: Ctx, Json(body): Json<Value>) -> Result<Json<store::AcceptAllResult>> {
    let user = c.user()?;
    let project_id = project_id_from(&body)?;
    let integration_id = integration_id_from(&body)?;
    let done = c
        .write(move |tx| store::accept_all(tx, &user, project_id, integration_id))
        .await?;
    Ok(Json(done))
}

pub async fn dismiss_proposal(c: Ctx, Path(id): Path<i64>) -> Result<Json<Value>> {
    let user = c.user()?;
    let proposal = c
        .write(move |tx| store::dismiss_proposal(tx, &user, id))
        .await?;
    Ok(Json(json!({ "proposal": proposal })))
}
