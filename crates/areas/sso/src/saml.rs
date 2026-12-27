//! SAML 2.0 service provider routes (`app/routes/auth_saml.py`), on top of the `twb-saml` crate.

use std::collections::HashMap;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde_json::{Value, json};
use twb_core::axum::body::{Body, Bytes};
use twb_core::axum::http::StatusCode;
use twb_core::axum::response::Response;
use twb_core::{App, Ctx, Error, Json, Query, Result, auth};
use twb_saml::{Delivery, LoginOptions, RequestBinding, Settings as SamlSettings};

use crate::auth_method;
use crate::oidc::{configured_base, safe_next};
use crate::settings;
use crate::store;

#[derive(Debug, Clone)]
pub struct SamlConfig {
    pub enabled: bool,
    pub sp_entity_id: String,
    pub sp_acs_url: String,
    pub sp_x509_cert: String,
    pub sp_private_key: String,
    pub idp_entity_id: String,
    pub idp_sso_url: String,
    pub idp_x509_cert: String,
    pub idp_metadata_url: String,
    pub want_assertions_signed: bool,
    pub clock_skew_seconds: i64,
    pub admin_group: String,
    pub admin_emails: String,
    pub auth_method: String,
}

impl SamlConfig {
    pub fn from_reader(r: &twb_core::Reader) -> Result<Self> {
        Ok(Self {
            enabled: r.setting(settings::SAML_ENABLED)?,
            sp_entity_id: r.setting(settings::SAML_SP_ENTITY_ID)?,
            sp_acs_url: r.setting(settings::SAML_SP_ACS_URL)?,
            sp_x509_cert: r.setting(settings::SAML_SP_X509_CERT)?,
            sp_private_key: r.secret_setting(settings::SAML_SP_PRIVATE_KEY)?,
            idp_entity_id: r.setting(settings::SAML_IDP_ENTITY_ID)?,
            idp_sso_url: r.setting(settings::SAML_IDP_SSO_URL)?,
            idp_x509_cert: r.setting(settings::SAML_IDP_X509_CERT)?,
            idp_metadata_url: r.setting(settings::SAML_IDP_METADATA_URL)?,
            want_assertions_signed: r.setting(settings::SAML_WANT_ASSERTIONS_SIGNED)?,
            clock_skew_seconds: r.setting(settings::SAML_CLOCK_SKEW_SECONDS)?,
            admin_group: r.setting(settings::SAML_ADMIN_GROUP)?,
            admin_emails: r.setting(settings::SAML_ADMIN_EMAILS)?,
            auth_method: r.setting(settings::AUTH_METHOD)?,
        })
    }

    pub fn is_enabled(&self) -> bool {
        self.enabled || auth_method::auth_includes_saml(Some(&self.auth_method))
    }

    pub fn admin_groups(&self) -> Vec<String> {
        if self.admin_group.trim().is_empty() {
            Vec::new()
        } else {
            vec![self.admin_group.trim().to_owned()]
        }
    }

    /// The settings the SAML crate takes, with the same defaults as the old `_saml_settings`.
    pub fn saml_settings(&self, base_url: &str, _now: SystemTime) -> SamlSettings {
        let nonempty = |text: &str| {
            let trimmed = text.trim();
            (!trimmed.is_empty()).then(|| trimmed.to_owned())
        };
        SamlSettings {
            enabled: self.is_enabled(),
            base_url: base_url.trim().trim_end_matches('/').to_owned(),
            sp_entity_id: nonempty(&self.sp_entity_id),
            sp_acs_url: nonempty(&self.sp_acs_url),
            sp_slo_url: None,
            sp_x509_cert: nonempty(&self.sp_x509_cert),
            sp_private_key: nonempty(&self.sp_private_key),
            idp_entity_id: self.idp_entity_id.trim().to_owned(),
            idp_sso_url: self.idp_sso_url.trim().to_owned(),
            idp_slo_url: None,
            idp_x509_certs: nonempty(&self.idp_x509_cert).into_iter().collect(),
            want_assertions_signed: self.want_assertions_signed,
            sign_authn_requests: false,
            clock_skew_seconds: self.clock_skew_seconds.max(0) as u64,
            allow_idp_initiated: true,
        }
    }
}

pub fn system_time(app: &App) -> SystemTime {
    UNIX_EPOCH + Duration::from_secs(app.now().unix().max(0) as u64)
}

fn redirect_found(location: &str) -> Result<Response> {
    Response::builder()
        .status(StatusCode::FOUND)
        .header("location", location)
        .body(Body::empty())
        .map_err(Error::internal)
}

fn sign_in_error(code: &str) -> Result<Response> {
    redirect_found(&format!("/sign-in?error={code}"))
}

fn html_escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}

fn post_form_response(action: &str, fields: &[(String, String)]) -> Result<Response> {
    let mut inputs = String::new();
    for (name, value) in fields {
        inputs.push_str(&format!(
            "<input type=\"hidden\" name=\"{}\" value=\"{}\">",
            html_escape(name),
            html_escape(value)
        ));
    }
    let html = format!(
        "<!doctype html><html><body onload=\"document.forms[0].submit()\"><form method=\"post\" action=\"{}\">{inputs}<noscript><button type=\"submit\">Continue</button></noscript></form></body></html>",
        html_escape(action)
    );
    Response::builder()
        .status(StatusCode::OK)
        .header("content-type", "text/html; charset=utf-8")
        .body(Body::from(html))
        .map_err(Error::internal)
}

async fn read_base(c: &Ctx) -> Result<String> {
    let app_base: String = c.read(|r| r.setting("app_base_url")).await?;
    Ok(configured_base(&app_base))
}

pub async fn login(c: Ctx, Query(query): Query<HashMap<String, String>>) -> Result<Response> {
    let cfg: SamlConfig = c.read(SamlConfig::from_reader).await?;
    if !cfg.is_enabled() {
        return sign_in_error("saml_not_enabled");
    }
    if cfg.idp_sso_url.trim().is_empty() {
        return sign_in_error("saml_not_configured");
    }
    let base = read_base(&c).await?;
    if base.is_empty() {
        return sign_in_error("saml_not_configured");
    }
    let now = system_time(&c.app);
    let state = auth::random_token();
    let next_url = safe_next(query.get("next").map(String::as_str));
    let saml_settings = cfg.saml_settings(&base, now);
    let options = LoginOptions {
        binding: RequestBinding::Redirect,
        sign: false,
        relay_state: Some(state.clone()),
    };
    let started = match twb_saml::start_login(&saml_settings, &options, now) {
        Ok(started) => started,
        Err(_) => return sign_in_error("saml_not_configured"),
    };
    let snapshot = match serde_json::to_string(&started.snapshot()) {
        Ok(text) => text,
        Err(_) => return sign_in_error("saml_not_configured"),
    };
    let state_copy = state.clone();
    let next_copy = next_url.clone();
    c.write(move |tx| {
        store::save_login_state(
            tx,
            "saml",
            &state_copy,
            None,
            None,
            None,
            next_copy.as_deref(),
            Some(&snapshot),
        )
    })
    .await?;
    let clear_cookie = auth::session_cookie("", false, c.https);
    match started.delivery {
        Delivery::Redirect { url } => Response::builder()
            .status(StatusCode::FOUND)
            .header("location", url)
            .header("set-cookie", clear_cookie)
            .body(Body::empty())
            .map_err(Error::internal),
        Delivery::Post { action, fields } => post_form_response(&action, &fields),
    }
}

enum AcsOutcome {
    SignedIn { token: String },
    Failed(&'static str),
}

pub async fn acs(c: Ctx, bytes: Bytes) -> Result<Response> {
    let cfg: SamlConfig = c.read(SamlConfig::from_reader).await?;
    if !cfg.is_enabled() {
        return sign_in_error("saml_not_enabled");
    }
    let base = read_base(&c).await?;
    if base.is_empty() {
        return sign_in_error("saml_not_configured");
    }
    let pairs: Vec<(String, String)> = url::form_urlencoded::parse(&bytes)
        .map(|(key, value)| (key.into_owned(), value.into_owned()))
        .collect();
    let relay_state = pairs
        .iter()
        .find(|(key, _)| key.eq_ignore_ascii_case("RelayState"))
        .map(|(_, value)| value.trim().to_owned())
        .filter(|value| !value.is_empty());
    let mut next_url = "/".to_owned();
    let pending = if let Some(state) = relay_state {
        let taken = c
            .write({
                let state = state.clone();
                move |tx| store::take_login_state(tx, "saml", &state)
            })
            .await?;
        let Some(taken) = taken else {
            return sign_in_error("saml_failed");
        };
        if let Some(next) = taken
            .next_url
            .as_deref()
            .and_then(|value| safe_next(Some(value)))
        {
            next_url = next;
        }
        taken
            .pending_json
            .as_deref()
            .and_then(store::parse_pending_saml)
    } else {
        None
    };
    let now = system_time(&c.app);
    let saml_settings = cfg.saml_settings(&base, now);
    let admin_emails = store::parse_admin_emails(&cfg.admin_emails);
    let admin_groups = cfg.admin_groups();
    let outcome = c
        .write(move |tx| {
            let result = {
                let mut replay = store::TxOneUse::new(tx);
                twb_saml::check_response(&saml_settings, pending.as_ref(), &pairs, &mut replay, now)
            };
            let result = match result {
                Ok(result) => result,
                Err(error) => {
                    tracing::warn!("SAML response refused: {error}");
                    return Ok(AcsOutcome::Failed("saml_failed"));
                }
            };
            let claims = result.claims();
            let issuer = if result.issuer.trim().is_empty() {
                if cfg.idp_entity_id.trim().is_empty() {
                    "saml".to_owned()
                } else {
                    cfg.idp_entity_id.trim().to_owned()
                }
            } else {
                result.issuer.clone()
            };
            let provision = store::provision_external_user(
                tx,
                &store::Provision {
                    provider: "saml".into(),
                    subject: claims.subject,
                    issuer,
                    email: claims.email,
                    full_name: claims.full_name,
                    groups: claims.groups,
                    admin_emails,
                    admin_groups,
                    username: None,
                },
            )?;
            let Some(user_id) = provision.user_id else {
                return Ok(AcsOutcome::Failed(provision.error.unwrap_or("saml_failed")));
            };
            if !twb_users::external::is_user_active(tx, user_id)? {
                return Ok(AcsOutcome::Failed("inactive"));
            }
            let token = auth::create_session(tx, user_id, true)?;
            let username = twb_users::external::username_of(tx, user_id)?;
            tx.log(twb_core::Change::new("login", "user", user_id, username))?;
            Ok(AcsOutcome::SignedIn { token })
        })
        .await?;
    match outcome {
        AcsOutcome::SignedIn { token } => {
            let cookie = auth::session_cookie(&token, true, c.https);
            Response::builder()
                .status(StatusCode::FOUND)
                .header("location", next_url)
                .header("set-cookie", cookie)
                .body(Body::empty())
                .map_err(Error::internal)
        }
        AcsOutcome::Failed(code) => sign_in_error(code),
    }
}

pub async fn metadata(c: Ctx) -> Result<Response> {
    let cfg: SamlConfig = c.read(SamlConfig::from_reader).await?;
    if !cfg.is_enabled() {
        return Err(Error::not_found("SAML not enabled"));
    }
    let base = read_base(&c).await?;
    if base.is_empty() {
        return Err(Error::new(
            StatusCode::BAD_REQUEST,
            "base_url_missing",
            "Set the office web address in Office settings before using SAML.",
        ));
    }
    let now = system_time(&c.app);
    let settings = cfg.saml_settings(&base, now);
    match twb_saml::sp_metadata(&settings, now) {
        Ok(xml) => Ok(Response::builder()
            .status(StatusCode::OK)
            .header("content-type", "application/xml")
            .body(Body::from(xml))
            .map_err(Error::internal)?),
        Err(error) => Err(Error::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            "saml_metadata",
            format!("SAML metadata cannot be made: {error}"),
        )),
    }
}

/// The summary for the SAML admin screen.
pub async fn summary(c: Ctx) -> Result<Json<Value>> {
    let cfg: SamlConfig = c.read(SamlConfig::from_reader).await?;
    let base = read_base(&c).await?;
    let app_base_url_set = !base.is_empty();
    let url = |path: &str| {
        if base.is_empty() {
            String::new()
        } else {
            format!("{base}{path}")
        }
    };
    let sp_entity = if cfg.sp_entity_id.trim().is_empty() {
        url("/auth/saml/metadata")
    } else {
        cfg.sp_entity_id.trim().to_owned()
    };
    let acs_url = if cfg.sp_acs_url.trim().is_empty() {
        url("/auth/saml/acs")
    } else {
        cfg.sp_acs_url.trim().to_owned()
    };
    Ok(Json(json!({
        "app_base_url_set": app_base_url_set,
        "enabled": cfg.is_enabled(),
        "sp_entity_id": sp_entity,
        "sp_acs_url": acs_url,
        "metadata_url": url("/auth/saml/metadata"),
        "idp_entity_id": cfg.idp_entity_id,
        "idp_sso_url": cfg.idp_sso_url,
        "idp_metadata_url": cfg.idp_metadata_url,
        "idp_cert_set": !cfg.idp_x509_cert.trim().is_empty(),
        "sp_cert_set": !cfg.sp_x509_cert.trim().is_empty(),
        "sp_key_set": !cfg.sp_private_key.trim().is_empty(),
        "want_assertions_signed": cfg.want_assertions_signed,
        "clock_skew_seconds": cfg.clock_skew_seconds,
    })))
}
