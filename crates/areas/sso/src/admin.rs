//! Admin doors of the sso area: LDAP configuration and wizard, the LDAP sign-in fallback door,
//! and the overview of the single sign-on pages.

use serde::Deserialize;
use serde_json::{Value, json};
use twb_core::axum::http::{HeaderValue, StatusCode, header};
use twb_core::axum::response::{IntoResponse, Response};
use twb_core::{Ctx, Error, Json, Result, User, auth};

use crate::auth_method;
use crate::ldap::{self, LdapConfig};
use crate::oidc::{self, OidcConfig};
use crate::saml::SamlConfig;
use crate::settings;

fn json_response(status: StatusCode, value: Value) -> Response {
    (status, Json(value)).into_response()
}

fn body_str(data: &Value, key: &str) -> String {
    match data.get(key) {
        Some(Value::String(text)) => text.trim().to_owned(),
        Some(Value::Bool(flag)) => flag.to_string(),
        Some(Value::Number(number)) => number.to_string(),
        _ => String::new(),
    }
}

/// GET /api/v1/sso/overview: the state of every sign-in feature for the admin start page.
pub async fn overview(c: Ctx, headers: twb_core::axum::http::HeaderMap) -> Result<Json<Value>> {
    let (
        auth_method_value,
        oidc_cfg,
        ldap_cfg,
        saml_cfg,
        scim_enabled,
        scim_token_set,
        app_base,
        app_count,
    ) = c
        .read(|r| {
            Ok((
                r.setting::<String>(settings::AUTH_METHOD)?,
                OidcConfig::from_reader(r)?,
                LdapConfig::from_reader(r)?,
                SamlConfig::from_reader(r)?,
                r.setting::<bool>(settings::SCIM_ENABLED)?,
                !r.secret_setting(settings::SCIM_BEARER_TOKEN)?
                    .trim()
                    .is_empty(),
                r.setting::<String>("app_base_url")?,
                r.query_row("SELECT count(*) FROM oauth_applications", [], |x| {
                    x.get::<_, i64>(0)
                })?,
            ))
        })
        .await?;
    let base = oidc::request_base(&c, &headers, app_base.trim().trim_end_matches('/'));
    Ok(Json(json!({
        "auth_method": auth_method_value,
        "includes_local": auth_method::auth_includes_local(Some(&auth_method_value)),
        "includes_oidc": auth_method::auth_includes_oidc(Some(&auth_method_value)),
        "includes_ldap": auth_method::auth_includes_ldap(Some(&auth_method_value)),
        "includes_saml": auth_method::auth_includes_saml(Some(&auth_method_value)),
        "oidc": {
            "configured": oidc_cfg.configured(),
            "issuer": oidc_cfg.issuer,
            "client_secret_set": !oidc_cfg.client_secret.trim().is_empty(),
            "redirect_uri": oidc::effective_redirect_uri(&base, &oidc_cfg.redirect_uri),
        },
        "ldap": {
            "configured": !ldap_cfg.host.trim().is_empty() && !ldap_cfg.bind_dn.trim().is_empty(),
            "host": ldap_cfg.host,
            "port": ldap_cfg.port,
            "bind_password_set": !ldap_cfg.bind_password.trim().is_empty(),
        },
        "saml": {
            "enabled": saml_cfg.is_enabled(),
            "idp_configured": !saml_cfg.idp_entity_id.trim().is_empty() && !saml_cfg.idp_sso_url.trim().is_empty(),
            "metadata_url": format!("{base}/auth/saml/metadata"),
            "acs_url": format!("{base}/auth/saml/acs"),
        },
        "scim": {
            "enabled": scim_enabled,
            "token_set": scim_token_set,
            "users_url": format!("{base}/scim/v2/Users"),
        },
        "oauth_application_count": app_count,
    })))
}

/// GET /api/v1/sso/ldap: the old `_ldap_admin_display` summary.
pub async fn ldap_summary(c: Ctx) -> Result<Json<Value>> {
    let display = c.read(ldap::admin_display).await?;
    Ok(Json(json!({"ldap_settings": display})))
}

/// GET /api/v1/sso/ldap/wizard: the current configuration for the wizard form.
pub async fn ldap_wizard_get(c: Ctx) -> Result<Json<Value>> {
    let (auth_method_value, cfg) = c
        .read(|r| {
            Ok((
                r.setting::<String>(settings::AUTH_METHOD)?,
                LdapConfig::from_reader(r)?,
            ))
        })
        .await?;
    Ok(Json(json!({
        "auth_method": auth_method_value,
        "ldap_host": cfg.host,
        "ldap_port": cfg.port,
        "ldap_use_ssl": cfg.use_ssl,
        "ldap_use_tls": cfg.use_tls,
        "ldap_bind_dn": cfg.bind_dn,
        "bind_password_set": !cfg.bind_password.trim().is_empty(),
        "ldap_base_dn": cfg.base_dn,
        "ldap_user_dn": cfg.user_dn,
        "ldap_user_object_class": cfg.user_object_class,
        "ldap_user_login_attr": cfg.user_login_attr,
        "ldap_user_email_attr": cfg.user_email_attr,
        "ldap_user_fname_attr": cfg.user_fname_attr,
        "ldap_user_lname_attr": cfg.user_lname_attr,
        "ldap_group_dn": cfg.group_dn,
        "ldap_group_object_class": cfg.group_object_class,
        "ldap_admin_group": cfg.admin_group,
        "ldap_required_group": cfg.required_group,
        "ldap_tls_ca_cert_file": cfg.tls_ca_cert_file,
        "ldap_timeout": cfg.timeout,
    })))
}

fn test_result_json(result: &ldap::TestResult) -> Value {
    json!({
        "success": result.success,
        "message": if result.message.trim().is_empty() {
            "LDAP connection failed".to_owned()
        } else {
            result.message.clone()
        },
        "user_count": result.user_count,
    })
}

/// POST /api/v1/sso/ldap/test: test the stored LDAP configuration.
pub async fn ldap_test(c: Ctx) -> Result<Json<Value>> {
    let cfg: LdapConfig = c.read(LdapConfig::from_reader).await?;
    let result = ldap::test_connection(&cfg).await;
    Ok(Json(test_result_json(&result)))
}

/// POST /api/v1/sso/ldap/wizard/test-connection: test the values typed in the wizard.
pub async fn ldap_wizard_test(c: Ctx, Json(data): Json<Value>) -> Result<Json<Value>> {
    let mut cfg = ldap::wizard_cfg_from_json(&data);
    cfg.allow_private = c.read(|r| r.setting("allow_private_addresses")).await?;
    let result = ldap::test_connection(&cfg).await;
    Ok(Json(test_result_json(&result)))
}

/// POST /api/v1/sso/ldap/wizard/validate-config.
pub async fn ldap_wizard_validate(Json(data): Json<Value>) -> Result<Json<Value>> {
    let mut errors: Vec<Value> = Vec::new();
    if body_str(&data, "LDAP_HOST").is_empty() {
        errors.push(json!({"field": "LDAP_HOST", "message": "LDAP host is required"}));
    }
    if body_str(&data, "LDAP_BIND_DN").is_empty() {
        errors.push(json!({"field": "LDAP_BIND_DN", "message": "Bind DN is required"}));
    }
    let password_empty = match data.get("LDAP_BIND_PASSWORD") {
        None | Some(Value::Null) => true,
        Some(Value::String(text)) => text.trim().is_empty(),
        Some(_) => false,
    };
    if password_empty {
        errors.push(json!({"field": "LDAP_BIND_PASSWORD", "message": "Bind password is required"}));
    }
    if body_str(&data, "LDAP_BASE_DN").is_empty() {
        errors.push(json!({"field": "LDAP_BASE_DN", "message": "Base DN is required"}));
    }
    if body_str(&data, "LDAP_USER_LOGIN_ATTR").is_empty() {
        errors.push(
            json!({"field": "LDAP_USER_LOGIN_ATTR", "message": "Login attribute is required"}),
        );
    }
    let method = auth_method::normalize(Some(&body_str(&data, "AUTH_METHOD")));
    if !auth_method::auth_includes_ldap(Some(method)) {
        errors.push(json!({
            "field": "AUTH_METHOD",
            "message": "Authentication method must be 'ldap' or 'all'",
        }));
    }
    if let Some(port) = data
        .get("LDAP_PORT")
        .filter(|v| !v.is_null() && !body_str(&data, "LDAP_PORT").is_empty())
    {
        let parsed = match port {
            Value::Number(number) => number.as_i64(),
            Value::String(text) => text.trim().parse::<i64>().ok(),
            _ => None,
        };
        match parsed {
            Some(value) if (1..=65_535).contains(&value) => {}
            Some(_) => errors
                .push(json!({"field": "LDAP_PORT", "message": "Port must be between 1 and 65535"})),
            None => errors.push(json!({"field": "LDAP_PORT", "message": "Port must be a number"})),
        }
    }
    if let Some(timeout) = data
        .get("LDAP_TIMEOUT")
        .filter(|v| !v.is_null() && !body_str(&data, "LDAP_TIMEOUT").is_empty())
    {
        let parsed = match timeout {
            Value::Number(number) => number.as_i64(),
            Value::String(text) => text.trim().parse::<i64>().ok(),
            _ => None,
        };
        match parsed {
            Some(value) if (1..=120).contains(&value) => {}
            Some(_) => errors.push(json!({"field": "LDAP_TIMEOUT", "message": "Timeout must be between 1 and 120 seconds"})),
            None => errors.push(json!({"field": "LDAP_TIMEOUT", "message": "Timeout must be a number"})),
        }
    }
    Ok(Json(json!({"valid": errors.is_empty(), "errors": errors})))
}

/// POST /api/v1/sso/ldap/wizard/generate-config.
pub async fn ldap_wizard_generate(Json(data): Json<Value>) -> Result<Response> {
    let method = {
        let raw = body_str(&data, "AUTH_METHOD");
        auth_method::normalize(Some(if raw.is_empty() { "ldap" } else { &raw }))
    };
    if !auth_method::auth_includes_ldap(Some(method)) {
        return Ok(json_response(
            StatusCode::BAD_REQUEST,
            json!({"success": false, "error": "AUTH_METHOD must be 'ldap' or 'all'"}),
        ));
    }
    let cfg = ldap::wizard_cfg_from_json(&data);
    let raw_host = body_str(&data, "LDAP_HOST");
    let raw_bind_dn = body_str(&data, "LDAP_BIND_DN");
    let raw_bind_password = data
        .get("LDAP_BIND_PASSWORD")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_owned();
    let raw_base_dn = body_str(&data, "LDAP_BASE_DN");
    let env_vars: Vec<(&str, String)> = vec![
        ("AUTH_METHOD", method.to_owned()),
        ("LDAP_HOST", raw_host),
        ("LDAP_PORT", cfg.port.to_string()),
        (
            "LDAP_USE_SSL",
            if cfg.use_ssl { "true" } else { "false" }.to_owned(),
        ),
        (
            "LDAP_USE_TLS",
            if cfg.use_tls { "true" } else { "false" }.to_owned(),
        ),
        ("LDAP_BIND_DN", raw_bind_dn),
        ("LDAP_BIND_PASSWORD", raw_bind_password),
        ("LDAP_BASE_DN", raw_base_dn),
        ("LDAP_USER_DN", cfg.user_dn.clone()),
        ("LDAP_USER_OBJECT_CLASS", cfg.user_object_class.clone()),
        ("LDAP_USER_LOGIN_ATTR", cfg.user_login_attr.clone()),
        ("LDAP_USER_EMAIL_ATTR", cfg.user_email_attr.clone()),
        ("LDAP_USER_FNAME_ATTR", cfg.user_fname_attr.clone()),
        ("LDAP_USER_LNAME_ATTR", cfg.user_lname_attr.clone()),
        ("LDAP_GROUP_DN", cfg.group_dn.clone()),
        ("LDAP_GROUP_OBJECT_CLASS", cfg.group_object_class.clone()),
        ("LDAP_ADMIN_GROUP", cfg.admin_group.clone()),
        ("LDAP_REQUIRED_GROUP", cfg.required_group.clone()),
        ("LDAP_TLS_CA_CERT_FILE", cfg.tls_ca_cert_file.clone()),
        ("LDAP_TIMEOUT", cfg.timeout.to_string()),
    ];
    for required in [
        "LDAP_HOST",
        "LDAP_BIND_DN",
        "LDAP_BIND_PASSWORD",
        "LDAP_BASE_DN",
    ] {
        let value = env_vars
            .iter()
            .find(|(key, _)| *key == required)
            .map(|(_, value)| value.trim().to_owned())
            .unwrap_or_default();
        if value.is_empty() {
            return Ok(json_response(
                StatusCode::BAD_REQUEST,
                json!({"success": false, "error": format!("{required} is required")}),
            ));
        }
    }
    let optional_skip = [
        "LDAP_ADMIN_GROUP",
        "LDAP_REQUIRED_GROUP",
        "LDAP_TLS_CA_CERT_FILE",
        "LDAP_USER_DN",
    ];
    let mut env_lines = Vec::new();
    let mut compose_lines = vec!["      # LDAP configuration".to_owned()];
    for (key, value) in &env_vars {
        if value.trim().is_empty() && optional_skip.contains(key) {
            continue;
        }
        let escaped = ldap::wizard_escape_env_value(value);
        env_lines.push(format!("{key}={escaped}"));
        compose_lines.push(format!("      - {key}={escaped}"));
    }
    Ok(json_response(
        StatusCode::OK,
        json!({
            "success": true,
            "env_content": env_lines.join("\n"),
            "docker_compose_content": compose_lines.join("\n"),
        }),
    ))
}

// ---------------------------------------------------------------- LDAP sign-in door

#[derive(Deserialize)]
pub struct LdapLoginInput {
    username: String,
    password: String,
    #[serde(default)]
    remember: bool,
    #[serde(default)]
    code: Option<String>,
    #[serde(default)]
    token: bool,
}

/// POST /api/v1/auth/ldap: sign-in with an LDAP name and password.
///
/// The core sign-in door is in `core`; this area owns LDAP, so it gives the same session cookie
/// here. The sign-in screen can post here when the method includes LDAP.
enum LdapSignIn {
    Wrong,
    NeedSecondStep,
    WrongCode,
    SignedIn {
        id: i64,
        username: String,
        remember: bool,
    },
}

pub async fn ldap_login(c: Ctx, Json(input): Json<LdapLoginInput>) -> Result<Response> {
    let wrong = || {
        Error::new(
            StatusCode::UNAUTHORIZED,
            "wrong_login",
            "Wrong user name or password.",
        )
    };
    let auth_method_value: String = c.read(|r| r.setting(settings::AUTH_METHOD)).await?;
    if !auth_method::ldap_enabled_from_auth_method(Some(&auth_method_value)) {
        return Err(wrong());
    }
    let username = input
        .username
        .trim()
        .to_lowercase()
        .chars()
        .take(100)
        .collect::<String>();
    let password = input.password;
    let remember = input.remember;
    if username.is_empty() || password.is_empty() {
        return Err(wrong());
    }
    let ip = c.ip;
    let (attempt, delay) = c
        .write({
            let name = username.clone();
            move |tx| {
                auth::check_attempts(tx, ip, &name)?;
                auth::record_failure(tx, ip, &name)?;
                let attempt = tx.last_insert_rowid();
                Ok((attempt, auth::name_delay(tx, &name)?))
            }
        })
        .await?;
    tokio::time::sleep(delay).await;
    let cfg: LdapConfig = c.read(LdapConfig::from_reader).await?;
    let Some(ldap_auth) = ldap::authenticate(&cfg, &username, &password).await else {
        return Err(wrong());
    };
    let code = input
        .code
        .as_deref()
        .map(str::trim)
        .filter(|c| !c.is_empty())
        .map(str::to_owned);
    let outcome = c
        .write({
            let name = username.clone();
            move |tx| {
                let Some(id) = ldap::sync_user(tx, &ldap_auth)? else {
                    return Ok(LdapSignIn::Wrong);
                };
                let (active, two_factor) = twb_users::external::login_state(tx, id)?;
                if !active {
                    return Ok(LdapSignIn::Wrong);
                }
                if two_factor {
                    let Some(code) = code.clone() else {
                        return Ok(LdapSignIn::NeedSecondStep);
                    };
                    if !twb_users::store::check_second_step(tx, id, &code)? {
                        return Ok(LdapSignIn::WrongCode);
                    }
                }
                tx.execute("DELETE FROM core_login_attempts WHERE id = ?1", [attempt])?;
                Ok(LdapSignIn::SignedIn {
                    id,
                    username: name,
                    remember,
                })
            }
        })
        .await?;
    let (user_id, username, remember) = match outcome {
        LdapSignIn::Wrong => return Err(wrong()),
        LdapSignIn::NeedSecondStep => {
            return Ok(Json(json!({"second_step": true})).into_response());
        }
        LdapSignIn::WrongCode => {
            return Err(Error::new(
                StatusCode::UNAUTHORIZED,
                "wrong_code",
                "This code is not right.",
            )
            .and_field("code", "This code is not right."));
        }
        LdapSignIn::SignedIn {
            id,
            username,
            remember,
        } => (id, username, remember),
    };
    c.app.recheck_live();
    let wanted_token = input.token;
    let (user, token, api_token) = c
        .write(move |tx| {
            let user = User::load(tx, user_id)?.ok_or_else(wrong)?;
            tx.log(twb_core::Change::new("login", "user", user_id, &username))?;
            let token = auth::create_session(tx, user_id, remember)?;
            let api_token = if wanted_token {
                Some(twb_users::store::mint_app_token(tx, &user)?)
            } else {
                None
            };
            Ok((user, token, api_token))
        })
        .await?;
    let cookie = auth::session_cookie(&token, remember, c.https);
    let mut body = json!({
        "ok": true,
        "user": {
            "id": user.id,
            "username": user.username,
            "name": user.display_name(),
            "full_name": user.full_name,
            "email": user.email,
            "role": user.role,
            "roles": user.roles,
            "is_admin": user.is_admin,
        },
    });
    if let Some(text) = api_token
        && let Some(object) = body.as_object_mut()
    {
        object.insert("token".to_owned(), Value::String(text));
    }
    let mut response = Json(body).into_response();
    response.headers_mut().insert(
        header::SET_COOKIE,
        HeaderValue::from_str(&cookie).map_err(Error::internal)?,
    );
    Ok(response)
}

/// GET /api/v1/auth/providers: which ways of signing in are turned on (for the sign-in screen).
pub async fn auth_providers(c: Ctx) -> Result<Json<Value>> {
    let (method, oidc_cfg, saml_cfg) = c
        .read(|r| {
            Ok((
                r.setting::<String>(settings::AUTH_METHOD)?,
                OidcConfig::from_reader(r)?,
                SamlConfig::from_reader(r)?,
            ))
        })
        .await?;
    Ok(Json(json!({
        "auth_method": auth_method::normalize(Some(&method)),
        "includes_local": auth_method::auth_includes_local(Some(&method)),
        "includes_ldap": auth_method::auth_includes_ldap(Some(&method)),
        "includes_oidc": auth_method::auth_includes_oidc(Some(&method)),
        "includes_saml": auth_method::auth_includes_saml(Some(&method)) || saml_cfg.enabled,
        "requires_password_form": auth_method::requires_password_form(Some(&method)),
        "allows_passwordless_login": auth_method::allows_passwordless_login(Some(&method)),
        "forgot_password_available": auth_method::forgot_password_available(Some(&method)),
        "oidc_configured": oidc_cfg.configured(),
        "ldap_enabled": auth_method::ldap_enabled_from_auth_method(Some(&method)),
        "saml_enabled": saml_cfg.is_enabled(),
    })))
}

/// The hook of `POST /api/v1/auth/login`: LDAP checks the name and password when `auth_method`
/// includes LDAP. When a sign-in service is lost, the last active administrator may still sign in
/// with a local password (the base checks it).
pub fn login_check(
    app: twb_core::App,
    username: String,
    password: String,
    local_user_id: Option<i64>,
    local_ok: bool,
) -> twb_core::registry::LoginCheckFuture {
    Box::pin(async move {
        let method: String = app.read(|r| r.setting(settings::AUTH_METHOD)).await?;
        let m = auth_method::normalize(Some(&method));
        let ldap_method = auth_method::auth_includes_ldap(Some(&method));
        let last_admin = |id: i64| {
            let app = app.clone();
            async move {
                app.read(move |r| {
                    twb_users::external::would_lock_out_last_admin(r, id, false, false)
                })
                .await
            }
        };
        if !ldap_method {
            // SSO-only: local passwords are refused, except for the last active administrator.
            if (m == "oidc" || m == "saml") && local_ok {
                if let Some(id) = local_user_id
                    && last_admin(id).await?
                {
                    return Ok(twb_core::LoginCheck::NotHandled);
                }
                return Ok(twb_core::LoginCheck::Refused);
            }
            return Ok(twb_core::LoginCheck::NotHandled);
        }
        // "all" includes local passwords: when one matched, the base signs the person in.
        if m == "all" && local_ok {
            return Ok(twb_core::LoginCheck::NotHandled);
        }
        // "ldap" only: the last administrator keeps a way in with the local password.
        if m == "ldap"
            && local_ok
            && let Some(id) = local_user_id
            && last_admin(id).await?
        {
            return Ok(twb_core::LoginCheck::NotHandled);
        }
        let cfg = app.read(LdapConfig::from_reader).await?;
        let Some(ldap_auth) = ldap::authenticate(&cfg, &username, &password).await else {
            return Ok(if m == "ldap" {
                twb_core::LoginCheck::Refused
            } else {
                twb_core::LoginCheck::NotHandled
            });
        };
        let id = app.write(move |tx| ldap::sync_user(tx, &ldap_auth)).await?;
        match id {
            Some(id) => Ok(twb_core::LoginCheck::Verified(id)),
            None => Ok(twb_core::LoginCheck::Refused),
        }
    })
}
