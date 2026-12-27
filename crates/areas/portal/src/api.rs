//! The doors of the client portal: the signed-in portal pages' data, the public sign-in and survey
//! doors, the admin customization and feedback pages, and the old `/api/v1/portal` API for client
//! tokens. The old program: app/routes/client_portal.py, app/routes/api_v1_client_portal.py,
//! app/routes/client_portal_customization.py and the survey part of app/routes/admin.py.

use std::convert::Infallible;
use std::time::Duration;

use serde::Deserialize;
use serde_json::{Value, json};
use tokio_stream::wrappers::ReceiverStream;
use twb_core::auth;
use twb_core::axum::http::{HeaderMap, StatusCode, header};
use twb_core::axum::response::sse::{Event as SseEvent, KeepAlive, Sse};
use twb_core::axum::response::{IntoResponse, Response};
use twb_core::rusqlite::{Connection, OptionalExtension};
use twb_core::{
    Ctx, Date, Dec4, Error, Instant, Json, Path, Query, Reader, Result, Upload, User, files,
};

use crate::rules;
use crate::store::{
    self, ApprovalView, CommentView, Customization, CustomizationEdit, DashboardPrefs,
    DocumentView, FeedItem, PortalInvoice, PortalInvoiceDetail, PortalIssue, PortalNotification,
    PortalProfile, PortalProject, PortalTimeEntry, ReportData, SurveyView,
};
/// Price keys that the portal keeps visible to its clients on their own rows (quotes' list plus the
/// amounts of a bill and a project budget).
pub const PORTAL_MONEY: &[&str] = &[
    "subtotal",
    "discount_value",
    "subtotal_after_discount",
    "tax_amount",
    "tax2_amount",
    "total_amount",
    "amount_paid",
    "paid_amount",
    "outstanding_amount",
    "overpaid_amount",
    "overpaid_invoice_amount",
    "late_fee_amount",
    "discount_amount",
    "unit_price",
    "budget_amount",
    "amount",
    "taxable",
];

/// The client of this client door and the office person behind it, when there is one. The core
/// checked both before the handler ran.
async fn portal_client(c: &Ctx) -> Result<(i64, Option<i64>)> {
    Ok((c.portal_client_id()?, c.portal_user_id()))
}

// ---------------------------------------------------------------------------
// Public sign-in
// ---------------------------------------------------------------------------

pub const PORTAL_SESSION_COOKIE: &str = "twb_portal";

fn cookie_value(headers: &HeaderMap, name: &str) -> Option<String> {
    headers
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(';'))
        .filter_map(|part| part.trim().split_once('='))
        .find(|(key, _)| *key == name)
        .map(|(_, value)| value.to_owned())
}

fn clean_username(text: &str) -> String {
    text.trim().to_lowercase().chars().take(100).collect()
}

fn host_only(headers: &HeaderMap) -> String {
    let text = headers
        .get(header::HOST)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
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

/// `resolve_portal_client_for_host`: an active portal client by its custom domain when the office
/// allows custom domains.
fn domain_client(r: &Reader, host: &str) -> Result<Option<(i64, String, Option<String>)>> {
    if !r
        .registry()
        .settings
        .contains_key("portal_allowed_custom_domains")
        || !r.setting::<bool>("portal_allowed_custom_domains")?
    {
        return Ok(None);
    }
    if host.is_empty() {
        return Ok(None);
    }
    Ok(r.query_row(
        "SELECT id, name, portal_username FROM clients
         WHERE custom_domain = ?1 AND status = 'active' AND portal_enabled = 1
           AND portal_username IS NOT NULL AND portal_password_hash IS NOT NULL",
        [host],
        |x| Ok((x.get(0)?, x.get(1)?, x.get(2)?)),
    )
    .optional()?)
}

#[derive(Debug, Deserialize)]
pub struct LoginInput {
    #[serde(default)]
    pub username: String,
    #[serde(default)]
    pub password: String,
    #[serde(default)]
    pub remember: bool,
    /// The code of the second step, sent after the reply `{"second_step": true}`.
    #[serde(default)]
    pub code: Option<String>,
}

enum Identity {
    Client(i64),
    User {
        user_id: i64,
        client_id: i64,
        portal_only: bool,
    },
}

impl Identity {
    fn client_id(&self) -> i64 {
        match self {
            Identity::Client(id) => *id,
            Identity::User { client_id, .. } => *client_id,
        }
    }
}

fn wrong_login() -> Error {
    Error::new(
        StatusCode::UNAUTHORIZED,
        "wrong_login",
        "Invalid username or password.",
    )
}

pub async fn login(c: Ctx, headers: HeaderMap, Json(input): Json<LoginInput>) -> Result<Response> {
    if !headers.contains_key(auth::CSRF_HEADER) {
        return Err(Error::new(
            StatusCode::FORBIDDEN,
            "missing_header",
            "Reload the page and try again.",
        ));
    }
    let username = clean_username(&input.username);
    if username.is_empty() || input.password.is_empty() {
        return Err(Error::invalid("Username and password are required.")
            .and_field("username", "Username and password are required.")
            .and_field("password", "Username and password are required."));
    }
    let ip = c.ip;
    let (attempt, delay) = {
        let name = username.clone();
        c.write(move |tx| {
            auth::check_attempts(tx, ip, &name)?;
            auth::record_failure(tx, ip, &name)?;
            let attempt = tx.last_insert_rowid();
            let delay = auth::name_delay(tx, &name)?;
            Ok((attempt, delay))
        })
        .await?
    };
    tokio::time::sleep(delay).await;
    let host = host_only(&headers);
    let domain = {
        let host = host.clone();
        c.read(move |r| domain_client(r, &host)).await?
    };
    let native = {
        let (username, password) = (username.clone(), input.password.clone());
        c.read(move |r| twb_clients::helpers::authenticate_portal(r, &username, &password))
            .await?
    };
    let identity = if let Some(client_id) = native {
        Identity::Client(client_id)
    } else {
        // A person of the office with portal access follows the office sign-in rules
        // (company sign-in only, blocked accounts, second step); one shared check in core.
        let username_c = username.clone();
        type LoginRow = (
            i64,
            Option<String>,
            bool,
            bool,
            Option<i64>,
            bool,
            bool,
            String,
            bool,
        );
        let row: Option<LoginRow> = c
            .read(move |r| {
                Ok(r.query_row(
                    "SELECT id, password_hash, is_active = 1, two_factor_enabled, client_id,
                            client_portal_enabled, portal_only, coalesce(auth_provider, 'local'),
                            (role = 'admin' OR EXISTS (SELECT 1 FROM user_roles ur JOIN roles ro ON ro.id = ur.role_id
                             WHERE ur.user_id = users.id AND ro.name IN ('admin', 'super_admin')))
                     FROM users WHERE twb_lower(username) = twb_lower(?1)",
                    [&username_c],
                    |x| {
                        Ok((
                            x.get(0)?,
                            x.get(1)?,
                            x.get(2)?,
                            x.get(3)?,
                            x.get(4)?,
                            x.get(5)?,
                            x.get(6)?,
                            x.get(7)?,
                            x.get(8)?,
                        ))
                    },
                )
                .optional()?)
            })
            .await?;
        let Some((
            user_id,
            hash,
            active,
            two_step,
            client_id,
            client_portal_enabled,
            portal_only,
            auth_provider,
            is_admin,
        )) = row
        else {
            return Err(wrong_login());
        };
        let Some(client_id) = client_id.filter(|_| client_portal_enabled) else {
            return Err(wrong_login());
        };
        let method = c.read(twb_core::settings::sign_in_method).await?;
        let account = auth::AccountSignIn {
            user_id,
            password_hash: hash.as_deref(),
            is_active: active,
            auth_provider: auth_provider.as_str(),
            two_factor_enabled: two_step,
            is_admin,
        };
        match auth::check_account_sign_in(
            &c.app,
            method,
            &account,
            &input.password,
            input.code.as_deref(),
        )
        .await?
        {
            auth::SignInOutcome::SecondStep => {
                c.write(move |tx| {
                    twb_core::auth::clear_login_attempt(tx, attempt)?;
                    Ok(())
                })
                .await?;
                return Ok(Json(json!({"second_step": true})).into_response());
            }
            auth::SignInOutcome::WrongCode => {
                return Err(Error::new(
                    StatusCode::UNAUTHORIZED,
                    "wrong_code",
                    "This code is not right.",
                )
                .and_field("code", "This code is not right."));
            }
            auth::SignInOutcome::Refused => return Err(wrong_login()),
            auth::SignInOutcome::SignedIn => {}
        }
        let active: bool = c
            .read(move |r| {
                Ok(r.query_row(
                    "SELECT status = 'active' FROM clients WHERE id = ?1",
                    [client_id],
                    |x| x.get(0),
                )?)
            })
            .await?;
        if !active {
            return Err(wrong_login());
        }
        Identity::User {
            user_id,
            client_id,
            portal_only,
        }
    };
    if let Some((domain_id, domain_name, _)) = &domain
        && identity.client_id() != *domain_id
    {
        return Err(
            Error::invalid(format!("This portal is reserved for {domain_name}."))
                .and_field("username", "This portal is reserved for this client."),
        );
    }
    let client_id = identity.client_id();
    let remember = input.remember;
    let username_for_log = username.clone();
    let (token, session_user) = c
        .write(move |tx| {
            twb_core::auth::clear_login_attempt(tx, attempt)?;
            let (token, user_id) = match identity {
                Identity::User {
                    user_id,
                    portal_only: false,
                    ..
                } => (auth::create_session(tx, user_id, remember)?, Some(user_id)),
                // A portal-only account and the login of a client get a client session.
                Identity::User { user_id, .. } => (
                    auth::create_portal_person_session(tx, user_id, client_id, remember)?,
                    None,
                ),
                Identity::Client(_) => {
                    (auth::create_client_session(tx, client_id, remember)?, None)
                }
            };
            tx.log(twb_core::Change::new(
                "login",
                "client_portal",
                client_id,
                &username_for_log,
            ))?;
            Ok((token, user_id))
        })
        .await?;
    let info = c.read(move |r| store::client_info(r, client_id)).await?;
    let cookie = auth::session_cookie(&token, remember, c.https);
    let body = json!({
        "ok": true,
        "message": format!("Welcome, {}!", info.name),
        "user_id": session_user,
        "client": info,
    });
    Ok(([(header::SET_COOKIE, cookie)], Json(body)).into_response())
}

pub async fn logout(c: Ctx, headers: HeaderMap) -> Result<Response> {
    if !headers.contains_key(auth::CSRF_HEADER) {
        return Err(Error::new(
            StatusCode::FORBIDDEN,
            "missing_header",
            "Reload the page and try again.",
        ));
    }
    if let Some(token) = cookie_value(&headers, auth::SESSION_COOKIE) {
        c.write(move |tx| auth::end_session(tx, &token)).await?;
        c.app.recheck_live();
    }
    let gone = auth::session_cookie("", false, c.https);
    Ok(([(header::SET_COOKIE, gone)], StatusCode::NO_CONTENT).into_response())
}

#[derive(Debug, serde::Serialize, ts_rs::TS)]
pub struct LoginClient {
    pub id: i64,
    pub name: String,
    pub portal_username: Option<String>,
}

#[derive(Debug, serde::Serialize, ts_rs::TS)]
pub struct LoginInfo {
    pub portal_client: Option<LoginClient>,
    pub customization: Option<Customization>,
    pub css_variables: String,
}

pub async fn login_info(c: Ctx, headers: HeaderMap) -> Result<Json<LoginInfo>> {
    let host = host_only(&headers);
    let found = c
        .read(move |r| {
            let Some((id, name, portal_username)) = domain_client(r, &host)? else {
                return Ok(None);
            };
            let customization = store::customization_or_default(r, id)?;
            Ok(Some((id, name, portal_username, customization)))
        })
        .await?;
    Ok(Json(match found {
        Some((id, name, portal_username, customization)) => {
            let css = rules::css_variables(
                customization.primary_color.as_deref(),
                customization.secondary_color.as_deref(),
                customization.accent_color.as_deref(),
                customization.font_family.as_deref(),
                customization.heading_font.as_deref(),
            );
            let _ = id;
            LoginInfo {
                portal_client: Some(LoginClient {
                    id,
                    name,
                    portal_username,
                }),
                customization: Some(customization),
                css_variables: css,
            }
        }
        None => LoginInfo {
            portal_client: None,
            customization: None,
            css_variables: String::new(),
        },
    }))
}

#[derive(Debug, serde::Serialize, ts_rs::TS)]
pub struct SetPasswordInfo {
    pub valid: bool,
    pub client_name: String,
    pub portal_username: Option<String>,
}

pub async fn set_password_info(c: Ctx, Path(token): Path<String>) -> Result<Json<SetPasswordInfo>> {
    let found = c
        .read(move |r| {
            let Some(client_id) = twb_clients::helpers::find_by_password_token(r, &token)? else {
                return Ok(None);
            };
            let row: Option<(String, Option<String>)> = r
                .query_row(
                    "SELECT name, portal_username FROM clients WHERE id = ?1",
                    [client_id],
                    |x| Ok((x.get(0)?, x.get(1)?)),
                )
                .optional()?;
            Ok(row)
        })
        .await?;
    match found {
        Some((client_name, portal_username)) => Ok(Json(SetPasswordInfo {
            valid: true,
            client_name,
            portal_username,
        })),
        None => Err(Error::field(
            "token",
            "Invalid or expired password setup token. Please request a new one.",
        )),
    }
}

#[derive(Debug, Deserialize)]
pub struct SetPasswordInput {
    #[serde(default)]
    pub token: String,
    #[serde(default)]
    pub password: String,
    #[serde(default)]
    pub password_confirm: String,
}

pub async fn set_password(c: Ctx, Json(input): Json<SetPasswordInput>) -> Result<Json<Value>> {
    let found = {
        let token = input.token.clone();
        c.read(move |r| twb_clients::helpers::find_by_password_token(r, &token))
            .await?
    };
    let Some(client_id) = found else {
        return Err(Error::field(
            "token",
            "Invalid or expired password setup token. Please request a new one.",
        ));
    };
    let password = input.password.trim().to_owned();
    if password.is_empty() {
        return Err(Error::field("password", "Password is required."));
    }
    if password.chars().count() < auth::MIN_PASSWORD {
        return Err(Error::field(
            "password",
            "Password must be at least 8 characters long.",
        ));
    }
    if password != input.password_confirm.trim() {
        return Err(Error::field("password_confirm", "Passwords do not match."));
    }
    let hash = tokio::task::spawn_blocking(move || auth::hash_password(&password))
        .await
        .map_err(Error::internal)??;
    let token = input.token.clone();
    c.write(move |tx| {
        // The token may have been used or expired while the password was hashed.
        let still = twb_clients::helpers::find_by_password_token(tx, &token)?;
        if still != Some(client_id) {
            return Err(Error::field(
                "token",
                "Invalid or expired password setup token. Please request a new one.",
            ));
        }
        twb_clients::helpers::set_portal_password(tx, client_id, Some(&hash))?;
        twb_clients::helpers::clear_password_setup_token(tx, client_id)?;
        let name: String =
            tx.query_row("SELECT name FROM clients WHERE id = ?1", [client_id], |x| {
                x.get(0)
            })?;
        tx.log(twb_core::Change::new(
            "password_set",
            "client_portal",
            client_id,
            &name,
        ))?;
        Ok(())
    })
    .await?;
    c.app.recheck_live();
    Ok(Json(json!({
        "ok": true,
        "message": "Password set successfully! You can now log in to the portal.",
    })))
}

// ---------------------------------------------------------------------------
// Survey (public, by token)
// ---------------------------------------------------------------------------

#[derive(Debug, serde::Serialize, ts_rs::TS)]
pub struct SurveyReply {
    pub survey: SurveyView,
    pub client_name: Option<String>,
    pub message: Option<String>,
}

async fn survey_reply(c: &Ctx, survey: SurveyView) -> Result<SurveyReply> {
    let client_id = survey.client_id;
    let client_name = c
        .read(move |r| {
            Ok(
                r.query_row("SELECT name FROM clients WHERE id = ?1", [client_id], |x| {
                    x.get::<_, Option<String>>(0)
                })
                .optional()?
                .flatten(),
            )
        })
        .await?;
    Ok(SurveyReply {
        survey,
        client_name,
        message: None,
    })
}

pub async fn survey_get(c: Ctx, Path(token): Path<String>) -> Result<Json<SurveyReply>> {
    let survey = c
        .read(move |r| store::survey_by_token(r, &token))
        .await?
        .ok_or_else(|| Error::not_found("Survey not found"))?;
    Ok(Json(survey_reply(&c, survey).await?))
}

#[derive(Debug, Deserialize)]
pub struct SurveyInput {
    #[serde(default)]
    pub nps_score: Option<Value>,
    #[serde(default)]
    pub comment: Option<String>,
}

fn parse_score(value: Option<&Value>) -> Result<i64> {
    match value {
        Some(Value::Number(n)) if n.is_i64() => Ok(n.as_i64().unwrap_or(0)),
        Some(Value::String(text)) => text
            .trim()
            .parse::<i64>()
            .map_err(|_| Error::field("nps_score", "Invalid score.")),
        _ => Err(Error::field("nps_score", "Invalid score.")),
    }
}

pub async fn survey_submit(
    c: Ctx,
    Path(token): Path<String>,
    Json(input): Json<SurveyInput>,
) -> Result<Json<SurveyReply>> {
    let score = parse_score(input.nps_score.as_ref())?;
    if !(0..=10).contains(&score) {
        return Err(Error::field(
            "nps_score",
            "NPS score must be between 0 and 10",
        ));
    }
    let comment = input.comment.clone();
    let survey = c
        .write(move |tx| {
            let before = store::survey_by_token(tx, &token)?
                .ok_or_else(|| Error::not_found("Survey not found"))?;
            if before.is_completed {
                return Err(Error::new(
                    StatusCode::CONFLICT,
                    "survey_completed",
                    "This feedback was already recorded.",
                ));
            }
            if before.is_expired {
                return Err(Error::new(
                    StatusCode::CONFLICT,
                    "survey_expired",
                    "This feedback link has expired.",
                ));
            }
            store::submit_survey(tx, &token, score, comment.as_deref())
        })
        .await?;
    let mut reply = survey_reply(&c, survey).await?;
    reply.message = Some("Thank you for your feedback!".to_owned());
    Ok(Json(reply))
}

// ---------------------------------------------------------------------------
// Portal pages (signed-in client portal user)
// ---------------------------------------------------------------------------

pub async fn profile(c: Ctx) -> Result<Json<PortalProfile>> {
    let (client_id, user_id) = portal_client(&c).await?;
    let profile = c
        .read(move |r| store::profile(r, client_id, user_id))
        .await?;
    Ok(Json(profile))
}

pub async fn dashboard(c: Ctx) -> Result<Json<store::Dashboard>> {
    let (client_id, user_id) = portal_client(&c).await?;
    let data = c
        .read(move |r| store::dashboard(r, client_id, user_id))
        .await?;
    Ok(Json(data))
}

pub async fn dashboard_prefs(c: Ctx) -> Result<Json<DashboardPrefs>> {
    let (client_id, user_id) = portal_client(&c).await?;
    let prefs = c
        .read(move |r| store::effective_widgets(r, client_id, user_id))
        .await?;
    Ok(Json(prefs))
}

#[derive(Debug, Deserialize)]
pub struct DashboardPrefsInput {
    #[serde(default)]
    pub widget_ids: Option<Value>,
    #[serde(default)]
    pub widget_order: Option<Value>,
}

fn string_list(value: Option<&Value>, field: &str) -> Result<Option<Vec<String>>> {
    match value {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Array(items)) => {
            let mut out = Vec::new();
            for item in items {
                let Some(text) = item.as_str() else {
                    return Err(Error::field(field, format!("{field} must be a list")));
                };
                out.push(text.to_owned());
            }
            Ok(Some(out))
        }
        Some(_) => Err(Error::field(field, format!("{field} must be a list"))),
    }
}

pub async fn dashboard_prefs_save(
    c: Ctx,
    Json(input): Json<DashboardPrefsInput>,
) -> Result<Json<DashboardPrefs>> {
    let (client_id, user_id) = portal_client(&c).await?;
    let Some(ids) = string_list(input.widget_ids.as_ref(), "widget_ids")? else {
        return Err(Error::field("widget_ids", "widget_ids must be a list"));
    };
    let invalid: Vec<&str> = ids
        .iter()
        .filter(|id| !rules::valid_widget(id))
        .map(String::as_str)
        .collect();
    if !invalid.is_empty() {
        return Err(Error::field(
            "widget_ids",
            format!("Invalid widget id(s): {}", invalid.join(", ")),
        ));
    }
    let order = string_list(input.widget_order.as_ref(), "widget_order")?;
    if let Some(order) = &order {
        let bad: Vec<&str> = order
            .iter()
            .filter(|id| !rules::valid_widget(id))
            .map(String::as_str)
            .collect();
        if !bad.is_empty() {
            return Err(Error::field(
                "widget_order",
                format!("Invalid widget id(s) in order: {}", bad.join(", ")),
            ));
        }
    }
    let saved = c
        .write(move |tx| store::save_widgets(tx, client_id, user_id, ids, order))
        .await?;
    Ok(Json(saved))
}

#[derive(Debug, serde::Serialize, ts_rs::TS)]
pub struct ProjectsReply {
    pub projects: Vec<PortalProject>,
}

pub async fn projects(c: Ctx) -> Result<Json<ProjectsReply>> {
    let (client_id, _) = portal_client(&c).await?;
    let projects = c
        .read(move |r| store::portal_projects(r, client_id))
        .await?;
    Ok(Json(ProjectsReply { projects }))
}

#[derive(Debug, serde::Serialize, ts_rs::TS)]
pub struct ProjectRef {
    pub id: i64,
    pub name: String,
}

#[derive(Debug, serde::Serialize, ts_rs::TS)]
pub struct ProjectCommentsReply {
    pub project: ProjectRef,
    pub comments: Vec<CommentView>,
}

pub async fn project_comments_get(
    c: Ctx,
    Path(project_id): Path<i64>,
) -> Result<Json<ProjectCommentsReply>> {
    let (client_id, _) = portal_client(&c).await?;
    let (project, comments) = c
        .read(move |r| {
            let (id, name) = store::project_of_client(r, client_id, project_id)?;
            let comments = store::project_comments(r, project_id)?;
            Ok((ProjectRef { id, name }, comments))
        })
        .await?;
    Ok(Json(ProjectCommentsReply { project, comments }))
}

#[derive(Debug, Deserialize)]
pub struct CommentInput {
    #[serde(default)]
    pub comment: String,
}

pub async fn project_comments_post(
    c: Ctx,
    Path(project_id): Path<i64>,
    Json(input): Json<CommentInput>,
) -> Result<(StatusCode, Json<Value>)> {
    let (client_id, _) = portal_client(&c).await?;
    let comment = c
        .write(move |tx| store::add_project_comment(tx, client_id, project_id, &input.comment))
        .await?;
    Ok((
        StatusCode::CREATED,
        Json(json!({"ok": true, "comment": comment, "message": "Comment added successfully."})),
    ))
}

#[derive(Debug, Deserialize)]
pub struct InvoiceQuery {
    status: Option<String>,
}

#[derive(Debug, serde::Serialize, ts_rs::TS)]
pub struct InvoicesReply {
    pub invoices: Vec<PortalInvoice>,
    pub status_filter: String,
}

pub async fn invoices(c: Ctx, Query(q): Query<InvoiceQuery>) -> Result<Json<InvoicesReply>> {
    let (client_id, _) = portal_client(&c).await?;
    let filter = q
        .status
        .unwrap_or_else(|| "all".to_owned())
        .trim()
        .to_owned();
    let filter_for_read = filter.clone();
    let list = c
        .read(move |r| {
            let all = store::invoices_of_client(r, client_id)?;
            let kept: Vec<PortalInvoice> = match filter_for_read.as_str() {
                "paid" => all
                    .into_iter()
                    .filter(|i| i.payment_status == "fully_paid" || i.payment_status == "overpaid")
                    .collect(),
                "unpaid" => all
                    .into_iter()
                    .filter(|i| {
                        i.payment_status == "unpaid" || i.payment_status == "partially_paid"
                    })
                    .collect(),
                "overdue" => all.into_iter().filter(|i| i.is_overdue).collect(),
                _ => all,
            };
            Ok(kept)
        })
        .await?;
    Ok(Json(InvoicesReply {
        invoices: list,
        status_filter: filter,
    }))
}

#[derive(Debug, serde::Serialize, ts_rs::TS)]
pub struct InvoiceReply {
    pub invoice: PortalInvoiceDetail,
}

pub async fn invoice_get(c: Ctx, Path(id): Path<i64>) -> Result<Json<InvoiceReply>> {
    let (client_id, _) = portal_client(&c).await?;
    let invoice = c
        .read(move |r| store::invoice_detail(r, client_id, id))
        .await?;
    Ok(Json(InvoiceReply { invoice }))
}

pub async fn invoice_pdf(c: Ctx, Path(id): Path<i64>) -> Result<Response> {
    let (client_id, _) = portal_client(&c).await?;
    c.read(move |r| {
        twb_bills::store::find(r, id)?
            .filter(|inv| inv.client_id == client_id)
            .ok_or_else(|| Error::not_found("Invoice not found."))
            .map(|_| ())
    })
    .await?;
    let out = twb_bills::pdf::render_on(&c.app, id, false, "a4").await?;
    files::download(out.bytes, &format!("{}.pdf", out.number))
}

#[derive(Debug, serde::Serialize, ts_rs::TS)]
pub struct PayInfo {
    pub invoice_id: i64,
    pub payable: bool,
    pub provider: Option<String>,
    pub message: Option<String>,
}

pub async fn invoice_pay(c: Ctx, Path(id): Path<i64>) -> Result<Json<PayInfo>> {
    let (client_id, _) = portal_client(&c).await?;
    let info = c
        .read(move |r| {
            let inv = twb_bills::store::find(r, id)?
                .filter(|i| i.client_id == client_id)
                .ok_or_else(|| Error::not_found("Invoice not found."))?;
            if inv.payment_status == "fully_paid" || inv.payment_status == "overpaid" {
                return Ok(PayInfo {
                    invoice_id: id,
                    payable: false,
                    provider: None,
                    message: Some("This invoice is already paid.".to_owned()),
                });
            }
            let open = twb_bills::math::owed(inv.status(), twb_bills::calc::open_amount(r, &inv)?, inv.amount_paid);
            if open <= Dec4::ZERO {
                return Ok(PayInfo {
                    invoice_id: id,
                    payable: false,
                    provider: None,
                    message: Some("This invoice cannot be paid online.".to_owned()),
                });
            }
            let gateway = twb_payments::gateway::get_active_gateway(r, None)?;
            match gateway {
                None => Ok(PayInfo {
                    invoice_id: id,
                    payable: false,
                    provider: None,
                    message: Some(
                        "Online payment is not currently available. Please contact us for payment instructions."
                            .to_owned(),
                    ),
                }),
                Some(gateway) => {
                    if let Some(problem) = twb_onlinepay::api::gateway_problem(r, &gateway)? {
                        Ok(PayInfo {
                            invoice_id: id,
                            payable: false,
                            provider: None,
                            message: Some(problem),
                        })
                    } else {
                        Ok(PayInfo {
                            invoice_id: id,
                            payable: true,
                            provider: Some(gateway.provider),
                            message: None,
                        })
                    }
                }
            }
        })
        .await?;
    Ok(Json(info))
}

#[derive(Debug, Deserialize)]
pub struct CheckoutInput {
    #[serde(default)]
    pub provider: Option<String>,
}

#[derive(Debug, serde::Serialize, ts_rs::TS)]
pub struct CheckoutReply {
    pub success: bool,
    pub url: Option<String>,
    pub session_id: Option<String>,
    pub message: Option<String>,
}

/// Starts the online payment of a bill through the onlinepay area (old `CheckoutService`).
pub async fn invoice_checkout(
    c: Ctx,
    Path(id): Path<i64>,
    Json(input): Json<CheckoutInput>,
) -> Result<Json<CheckoutReply>> {
    let (client_id, _) = portal_client(&c).await?;
    let provider = input.provider.clone();
    let base = c
        .read(move |r| {
            let inv = twb_bills::store::find(r, id)?
                .filter(|i| i.client_id == client_id)
                .ok_or_else(|| Error::not_found("Invoice not found."))?;
            if inv.payment_status == "fully_paid" || inv.payment_status == "overpaid" {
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
            Ok(base.trim().trim_end_matches('/').to_owned())
        })
        .await?;
    if base.is_empty() {
        return Err(Error::invalid(
            "Set the web address of the program in the settings first.",
        ));
    }
    let success_url = format!("{base}/client-portal/payment/success?invoice_id={id}");
    let cancel_url = format!("{base}/client-portal/invoices/{id}");
    let result = twb_onlinepay::checkout::start_checkout(
        &c.app,
        id,
        provider.as_deref(),
        &success_url,
        &cancel_url,
    )
    .await?;
    Ok(Json(CheckoutReply {
        success: result.success,
        url: result.url,
        session_id: result.session_id,
        message: result.message,
    }))
}

#[derive(Debug, Deserialize)]
pub struct PaymentSuccessQuery {
    invoice_id: Option<String>,
    token: Option<String>,
}

#[derive(Debug, serde::Serialize, ts_rs::TS)]
pub struct PaymentSuccess {
    pub invoice_id: i64,
    pub payment_status: String,
    pub is_paid: bool,
    pub ledger_written: bool,
    pub message: String,
}

pub async fn payment_success(
    c: Ctx,
    Query(q): Query<PaymentSuccessQuery>,
) -> Result<Json<PaymentSuccess>> {
    let (client_id, _) = portal_client(&c).await?;
    let invoice_id: i64 = q
        .invoice_id
        .as_deref()
        .and_then(|s| s.trim().parse().ok())
        .ok_or_else(|| Error::invalid("Invalid payment return."))?;
    let token = q.token.clone().filter(|t| !t.trim().is_empty());
    // The bill must belong to the signed-in client before anything is captured or written.
    c.read(move |r| {
        twb_bills::store::find(r, invoice_id)?
            .filter(|i| i.client_id == client_id)
            .ok_or_else(|| Error::not_found("Invoice not found."))
            .map(|_| ())
    })
    .await?;
    let paypal = c
        .read(|r| twb_payments::gateway::active_gateway_with_config(r, "paypal"))
        .await?;
    let has_paypal = paypal.is_some();
    let mut ledger_written = false;
    let mut waiting = false;
    if let (Some(token), Some((gateway, config))) = (token.clone(), paypal) {
        let outcome = twb_onlinepay::checkout::capture_paypal_return(
            &c.app, &gateway, &config, &token, invoice_id,
        )
        .await?;
        if outcome.waiting {
            waiting = true;
        } else if !outcome.success {
            return Err(Error::new(
                StatusCode::BAD_GATEWAY,
                "payment_capture_failed",
                outcome.message.unwrap_or_else(|| {
                    "Payment capture failed. Please contact support.".to_owned()
                }),
            ));
        } else {
            ledger_written = true;
        }
    }
    let use_ledger = token.is_some() && !ledger_written && !has_paypal;
    let ledger_written = if use_ledger {
        match token {
            Some(token) => {
                c.write(move |tx| {
                    let inv = twb_bills::store::find(tx, invoice_id)?
                        .filter(|i| i.client_id == client_id)
                        .ok_or_else(|| Error::not_found("Invoice not found."))?;
                    let Some(transaction) = twb_payments::gateway::transaction_by_ref(tx, &token)?
                    else {
                        return Ok(false);
                    };
                    if transaction.invoice_id != invoice_id || transaction.status != "completed" {
                        return Ok(false);
                    }
                    let provider = match transaction
                        .payment_method
                        .clone()
                        .filter(|p| !p.trim().is_empty())
                    {
                        Some(provider) => provider,
                        None => {
                            match twb_payments::gateway::get_gateway(tx, transaction.gateway_id)? {
                                Some(gateway) => gateway.provider,
                                None => "gateway".to_owned(),
                            }
                        }
                    };
                    let Some(actor) = User::load(tx, inv.created_by)? else {
                        return Ok(false);
                    };
                    let created = twb_payments::gateway::ensure_payment_ledger(
                        tx,
                        &actor,
                        &token,
                        invoice_id,
                        transaction.amount,
                        &transaction.currency,
                        &provider,
                    )?;
                    Ok(created.is_some())
                })
                .await?
            }
            None => false,
        }
    } else {
        ledger_written
    };
    let status = c
        .read(move |r| {
            let inv = twb_bills::store::find(r, invoice_id)?
                .filter(|i| i.client_id == client_id)
                .ok_or_else(|| Error::not_found("Invoice not found."))?;
            Ok(inv.payment_status)
        })
        .await?;
    let is_paid = status == "fully_paid" || status == "overpaid";
    let message = if is_paid {
        "Thank you! Your payment has been received."
    } else if waiting {
        "We are waiting for the payment service"
    } else {
        "Your payment is being processed. We will confirm once it is complete."
    };
    Ok(Json(PaymentSuccess {
        invoice_id,
        payment_status: status,
        is_paid,
        ledger_written,
        message: message.to_owned(),
    }))
}

#[derive(Debug, Deserialize)]
pub struct TimeEntriesQuery {
    project_id: Option<i64>,
    date_from: Option<String>,
    date_to: Option<String>,
    billable: Option<String>,
}

#[derive(Debug, serde::Serialize, ts_rs::TS)]
pub struct TimeEntriesReply {
    pub projects: Vec<ProjectRef>,
    pub time_entries: Vec<PortalTimeEntry>,
    pub total_entries: i64,
    pub total_hours: Dec4,
    pub selected_project_id: Option<i64>,
    pub date_from: Option<String>,
    pub date_to: Option<String>,
}

pub async fn time_entries(
    c: Ctx,
    Query(q): Query<TimeEntriesQuery>,
) -> Result<Json<TimeEntriesReply>> {
    let (client_id, _) = portal_client(&c).await?;
    let parse_date = |text: Option<&str>| -> Option<Date> {
        text.map(str::trim)
            .filter(|t| !t.is_empty())
            .and_then(|t| Date::parse(t).ok())
    };
    let date_from = parse_date(q.date_from.as_deref());
    let date_to = parse_date(q.date_to.as_deref());
    let project_id = q.project_id;
    let billable = q
        .billable
        .as_deref()
        .map(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "1" | "true" | "yes"));
    let date_from_text = q.date_from.clone();
    let date_to_text = q.date_to.clone();
    let (projects, entries) = c
        .read(move |r| {
            let projects: Vec<ProjectRef> = store::active_projects(r, client_id)?
                .into_iter()
                .map(|(id, name, _, _)| ProjectRef { id, name })
                .collect();
            let mut entries = store::web_entries(r, client_id, project_id, date_from, date_to)?;
            if let Some(want) = billable {
                entries.retain(|e| e.billable == want);
            }
            Ok((projects, entries))
        })
        .await?;
    let seconds: i64 = entries.iter().map(|e| e.duration_seconds).sum();
    let total_hours = Dec4::hours_from_seconds(seconds)?.round_to(2)?;
    Ok(Json(TimeEntriesReply {
        projects,
        total_entries: entries.len() as i64,
        time_entries: entries,
        total_hours,
        selected_project_id: project_id,
        date_from: date_from_text,
        date_to: date_to_text,
    }))
}

#[derive(Debug, Deserialize)]
pub struct ApprovalQuery {
    status: Option<String>,
}

#[derive(Debug, serde::Serialize, ts_rs::TS)]
pub struct ApprovalsReply {
    pub approvals: Vec<ApprovalView>,
    pub pending_count: i64,
    pub status_filter: String,
}

pub async fn approvals(c: Ctx, Query(q): Query<ApprovalQuery>) -> Result<Json<ApprovalsReply>> {
    let (client_id, _) = portal_client(&c).await?;
    let status = q
        .status
        .unwrap_or_else(|| "pending".to_owned())
        .trim()
        .to_owned();
    let status_for_read = status.clone();
    let (list, pending) = c
        .read(move |r| {
            let list = store::approvals_of_client(r, client_id, &status_for_read)?;
            let pending = store::pending_count(r, client_id)?;
            Ok((list, pending))
        })
        .await?;
    Ok(Json(ApprovalsReply {
        approvals: list,
        pending_count: pending,
        status_filter: status,
    }))
}

#[derive(Debug, serde::Serialize, ts_rs::TS)]
pub struct ApprovalReply {
    pub approval: ApprovalView,
    pub message: Option<String>,
}

pub async fn approval_get(c: Ctx, Path(id): Path<i64>) -> Result<Json<ApprovalView>> {
    let (client_id, _) = portal_client(&c).await?;
    let view = c
        .read(move |r| store::approval_of_client(r, client_id, id))
        .await?;
    Ok(Json(view))
}

#[derive(Debug, Deserialize)]
pub struct ApproveInput {
    #[serde(default)]
    pub comment: Option<String>,
}

pub async fn approval_approve(
    c: Ctx,
    Path(id): Path<i64>,
    Json(input): Json<ApproveInput>,
) -> Result<Json<ApprovalReply>> {
    let (client_id, _) = portal_client(&c).await?;
    let comment = input.comment.clone();
    let view = c
        .write(move |tx| {
            let contact = store::resolve_portal_contact(tx, client_id)?
                .ok_or_else(|| Error::conflict("No contact found for approval."))?;
            store::approve(tx, client_id, id, contact.id, comment)
        })
        .await?;
    Ok(Json(ApprovalReply {
        approval: view,
        message: Some("Time entry approved successfully.".to_owned()),
    }))
}

#[derive(Debug, Deserialize)]
pub struct RejectInput {
    #[serde(default)]
    pub reason: Option<String>,
}

pub async fn approval_reject(
    c: Ctx,
    Path(id): Path<i64>,
    Json(input): Json<RejectInput>,
) -> Result<Json<ApprovalReply>> {
    let (client_id, _) = portal_client(&c).await?;
    let reason = input.reason.clone().unwrap_or_default();
    let view = c
        .write(move |tx| {
            let contact = store::resolve_portal_contact(tx, client_id)?
                .ok_or_else(|| Error::conflict("No contact found for approval."))?;
            store::reject(tx, client_id, id, contact.id, &reason)
        })
        .await?;
    Ok(Json(ApprovalReply {
        approval: view,
        message: Some("Time entry rejected.".to_owned()),
    }))
}

#[derive(Debug, Deserialize)]
pub struct NotificationQuery {
    filter: Option<String>,
    limit: Option<i64>,
}

#[derive(Debug, serde::Serialize, ts_rs::TS)]
pub struct NotificationsReply {
    pub notifications: Vec<PortalNotification>,
    pub unread_count: i64,
    pub filter_type: String,
}

pub async fn notifications(
    c: Ctx,
    Query(q): Query<NotificationQuery>,
) -> Result<Json<NotificationsReply>> {
    let (client_id, _) = portal_client(&c).await?;
    let filter_type = q.filter.unwrap_or_else(|| "all".to_owned());
    let unread_only = filter_type == "unread";
    let limit = q.limit.unwrap_or(100);
    let (notifications, unread) = c
        .read(move |r| {
            let list = store::notifications_of_client(r, client_id, unread_only, limit)?;
            let count = store::unread_notifications(r, client_id)?;
            Ok((list, count))
        })
        .await?;
    Ok(Json(NotificationsReply {
        notifications,
        unread_count: unread,
        filter_type,
    }))
}

pub async fn notification_read(c: Ctx, Path(id): Path<i64>) -> Result<Json<Value>> {
    let (client_id, _) = portal_client(&c).await?;
    let ok = c
        .write(move |tx| store::mark_notification_read(tx, client_id, id))
        .await?;
    if !ok {
        return Err(Error::not_found("Notification not found."));
    }
    Ok(Json(
        json!({"ok": true, "message": "Notification marked as read."}),
    ))
}

pub async fn notifications_mark_all_read(c: Ctx) -> Result<Json<Value>> {
    let (client_id, _) = portal_client(&c).await?;
    let count = c
        .write(move |tx| store::mark_all_notifications_read(tx, client_id))
        .await?;
    Ok(Json(json!({
        "ok": true,
        "marked": count,
        "message": format!("Marked {count} notifications as read."),
    })))
}

#[derive(Debug, Deserialize)]
pub struct MessagesQuery {
    after_id: Option<i64>,
}

#[derive(Debug, serde::Serialize, ts_rs::TS)]
pub struct MessagesReply {
    pub messages: Vec<store::MessageView>,
    pub unread_count: i64,
}

pub async fn messages(c: Ctx, Query(q): Query<MessagesQuery>) -> Result<Json<MessagesReply>> {
    let (client_id, _) = portal_client(&c).await?;
    let after_id = q.after_id;
    let (list, unread) = c
        .write(move |tx| {
            store::mark_client_thread_read(tx, client_id)?;
            let list = store::messages_of_client(tx, client_id, after_id)?;
            let unread = store::unread_for_client(tx, client_id)?;
            Ok((list, unread))
        })
        .await?;
    Ok(Json(MessagesReply {
        messages: list,
        unread_count: unread,
    }))
}

#[derive(Debug, Deserialize)]
pub struct MessageInput {
    #[serde(default)]
    pub body: String,
    #[serde(default)]
    pub attachments: Option<Value>,
}

pub async fn message_send(
    c: Ctx,
    Json(input): Json<MessageInput>,
) -> Result<(StatusCode, Json<Value>)> {
    let (client_id, _) = portal_client(&c).await?;
    let message = c
        .write(move |tx| {
            let info = store::client_info(tx, client_id)?;
            store::send_client_message(tx, client_id, &info.name, &input.body, input.attachments)
        })
        .await?;
    Ok((
        StatusCode::CREATED,
        Json(json!({"success": true, "message": message})),
    ))
}

pub async fn messages_poll(c: Ctx, Query(q): Query<MessagesQuery>) -> Result<Json<Value>> {
    let (client_id, _) = portal_client(&c).await?;
    let after_id = q.after_id;
    let messages = c
        .read(move |r| store::messages_of_client(r, client_id, after_id))
        .await?;
    Ok(Json(json!({"messages": messages})))
}

/// Server-sent events for the message hub: new messages every two seconds, for two minutes
/// The live stream of the client portal: only what belongs to this client.
pub async fn client_live(c: Ctx, headers: HeaderMap) -> Result<Response> {
    let client_id = c.portal_client_id()?;
    let token = cookie_value(&headers, auth::SESSION_COOKIE).unwrap_or_default();
    Ok(twb_core::web::client_live(&c.app, token, client_id).await)
}

/// (old `portal_messages_stream`).
pub async fn messages_stream(
    c: Ctx,
    headers: HeaderMap,
    Query(q): Query<MessagesQuery>,
) -> Result<Response> {
    let (client_id, _) = portal_client(&c).await?;
    let token = cookie_value(&headers, auth::SESSION_COOKIE).unwrap_or_default();
    let app = c.app.clone();
    let (send, receive) =
        tokio::sync::mpsc::channel::<std::result::Result<SseEvent, Infallible>>(16);
    tokio::spawn(async move {
        let mut last_id = q.after_id.unwrap_or(0);
        for tick in 0..60 {
            if app.stopping() {
                break;
            }
            let token = token.clone();
            let list = app
                .read(move |r| {
                    // Asked on every look, as `client_live` does: a right taken away ends it.
                    if !twb_core::web::client_session_still(r, &token, client_id)? {
                        return Ok(None);
                    }
                    store::messages_of_client(r, client_id, Some(last_id)).map(Some)
                })
                .await;
            let Ok(Some(list)) = list else {
                return;
            };
            let messages = list;
            match messages {
                messages if !messages.is_empty() => {
                    if let Some(last) = messages.last() {
                        last_id = last.id;
                    }
                    let text = serde_json::to_string(&json!({"messages": messages}))
                        .unwrap_or_else(|_| "{}".to_owned());
                    if send.send(Ok(SseEvent::default().data(text))).await.is_err() {
                        return;
                    }
                }
                _ => {
                    if send
                        .send(Ok(SseEvent::default().comment("keepalive")))
                        .await
                        .is_err()
                    {
                        return;
                    }
                }
            }
            if tick < 59 {
                tokio::time::sleep(Duration::from_secs(2)).await;
            }
        }
    });
    Ok(Sse::new(ReceiverStream::new(receive))
        .keep_alive(KeepAlive::default())
        .into_response())
}

#[derive(Debug, serde::Serialize, ts_rs::TS)]
pub struct DocumentsReply {
    pub documents: Vec<DocumentView>,
}

pub async fn documents(c: Ctx) -> Result<Json<DocumentsReply>> {
    let (client_id, _) = portal_client(&c).await?;
    let documents = c
        .read(move |r| store::documents_of_client(r, client_id))
        .await?;
    Ok(Json(DocumentsReply { documents }))
}

#[derive(Debug, Deserialize)]
pub struct DownloadQuery {
    #[serde(rename = "type")]
    kind: Option<String>,
}

pub async fn document_download(
    c: Ctx,
    Path(id): Path<i64>,
    Query(q): Query<DownloadQuery>,
) -> Result<Response> {
    let (client_id, _) = portal_client(&c).await?;
    let kind = q.kind.unwrap_or_else(|| "client".to_owned());
    let found = match kind.as_str() {
        "client" => {
            c.read(move |r| {
                let row: Option<(i64, String, String, bool)> = r
                    .query_row(
                        "SELECT client_id, file_path, original_filename, is_visible_to_client
                         FROM client_attachments WHERE id = ?1",
                        [id],
                        |x| Ok((x.get(0)?, x.get(1)?, x.get(2)?, x.get(3)?)),
                    )
                    .optional()?;
                match row {
                    Some((cid, path, name, true)) if cid == client_id => Ok(Some((path, name))),
                    _ => Ok(None),
                }
            })
            .await?
        }
        "project" => {
            c.read(move |r| {
                let row: Option<(String, String, i64)> = r
                    .query_row(
                        "SELECT a.file_path, a.original_filename, p.client_id
                         FROM project_attachments a JOIN projects p ON p.id = a.project_id
                         WHERE a.id = ?1 AND a.is_visible_to_client = 1",
                        [id],
                        |x| Ok((x.get(0)?, x.get(1)?, x.get(2)?)),
                    )
                    .optional()?;
                match row {
                    Some((path, name, cid)) if cid == client_id => Ok(Some((path, name))),
                    _ => Ok(None),
                }
            })
            .await?
        }
        _ => return Err(Error::invalid("Invalid attachment type.")),
    };
    let Some((path, name)) = found else {
        return Err(Error::not_found("Attachment not found or access denied."));
    };
    c.app.files().download(&path, &name).await
}

#[derive(Debug, Deserialize)]
pub struct IssueQuery {
    status: Option<String>,
}

#[derive(Debug, serde::Serialize, ts_rs::TS)]
pub struct IssuesReply {
    pub issues: Vec<PortalIssue>,
    pub status_filter: String,
    pub portal_issues_enabled: bool,
}

fn require_issues_enabled(r: &Connection, client_id: i64) -> Result<()> {
    let enabled: bool = r.query_row(
        "SELECT portal_issues_enabled FROM clients WHERE id = ?1",
        [client_id],
        |x| x.get(0),
    )?;
    if enabled {
        Ok(())
    } else {
        Err(Error::new(
            StatusCode::FORBIDDEN,
            "issues_disabled",
            "Issue reporting is not available.",
        ))
    }
}

pub async fn issues(c: Ctx, Query(q): Query<IssueQuery>) -> Result<Json<IssuesReply>> {
    let (client_id, _) = portal_client(&c).await?;
    let status_filter = q.status.unwrap_or_else(|| "all".to_owned());
    let filter_for_read = status_filter.clone();
    let list = c
        .read(move |r| {
            require_issues_enabled(r, client_id)?;
            store::issues_of_client(r, client_id, Some(&filter_for_read))
        })
        .await?;
    Ok(Json(IssuesReply {
        issues: list,
        status_filter,
        portal_issues_enabled: true,
    }))
}

#[derive(Debug, serde::Serialize, ts_rs::TS)]
pub struct IssueReply {
    pub issue: PortalIssue,
}

pub async fn issue_get(c: Ctx, Path(id): Path<i64>) -> Result<Json<IssueReply>> {
    let (client_id, _) = portal_client(&c).await?;
    let issue = c
        .read(move |r| {
            require_issues_enabled(r, client_id)?;
            store::issue_of_client(r, client_id, id)
        })
        .await?;
    Ok(Json(IssueReply { issue }))
}

#[derive(Debug, Deserialize)]
pub struct IssueInput {
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub project_id: Option<i64>,
    #[serde(default)]
    pub priority: Option<String>,
    #[serde(default)]
    pub submitter_name: Option<String>,
    #[serde(default)]
    pub submitter_email: Option<String>,
}

pub async fn issue_create(
    c: Ctx,
    Json(input): Json<IssueInput>,
) -> Result<(StatusCode, Json<IssueReply>)> {
    let (client_id, _) = portal_client(&c).await?;
    let title = input.title.trim().to_owned();
    if title.is_empty() {
        return Err(Error::field("title", "Title is required."));
    }
    let priority = input
        .priority
        .as_deref()
        .map(str::trim)
        .filter(|p| !p.is_empty())
        .unwrap_or("medium")
        .to_owned();
    if !rules::valid_priority(&priority) {
        return Err(Error::field(
            "priority",
            "Choose low, medium, high or urgent.",
        ));
    }
    let input = (
        input.description,
        input.project_id,
        priority,
        input.submitter_name,
        input.submitter_email,
    );
    let issue = c
        .write(move |tx| {
            require_issues_enabled(tx, client_id)?;
            let (description, project_id, priority, submitter_name, submitter_email) = input;
            if let Some(pid) = project_id {
                store::project_of_client(tx, client_id, pid)
                    .map_err(|_| Error::field("project_id", "Invalid project selected."))?;
            }
            let created = twb_issues::store::create(
                tx,
                twb_issues::store::NewIssue {
                    client_id,
                    project_id,
                    task_id: None,
                    title,
                    description: description
                        .as_deref()
                        .map(str::trim)
                        .filter(|t| !t.is_empty())
                        .map(str::to_owned),
                    status: "open".to_owned(),
                    priority,
                    submitted_by_client: true,
                    client_submitter_name: submitter_name
                        .as_deref()
                        .map(str::trim)
                        .filter(|t| !t.is_empty())
                        .map(str::to_owned),
                    client_submitter_email: submitter_email
                        .as_deref()
                        .map(str::trim)
                        .filter(|t| !t.is_empty())
                        .map(str::to_owned),
                    assigned_to: None,
                    created_by: None,
                },
            )?;
            store::issue_of_client(tx, client_id, created.id)
        })
        .await?;
    Ok((StatusCode::CREATED, Json(IssueReply { issue })))
}

#[derive(Debug, Deserialize)]
pub struct ActivityQuery {
    limit: Option<i64>,
    since: Option<String>,
}

#[derive(Debug, serde::Serialize, ts_rs::TS)]
pub struct ActivityReply {
    pub items: Vec<FeedItem>,
}

pub async fn activity(c: Ctx, Query(q): Query<ActivityQuery>) -> Result<Json<ActivityReply>> {
    let (client_id, _) = portal_client(&c).await?;
    let since = match q.since.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        Some(text) => Some(Instant::parse(text)?),
        None => None,
    };
    let limit = q.limit.unwrap_or(50);
    let items = c
        .read(move |r| store::activity_feed(r, client_id, limit, since))
        .await?;
    Ok(Json(ActivityReply { items }))
}

#[derive(Debug, Deserialize)]
pub struct ReportQuery {
    days: Option<i64>,
    format: Option<String>,
}

fn csv_cell(text: &str) -> String {
    if text.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", text.replace('"', "\"\""))
    } else {
        text.to_owned()
    }
}

fn reports_csv(client_name: &str, data: &ReportData) -> String {
    let mut out = String::new();
    let mut row = |cells: &[String]| {
        out.push_str(
            &cells
                .iter()
                .map(|c| csv_cell(c))
                .collect::<Vec<_>>()
                .join(","),
        );
        out.push_str("\r\n");
    };
    let money = |v: Dec4| v.format(2).unwrap_or_else(|_| v.to_string());
    let hours = |v: Dec4| v.format(2).unwrap_or_else(|_| v.to_string());
    row(&[
        "Client Report".to_owned(),
        client_name.to_owned(),
        format!("Last {} days", data.date_range_days),
    ]);
    row(&[]);
    row(&["Summary".to_owned()]);
    row(&["Total Hours".to_owned(), hours(data.total_hours)]);
    row(&[
        "Total Invoiced".to_owned(),
        money(data.invoice_summary.total),
    ]);
    row(&["Paid".to_owned(), money(data.invoice_summary.paid_amount)]);
    row(&["Outstanding".to_owned(), money(data.invoice_summary.unpaid)]);
    if !data.invoice_summary.overpaid_amount.is_zero() {
        row(&[
            "Paid more than the bill".to_owned(),
            money(data.invoice_summary.overpaid_amount),
        ]);
    }
    row(&[]);
    row(&["Hours by Project".to_owned()]);
    row(&[
        "Project".to_owned(),
        "Hours".to_owned(),
        "Billable Hours".to_owned(),
    ]);
    for ph in &data.project_hours {
        row(&[
            ph.project.name.clone(),
            hours(ph.hours),
            hours(ph.billable_hours),
        ]);
    }
    row(&[]);
    row(&["Time by Date".to_owned()]);
    row(&["Date".to_owned(), "Hours".to_owned()]);
    for line in &data.time_by_date {
        row(&[line.date.to_string(), hours(line.hours)]);
    }
    out
}

pub async fn reports(c: Ctx, Query(q): Query<ReportQuery>) -> Result<Response> {
    let (client_id, _) = portal_client(&c).await?;
    let days = q.days.unwrap_or(30).clamp(1, 365);
    let want_csv = q.format.as_deref() == Some("csv");
    let (data, client_name, today) = c
        .read(move |r| {
            let data = store::report_data(r, client_id, days)?;
            let name = store::client_info(r, client_id)?.name;
            let today = r.today()?;
            Ok((data, name, today))
        })
        .await?;
    if want_csv {
        let body = reports_csv(&client_name, &data);
        let filename = format!("client-report-{today}.csv");
        return Response::builder()
            .status(StatusCode::OK)
            .header(header::CONTENT_TYPE, "text/csv; charset=utf-8")
            .header(
                header::CONTENT_DISPOSITION,
                format!("attachment; filename={filename}"),
            )
            .body(body.into())
            .map_err(Error::internal);
    }
    serde_json::to_value(&data)
        .map(|value| Json(value).into_response())
        .map_err(Error::internal)
}

// ---------------------------------------------------------------------------
// Admin: customization, logo and client feedback
// ---------------------------------------------------------------------------

#[derive(Debug, serde::Serialize, ts_rs::TS)]
pub struct CustomizationAdmin {
    pub client: store::ClientInfo,
    pub customization: Customization,
}

pub async fn customization_get(
    c: Ctx,
    Path(client_id): Path<i64>,
) -> Result<Json<CustomizationAdmin>> {
    let _ = c.user()?;
    let (client, customization) = c
        .write(move |tx| {
            let client = store::client_info(tx, client_id)?;
            let customization = store::customization(tx, client_id)?;
            Ok((client, customization))
        })
        .await?;
    Ok(Json(CustomizationAdmin {
        client,
        customization,
    }))
}

fn text_field(map: &serde_json::Map<String, Value>, name: &str) -> Result<Option<Option<String>>> {
    match map.get(name) {
        None => Ok(None),
        Some(Value::Null) => Ok(Some(None)),
        Some(Value::String(text)) => Ok(Some(rules::clean(Some(text.as_str())))),
        Some(_) => Err(Error::field(name, "This is not a text.")),
    }
}

fn bool_field(map: &serde_json::Map<String, Value>, name: &str) -> Result<Option<bool>> {
    match map.get(name) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Bool(value)) => Ok(Some(*value)),
        Some(Value::Number(n)) => Ok(Some(n.as_i64().unwrap_or(0) != 0)),
        Some(Value::String(text)) => Ok(Some(matches!(
            text.trim().to_ascii_lowercase().as_str(),
            "true" | "on" | "1" | "yes"
        ))),
        Some(_) => Err(Error::field(name, "This is not a switch.")),
    }
}

pub async fn customization_save(
    c: Ctx,
    Path(client_id): Path<i64>,
    Json(body): Json<Value>,
) -> Result<Json<Value>> {
    let _ = c.user()?;
    let map = body
        .as_object()
        .ok_or_else(|| Error::invalid("Send the customization as a JSON object."))?;
    let edit = CustomizationEdit {
        primary_color: text_field(map, "primary_color")?,
        secondary_color: text_field(map, "secondary_color")?,
        accent_color: text_field(map, "accent_color")?,
        font_family: text_field(map, "font_family")?,
        heading_font: text_field(map, "heading_font")?,
        custom_css: text_field(map, "custom_css")?,
        custom_header_html: text_field(map, "custom_header_html")?,
        custom_footer_html: text_field(map, "custom_footer_html")?,
        portal_title: text_field(map, "portal_title")?,
        portal_description: text_field(map, "portal_description")?,
        welcome_message: text_field(map, "welcome_message")?,
        logo_url: text_field(map, "logo_url")?,
        show_projects: bool_field(map, "show_projects")?,
        show_invoices: bool_field(map, "show_invoices")?,
        show_time_entries: bool_field(map, "show_time_entries")?,
        show_quotes: bool_field(map, "show_quotes")?,
    };
    let (_, saved) = c
        .write(move |tx| store::save_customization(tx, client_id, edit))
        .await?;
    Ok(Json(json!({"success": true, "customization": saved})))
}

pub async fn customization_logo(
    c: Ctx,
    Path(client_id): Path<i64>,
    upload: Upload,
) -> Result<Json<Value>> {
    let _ = c.user()?;
    c.read(move |r| store::client_info(r, client_id).map(|_| ()))
        .await?;
    let file = upload
        .files
        .iter()
        .find(|f| f.field == "logo")
        .or_else(|| upload.files.first())
        .ok_or_else(|| Error::field("logo", "No file provided"))?;
    if !rules::allowed_logo(&file.name) {
        return Err(Error::field(
            "logo",
            format!(
                "This kind of file is not allowed. Allowed: {}.",
                rules::LOGO_EXTENSIONS.join(", ")
            ),
        ));
    }
    if file.bytes.len() > rules::LOGO_MAX_BYTES {
        return Err(Error::field("logo", "File too large. Maximum 5MB."));
    }
    let stored = c
        .app
        .files()
        .save(
            "portal_customization",
            &file.name,
            &file.bytes,
            files::Rules {
                max_bytes: rules::LOGO_MAX_BYTES,
                extensions: rules::LOGO_EXTENSIONS,
            },
        )
        .await?;
    let filename = stored
        .path
        .rsplit('/')
        .next()
        .unwrap_or(&stored.name)
        .to_owned();
    let upload_path = format!("/uploads/portal_customization/{filename}");
    let result = c
        .write(move |tx| store::set_logo_path(tx, client_id, &upload_path))
        .await;
    match result {
        Ok((_, saved)) => Ok(Json(json!({"success": true, "customization": saved}))),
        Err(e) => {
            let _ = c.app.files().delete(&stored.path).await;
            Err(e)
        }
    }
}

/// Serves a logo uploaded by the admin customization page (old `/uploads/portal_customization/...`).
pub async fn serve_portal_upload(c: Ctx, Path(filename): Path<String>) -> Result<Response> {
    let valid = !filename.is_empty()
        && !filename.contains(['/', '\\', ':', '\0'])
        && !filename.contains("..");
    if !valid {
        return Err(Error::not_found("The file was not found."));
    }
    c.app
        .files()
        .download(&format!("portal_customization/{filename}"), &filename)
        .await
}

pub async fn admin_surveys(c: Ctx) -> Result<Json<store::SurveyAdminReply>> {
    let _ = c.user()?;
    let reply = c.read(|r| store::admin_surveys(r)).await?;
    Ok(Json(reply))
}

// ---------------------------------------------------------------------------
// Old API v1 `/api/v1/portal/*` for client portal API tokens
// ---------------------------------------------------------------------------

fn bearer_token(headers: &HeaderMap) -> Option<String> {
    let bearer = headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|text| {
            let mut parts = text.split_whitespace();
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
    bearer.or_else(|| {
        headers
            .get("x-api-key")
            .and_then(|v| v.to_str().ok())
            .map(str::to_owned)
    })
}

struct TokenCall {
    client_id: i64,
}

async fn token_client(
    c: &Ctx,
    headers: &HeaderMap,
    query_client_id: Option<i64>,
    allowed_scopes: &[&str],
) -> Result<TokenCall> {
    let token = bearer_token(headers).ok_or_else(|| {
        Error::new(
            StatusCode::UNAUTHORIZED,
            "unauthorized",
            "Sign in to go on.",
        )
    })?;
    // The core already took the limit and counted the use when it knew the key as a client key.
    let take_limit = c.client_id().is_none();
    let key = twb_core::auth::check_portal_key(&c.app, &token, c.ip, take_limit)
        .await?
        .ok_or_else(|| {
            Error::new(
                StatusCode::UNAUTHORIZED,
                "invalid_token",
                "This API key is not valid.",
            )
        })?;
    if !allowed_scopes
        .iter()
        .any(|scope| auth::scope_allows(&key.scopes, scope))
    {
        return Err(Error::new(
            StatusCode::FORBIDDEN,
            "forbidden",
            "This API key lacks the scope for this door.",
        ));
    }
    if let Some(client_id) = key.client_id {
        let valid = c
            .read(move |r| auth::portal_client_of(r, auth::PortalWho::Client(client_id)))
            .await?;
        if valid.is_none() {
            return Err(Error::new(
                StatusCode::FORBIDDEN,
                "forbidden",
                "Portal token must be bound to a client, or pass client_id with admin scope",
            ));
        }
        return Ok(TokenCall { client_id });
    }
    // An admin token may name the client.
    let _ = key.office_user;
    let admin = auth::scope_allows(&key.scopes, "admin:all");
    match (admin, query_client_id) {
        (true, Some(id)) => Ok(TokenCall { client_id: id }),
        _ => Err(Error::new(
            StatusCode::FORBIDDEN,
            "forbidden",
            "Portal token must be bound to a client, or pass client_id with admin scope",
        )),
    }
}

#[derive(Debug, Deserialize)]
pub struct TokenQuery {
    client_id: Option<i64>,
    after_id: Option<i64>,
    billable: Option<String>,
}

pub async fn token_projects(
    c: Ctx,
    headers: HeaderMap,
    Query(q): Query<TokenQuery>,
) -> Result<Json<Value>> {
    let client_id = token_client(
        &c,
        &headers,
        q.client_id,
        &["portal:read", "portal:all", "read:projects", "admin:all"],
    )
    .await?
    .client_id;
    let projects = c
        .read(move |r| {
            let mut q = r.prepare(
                "SELECT id, name, status, description FROM projects WHERE client_id = ?1 ORDER BY name, id",
            )?;
            let rows = q.query_map([client_id], |x| {
                Ok(json!({
                    "id": x.get::<_, i64>(0)?,
                    "name": x.get::<_, String>(1)?,
                    "status": x.get::<_, String>(2)?,
                    "description": x.get::<_, Option<String>>(3)?,
                }))
            })?;
            let list: Vec<Value> = rows.collect::<twb_core::rusqlite::Result<_>>()?;
            Ok(list)
        })
        .await?;
    Ok(Json(json!({"projects": projects})))
}

pub async fn token_invoices(
    c: Ctx,
    headers: HeaderMap,
    Query(q): Query<TokenQuery>,
) -> Result<Json<Value>> {
    let client_id = token_client(
        &c,
        &headers,
        q.client_id,
        &["portal:read", "portal:all", "read:invoices", "admin:all"],
    )
    .await?
    .client_id;
    let invoices = c
        .read(move |r| {
            let today = r.today()?;
            let mut q = r.prepare(
                "SELECT id FROM invoices WHERE client_id = ?1 ORDER BY created_at DESC, id DESC LIMIT 100",
            )?;
            let ids: Vec<i64> = q
                .query_map([client_id], |x| x.get(0))?
                .collect::<twb_core::rusqlite::Result<_>>()?;
            let mut out = Vec::new();
            for id in ids {
                let inv = twb_bills::store::get(r, id)?;
                let view = store::portal_invoice(r, &inv, today)?;
                out.push(json!({
                    "id": view.id,
                    "invoice_number": view.invoice_number,
                    "display_number": view.display_number,
                    "status": view.status,
                    "total_amount": view.total_amount,
                    "currency_code": view.currency_code,
                    "due_date": view.due_date,
                    "issue_date": view.issue_date,
                    "payment_status": view.payment_status,
                    "outstanding_amount": view.outstanding_amount,
                    "overpaid_amount": view.overpaid_amount,
                    "amount_paid": view.amount_paid,
                }));
            }
            Ok(out)
        })
        .await?;
    Ok(Json(json!({"invoices": invoices})))
}

pub async fn token_invoice_get(
    c: Ctx,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Query(q): Query<TokenQuery>,
) -> Result<Json<Value>> {
    let client_id = token_client(
        &c,
        &headers,
        q.client_id,
        &["portal:read", "portal:all", "read:invoices", "admin:all"],
    )
    .await?
    .client_id;
    let detail = c
        .read(move |r| {
            let inv = twb_bills::store::find(r, id)?
                .ok_or_else(|| Error::not_found("Invoice not found"))?;
            if inv.client_id != client_id {
                return Err(Error::new(
                    StatusCode::FORBIDDEN,
                    "forbidden",
                    "Invoice does not belong to this client",
                ));
            }
            store::invoice_detail(r, client_id, id)
        })
        .await?;
    let items: Vec<Value> = detail
        .items
        .iter()
        .map(|i| {
            json!({
                "description": i.description,
                "quantity": i.quantity,
                "unit_price": i.unit_price,
                "tax2_applies": i.tax2_applies,
                "total_amount": i.total_amount,
            })
        })
        .collect();
    let tax_lines: Vec<Value> = detail
        .tax_lines
        .iter()
        .map(|line| {
            json!({
                "kind": line.kind,
                "rate": line.rate,
                "rate_text": line.rate_text,
                "compound": line.compound,
                "taxable": line.taxable,
                "amount": line.amount,
            })
        })
        .collect();
    Ok(Json(json!({
        "invoice": {
            "id": detail.id,
            "invoice_number": detail.invoice_number,
            "display_number": detail.display_number,
            "status": detail.status,
            "client_name": detail.client_name,
            "subtotal": detail.subtotal,
            "total_amount": detail.total_amount,
            "tax_rate": detail.tax_rate,
            "tax2_rate": detail.tax2_rate,
            "tax2_compound": detail.tax2_compound,
            "tax_amount": detail.tax_amount,
            "tax2_amount": detail.tax2_amount,
            "tax_lines": tax_lines,
            "currency_code": detail.currency_code,
            "due_date": detail.due_date,
            "notes": detail.notes,
            "terms": detail.terms,
            "items": items,
            "payment_status": detail.payment_status,
            "outstanding_amount": detail.outstanding_amount,
            "overpaid_amount": detail.overpaid_amount,
            "amount_paid": detail.amount_paid,
        }
    })))
}

pub async fn token_time_entries(
    c: Ctx,
    headers: HeaderMap,
    Query(q): Query<TokenQuery>,
) -> Result<Json<Value>> {
    let client_id = token_client(
        &c,
        &headers,
        q.client_id,
        &[
            "portal:read",
            "portal:all",
            "read:time_entries",
            "admin:all",
        ],
    )
    .await?
    .client_id;
    let billable = q
        .billable
        .as_deref()
        .map(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "1" | "true" | "yes"));
    let entries = c
        .read(move |r| store::api_entries(r, client_id, billable))
        .await?;
    let list: Vec<Value> = entries
        .iter()
        .map(|e| {
            json!({
                "id": e.id,
                "project_id": e.project_id,
                "duration_hours": e.duration_hours,
                "notes": e.notes,
                "billable": e.billable,
                "start_time": e.start_time,
                "end_time": e.end_time,
            })
        })
        .collect();
    Ok(Json(json!({"time_entries": list})))
}

pub async fn token_messages(
    c: Ctx,
    headers: HeaderMap,
    Query(q): Query<TokenQuery>,
) -> Result<Json<Value>> {
    let client_id = token_client(
        &c,
        &headers,
        q.client_id,
        &["portal:read", "portal:all", "admin:all"],
    )
    .await?
    .client_id;
    let after_id = q.after_id;
    let messages = c
        .read(move |r| store::messages_of_client(r, client_id, after_id))
        .await?;
    Ok(Json(json!({"messages": messages})))
}

#[derive(Debug, Deserialize)]
pub struct TokenMessageInput {
    #[serde(default)]
    pub client_id: Option<i64>,
    #[serde(default)]
    pub body: Option<String>,
    #[serde(default)]
    pub attachments: Option<Value>,
}

pub async fn token_message_send(
    c: Ctx,
    headers: HeaderMap,
    Json(input): Json<TokenMessageInput>,
) -> Result<(StatusCode, Json<Value>)> {
    let client_id = token_client(
        &c,
        &headers,
        input.client_id,
        &["portal:write", "portal:all", "admin:all"],
    )
    .await?
    .client_id;
    let body = input.body.unwrap_or_default();
    if body.trim().is_empty() {
        return Err(Error::field("body", "required"));
    }
    let attachments = input.attachments;
    let message = c
        .write(move |tx| {
            let info = store::client_info(tx, client_id)?;
            store::send_client_message(tx, client_id, &info.name, &body, attachments)
        })
        .await?;
    Ok((StatusCode::CREATED, Json(json!({"message": message}))))
}

pub async fn token_approve(
    c: Ctx,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Query(q): Query<TokenQuery>,
    Json(input): Json<ApproveInput>,
) -> Result<Json<Value>> {
    let client_id = token_client(
        &c,
        &headers,
        q.client_id,
        &["portal:write", "portal:all", "admin:all"],
    )
    .await?
    .client_id;
    let comment = input.comment.clone();
    let view = c
        .write(move |tx| {
            let contact = store::resolve_portal_contact(tx, client_id)?
                .ok_or_else(|| Error::invalid("No contact available to approve"))?;
            store::approve(tx, client_id, id, contact.id, comment).map_err(to_invalid_status)
        })
        .await?;
    Ok(Json(json!({
        "success": true,
        "approval_id": id,
        "status": "approved",
        "result": {
            "success": true,
            "message": "Time entry approved",
            "approval": view,
        },
    })))
}

pub async fn token_reject(
    c: Ctx,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Query(q): Query<TokenQuery>,
    Json(input): Json<RejectInput>,
) -> Result<Json<Value>> {
    let client_id = token_client(
        &c,
        &headers,
        q.client_id,
        &["portal:write", "portal:all", "admin:all"],
    )
    .await?
    .client_id;
    let reason = input
        .reason
        .as_deref()
        .map(str::trim)
        .filter(|r| !r.is_empty())
        .unwrap_or("Rejected via API")
        .to_owned();
    let view = c
        .write(move |tx| {
            let contact = store::resolve_portal_contact(tx, client_id)?
                .ok_or_else(|| Error::invalid("No contact available to reject"))?;
            store::reject(tx, client_id, id, contact.id, &reason).map_err(to_invalid_status)
        })
        .await?;
    Ok(Json(json!({
        "success": true,
        "approval_id": id,
        "status": "rejected",
        "result": {
            "success": true,
            "message": "Time entry rejected",
            "approval": view,
        },
    })))
}

fn to_invalid_status(error: Error) -> Error {
    if error.status == StatusCode::CONFLICT {
        Error::invalid(error.message)
    } else {
        error
    }
}

pub async fn token_documents(
    c: Ctx,
    headers: HeaderMap,
    Query(q): Query<TokenQuery>,
) -> Result<Json<Value>> {
    let client_id = token_client(
        &c,
        &headers,
        q.client_id,
        &["portal:read", "portal:all", "admin:all"],
    )
    .await?
    .client_id;
    let docs = c
        .read(move |r| store::documents_of_client(r, client_id))
        .await?;
    let list: Vec<Value> = docs
        .iter()
        .map(|d| {
            let mut out = json!({
                "id": d.id,
                "type": d.kind,
                "filename": d.original_filename,
                "mime_type": d.mime_type,
                "created_at": d.uploaded_at,
            });
            if let Some(pid) = d.project_id {
                out["project_id"] = json!(pid);
            }
            out
        })
        .collect();
    Ok(Json(json!({"documents": list})))
}
