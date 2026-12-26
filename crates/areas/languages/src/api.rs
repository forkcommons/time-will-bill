//! The doors of languages.
//! Old doors: POST /api/language, GET/POST /i18n/set-language, GET /set-language/<language>,
//! GET /debug/i18n. The clear `/api/v1/` paths are used; the old names are kept in the notes.

use std::collections::HashMap;

use serde::{Deserialize, Serialize};
use ts_rs::TS;
use twb_core::axum::body::to_bytes;
use twb_core::axum::extract::Request;
use twb_core::axum::http::{HeaderMap, HeaderValue, Method, StatusCode, header};
use twb_core::axum::response::{IntoResponse, Response};
use twb_core::serde_json::{Value, json};
use twb_core::{Ctx, Error, Json, Path, Query, Result};

use crate::rules;

#[derive(Debug, Deserialize, TS)]
pub struct SetLanguageInput {
    pub language: String,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct LanguageInfo {
    pub code: String,
    pub name: String,
    pub rtl: bool,
    /// The default language of the office.
    pub default: bool,
}

#[derive(Debug, Serialize, TS)]
pub struct LanguagesReply {
    pub default_locale: String,
    pub current_locale: String,
    pub languages: Vec<LanguageInfo>,
}

#[derive(Debug, Serialize, TS)]
pub struct DebugI18nReply {
    pub current_locale: String,
    pub default_locale: String,
    /// The old program kept a language in the server session; the new screens keep it in
    /// the browser and in the person's own setting.
    pub session_language: Option<String>,
    pub user_language: Option<String>,
    pub rtl: bool,
    pub languages: Vec<LanguageInfo>,
    /// The languages that have a translation file in the screens (English is the key text).
    pub translation_files: Vec<String>,
    /// The old Babel catalog `nb` (Norwegian Bokmål) is the `no` language file in the new screens.
    pub nb_uses_no: bool,
}

fn language_infos(default: &str) -> Vec<LanguageInfo> {
    rules::LANGUAGES
        .iter()
        .map(|(code, name)| LanguageInfo {
            code: (*code).to_owned(),
            name: (*name).to_owned(),
            rtl: rules::is_rtl(code),
            default: *code == default,
        })
        .collect()
}

fn non_empty(value: Option<String>) -> Option<String> {
    value.map(|v| v.trim().to_owned()).filter(|v| !v.is_empty())
}

/// `GET /api/v1/languages`: the languages of the program and the default of the office.
pub async fn list(c: Ctx) -> Result<Json<LanguagesReply>> {
    let user = c.user()?;
    let reply = c
        .read(move |r| {
            let default_locale = rules::default_locale(r)?;
            let current_locale = rules::current_locale(r, &user)?;
            Ok(LanguagesReply {
                languages: language_infos(&default_locale),
                default_locale,
                current_locale,
            })
        })
        .await?;
    Ok(Json(reply))
}

/// `POST /api/v1/language` (old `POST /api/language`): the quick language switcher.
pub async fn set_language(c: Ctx, Json(input): Json<SetLanguageInput>) -> Result<Json<Value>> {
    let user = c.user()?;
    let Some(code) = rules::valid_code(&input.language) else {
        return Err(Error::field("language", "Invalid language"));
    };
    let chosen = code.to_owned();
    c.write(move |tx| tx.set_person_setting(user.id, "preferred_language", &chosen))
        .await?;
    Ok(Json(json!({
        "success": true,
        "language": code,
        "message": "Language updated successfully"
    })))
}

/// `GET /api/v1/debug/i18n` (old `GET /debug/i18n`): the language state, for an administrator.
pub async fn debug_i18n(c: Ctx) -> Result<Json<DebugI18nReply>> {
    let user = c.user()?;
    let reply = c
        .read(move |r| {
            let default_locale = rules::default_locale(r)?;
            let current_locale = rules::current_locale(r, &user)?;
            let user_language = non_empty(user.language.clone());
            Ok(DebugI18nReply {
                rtl: rules::is_rtl(&current_locale),
                languages: language_infos(&default_locale),
                translation_files: rules::TRANSLATION_FILES
                    .iter()
                    .map(|c| (*c).to_owned())
                    .collect(),
                nb_uses_no: true,
                current_locale,
                default_locale,
                session_language: None,
                user_language,
            })
        })
        .await?;
    Ok(Json(reply))
}

fn redirect(target: &str, cache_bust: bool) -> Response {
    let value = match HeaderValue::from_str(target) {
        Ok(v) => v,
        Err(_) => HeaderValue::from_static("/"),
    };
    let mut response = (StatusCode::FOUND, [(header::LOCATION, value)]).into_response();
    if cache_bust {
        let headers = response.headers_mut();
        headers.insert(
            header::CACHE_CONTROL,
            HeaderValue::from_static("no-cache, no-store, must-revalidate"),
        );
        headers.insert(header::PRAGMA, HeaderValue::from_static("no-cache"));
        headers.insert(header::EXPIRES, HeaderValue::from_static("0"));
    }
    response
}

fn header_text(headers: &HeaderMap, name: header::HeaderName) -> Option<String> {
    headers
        .get(name)
        .and_then(|v| v.to_str().ok())
        .map(str::to_owned)
}

async fn redirect_target(c: &Ctx, headers: &HeaderMap, fallback: &str) -> Result<String> {
    let host = header_text(headers, header::HOST);
    let referer = header_text(headers, header::REFERER);
    let base = c.read(|r| r.setting::<String>("app_base_url")).await?;
    Ok(rules::safe_redirect_target(
        referer.as_deref(),
        host.as_deref(),
        &base,
        fallback,
    ))
}

fn refuse_forged_change(c: &Ctx, headers: &HeaderMap) -> Result<()> {
    // A cookie session may only change on a request with the X-TWB header, GET included.
    if c.user().is_ok() && !headers.contains_key(twb_core::auth::CSRF_HEADER) {
        return Err(Error::new(
            StatusCode::FORBIDDEN,
            "missing_header",
            "Reload the page and try again.",
        ));
    }
    Ok(())
}

/// `GET /api/v1/set-language/{language}` (old `GET /set-language/<language>`): the link of the old
/// language menu. It sets the language of the signed-in person and goes back to the page before.
pub async fn set_language_direct(
    c: Ctx,
    Path(language): Path<String>,
    headers: HeaderMap,
) -> Result<Response> {
    refuse_forged_change(&c, &headers)?;
    let code = rules::valid_code(&language);
    if let Some(code) = code
        && let Ok(user) = c.user()
    {
        let chosen = code.to_owned();
        c.write(move |tx| tx.set_person_setting(user.id, "preferred_language", &chosen))
            .await?;
    }
    // An unknown language was a message and the start page in the old program.
    let fallback = "/";
    let target = if code.is_some() {
        redirect_target(&c, &headers, fallback).await?
    } else {
        fallback.to_owned()
    };
    Ok(redirect(&target, false))
}

/// `GET` and `POST /api/v1/i18n/set-language` (old `/i18n/set-language`): sets the language from
/// `lang` in the query, a form or JSON, then goes back to the page before. An unknown language
/// becomes the default of the office, as in the old program.
pub async fn set_language_form(
    c: Ctx,
    headers: HeaderMap,
    Query(query): Query<HashMap<String, String>>,
    request: Request,
) -> Result<Response> {
    refuse_forged_change(&c, &headers)?;
    let (parts, body) = request.into_parts();
    let method = parts.method;
    let content_type = header_text(&headers, header::CONTENT_TYPE).unwrap_or_default();
    let bytes = to_bytes(body, 64 * 1024)
        .await
        .map_err(|_| Error::invalid("The request could not be read."))?;
    let mut lang = query.get("lang").cloned();
    if lang.is_none() && method == Method::POST {
        if content_type
            .to_ascii_lowercase()
            .contains("application/json")
        {
            if let Ok(Value::Object(map)) = serde_json::from_slice::<Value>(&bytes) {
                lang = map.get("lang").and_then(Value::as_str).map(str::to_owned);
            }
        } else {
            lang = url::form_urlencoded::parse(&bytes)
                .find(|(key, _)| key == "lang")
                .map(|(_, value)| value.into_owned());
        }
    }
    let default_locale = c.read(rules::default_locale).await?;
    let chosen = lang
        .as_deref()
        .and_then(rules::valid_code)
        .map(str::to_owned)
        .unwrap_or(default_locale);
    if let Ok(user) = c.user() {
        let code = chosen.clone();
        c.write(move |tx| tx.set_person_setting(user.id, "preferred_language", &code))
            .await?;
    }
    let base = redirect_target(&c, &headers, "/").await?;
    let separator = if base.contains('?') { '&' } else { '?' };
    let next = format!("{base}{separator}_lang_refresh={}", c.app.now().unix());
    Ok(redirect(&next, true))
}
