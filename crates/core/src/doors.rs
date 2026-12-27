//! The doors of the base itself: health, first setup, sign-in, who am I, live updates, API description;
//! and the settings and jobs that the base needs.

use std::convert::Infallible;
use std::time::Duration;

use axum::http::{HeaderMap, StatusCode, header};
use axum::response::sse::{Event as SseEvent, KeepAlive, Sse};
use axum::response::{IntoResponse, Response};
use rusqlite::OptionalExtension;
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::sync::broadcast::error::RecvError;

use crate::auth;
use crate::db::{Change, Reader};
use crate::dec::{Dec4, is_currency};
use crate::error::{Error, Result};
use crate::events::{self, Signal};
use crate::modules;
use crate::registry::{Area, Job, Need};
use crate::settings::{Kind, Setting};
use crate::time::zone;
use crate::user::User;
use crate::web::{Ctx, Json, Path, cookie};

const SETTINGS: &[Setting] = &[
    Setting::text("company_name", "", "Office name").public(),
    Setting::timezone("timezone", "Europe/Rome", "Time zone of the office").public(),
    Setting::currency("currency", "EUR", "Currency").public(),
    Setting::text("date_format", "YYYY-MM-DD", "Date format").public(),
    Setting::choice("time_format", &["24h", "12h"], "24h", "Time format").public(),
    Setting::text("app_base_url", "", "Web address of the program"),
    Setting::text("disabled_module_ids", "[]", "Switched off modules"),
    Setting::text(
        "trusted_proxies",
        "",
        "Addresses of proxies in front of the program",
    ),
    Setting::bool(
        "allow_private_addresses",
        false,
        "Allow calls to addresses in your own network",
    )
    .admin_only(),
    Setting::int(
        crate::perf::SLOW_QUERY_KEY,
        "0",
        "Log slower SQL statements than milliseconds (0 = off)",
    )
    .range(0, 600_000)
    .admin_only(),
    Setting::int(
        crate::perf::SLOW_REQUEST_KEY,
        "0",
        "Log slower requests than milliseconds (0 = off)",
    )
    .range(0, 600_000)
    .admin_only(),
    Setting::bool(
        crate::perf::QUERY_PROFILE_KEY,
        false,
        "Count SQL statements for the slow request log",
    )
    .admin_only(),
    Setting::bool("mail_enabled", false, "Send mail"),
    Setting::text("mail_server", "", "Mail server"),
    Setting::int("mail_port", "587", "Mail server port").range(1, 65_535),
    Setting::bool("mail_use_tls", true, "Use STARTTLS"),
    Setting::bool("mail_use_ssl", false, "Use TLS from the start"),
    Setting::text("mail_username", "", "Mail user name"),
    Setting::secret("mail_password", "Mail password"),
    Setting::text("mail_default_sender", "", "Sender address"),
    Setting::text("vapid_public_key", "", "Browser push public key").public(),
    Setting::secret("vapid_private_key", "Browser push private key"),
    Setting::text("vapid_contact_email", "", "Browser push contact address"),
];

pub(crate) fn core_area() -> Area {
    Area::new("core")
        .settings(SETTINGS)
        .settings_page("network", &["allow_private_addresses"])
        .settings_page(
            "diagnostics",
            &[
                crate::perf::SLOW_QUERY_KEY,
                crate::perf::SLOW_REQUEST_KEY,
                crate::perf::QUERY_PROFILE_KEY,
            ],
        )
        .routes(|r| {
            r.get(
                "/api/v1/health",
                Need::public("watching that the program runs").before_setup(),
                health,
            )
            .get(
                "/api/v1/setup/state",
                Need::public("the screen must know if setup is needed").before_setup(),
                setup_state,
            )
            .post(
                "/api/v1/setup",
                Need::public("makes the first admin; needs the code of the setup link")
                    .before_setup(),
                setup,
            )
            .post("/api/v1/auth/login", Need::public("sign-in"), login)
            .post(
                "/api/v1/auth/recovery",
                Need::public("one-time sign-in link made on the server computer"),
                recovery,
            )
            .post(
                "/api/v1/auth/logout",
                Need::public("sign-out").allows_client(),
                logout,
            )
            .post(
                "/api/v1/auth/forgot",
                Need::public("forgotten password"),
                forgot,
            )
            .until_an_area_has_it()
            .get("/api/v1/me", Need::signed_in(), me)
            .patch("/api/v1/me/settings", Need::signed_in(), change_look)
            .get("/api/v1/settings/{page}", Need::signed_in(), read_page)
            .put("/api/v1/settings/{page}", Need::signed_in(), save_page)
            .get("/api/v1/live", Need::signed_in(), live)
            .get("/api/v1/system/status", Need::admin(), system_status)
            .post(
                "/api/v1/system/events/{id}/retry",
                Need::admin(),
                retry_event,
            )
            .get("/api/v1/push/config", Need::signed_in(), push_config)
            .get("/api/v1/openapi.json", Need::signed_in(), openapi)
        })
        .job(Job::every("core.mail", 30, |app| async move {
            crate::mail::send_queue(&app).await.map(|_| ())
        }))
        .job(Job::daily("core.cleanup", 3, 10, |app| async move {
            let now = app.now();
            app.write(move |tx| {
                tx.execute("DELETE FROM core_sessions WHERE expires_at < ?1", [now])?;
                tx.execute(
                    "DELETE FROM core_login_attempts WHERE created_at < ?1",
                    [now.add_seconds(-86_400)],
                )?;
                tx.execute(
                    "DELETE FROM core_events WHERE done_at < ?1",
                    [now.add_seconds(-30 * 86_400)],
                )?;
                Ok(())
            })
            .await
        }))
}

async fn health(c: Ctx) -> Result<Json<Value>> {
    let (now, failed) = c
        .read(|r| {
            // Events that were given up: the system page shows them.
            let failed: i64 = r.query_row(
                "SELECT count(DISTINCT event_id) FROM core_deliveries WHERE given_up_at IS NOT NULL",
                [],
                |x| x.get(0),
            )?;
            Ok((r.now(), failed))
        })
        .await?;
    // `status` and `timestamp` as the old program.
    Ok(Json(
        json!({"status": "healthy", "timestamp": now, "version": env!("CARGO_PKG_VERSION"),
               "failed_events": failed}),
    ))
}

/// What an admin must know about the program itself, for the system page.
async fn system_status(c: Ctx) -> Result<Json<crate::events::SystemStatus>> {
    let failed_events = c.read(events::given_up).await?;
    Ok(Json(crate::events::SystemStatus {
        warnings: c.app.warnings(),
        failed_events,
    }))
}

async fn retry_event(c: Ctx, Path(id): Path<i64>) -> Result<Json<Value>> {
    let found = c.write(move |tx| events::try_again(tx, id)).await?;
    if !found {
        return Err(Error::not_found("There is no such failed event."));
    }
    c.app.wake();
    Ok(Json(json!({"ok": true})))
}

async fn setup_state(c: Ctx) -> Result<Json<Value>> {
    let needed = !c.app.has_user().await?;
    Ok(Json(json!({"needed": needed, "code_required": needed})))
}

fn need_header(headers: &HeaderMap) -> Result<()> {
    if headers.contains_key(auth::CSRF_HEADER) {
        Ok(())
    } else {
        Err(Error::new(
            StatusCode::FORBIDDEN,
            "missing_header",
            "Reload the page and try again.",
        ))
    }
}

fn clean_username(text: &str) -> String {
    text.trim().to_lowercase()
}

fn check_username(name: &str) -> Result<()> {
    let fits = !name.is_empty()
        && name.len() <= 100
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b));
    if fits {
        Ok(())
    } else {
        Err(Error::field(
            "username",
            "Use letters, digits, dot, dash or underscore.",
        ))
    }
}

fn me_value(r: &Reader, user: &User) -> Result<Value> {
    let disabled: String = r.setting("disabled_module_ids")?;
    let disabled = serde_json::from_str(&disabled).unwrap_or_default();
    let who = modules::Who {
        is_admin: user.is_admin,
        is_super_admin: user.is_super_admin,
        hidden_by_role: &user.hidden_modules_by_role,
    };
    let enabled: Vec<&str> = modules::MODULES
        .iter()
        .map(|m| m.id)
        .filter(|id| modules::is_enabled(id, &disabled, &who))
        .collect();
    let mut settings = serde_json::Map::new();
    for s in r
        .registry()
        .settings
        .values()
        .filter(|s| s.public && !s.person)
    {
        settings.insert(s.key.to_owned(), Value::String(r.setting(s.key)?));
    }
    let (change, date_format, time_format, has_password, auth_provider, two_factor_enabled): (
        bool,
        Option<String>,
        Option<String>,
        bool,
        String,
        bool,
    ) = r.query_row(
        "SELECT password_change_required, date_format, time_format,
                password_hash IS NOT NULL AND password_hash <> '', auth_provider, two_factor_enabled
         FROM users WHERE id = ?1",
        [user.id],
        |x| {
            Ok((
                x.get(0)?,
                x.get(1)?,
                x.get(2)?,
                x.get(3)?,
                x.get(4)?,
                x.get(5)?,
            ))
        },
    )?;
    let (two_factor_secret, two_factor_confirmed): (Option<String>, Option<crate::Instant>) = r
        .query_row(
            "SELECT two_factor_secret, two_factor_confirmed_at FROM users WHERE id = ?1",
            [user.id],
            |x| Ok((x.get(0)?, x.get(1)?)),
        )?;
    let needs_two_factor = {
        let reset_needed = two_factor_enabled
            && (two_factor_confirmed.is_none()
                || two_factor_secret.as_deref() == Some(crate::TWO_FACTOR_RESET_MARKER));
        let required = r.registry().settings.contains_key("require_2fa_for_admins")
            && r.setting::<bool>("require_2fa_for_admins")?;
        reset_needed || (required && user.is_admin && !two_factor_enabled)
    };
    let zone = r.zone_of(user)?.name();
    let own = |key: &str, value: Option<String>| -> Result<String> {
        match value.filter(|v| !v.is_empty()) {
            Some(v) => Ok(v),
            None => r.setting(key),
        }
    };
    // A person without a language of their own sees the default language of the office.
    let language = match user
        .language
        .as_deref()
        .map(str::trim)
        .filter(|v| !v.is_empty())
    {
        Some(code) => code.to_owned(),
        None => {
            let office: String = if r.registry().settings.contains_key("default_locale") {
                r.setting("default_locale")?
            } else {
                String::new()
            };
            let office = office.trim();
            if office.is_empty() {
                "en".to_owned()
            } else {
                office.to_owned()
            }
        }
    };
    for (key, value) in [
        ("office_name", json!(r.setting::<String>("company_name")?)),
        ("timezone", json!(zone)),
        ("date_format", json!(own("date_format", date_format)?)),
        ("time_format", json!(own("time_format", time_format)?)),
        ("week_start_day", json!(user.week_start_day)),
        // The old program has no other way to write hours.
        ("hours_format", json!("decimal")),
        ("language", json!(language)),
        ("theme", json!(user.theme.as_deref().unwrap_or("system"))),
    ] {
        settings.insert(key.to_owned(), value);
    }
    // The menu switches of each person (`ui_show_*`), so that the frame hides what they turned off.
    for s in r
        .registry()
        .settings
        .values()
        .filter(|s| s.person && s.key.starts_with("ui_show_"))
    {
        settings.insert(
            s.key.to_owned(),
            json!(r.person_setting::<bool>(user.id, s.key)?),
        );
    }
    Ok(json!({
        "user": {
            "id": user.id,
            "username": user.username,
            "name": user.display_name(),
            "full_name": user.full_name,
            "email": user.email,
            "role": user.role,
            "roles": user.roles,
            "is_admin": user.is_admin,
            "password_change_required": change,
            "two_factor_setup_required": needs_two_factor,
            "has_password": has_password,
            "auth_provider": auth_provider,
        },
        "permissions": user.permissions,
        "modules": enabled,
        "settings": settings,
    }))
}

#[derive(Deserialize)]
struct Look {
    theme: Option<String>,
    language: Option<String>,
}

async fn change_look(c: Ctx, Json(look): Json<Look>) -> Result<Json<Value>> {
    let user = c.user()?;
    if let Some(t) = &look.theme
        && !["light", "dark", "system"].contains(&t.as_str())
    {
        return Err(Error::field(
            "theme",
            "Choose light, dark or like the system.",
        ));
    }
    if let Some(l) = &look.language
        && !((2..=10).contains(&l.len())
            && l.bytes()
                .all(|b| b.is_ascii_alphabetic() || b == b'-' || b == b'_'))
    {
        return Err(Error::field("language", "This is not a language."));
    }
    c.write(move |tx| {
        tx.execute(
            "UPDATE users SET theme_preference = coalesce(?1, theme_preference),
                 preferred_language = coalesce(?2, preferred_language) WHERE id = ?3",
            (look.theme, look.language, user.id),
        )?;
        Ok(())
    })
    .await?;
    Ok(Json(json!({"ok": true})))
}

/// The settings of a page, when this person may see and change them.
fn page_of(r: &Reader, user: &User, id: &str) -> Result<Vec<Setting>> {
    let missing = || Error::not_found("There is no such settings page.");
    let page = r.registry().settings_pages.get(id).ok_or_else(missing)?;
    if let Some(module) = page.module {
        let disabled: String = r.setting("disabled_module_ids")?;
        let disabled = serde_json::from_str(&disabled).unwrap_or_default();
        let who = modules::Who {
            is_admin: user.is_admin,
            is_super_admin: user.is_super_admin,
            hidden_by_role: &user.hidden_modules_by_role,
        };
        if !modules::is_enabled(module, &disabled, &who) {
            return Err(missing());
        }
    }
    let settings: Vec<Setting> = page
        .keys
        .iter()
        .filter_map(|k| r.registry().settings.get(k).copied())
        .collect();
    for s in settings.iter().filter(|s| !s.person) {
        user.require(s.changed_by)?;
    }
    if !settings.is_empty() && settings.iter().all(|s| s.admin_only) && !user.is_admin {
        return Err(admin_only_error());
    }
    Ok(settings)
}

fn admin_only_error() -> Error {
    Error::new(
        StatusCode::FORBIDDEN,
        "forbidden",
        "Only an administrator can change this setting.",
    )
}

/// The current value of a setting as the text a form sends back.
fn current_text(r: &Reader, user: &User, s: &Setting) -> Result<String> {
    let values = page_values(r, user, std::slice::from_ref(s))?;
    Ok(match values.get(s.key).cloned().unwrap_or(Value::Null) {
        Value::String(text) => text,
        Value::Null => String::new(),
        other => other.to_string(),
    })
}

/// Values by name: switches as true/false, numbers as numbers. A secret is never sent back.
fn page_values(r: &Reader, user: &User, settings: &[Setting]) -> Result<Value> {
    let mut values = serde_json::Map::new();
    for s in settings {
        let person = s.person;
        let value = match s.kind {
            Kind::Secret => json!(""),
            Kind::Bool => json!(if person {
                r.person_setting::<bool>(user.id, s.key)?
            } else {
                r.setting::<bool>(s.key)?
            }),
            Kind::Int => json!(if person {
                r.person_setting::<i64>(user.id, s.key)?
            } else {
                r.setting::<i64>(s.key)?
            }),
            Kind::Dec => json!(if person {
                r.person_setting::<Dec4>(user.id, s.key)?
            } else {
                r.setting::<Dec4>(s.key)?
            }),
            Kind::Text | Kind::TimeZone | Kind::Currency | Kind::Choice(_) => {
                json!(if person {
                    r.person_setting::<String>(user.id, s.key)?
                } else {
                    r.setting::<String>(s.key)?
                })
            }
        };
        values.insert(s.key.to_owned(), value);
    }
    Ok(Value::Object(values))
}

async fn read_page(c: Ctx, Path(id): Path<String>) -> Result<Json<Value>> {
    let user = c.user()?;
    c.read(move |r| page_values(r, &user, &page_of(r, &user, &id)?))
        .await
        .map(Json)
}

/// A key that is not sent stays; so does a secret sent empty (the screen never got it).
async fn save_page(
    c: Ctx,
    Path(id): Path<String>,
    Json(input): Json<serde_json::Map<String, Value>>,
) -> Result<Json<Value>> {
    let user = c.user()?;
    c.write(move |tx| {
        let settings = page_of(tx, &user, &id)?;
        for s in &settings {
            let Some(value) = input.get(s.key) else {
                continue;
            };
            // A hidden price was sent to the screen as null: it stays.
            if value.is_null() && tx.hidden_from(s.key, &user) {
                continue;
            }
            let text = match value {
                Value::String(t) => t.clone(),
                Value::Null => String::new(),
                Value::Bool(_) | Value::Number(_) => value.to_string(),
                _ => return Err(Error::field(s.key, "This is not a value.")),
            };
            if s.admin_only && !user.is_admin {
                let unchanged = if s.kind == Kind::Secret {
                    matches!(value, Value::String(t) if t.is_empty())
                } else {
                    text == current_text(tx, &user, s)?
                };
                if unchanged {
                    continue;
                }
                return Err(admin_only_error());
            }
            // An empty secret keeps the saved one; a null clears it (the Clear button).
            if s.kind == Kind::Secret && matches!(value, Value::String(t) if t.is_empty()) {
                continue;
            }
            if s.person {
                tx.set_person_setting(user.id, s.key, &text)?;
            } else {
                tx.set_setting(s.key, &text)?;
            }
        }
        if let Some(hook) = tx.registry().settings_saved() {
            hook(tx, &id, &input)?;
        }
        page_values(tx, &user, &settings)
    })
    .await
    .map(Json)
}

#[derive(Deserialize)]
struct Forgot {
    #[serde(rename = "identifier")]
    _identifier: String,
}

/// Until the area `users` sends the mail: say so, and never pretend that a mail went out.
async fn forgot(headers: HeaderMap, Json(_input): Json<Forgot>) -> Result<Response> {
    need_header(&headers)?;
    Err(Error::new(
        StatusCode::NOT_IMPLEMENTED,
        "not_available",
        "This program cannot send a reset link yet. Ask your office administrator for a new password.",
    ))
}

/// The key in `core_settings` that holds the one-time administrator link made on the server
/// computer (`twb setup-link`). Not a declared setting: no screen can read or change it.
pub(crate) const RECOVERY_KEY: &str = "core_recovery_link";

/// The time a one-time administrator link works.
pub const RECOVERY_SECONDS: i64 = 900;

fn same_secret(a: &str, b: &str) -> bool {
    let (a, b) = (a.as_bytes(), b.as_bytes());
    if a.len() != b.len() {
        return false;
    }
    a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

#[derive(Deserialize)]
struct Recovery {
    code: String,
}

/// `POST /api/v1/auth/recovery`: the one-time link for an administrator, made on the server
/// computer when the company sign-in service cannot be reached. Works once, for one active
/// administrator. It opens a session only; never an API token and never a local password.
async fn recovery(c: Ctx, headers: HeaderMap, Json(input): Json<Recovery>) -> Result<Response> {
    need_header(&headers)?;
    let code = input.code.trim().to_owned();
    let bad = || {
        Error::new(
            StatusCode::UNAUTHORIZED,
            "invalid_recovery",
            "This sign-in link is not valid or has expired. Ask an administrator to make a new one on the computer that runs Time Will Bill.",
        )
    };
    if code.is_empty() {
        return Err(bad());
    }
    let (id, token) = c
        .write(move |tx| {
            let stored: Option<String> = tx
                .query_row(
                    "SELECT value FROM core_settings WHERE key = ?1",
                    [RECOVERY_KEY],
                    |x| x.get(0),
                )
                .optional()?;
            let Some(stored) = stored else {
                return Err(bad());
            };
            let opened = tx.unseal(&stored).map_err(|_| bad())?;
            let mut parts = opened.splitn(4, ':');
            let (tag, id, until, expected) =
                (parts.next(), parts.next(), parts.next(), parts.next());
            if tag != Some("recovery") {
                return Err(bad());
            }
            let (Some(id), Some(until), Some(expected)) = (id, until, expected) else {
                return Err(bad());
            };
            let id: i64 = id.parse().map_err(|_| bad())?;
            let until: i64 = until.parse().map_err(|_| bad())?;
            if until < tx.now().unix() || !same_secret(expected, &code) {
                return Err(bad());
            }
            let is_active_admin: bool = tx.query_row(
                "SELECT is_active = 1 AND (role = 'admin' OR EXISTS (
                    SELECT 1 FROM user_roles ur JOIN roles r ON r.id = ur.role_id
                    WHERE ur.user_id = users.id AND r.name IN ('admin', 'super_admin')))
                 FROM users WHERE id = ?1",
                [id],
                |x| x.get(0),
            )?;
            if !is_active_admin {
                return Err(bad());
            }
            // One time: the link is used up now.
            tx.execute("DELETE FROM core_settings WHERE key = ?1", [RECOVERY_KEY])?;
            let username: String =
                tx.query_row("SELECT username FROM users WHERE id = ?1", [id], |x| {
                    x.get(0)
                })?;
            tx.log(
                Change::new("recovery_sign_in", "user", id, &username)
                    .describe("One-time sign-in link from the server computer"),
            )?;
            let token = auth::create_session(tx, id, false)?;
            Ok((id, token))
        })
        .await?;
    c.app.recheck_live();
    signed_in(&c, id, token, false, None).await
}

async fn me(c: Ctx) -> Result<Json<Value>> {
    let user = c.user()?;
    c.read(move |r| me_value(r, &user)).await.map(Json)
}

/// The VAPID public key for the browser push subscription of the person's settings page.
async fn push_config(c: Ctx) -> Result<Json<Value>> {
    let _ = c.user()?;
    let public = c
        .write(|tx| Ok(crate::push::ensure_keys(tx)?.public))
        .await?;
    Ok(Json(json!({"enabled": true, "public_key": public})))
}

/// The reply after sign-in: the cookie and the same content as `GET /api/v1/me`.
async fn signed_in(
    c: &Ctx,
    user_id: i64,
    token: String,
    remember: bool,
    api_token: Option<String>,
) -> Result<Response> {
    let mut me = c
        .read(move |r| me_value(r, &User::load(r, user_id)?.ok_or_else(Error::unauthorized)?))
        .await?;
    if let Some(text) = api_token
        && let Some(object) = me.as_object_mut()
    {
        object.insert("token".to_owned(), Value::String(text));
    }
    let cookie = auth::session_cookie(&token, remember, c.https);
    Ok(([(header::SET_COOKIE, cookie)], Json(me)).into_response())
}

#[derive(Deserialize)]
struct Setup {
    #[serde(alias = "company_name")]
    office_name: String,
    username: String,
    password: String,
    #[serde(default)]
    currency: Option<String>,
    #[serde(default)]
    timezone: Option<String>,
    #[serde(default)]
    code: Option<String>,
}

async fn setup(c: Ctx, headers: HeaderMap, Json(input): Json<Setup>) -> Result<Response> {
    need_header(&headers)?;
    let done = || Error::conflict("The setup is done already.");
    if c.app.has_user().await? {
        return Err(done());
    }
    if input.code.as_deref().map(str::trim) != Some(c.app.setup_code()) {
        let ip = c.ip;
        c.write(move |tx| {
            auth::check_attempts(tx, ip, "setup")?;
            auth::record_failure(tx, ip, "setup")
        })
        .await?;
        return Err(Error::field(
            "code",
            "Open the setup link of the program, or enter the code at its end.",
        ));
    }
    let username = clean_username(&input.username);
    check_username(&username)?;
    let company = input.office_name.trim().to_owned();
    if company.is_empty() {
        return Err(Error::field(
            "office_name",
            "Enter the name of your office.",
        ));
    }
    let currency = input
        .currency
        .unwrap_or_else(|| "EUR".into())
        .trim()
        .to_ascii_uppercase();
    if !is_currency(&currency) {
        return Err(Error::field(
            "currency",
            "Enter a currency code, like EUR or USD.",
        ));
    }
    let timezone = input.timezone.unwrap_or_else(|| "UTC".into());
    zone(&timezone).map_err(|e| Error::field("timezone", e.message))?;
    let password = input.password;
    let hash = tokio::task::spawn_blocking(move || auth::hash_password(&password))
        .await
        .map_err(Error::internal)??;
    let (id, token) = c
        .write(move |tx| {
            let users: i64 = tx.query_row("SELECT count(*) FROM users", [], |x| x.get(0))?;
            if users > 0 {
                return Err(done());
            }
            tx.execute(
                "INSERT INTO users (username, role, password_hash, created_at) VALUES (?1, 'admin', ?2, ?3)",
                (&username, hash, tx.now()),
            )?;
            let id = tx.last_insert_rowid();
            tx.execute(
                "INSERT INTO user_roles (user_id, role_id, assigned_at) SELECT ?1, id, ?2 FROM roles WHERE name = 'super_admin'",
                (id, tx.now()),
            )?;
            tx.set_setting("company_name", &company)?;
            tx.set_setting("currency", &currency)?;
            tx.set_setting("timezone", &timezone)?;
            let off: Vec<&str> = modules::MODULES.iter().filter(|m| !m.default_enabled).map(|m| m.id).collect();
            tx.set_setting("disabled_module_ids", &serde_json::to_string(&off)?)?;
            tx.log(Change::created("user", id, &username).describe("First administrator"))?;
            Ok((id, auth::create_session(tx, id, false)?))
        })
        .await?;
    c.app.end_setup();
    let mut response = signed_in(&c, id, token, false, None).await?;
    *response.status_mut() = StatusCode::CREATED;
    Ok(response)
}

#[derive(Deserialize)]
struct Login {
    username: String,
    password: String,
    #[serde(default)]
    remember: bool,
    /// The code of the second step, sent after the reply `{"second_step": true}`.
    #[serde(default)]
    code: Option<String>,
    /// The caller (the phone app, tools) asks for an API token in the reply, as the old API v1 did.
    #[serde(default)]
    token: bool,
}

/// Scopes of a token made by sign-in: never admin scopes for a person who is not an admin.
fn app_login_scopes(user: &User) -> String {
    if user.is_admin {
        return "admin:all".to_owned();
    }
    if user.portal_only || (user.client_portal_enabled && user.client_id.is_some()) {
        return "read:invoices,read:payments,read:clients,read:projects".to_owned();
    }
    "read:projects,write:projects,read:time_entries,write:time_entries,read:invoices,write:invoices,\
     read:clients,write:clients,read:tasks,write:tasks,read:payments,write:payments,\
     read:contacts,write:contacts,read:expenses,write:expenses,read:reports"
        .to_owned()
}

/// The office setting, when the area that declares it is in this program.
fn declared_setting(r: &Reader, key: &str) -> Option<Setting> {
    r.registry().settings.get(key).copied()
}

/// The names that are kept for administrators; none unless the office lists some.
fn admin_usernames(r: &Reader) -> Vec<String> {
    if declared_setting(r, "admin_usernames").is_none() {
        return Vec::new();
    }
    r.setting::<String>("admin_usernames")
        .unwrap_or_default()
        .split(',')
        .map(|u| u.trim().to_lowercase())
        .filter(|u| !u.is_empty())
        .collect()
}

async fn login(c: Ctx, headers: HeaderMap, Json(input): Json<Login>) -> Result<Response> {
    need_header(&headers)?;
    let username: String = clean_username(&input.username).chars().take(100).collect();
    let (name, ip) = (username.clone(), c.ip);
    // The try is counted before the password is checked, so that many at once do not get past the limit.
    let (attempt, delay) = c
        .write(move |tx| {
            auth::check_attempts(tx, ip, &name)?;
            auth::record_failure(tx, ip, &name)?;
            let attempt = tx.last_insert_rowid();
            Ok((attempt, auth::name_delay(tx, &name)?))
        })
        .await?;
    tokio::time::sleep(delay).await;
    let method = c.read(crate::settings::sign_in_method).await?;
    let wrong = || {
        Error::new(
            StatusCode::UNAUTHORIZED,
            "wrong_login",
            "Wrong user name or password.",
        )
    };
    // Company sign-in only: the browser uses the sign-in service, never a local password.
    if matches!(method, "oidc" | "saml") {
        return Err(wrong());
    }
    let name = username.clone();
    let found: Option<(i64, Option<String>, bool, bool, String, bool)> = c
        .read(move |r| {
            let mut q = r.prepare(
                "SELECT id, password_hash, is_active = 1 AND portal_only = 0, two_factor_enabled,
                        auth_provider,
                        (role = 'admin' OR EXISTS (SELECT 1 FROM user_roles ur JOIN roles ro ON ro.id = ur.role_id
                         WHERE ur.user_id = users.id AND ro.name IN ('admin', 'super_admin')))
                 FROM users WHERE username = ?1",
            )?;
            let mut rows = q.query_map([name], |x| {
                Ok((x.get(0)?, x.get(1)?, x.get(2)?, x.get(3)?, x.get(4)?, x.get(5)?))
            })?;
            Ok(rows.next().transpose()?)
        })
        .await?;
    let wanted_token = input.token;
    // An administrator without a password, under `none`, sets one of 8+ characters at sign-in.
    let mut initial_admin_hash: Option<String> = None;
    let (id, two_step) = if method == "none" {
        let Some((id, hash, active, two_step, _provider, is_admin)) = found.clone() else {
            return self_register(c, username, input.password, wanted_token).await;
        };
        if !active {
            return Err(wrong());
        }
        if is_admin {
            let has_hash = hash.as_deref().is_some_and(|h| !h.is_empty());
            let password = input.password.clone();
            if has_hash {
                if password.is_empty() {
                    return Err(wrong());
                }
                let right = tokio::task::spawn_blocking(move || {
                    auth::verify_password(&password, hash.as_deref())
                })
                .await
                .map_err(Error::internal)?;
                if !right {
                    return Err(wrong());
                }
            } else {
                if password.chars().count() < auth::MIN_PASSWORD {
                    return Err(Error::field(
                        "password",
                        "Administrator accounts require a password of at least 8 characters. Enter a new password to set one and sign in.",
                    ));
                }
                initial_admin_hash = Some(
                    tokio::task::spawn_blocking(move || auth::hash_password(&password))
                        .await
                        .map_err(Error::internal)??,
                );
            }
        }
        (id, two_step)
    } else {
        // The rules of the office sign-in for a local account (shared with the client page).
        let local = match found.as_ref() {
            Some((id, hash, active, two_step, provider, is_admin)) => {
                let account = auth::AccountSignIn {
                    user_id: *id,
                    password_hash: hash.as_deref(),
                    is_active: *active,
                    auth_provider: provider.as_str(),
                    two_factor_enabled: *two_step,
                    is_admin: *is_admin,
                };
                auth::check_account_sign_in(&c.app, method, &account, &input.password, None)
                    .await?
            }
            None => auth::SignInOutcome::Refused,
        };
        let includes_local = matches!(method, "local" | "both" | "all");
        // Only a local account signs in with a local password. Outside accounts never do.
        let local_id = match local {
            auth::SignInOutcome::SignedIn | auth::SignInOutcome::SecondStep => {
                found.as_ref().map(|f| f.0)
            }
            _ => None,
        };
        // Another way of signing in (LDAP) may check the name and password.
        let mut outside: Option<i64> = None;
        if let Some(check) = c.app.registry().login_check {
            match check(
                c.app.clone(),
                username.clone(),
                input.password.clone(),
                local_id,
                local_id.is_some(),
            )
            .await?
            {
                crate::registry::LoginCheck::NotHandled => {}
                crate::registry::LoginCheck::Refused => return Err(wrong()),
                crate::registry::LoginCheck::Verified(id) => outside = Some(id),
            }
        }
        if let Some(id) = outside {
            let state: Option<(bool, bool)> = c
                .read(move |r| {
                    Ok(r.query_row(
                        "SELECT is_active, two_factor_enabled FROM users WHERE id = ?1",
                        [id],
                        |x| Ok((x.get(0)?, x.get(1)?)),
                    )
                    .optional()?)
                })
                .await?;
            let Some((active, two_step)) = state else {
                return Err(wrong());
            };
            if !active {
                return Err(wrong());
            }
            (id, two_step)
        } else if let Some(id) = local_id {
            let two_step = found.as_ref().is_some_and(|f| f.3);
            (id, two_step)
        } else if found.is_none() && includes_local {
            // Self-registration when the office allows it and the person types a new name with a password.
            return self_register(c, username, input.password, wanted_token).await;
        } else {
            return Err(wrong());
        }
    };
    if two_step {
        let Some(code) = input
            .code
            .as_deref()
            .map(str::trim)
            .filter(|c| !c.is_empty())
            .map(str::to_owned)
        else {
            // The password was right: this was not a wrong try.
            let name = username.clone();
            let temp = if wanted_token {
                let until = c.app.now().add_seconds(300).unix();
                Some(
                    c.write(move |tx| tx.seal(&format!("api_2fa:{id}:{until}")))
                        .await?,
                )
            } else {
                None
            };
            c.write(move |tx| {
                tx.execute("DELETE FROM core_login_attempts WHERE id = ?1", [attempt])?;
                let _ = name;
                Ok(())
            })
            .await?;
            if let Some(temp_token) = temp {
                return Ok((
                    StatusCode::FORBIDDEN,
                    Json(json!({
                        "requires_2fa": true,
                        "temp_token": temp_token,
                        "error": "Two-factor authentication required",
                    })),
                )
                    .into_response());
            }
            return Ok(Json(json!({"second_step": true})).into_response());
        };
        // Never a session with the password alone.
        if !auth::check_second_step_code(&c.app, id, &code).await? {
            return Err(Error::new(
                StatusCode::UNAUTHORIZED,
                "wrong_code",
                "This code is not right.",
            )
            .and_field("code", "This code is not right."));
        }
    }
    let remember = input.remember;
    let actor = crate::db::Actor {
        user_id: Some(id),
        ..c.actor()
    };
    let username_for_log = username.clone();
    let (token, api_token) = c
        .app
        .write_as(actor, move |tx| {
            tx.execute("DELETE FROM core_login_attempts WHERE id = ?1", [attempt])?;
            if let Some(hash) = &initial_admin_hash {
                tx.execute(
                    "UPDATE users SET password_hash = ?1 WHERE id = ?2",
                    rusqlite::params![hash, id],
                )?;
            }
            tx.log(Change::new("login", "user", id, username_for_log))?;
            let session = auth::create_session(tx, id, remember)?;
            let api_token = if wanted_token {
                let user = User::load(tx, id)?.ok_or_else(Error::unauthorized)?;
                let scopes = app_login_scopes(&user);
                let list: Vec<&str> = scopes
                    .split(',')
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .collect();
                let name = format!("App login - {}", user.username);
                let expires = auth::app_token_expiry(tx);
                let (_, plain) = auth::create_api_token(tx, id, &name, &list, expires)?;
                Some(plain)
            } else {
                None
            };
            Ok((session, api_token))
        })
        .await?;
    signed_in(&c, id, token, remember, api_token).await
}

/// Makes the first account of a person who types a new name in sign-in, when the office allows it.
async fn self_register(
    c: Ctx,
    username: String,
    password: String,
    wanted_token: bool,
) -> Result<Response> {
    let allowed = c
        .read(|r| {
            Ok(declared_setting(r, "allow_self_register").is_some()
                && r.setting::<bool>("allow_self_register").unwrap_or(false))
        })
        .await?;
    let wrong = || {
        Error::new(
            StatusCode::UNAUTHORIZED,
            "wrong_login",
            "Wrong user name or password.",
        )
    };
    if !allowed {
        return Err(wrong());
    }
    check_username(&username)?;
    if !password.is_empty() && password.chars().count() < auth::MIN_PASSWORD {
        return Err(Error::field(
            "password",
            "Password must be at least 8 characters long.",
        ));
    }
    if password.is_empty() {
        return Err(Error::field(
            "password",
            "Password is required to create an account.",
        ));
    }
    let reserved: bool = c
        .read({
            let name = username.clone();
            move |r| {
                Ok(r.query_row(
                    "SELECT EXISTS (SELECT 1 FROM deleted_usernames WHERE username = ?1)",
                    [name],
                    |x| x.get(0),
                )?)
            }
        })
        .await?;
    if reserved {
        return Err(wrong());
    }
    // A name that is kept for administrators cannot be taken: an account that a person made alone
    // is never an admin, and must not look like one to a later rule that goes by the name.
    if c.read(|r| Ok(admin_usernames(r)))
        .await?
        .contains(&username)
    {
        return Err(wrong());
    }
    let password_for_hash = password;
    let hash = tokio::task::spawn_blocking(move || auth::hash_password(&password_for_hash))
        .await
        .map_err(Error::internal)??;
    let name_for_log = username.clone();
    let (id, token, api_token) = c
        .write(move |tx| {
            let taken: bool = tx.query_row(
                "SELECT EXISTS (SELECT 1 FROM users WHERE username = ?1)",
                [&username],
                |x| x.get(0),
            )?;
            if taken {
                return Err(wrong());
            }
            let hours: Option<i64> = tx
                .query_row(
                    "SELECT default_daily_working_hours FROM settings ORDER BY id LIMIT 1",
                    [],
                    |x| x.get(0),
                )
                .optional()?;
            tx.execute(
                "INSERT INTO users (username, role, password_hash, created_at, standard_hours_per_day)
                 VALUES (?1, 'user', ?2, ?3, coalesce(?4, 80000))",
                rusqlite::params![&username, hash, tx.now(), hours],
            )?;
            let id = tx.last_insert_rowid();
            tx.execute(
                "INSERT OR IGNORE INTO user_roles (user_id, role_id, assigned_at) SELECT ?1, id, ?2 FROM roles WHERE name = 'user'",
                (id, tx.now()),
            )?;
            tx.log(Change::created("user", id, &name_for_log).describe("Signed up at sign-in"))?;
            if tx.registry().events.contains("user.created") {
                tx.event_for(
                    "user.created",
                    json!({"id": id, "username": username, "role": "user"}),
                    &crate::events::Audience::new().user(id).or_can("view_users"),
                )?;
            }
            let session = auth::create_session(tx, id, false)?;
            let api_token = if wanted_token {
                let user = User::load(tx, id)?.ok_or_else(Error::unauthorized)?;
                let scopes = app_login_scopes(&user);
                let list: Vec<&str> = scopes.split(',').map(str::trim).filter(|s| !s.is_empty()).collect();
                let name = format!("App login - {}", user.username);
                let expires = auth::app_token_expiry(tx);
                let (_, plain) = auth::create_api_token(tx, id, &name, &list, expires)?;
                Some(plain)
            } else {
                None
            };
            Ok((id, session, api_token))
        })
        .await?;
    // The name exists now; a second try with the same name is a normal sign-in.
    signed_in(&c, id, token, false, api_token).await
}

async fn logout(c: Ctx, headers: HeaderMap) -> Result<Response> {
    need_header(&headers)?;
    if let Some(token) = cookie(&headers, auth::SESSION_COOKIE) {
        c.write(move |tx| auth::end_session(tx, &token)).await?;
        c.app.recheck_live();
    }
    let gone = auth::session_cookie("", false, c.https);
    // Sign out of the sign-in service too, when an area registered one (OIDC end session).
    let redirect = match c.app.registry().logout_target {
        Some(target) => target(c.app.clone()).await.ok().flatten(),
        None => None,
    };
    if let Some(url) = redirect {
        let body = Json(json!({"ok": true, "redirect": url}));
        return Ok(([(header::SET_COOKIE, gone)], body).into_response());
    }
    Ok(([(header::SET_COOKIE, gone)], StatusCode::NO_CONTENT).into_response())
}

/// How often an open stream looks again whether its session still holds.
const LIVE_CHECK: Duration = Duration::from_secs(5);

/// Unnamed server-sent events: `data: {"event":"weekly_goal.created","data":{"id":7}}`. The screen loads again
/// what it shows. Who is told what: [`crate::events::Audience`]. The stream ends with the session.
async fn live(c: Ctx, headers: HeaderMap) -> Result<Response> {
    let token = cookie(&headers, auth::SESSION_COOKIE).ok_or_else(Error::unauthorized)?;
    let (send, receive) =
        tokio::sync::mpsc::channel::<std::result::Result<SseEvent, Infallible>>(64);
    let mut signals = c.app.live();
    let mut stop = c.app.stopped();
    let app = c.app.clone();
    tokio::spawn(async move {
        let mut again = tokio::time::interval(LIVE_CHECK);
        loop {
            let (signal, lagged) = tokio::select! {
                m = signals.recv() => match m {
                    Ok(signal) => (Some(signal), false),
                    // Some were missed: load everything again.
                    Err(RecvError::Lagged(_)) => (None, true),
                    Err(RecvError::Closed) => return,
                },
                _ = again.tick() => (None, false),
                _ = stop.wait_for(|s| *s) => return,
                _ = send.closed() => return,
            };
            let (token, asked) = (token.clone(), signal.clone());
            let told = app
                .read(move |r| events::may_hear(r, &token, asked.as_ref()))
                .await;
            let Ok(Some(told)) = told else {
                return;
            };
            let text = match signal {
                Some(Signal::Event { message, .. }) if told => {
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
    Ok(
        Sse::new(tokio_stream::wrappers::ReceiverStream::new(receive))
            .keep_alive(KeepAlive::default())
            .into_response(),
    )
}

async fn openapi(c: Ctx) -> Json<Value> {
    Json(crate::describe::openapi(c.app.registry()))
}
