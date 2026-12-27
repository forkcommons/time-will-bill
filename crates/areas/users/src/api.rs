//! The doors: sign-in extras (forgot, reset, change password, second step), people, roles and
//! permissions, own profile and settings.

use serde::Deserialize;
use serde_json::{Map, Value, json};
use twb_core::axum::http::{StatusCode, header};
use twb_core::axum::response::{IntoResponse, Response};
use twb_core::rusqlite::OptionalExtension;
use twb_core::{Ctx, Error, Json, ListQuery, Path, Query, Result, Upload, User, auth};

use crate::rules;
use crate::store;

fn sent<'de, D, T>(d: D) -> std::result::Result<Option<Option<T>>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: serde::Deserialize<'de>,
{
    Option::<T>::deserialize(d).map(Some)
}

async fn hash_async(password: String) -> Result<String> {
    twb_core::tokio::task::spawn_blocking(move || auth::hash_password(&password))
        .await
        .map_err(Error::internal)?
}

async fn verify_async(password: String, hash: String) -> Result<bool> {
    twb_core::tokio::task::spawn_blocking(move || auth::verify_password(&password, Some(&hash)))
        .await
        .map_err(Error::internal)
}

fn parse_active(value: Option<&str>) -> Option<bool> {
    match value?.trim().to_ascii_lowercase().as_str() {
        "true" | "1" | "yes" | "active" => Some(true),
        "false" | "0" | "no" | "inactive" => Some(false),
        _ => None,
    }
}

// ---------------------------------------------------------------- sign-in: forgot, reset, change

#[derive(Deserialize)]
pub struct ForgotInput {
    identifier: String,
}

/// Always says the same thing, so that names cannot be tried out. Its own limit: 5 a minute from
/// one address. With company sign-in only (or no passwords) no reset link goes out.
pub async fn forgot(c: Ctx, Json(input): Json<ForgotInput>) -> Result<Json<Value>> {
    let ip = c.ip;
    let identifier = input.identifier;
    let allowed = c.read(twb_core::settings::local_password_allowed).await?;
    c.write(move |tx| {
        auth::check_forgot_limit(tx, ip)?;
        auth::record_forgot_attempt(tx, ip)?;
        if !allowed {
            return Ok(store::ForgotOutcome { emailed: false });
        }
        store::forgot_password(tx, &identifier)
    })
    .await?;
    Ok(Json(json!({
        "ok": true,
        "message": "If an account matches what you entered and email is configured, you'll receive a reset link shortly."
    })))
}

fn reset_not_available() -> Error {
    Error::new(
        StatusCode::BAD_REQUEST,
        "invalid_token",
        "This reset link is invalid or has expired. Please request a new one.",
    )
}

pub async fn reset_token(c: Ctx, Path(token): Path<String>) -> Result<Json<Value>> {
    let allowed = c.read(twb_core::settings::local_password_allowed).await?;
    if !allowed {
        return Err(reset_not_available());
    }
    let (_, username) = c.read(move |r| store::check_reset_token(r, &token)).await?;
    Ok(Json(json!({"valid": true, "username": username})))
}

#[derive(Deserialize)]
pub struct ResetPasswordInput {
    new_password: String,
    #[serde(default)]
    confirm_password: Option<String>,
}

pub async fn reset_password(
    c: Ctx,
    Path(token): Path<String>,
    Json(input): Json<ResetPasswordInput>,
) -> Result<Json<Value>> {
    rules::password_pair(
        &input.new_password,
        input.confirm_password.as_deref().unwrap_or(""),
    )?;
    let allowed = c.read(twb_core::settings::local_password_allowed).await?;
    if !allowed {
        return Err(reset_not_available());
    }
    let check = token.clone();
    c.read(move |r| store::check_reset_token(r, &check).map(|_| ()))
        .await?;
    let hash = hash_async(input.new_password).await?;
    c.write(move |tx| store::reset_password(tx, &token, &hash))
        .await?;
    Ok(Json(json!({"ok": true})))
}

#[derive(Deserialize)]
pub struct ChangePasswordInput {
    #[serde(default)]
    current_password: Option<String>,
    new_password: String,
    #[serde(default)]
    confirm_password: Option<String>,
    #[serde(default)]
    remember: bool,
}

pub async fn change_password(c: Ctx, Json(input): Json<ChangePasswordInput>) -> Result<Response> {
    let user = c.user()?;
    let id = user.id;
    let (hash, provider): (Option<String>, String) = c
        .read(move |r| {
            Ok(r.query_row(
                "SELECT password_hash, auth_provider FROM users WHERE id = ?1",
                [id],
                |x| Ok((x.get(0)?, x.get(1)?)),
            )?)
        })
        .await?;
    if provider != "local" {
        return Err(Error::conflict(
            "This account signs in from outside. It cannot set a local password.",
        ));
    }
    if let Some(hash) = hash.filter(|h| !h.is_empty()) {
        let current = input.current_password.clone().unwrap_or_default();
        if current.is_empty() {
            return Err(Error::field(
                "current_password",
                "Current password is required",
            ));
        }
        if !verify_async(current, hash).await? {
            return Err(Error::field(
                "current_password",
                "Current password is incorrect",
            ));
        }
    }
    rules::password_pair(
        &input.new_password,
        input.confirm_password.as_deref().unwrap_or(""),
    )?;
    let new_hash = hash_async(input.new_password).await?;
    let remember = input.remember;
    let token = c
        .write(move |tx| store::change_password_with_sign_in(tx, &user, &new_hash, remember))
        .await?;
    let cookie = auth::session_cookie(&token, remember, c.https);
    Ok(([(header::SET_COOKIE, cookie)], Json(json!({"ok": true}))).into_response())
}

// ---------------------------------------------------------------- second step of sign-in

#[derive(Deserialize)]
pub struct TwoFactorInput {
    action: String,
    #[serde(default)]
    code: Option<String>,
}

pub async fn two_factor_get(c: Ctx) -> Result<Json<store::TwoFactorStatus>> {
    let user = c.user()?;
    let id = user.id;
    let status = c.read(move |r| store::two_factor_status(r, id)).await?;
    if !status.enabled && status.secret.is_none() {
        c.write(move |tx| store::ensure_two_factor_secret(tx, id))
            .await?;
        let status = c.read(move |r| store::two_factor_status(r, id)).await?;
        return Ok(Json(status));
    }
    Ok(Json(status))
}

pub async fn two_factor_post(c: Ctx, Json(input): Json<TwoFactorInput>) -> Result<Json<Value>> {
    let user = c.user()?;
    let code = input.code.unwrap_or_default();
    match input.action.trim() {
        "enable" => {
            let codes = c
                .write(move |tx| store::enable_two_factor(tx, &user, &code))
                .await?;
            Ok(Json(
                json!({"ok": true, "enabled": true, "recovery_codes": codes}),
            ))
        }
        "disable" => {
            c.write(move |tx| store::disable_two_factor(tx, &user, &code))
                .await?;
            Ok(Json(json!({"ok": true, "enabled": false})))
        }
        _ => Err(Error::field("action", "Choose enable or disable.")),
    }
}

#[derive(Deserialize)]
pub struct ApiTwoFactorInput {
    temp_token: String,
    code: String,
}

/// `POST /api/v1/auth/2fa/verify`: completes an app sign-in after the code.
pub async fn api_two_factor_verify(
    c: Ctx,
    Json(input): Json<ApiTwoFactorInput>,
) -> Result<Json<Value>> {
    let temp = input.temp_token.trim().to_owned();
    let code = input.code;
    let challenge = || {
        Error::new(
            StatusCode::UNAUTHORIZED,
            "invalid_challenge",
            "Invalid or expired login challenge. Sign in again.",
        )
    };
    if temp.is_empty() || code.trim().is_empty() {
        return Err(Error::new(
            StatusCode::BAD_REQUEST,
            "validation_error",
            "temp_token and code are required",
        ));
    }
    let uid = c
        .read(move |r| Ok(store::temp_token_user(r, &temp)))
        .await?
        .ok_or_else(challenge)?;
    let (active, enabled): (bool, bool) = c
        .read(move |r| {
            let row: Option<(bool, bool)> = r
                .query_row(
                    "SELECT is_active, two_factor_enabled FROM users WHERE id = ?1",
                    [uid],
                    |x| Ok((x.get(0)?, x.get(1)?)),
                )
                .optional()?;
            Ok(row.unwrap_or((false, false)))
        })
        .await?;
    if !active || !enabled {
        return Err(challenge());
    }
    let token = c
        .write(move |tx| {
            if !store::check_second_step(tx, uid, &code)? {
                return Ok(None);
            }
            let user = User::load(tx, uid)?.ok_or_else(Error::unauthorized)?;
            Ok(Some(store::mint_app_token(tx, &user)?))
        })
        .await?;
    match token {
        Some(token) => Ok(Json(json!({"token": token}))),
        None => Err(Error::new(
            StatusCode::UNAUTHORIZED,
            "wrong_code",
            "Invalid authentication code",
        )),
    }
}

// ---------------------------------------------------------------- people (admin)

#[derive(Deserialize)]
pub struct WhichUsers {
    active: Option<String>,
    role: Option<String>,
}

fn filter_of(which: &WhichUsers) -> store::UserFilter {
    store::UserFilter {
        active: parse_active(which.active.as_deref()),
        role: which
            .role
            .as_deref()
            .map(str::trim)
            .filter(|r| !r.is_empty())
            .map(str::to_owned),
    }
}

pub async fn list_users(
    c: Ctx,
    Query(which): Query<WhichUsers>,
    Query(query): Query<ListQuery>,
) -> Result<Json<Value>> {
    let user = c.user()?;
    let filter = filter_of(&which);
    let page = c
        .read(move |r| store::page_users(r, &user, &filter, &query))
        .await?;
    let total = page.total;
    let page_no = page.page;
    let per_page = page.per_page;
    let mut value = page.also_as("users")?;
    value["pagination"] = json!({
        "page": page_no,
        "per_page": per_page,
        "total": total,
        "pages": (total + i64::from(per_page) - 1) / i64::from(per_page).max(1),
    });
    Ok(Json(value))
}

pub async fn user_stats(c: Ctx) -> Result<Json<store::UserStats>> {
    c.read(store::user_stats).await.map(Json)
}

#[derive(Deserialize)]
pub struct ChoiceQuery {
    q: Option<String>,
}

pub async fn user_choices(c: Ctx, Query(q): Query<ChoiceQuery>) -> Result<Json<Value>> {
    let search = q.q;
    let items = c
        .read(move |r| store::user_choices(r, search.as_deref()))
        .await?;
    Ok(Json(json!({"users": items.clone(), "items": items})))
}

/// The active users of the old `/api/users` (admin only), and the old `/api/v1/users/me`.
pub async fn users_me(c: Ctx) -> Result<Json<Value>> {
    let user = c.user()?;
    let id = user.id;
    let profile = c
        .read(move |r| {
            let view = store::profile_view(r, id)?;
            let row = store::get_user(r, id)?;
            Ok((view, row))
        })
        .await?;
    let (profile, row) = profile;
    Ok(Json(json!({
        "user": row,
        "profile": profile,
        "is_admin": profile.is_admin,
        "role_names": profile.roles.iter().map(|r| r.name.clone()).collect::<Vec<_>>(),
        "standard_hours_per_day": profile.standard_hours_per_day,
        "timezone": profile.resolved_timezone,
        "token_scopes": [],
    })))
}

pub async fn get_user(c: Ctx, Path(id): Path<i64>) -> Result<Json<store::UserDetail>> {
    c.read(move |r| store::user_detail(r, id)).await.map(Json)
}

pub async fn client_options(c: Ctx) -> Result<Json<Value>> {
    let items = c.read(store::client_options).await?;
    Ok(Json(json!({"items": items})))
}

#[derive(Deserialize)]
pub struct CreateUserInput {
    username: String,
    #[serde(default)]
    full_name: Option<String>,
    #[serde(default)]
    email: Option<String>,
    #[serde(default)]
    role: Option<String>,
    #[serde(default)]
    roles: Option<Vec<String>>,
    #[serde(default)]
    default_password: Option<String>,
    #[serde(default)]
    password: Option<String>,
    #[serde(default)]
    force_password_change: bool,
    #[serde(default)]
    is_active: Option<bool>,
    #[serde(default)]
    invite: bool,
}

pub async fn create_user(
    c: Ctx,
    Json(input): Json<CreateUserInput>,
) -> Result<(StatusCode, Json<Value>)> {
    let actor = c.user()?;
    let password = input
        .default_password
        .or(input.password)
        .filter(|p| !p.trim().is_empty());
    let hash = match password {
        Some(p) => {
            if p.chars().count() < 8 {
                return Err(Error::field(
                    "password",
                    "Type a first password of at least 8 characters for this person.",
                ));
            }
            Some(hash_async(p).await?)
        }
        None if !input.invite => {
            return Err(Error::field(
                "password",
                "Type a first password of at least 8 characters for this person.",
            ));
        }
        None => None,
    };
    let new = store::NewUser {
        username: input.username,
        full_name: input.full_name,
        email: input.email,
        role: input.role,
        roles: input.roles,
        password_hash: hash,
        force_password_change: input.force_password_change,
        is_active: input.is_active.unwrap_or(true),
        invite: input.invite,
    };
    let row = c
        .write(move |tx| store::create_user(tx, &actor, new))
        .await?;
    Ok((StatusCode::CREATED, Json(json!({"user": row}))))
}

#[derive(Deserialize)]
pub struct EditUserInput {
    #[serde(default)]
    username: Option<String>,
    #[serde(default, deserialize_with = "sent")]
    full_name: Option<Option<String>>,
    #[serde(default, deserialize_with = "sent")]
    email: Option<Option<String>>,
    #[serde(default)]
    role: Option<String>,
    #[serde(default)]
    roles: Option<Vec<String>>,
    #[serde(default)]
    is_active: Option<bool>,
    #[serde(default)]
    client_portal_enabled: Option<bool>,
    #[serde(default, deserialize_with = "sent")]
    client_id: Option<Option<i64>>,
    #[serde(default)]
    portal_only: Option<bool>,
    #[serde(default)]
    assigned_client_ids: Option<Vec<i64>>,
    #[serde(default)]
    new_password: Option<String>,
    #[serde(default)]
    password_confirm: Option<String>,
    #[serde(default)]
    force_password_change: Option<bool>,
    #[serde(default)]
    notification_remind_to_log: Option<bool>,
    #[serde(default, deserialize_with = "sent")]
    reminder_to_log_time: Option<Option<String>>,
}

pub async fn edit_user(
    c: Ctx,
    Path(id): Path<i64>,
    Json(input): Json<EditUserInput>,
) -> Result<Json<Value>> {
    let actor = c.user()?;
    let new_password = input.new_password.filter(|p| !p.is_empty());
    let hash = match new_password {
        Some(password) => {
            if password.chars().count() < 8 {
                return Err(Error::field(
                    "new_password",
                    "Password must be at least 8 characters long.",
                ));
            }
            if password != input.password_confirm.clone().unwrap_or_default() {
                return Err(Error::field("confirm_password", "Passwords do not match."));
            }
            Some(hash_async(password).await?)
        }
        None => None,
    };
    let changed = hash.is_some();
    let edit = store::UserEdit {
        username: input.username,
        full_name: input.full_name,
        email: input.email,
        role: input.role,
        roles: input.roles,
        is_active: input.is_active,
        client_portal_enabled: input.client_portal_enabled,
        client_id: input.client_id,
        portal_only: input.portal_only,
        assigned_client_ids: input.assigned_client_ids,
        password_hash: hash,
        force_password_change: input.force_password_change,
        password_changed: changed,
        notification_remind_to_log: input.notification_remind_to_log,
        reminder_to_log_time: input.reminder_to_log_time,
    };
    let row = c
        .write(move |tx| store::update_user(tx, &actor, id, edit))
        .await?;
    Ok(Json(json!({"user": row, "password_changed": changed})))
}

pub async fn archive_user(c: Ctx, Path(id): Path<i64>) -> Result<Json<Value>> {
    let actor = c.user()?;
    let row = c
        .write(move |tx| store::set_active(tx, &actor, id, false))
        .await?;
    Ok(Json(json!({"user": row})))
}

pub async fn restore_user(c: Ctx, Path(id): Path<i64>) -> Result<Json<Value>> {
    let actor = c.user()?;
    let row = c
        .write(move |tx| store::set_active(tx, &actor, id, true))
        .await?;
    Ok(Json(json!({"user": row})))
}

pub async fn delete_user(c: Ctx, Path(id): Path<i64>) -> Result<StatusCode> {
    let actor = c.user()?;
    c.write(move |tx| store::delete_user(tx, &actor, id))
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize, Default)]
pub struct ReasonInput {
    #[serde(default)]
    reason: Option<String>,
}

pub async fn erase_user(
    c: Ctx,
    Path(id): Path<i64>,
    Json(input): Json<ReasonInput>,
) -> Result<Json<store::AnonymizeResult>> {
    let actor = c.user()?;
    if id == actor.id {
        return Err(Error::conflict(
            "Use account settings or the API to erase your own account",
        ));
    }
    let reason = input.reason;
    let result = c
        .write(move |tx| store::anonymize_user(tx, actor.id, id, reason.as_deref()))
        .await?;
    if !result.success {
        return Err(Error::conflict(result.message));
    }
    Ok(Json(result))
}

#[derive(Deserialize)]
pub struct EraseSelfInput {
    #[serde(default)]
    confirm: bool,
    #[serde(default)]
    reason: Option<String>,
}

pub async fn erase_self(c: Ctx, Json(input): Json<EraseSelfInput>) -> Result<Response> {
    let user = c.user()?;
    if !input.confirm {
        return Err(Error::new(
            StatusCode::BAD_REQUEST,
            "confirmation_required",
            "Confirmation required. Send JSON {\"confirm\": true}.",
        ));
    }
    let reason = input.reason;
    let id = user.id;
    let result = c
        .write(move |tx| store::anonymize_user(tx, id, id, reason.as_deref()))
        .await?;
    if !result.success {
        return Err(Error::conflict(result.message));
    }
    let gone = auth::session_cookie("", false, c.https);
    Ok(([(header::SET_COOKIE, gone)], Json(result)).into_response())
}

pub async fn invite_user(c: Ctx, Path(id): Path<i64>) -> Result<Json<Value>> {
    let actor = c.user()?;
    c.write(move |tx| {
        let target = User::load(tx, id)?.ok_or_else(|| Error::not_found("User not found"))?;
        if target.is_admin && !actor.is_admin {
            return Err(Error::forbidden());
        }
        store::send_invite(tx, id)
    })
    .await?;
    Ok(Json(json!({"ok": true})))
}

#[derive(Deserialize)]
pub struct ExportQuery {
    format: Option<String>,
    q: Option<String>,
    sort: Option<String>,
    active: Option<String>,
    role: Option<String>,
}

pub async fn export_users(c: Ctx, Query(query): Query<ExportQuery>) -> Result<Response> {
    let user = c.user()?;
    let format = store::export_format(query.format.as_deref())?;
    let filter = store::UserFilter {
        active: parse_active(query.active.as_deref()),
        role: query
            .role
            .as_deref()
            .map(str::trim)
            .filter(|r| !r.is_empty())
            .map(str::to_owned),
    };
    let q = query.q;
    let sort = query.sort;
    let table = c
        .read(move |r| store::users_table(r, &user, &filter, q.as_deref(), sort.as_deref()))
        .await?;
    let download_user = c.user()?;
    table.download(&download_user, format, "users", ',')
}

// ---------------------------------------------------------------- roles and permissions

#[derive(Deserialize)]
pub struct RoleInput {
    #[serde(default)]
    name: Option<String>,
    #[serde(default, deserialize_with = "sent")]
    description: Option<Option<String>>,
    #[serde(default)]
    permissions: Option<Vec<Value>>,
    #[serde(default)]
    hidden_modules: Option<Vec<String>>,
}

fn role_change(input: RoleInput) -> store::RoleChange {
    store::RoleChange {
        name: input.name,
        description: input.description,
        permissions: input.permissions,
        hidden_modules: input.hidden_modules,
    }
}

pub async fn list_roles(c: Ctx, Query(query): Query<ListQuery>) -> Result<Json<Value>> {
    let user = c.user()?;
    let (page, stats) = c
        .read(move |r| {
            let page = store::page_roles(r, &user, &query)?;
            let stats = store::role_stats(r)?;
            Ok((page, stats))
        })
        .await?;
    let mut value = page.also_as("roles")?;
    value["stats"] = json!(stats);
    Ok(Json(value))
}

pub async fn role_detail(c: Ctx, Path(id): Path<i64>) -> Result<Json<store::RoleDetailView>> {
    c.read(move |r| store::role_detail(r, id)).await.map(Json)
}

pub async fn role_permissions(
    c: Ctx,
    Path(id): Path<i64>,
) -> Result<Json<store::RolePermissionsView>> {
    c.read(move |r| store::role_permissions_view(r, id))
        .await
        .map(Json)
}

pub async fn role_options(c: Ctx) -> Result<Json<Value>> {
    let actor = c.user()?;
    let items = c.read(move |r| store::role_options(r, &actor)).await?;
    Ok(Json(json!({"items": items})))
}

pub async fn module_options(c: Ctx) -> Result<Json<Value>> {
    let _ = c.user()?;
    Ok(Json(json!({"items": store::module_options()})))
}

pub async fn permissions_list(c: Ctx) -> Result<Json<Value>> {
    let items = c.read(store::permission_rows).await?;
    Ok(Json(json!({"items": items, "total": items.len()})))
}

pub async fn create_role(
    c: Ctx,
    Json(input): Json<RoleInput>,
) -> Result<(StatusCode, Json<Value>)> {
    let change = role_change(input);
    let role = c.write(move |tx| store::create_role(tx, change)).await?;
    Ok((StatusCode::CREATED, Json(json!({"role": role}))))
}

pub async fn update_role(
    c: Ctx,
    Path(id): Path<i64>,
    Json(input): Json<RoleInput>,
) -> Result<Json<Value>> {
    let change = role_change(input);
    let role = c
        .write(move |tx| store::update_role(tx, id, change))
        .await?;
    Ok(Json(json!({"role": role})))
}

pub async fn delete_role(c: Ctx, Path(id): Path<i64>) -> Result<StatusCode> {
    c.write(move |tx| store::delete_role(tx, id)).await?;
    Ok(StatusCode::NO_CONTENT)
}

pub async fn manage_roles_get(c: Ctx, Path(id): Path<i64>) -> Result<Json<store::ManageRolesView>> {
    let actor = c.user()?;
    c.read(move |r| store::manage_roles_view(r, &actor, id))
        .await
        .map(Json)
}

#[derive(Deserialize)]
pub struct AssignRolesInput {
    #[serde(default)]
    roles: Vec<Value>,
}

pub async fn manage_roles_put(
    c: Ctx,
    Path(id): Path<i64>,
    Json(input): Json<AssignRolesInput>,
) -> Result<Json<Value>> {
    let actor = c.user()?;
    let names: Vec<String> = input
        .roles
        .into_iter()
        .filter_map(|v| match v {
            Value::String(s) => Some(s),
            Value::Number(n) => n.as_i64().map(|i| i.to_string()),
            _ => None,
        })
        .collect();
    let row = c
        .write(move |tx| store::set_user_roles(tx, &actor, id, &names))
        .await?;
    Ok(Json(json!({"user": row})))
}

pub async fn user_permissions(
    c: Ctx,
    Path(id): Path<i64>,
) -> Result<Json<store::UserPermissionsView>> {
    let actor = c.user()?;
    if actor.id != id && !actor.is_admin {
        return Err(Error::forbidden());
    }
    c.read(move |r| store::user_permissions_view(r, id))
        .await
        .map(Json)
}

pub async fn see_as(c: Ctx, Path(id): Path<i64>) -> Result<Json<store::SeeAs>> {
    let actor = c.user()?;
    if actor.id != id && !actor.is_admin {
        return Err(Error::forbidden());
    }
    c.read(move |r| store::see_as(r, id)).await.map(Json)
}

// ---------------------------------------------------------------- own profile and settings

pub async fn profile_get(c: Ctx) -> Result<Json<store::ProfileView>> {
    let user = c.user()?;
    let id = user.id;
    c.read(move |r| store::profile_view(r, id)).await.map(Json)
}

pub async fn profile_put(c: Ctx, Json(input): Json<Map<String, Value>>) -> Result<Response> {
    let user = c.user()?;
    let id = user.id;
    let password = input
        .get("password")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|p| !p.is_empty())
        .map(str::to_owned);
    let hash = match password {
        Some(p) => {
            let (provider, allowed): (String, bool) = c
                .read(move |r| {
                    let provider: String =
                        r.query_row("SELECT auth_provider FROM users WHERE id = ?1", [id], |x| {
                            x.get(0)
                        })?;
                    Ok((provider, twb_core::settings::local_password_allowed(r)?))
                })
                .await?;
            if provider != "local" {
                return Err(Error::conflict(
                    "This account signs in from outside. It cannot set a local password.",
                ));
            }
            if !allowed {
                return Err(Error::conflict(
                    "Password sign-in is turned off. A local password cannot be set now.",
                ));
            }
            let confirm = input
                .get("password_confirm")
                .and_then(|v| v.as_str())
                .unwrap_or("");
            rules::password_pair(&p, confirm)?;
            Some(hash_async(p).await?)
        }
        None => None,
    };
    let changed = hash.is_some();
    let (view, _) = c
        .write(move |tx| store::update_profile(tx, &user, &input, hash))
        .await?;
    if changed {
        let token = c
            .write(move |tx| auth::create_session(tx, id, false))
            .await?;
        let cookie = auth::session_cookie(&token, false, c.https);
        return Ok((
            [(header::SET_COOKIE, cookie)],
            Json(json!({"profile": view, "ok": true})),
        )
            .into_response());
    }
    Ok(Json(json!({"profile": view, "ok": true})).into_response())
}

pub async fn settings_profile_get(c: Ctx) -> Result<Json<store::ProfileSettings>> {
    let user = c.user()?;
    let id = user.id;
    c.read(move |r| store::profile_settings(r, id))
        .await
        .map(Json)
}

pub async fn settings_profile_put(
    c: Ctx,
    Json(input): Json<Map<String, Value>>,
) -> Result<Json<store::ProfileSettings>> {
    let user = c.user()?;
    c.write(move |tx| store::update_profile_settings(tx, &user, &input))
        .await
        .map(Json)
}

pub async fn preferences_patch(
    c: Ctx,
    Json(input): Json<Map<String, Value>>,
) -> Result<Json<Value>> {
    let user = c.user()?;
    c.write(move |tx| store::update_preferences(tx, &user, &input))
        .await?;
    Ok(Json(
        json!({"success": true, "message": "Preferences updated"}),
    ))
}

#[derive(Deserialize)]
pub struct ThemeChoice {
    #[serde(default)]
    theme: Option<String>,
}

pub async fn profile_theme(c: Ctx, Json(input): Json<ThemeChoice>) -> Result<Json<Value>> {
    let user = c.user()?;
    let value = input.theme.unwrap_or_default().trim().to_lowercase();
    let stored: Option<String> = match value.as_str() {
        "light" | "dark" => Some(value.clone()),
        "system" | "" => None,
        _ => return Err(Error::field("theme", "Choose light, dark or system.")),
    };
    let id = user.id;
    let saved = stored.clone();
    c.write(move |tx| {
        tx.execute(
            "UPDATE users SET theme_preference = ?1 WHERE id = ?2",
            twb_core::rusqlite::params![saved, id],
        )?;
        Ok(())
    })
    .await?;
    Ok(Json(
        json!({"ok": true, "theme": stored.unwrap_or_else(|| "system".to_owned())}),
    ))
}

pub async fn theme_get(c: Ctx) -> Result<Json<store::ThemeView>> {
    let user = c.user()?;
    let id = user.id;
    c.read(move |r| store::theme_view(r, id)).await.map(Json)
}

pub async fn theme_save(
    c: Ctx,
    Json(input): Json<Map<String, Value>>,
) -> Result<Json<store::ThemeView>> {
    let user = c.user()?;
    c.write(move |tx| store::save_theme(tx, &user, &input))
        .await
        .map(Json)
}

#[derive(Deserialize)]
pub struct TimezoneInput {
    timezone: String,
}

pub async fn timezone_auto(c: Ctx, Json(input): Json<TimezoneInput>) -> Result<Json<Value>> {
    let user = c.user()?;
    let name = input.timezone.trim().to_owned();
    if name.is_empty() {
        return Err(Error::field("timezone", "Missing timezone"));
    }
    rules::check_timezone(&name)?;
    let id = user.id;
    let result = c
        .write(move |tx| {
            let (source, current): (String, Option<String>) = tx.query_row(
                "SELECT timezone_source, timezone FROM users WHERE id = ?1",
                [id],
                |x| Ok((x.get(0)?, x.get(1)?)),
            )?;
            if source != "auto" {
                return Ok(json!({"success": true, "timezone": current, "ignored": "manual"}));
            }
            let changed = current.as_deref() != Some(name.as_str());
            if changed {
                tx.execute(
                    "UPDATE users SET timezone = ?1 WHERE id = ?2",
                    twb_core::rusqlite::params![&name, id],
                )?;
            }
            Ok(json!({"success": true, "timezone": name, "changed": changed}))
        })
        .await?;
    Ok(Json(result))
}

// ---------------------------------------------------------------- avatar

pub async fn avatar_upload(c: Ctx, upload: Upload) -> Result<Json<Value>> {
    let user = c.user()?;
    let mut files = upload.files;
    let idx = files
        .iter()
        .position(|f| f.field == "avatar" || f.field == "file")
        .or_else(|| (!files.is_empty()).then_some(0));
    let file = idx
        .map(|i| files.swap_remove(i))
        .ok_or_else(|| Error::field("avatar", "Choose an image file."))?;
    let stored = c
        .app
        .files()
        .save(
            "avatars",
            &file.name,
            &file.bytes,
            twb_core::files::Rules::IMAGES,
        )
        .await
        .map_err(|e| match e.code {
            "validation_error" => Error::field("avatar", e.message),
            _ => e,
        })?;
    let id = user.id;
    let new_path = stored.path.clone();
    let old: Option<String> = c
        .write(move |tx| {
            let old: Option<String> = tx
                .query_row(
                    "SELECT avatar_filename FROM users WHERE id = ?1",
                    [id],
                    |x| x.get::<_, Option<String>>(0),
                )
                .optional()?
                .flatten();
            tx.execute(
                "UPDATE users SET avatar_filename = ?1 WHERE id = ?2",
                twb_core::rusqlite::params![&new_path, id],
            )?;
            Ok(old)
        })
        .await?;
    if let Some(old) = old.filter(|o| !o.is_empty() && o != &stored.path) {
        let _ = c.app.files().delete(&old).await;
    }
    let url = format!(
        "/api/v1/avatars/{}",
        stored.path.rsplit('/').next().unwrap_or(&stored.name)
    );
    Ok(Json(json!({"ok": true, "avatar_url": url})))
}

pub async fn avatar_remove(c: Ctx) -> Result<Json<Value>> {
    let user = c.user()?;
    let id = user.id;
    let old: Option<String> = c
        .write(move |tx| {
            let old: Option<String> = tx
                .query_row(
                    "SELECT avatar_filename FROM users WHERE id = ?1",
                    [id],
                    |x| x.get::<_, Option<String>>(0),
                )
                .optional()?
                .flatten();
            tx.execute(
                "UPDATE users SET avatar_filename = NULL WHERE id = ?1",
                [id],
            )?;
            Ok(old)
        })
        .await?;
    if let Some(old) = old.filter(|o| !o.is_empty()) {
        let _ = c.app.files().delete(&old).await;
    }
    Ok(Json(json!({"ok": true})))
}

pub async fn avatar_get(c: Ctx, Path(filename): Path<String>) -> Result<Response> {
    if filename.contains(['/', '\\']) || filename.contains("..") {
        return Err(Error::not_found("The file was not found."));
    }
    c.app
        .files()
        .download(&format!("avatars/{filename}"), &filename)
        .await
}
