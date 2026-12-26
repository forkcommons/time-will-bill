//! Single logout: SP-initiated request and response check, and IdP-initiated
//! request check and response.

use std::time::{Duration, SystemTime};

use saml_rs::constants::name_id_format;
use saml_rs::{
    Inbound, LogoutRequest, LogoutSubject, NameId, NameIdFormat, PendingLogoutRequest,
    PendingLogoutRequestSnapshot, Received, RelayState, ReplayPolicy, SamlValidationContext,
    SessionIndex, Status,
};

use crate::error::Error;
use crate::login::{delivery_of, Delivery, RequestBinding};
use crate::settings::Settings;
use crate::store::{OneUseStore, StoreAdapter};
use crate::{build_context, Context};

/// Fallback maximum age for an inbound LogoutRequest without `NotOnOrAfter`.
const LOGOUT_REQUEST_MAX_AGE_SECONDS: u64 = 300;

/// A logout request or response as it arrived from the browser.
#[derive(Debug, Clone, Copy)]
pub enum MessageInput<'a> {
    /// Raw HTTP-Redirect query string (with or without the leading `?`).
    Redirect(&'a str),
    /// HTTP-POST form fields, including duplicates.
    Post(&'a [(String, String)]),
}

/// Options for [`start_logout`].
#[derive(Debug, Clone)]
pub struct LogoutOptions {
    /// `NameID` text from the login.
    pub name_id: String,
    /// `NameID` format URI from the login, when present.
    pub name_id_format: Option<String>,
    /// At least one `SessionIndex` from the login.
    pub session_indexes: Vec<String>,
    /// Redirect or POST to the IdP.
    pub binding: RequestBinding,
    /// RelayState to round-trip.
    pub relay_state: Option<String>,
}

/// An SP-initiated LogoutRequest ready to send, plus the pending request to
/// save for [`check_logout_response`].
pub struct StartedLogout {
    /// Save this for the logout response.
    pub pending: PendingLogoutRequest,
    /// Redirect URL or POST form.
    pub delivery: Delivery,
}

impl std::fmt::Debug for StartedLogout {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("StartedLogout")
            .field("request_id", &self.pending.request_id().as_str())
            .field("delivery", &self.delivery)
            .finish()
    }
}

impl StartedLogout {
    /// Stored form of the pending request (serializable with `serde`).
    pub fn snapshot(&self) -> PendingLogoutRequestSnapshot {
        self.pending.snapshot()
    }
}

/// Values from a checked LogoutResponse.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LogoutResult {
    /// IdP entity ID from the response issuer.
    pub issuer: String,
    /// Top-level status URI (the call only returns `Ok` for `Success`).
    pub status_uri: String,
    /// RelayState returned with the response.
    pub relay_state: Option<String>,
}

/// A checked LogoutRequest from the IdP, ready to answer with
/// [`respond_logout`].
pub struct InboundLogout {
    request_id: String,
    issuer: String,
    name_id: Option<String>,
    name_id_format: Option<String>,
    session_indexes: Vec<String>,
    destination: Option<String>,
    relay_state: Option<String>,
    received: Received<LogoutRequest>,
}

impl std::fmt::Debug for InboundLogout {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("InboundLogout")
            .field("request_id", &self.request_id)
            .field("issuer", &self.issuer)
            .field("name_id", &self.name_id)
            .field("session_indexes", &self.session_indexes)
            .finish()
    }
}

impl InboundLogout {
    /// `ID` of the LogoutRequest.
    pub fn request_id(&self) -> &str {
        &self.request_id
    }

    /// Issuer (the configured IdP entity ID).
    pub fn issuer(&self) -> &str {
        &self.issuer
    }

    /// `NameID` text to end sessions for, when present.
    pub fn name_id(&self) -> Option<&str> {
        self.name_id.as_deref()
    }

    /// `NameID` format URI, when present.
    pub fn name_id_format(&self) -> Option<&str> {
        self.name_id_format.as_deref()
    }

    /// `SessionIndex` values named by the request. Empty means every session
    /// of this subject at this IdP.
    pub fn session_indexes(&self) -> &[String] {
        &self.session_indexes
    }

    /// `Destination` URL, when present.
    pub fn destination(&self) -> Option<&str> {
        self.destination.as_deref()
    }

    /// RelayState to copy into the logout response.
    pub fn relay_state(&self) -> Option<&str> {
        self.relay_state.as_deref()
    }

    /// True when the request names the saved login subject (same `NameID`
    /// including qualifiers, same format) and, if it lists session indexes,
    /// one of the saved indexes.
    pub fn targets_session(
        &self,
        name_id: &str,
        name_id_format_uri: Option<&str>,
        session_indexes: &[String],
    ) -> bool {
        let Some(request_name_id) = self.received.message().name_id() else {
            return false;
        };
        let wanted = name_id_with_format(name_id, name_id_format_uri);
        if !request_name_id.strongly_matches(&wanted) {
            return false;
        }
        let named = self.received.message().session_indexes();
        named.is_empty()
            || named
                .iter()
                .any(|index| session_indexes.iter().any(|saved| saved == index.as_str()))
    }
}

/// Start SP-initiated Single Logout. Needs `SAML_SP_SLO_URL` and
/// `SAML_IDP_SLO_URL`, and the SP certificate and private key for signing.
pub fn start_logout(
    settings: &Settings,
    options: &LogoutOptions,
    now: SystemTime,
) -> Result<StartedLogout, Error> {
    let context = build_context(settings, false, now)?;
    require_slo_settings(settings, &context)?;
    if options.session_indexes.is_empty() {
        return Err(Error::Settings(
            "start_logout needs at least one session index from the login".into(),
        ));
    }
    let peer = context.sp.identity_provider(&context.idp);
    let mut subject = LogoutSubject::new(name_id_with_format(
        &options.name_id,
        options.name_id_format.as_deref(),
    ));
    let mut indexes = Vec::with_capacity(options.session_indexes.len());
    for index in &options.session_indexes {
        indexes.push(SessionIndex::try_new(index.clone())?);
    }
    subject = subject.with_session_indexes(indexes);
    let mut logout = peer.logout_subject(&subject);
    if let Some(state) = &options.relay_state {
        logout = logout.relay_state(RelayState::try_new(state.clone())?);
    }
    let started = match options.binding {
        RequestBinding::Redirect => logout.redirect()?,
        RequestBinding::Post => logout.post()?,
    };
    let delivery = delivery_of(&started.outbound, options.binding)?;
    Ok(StartedLogout {
        pending: started.pending,
        delivery,
    })
}

/// Check the LogoutResponse that answers [`start_logout`].
pub fn check_logout_response(
    settings: &Settings,
    pending: &PendingLogoutRequest,
    input: MessageInput<'_>,
    store: &mut dyn OneUseStore,
    now: SystemTime,
) -> Result<LogoutResult, Error> {
    let context = build_context(settings, false, now)?;
    let sp_slo = require_slo_settings(settings, &context)?;
    let mut adapter = StoreAdapter::new(store, now);
    let validation = SamlValidationContext::new(now, ReplayPolicy::RequireCache(&mut adapter))
        .with_clock_skew(settings.clock_skew()?)
        .with_replay_retention(Duration::from_secs(LOGOUT_REQUEST_MAX_AGE_SECONDS))
        .with_recipient_endpoint(sp_slo);
    let peer = context.sp.identity_provider(&context.idp);
    let completed = match input {
        MessageInput::Redirect(query) => peer
            .finish_logout(pending, validation)
            .redirect(query.to_string())?,
        MessageInput::Post(fields) => peer
            .finish_logout(pending, validation)
            .inbound(Inbound::post_pairs(fields.to_vec()))?,
    };
    Ok(LogoutResult {
        issuer: completed.peer_entity_id().as_str().to_string(),
        status_uri: completed.status().top_level().as_uri().to_string(),
        relay_state: completed
            .relay_state()
            .map(|value| value.as_str().to_string()),
    })
}

/// Check a LogoutRequest that the IdP sent to the SP's logout endpoint.
/// The request must be signed by the configured IdP certificate.
pub fn check_logout_request(
    settings: &Settings,
    input: MessageInput<'_>,
    store: &mut dyn OneUseStore,
    now: SystemTime,
) -> Result<InboundLogout, Error> {
    let context = build_context(settings, false, now)?;
    let sp_slo = require_slo_settings(settings, &context)?;
    let mut adapter = StoreAdapter::new(store, now);
    let validation = SamlValidationContext::new(now, ReplayPolicy::RequireCache(&mut adapter))
        .with_clock_skew(settings.clock_skew()?)
        .with_recipient_endpoint(sp_slo)
        .with_logout_request_fallback_max_age(Duration::from_secs(LOGOUT_REQUEST_MAX_AGE_SECONDS));
    let peer = context.sp.identity_provider(&context.idp);
    let received = match input {
        MessageInput::Redirect(query) => peer
            .receive_logout(validation)
            .redirect(query.to_string())?,
        MessageInput::Post(fields) => peer
            .receive_logout(validation)
            .inbound(Inbound::post_pairs(fields.to_vec()))?,
    };
    let request = received.message();
    Ok(InboundLogout {
        request_id: request.id().as_str().to_string(),
        issuer: request.issuer().as_str().to_string(),
        name_id: request.name_id().map(|value| value.value().to_string()),
        name_id_format: request
            .name_id()
            .and_then(|value| value.format())
            .map(|format| format.as_uri().to_string()),
        session_indexes: request
            .session_indexes()
            .iter()
            .map(|index| index.as_str().to_string())
            .collect(),
        destination: request
            .destination()
            .map(|value| value.as_str().to_string()),
        relay_state: received
            .relay_state()
            .map(|value| value.as_str().to_string()),
        received,
    })
}

/// Build the LogoutResponse to an [`InboundLogout`]. The response copies the
/// request's RelayState. `success` is `true` for `Success`, `false` for
/// `Responder`.
pub fn respond_logout(
    settings: &Settings,
    request: &InboundLogout,
    success: bool,
    binding: RequestBinding,
    now: SystemTime,
) -> Result<Delivery, Error> {
    let context = build_context(settings, false, now)?;
    let peer = context.sp.identity_provider(&context.idp);
    let status = if success {
        Status::success()
    } else {
        Status::responder()
    };
    let respond = peer.respond_logout(&request.received, &status);
    let outbound = match binding {
        RequestBinding::Redirect => respond.redirect()?,
        RequestBinding::Post => respond.post()?,
    };
    delivery_of(&outbound, binding)
}

fn require_slo_settings(
    settings: &Settings,
    context: &Context,
) -> Result<saml_rs::EndpointUrl, Error> {
    let sp_slo = context
        .sp_slo
        .clone()
        .ok_or_else(|| Error::Settings("SAML_SP_SLO_URL is required for single logout".into()))?;
    if settings.idp_slo_url()?.is_none() {
        return Err(Error::Settings(
            "SAML_IDP_SLO_URL is required for single logout".into(),
        ));
    }
    Ok(sp_slo)
}

fn name_id_with_format(value: &str, format: Option<&str>) -> NameId {
    let name_id = NameId::new(value);
    match format {
        Some(uri) => name_id.with_format(name_id_format_from_uri(uri)),
        None => name_id,
    }
}

fn name_id_format_from_uri(uri: &str) -> NameIdFormat {
    match uri.trim() {
        name_id_format::EMAIL_ADDRESS => NameIdFormat::EmailAddress,
        name_id_format::PERSISTENT => NameIdFormat::Persistent,
        name_id_format::TRANSIENT => NameIdFormat::Transient,
        name_id_format::ENTITY => NameIdFormat::Entity,
        name_id_format::UNSPECIFIED => NameIdFormat::Unspecified,
        name_id_format::KERBEROS => NameIdFormat::Kerberos,
        name_id_format::WINDOWS_DOMAIN_QUALIFIED_NAME => NameIdFormat::WindowsDomainQualifiedName,
        name_id_format::X509_SUBJECT_NAME => NameIdFormat::X509SubjectName,
        other => NameIdFormat::Custom(other.to_string()),
    }
}
