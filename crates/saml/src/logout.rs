//! Single logout: SP-initiated request and response check, and IdP-initiated
//! request check and response.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use saml_rs::constants::name_id_format;
use saml_rs::{
    Inbound, LogoutRequest, LogoutSubject, NameId, NameIdFormat, PendingLogoutRequest,
    PendingLogoutRequestSnapshot, Received, RelayState, ReplayPolicy, SamlError,
    SamlValidationContext, SessionIndex, Status, XmlLimits,
};
use time::{format_description::well_known::Rfc3339, OffsetDateTime};

use crate::error::Error;
use crate::login::{delivery_of, Delivery, RequestBinding};
use crate::settings::Settings;
use crate::store::{OneUseStore, StoreAdapter, StoreError};
use crate::{build_context, profile_for, Context};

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
    /// `NameID` `NameQualifier` from the login, when present.
    pub name_id_name_qualifier: Option<String>,
    /// `NameID` `SPNameQualifier` from the login, when present.
    pub name_id_sp_name_qualifier: Option<String>,
    /// `NameID` `SPProvidedID` from the login, when present.
    pub name_id_sp_provided_id: Option<String>,
    /// At least one `SessionIndex` from the login.
    pub session_indexes: Vec<String>,
    /// Redirect or POST to the IdP.
    pub binding: RequestBinding,
    /// RelayState to round-trip. Limited to 80 UTF-8 bytes.
    pub relay_state: Option<String>,
}

impl Default for LogoutOptions {
    fn default() -> Self {
        Self {
            name_id: String::new(),
            name_id_format: None,
            name_id_name_qualifier: None,
            name_id_sp_name_qualifier: None,
            name_id_sp_provided_id: None,
            session_indexes: Vec::new(),
            binding: RequestBinding::Redirect,
            relay_state: None,
        }
    }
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
    name_id_name_qualifier: Option<String>,
    name_id_sp_name_qualifier: Option<String>,
    name_id_sp_provided_id: Option<String>,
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

    /// `NameID` `NameQualifier`, when present.
    pub fn name_id_name_qualifier(&self) -> Option<&str> {
        self.name_id_name_qualifier.as_deref()
    }

    /// `NameID` `SPNameQualifier`, when present.
    pub fn name_id_sp_name_qualifier(&self) -> Option<&str> {
        self.name_id_sp_name_qualifier.as_deref()
    }

    /// `NameID` `SPProvidedID`, when present.
    pub fn name_id_sp_provided_id(&self) -> Option<&str> {
        self.name_id_sp_provided_id.as_deref()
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
    /// one of the saved indexes. Use [`Self::targets_session_with_name_id`]
    /// when the saved `NameID` had qualifiers.
    pub fn targets_session(
        &self,
        name_id: &str,
        name_id_format_uri: Option<&str>,
        session_indexes: &[String],
    ) -> bool {
        self.targets_session_with_name_id(
            name_id,
            name_id_format_uri,
            None,
            None,
            None,
            session_indexes,
        )
    }

    /// True when the request names a saved login subject with the given
    /// `NameID` value, format, and qualifiers, and (if the request lists
    /// session indexes) one of the saved indexes.
    pub fn targets_session_with_name_id(
        &self,
        name_id: &str,
        name_id_format_uri: Option<&str>,
        name_qualifier: Option<&str>,
        sp_name_qualifier: Option<&str>,
        sp_provided_id: Option<&str>,
        session_indexes: &[String],
    ) -> bool {
        let Some(request_name_id) = self.received.message().name_id() else {
            return false;
        };
        let wanted = name_id_from_parts(
            name_id,
            name_id_format_uri,
            name_qualifier,
            sp_name_qualifier,
            sp_provided_id,
        );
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
    let context = build_context(
        settings,
        false,
        now,
        saml_rs::XmlSignatureProfile::StrictRsaSha2,
    )?;
    require_slo_settings(settings, &context)?;
    if options.session_indexes.is_empty() {
        return Err(Error::Settings(
            "start_logout needs at least one session index from the login".into(),
        ));
    }
    let peer = context.sp.identity_provider(&context.idp);
    let mut subject = LogoutSubject::new(name_id_from_parts(
        &options.name_id,
        options.name_id_format.as_deref(),
        options.name_id_name_qualifier.as_deref(),
        options.name_id_sp_name_qualifier.as_deref(),
        options.name_id_sp_provided_id.as_deref(),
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
    settings.check_idp_certs()?;
    let xml = message_xml(input, &["SAMLResponse", "SAMLRequest"])?;
    let profile = profile_for(settings, xml.as_deref())?;
    let context = build_context(settings, false, now, profile)?;
    let sp_slo = require_slo_settings(settings, &context)?;
    let retention = Duration::from_secs(
        settings
            .clock_skew_seconds
            .saturating_add(LOGOUT_REQUEST_MAX_AGE_SECONDS),
    );
    let completed = {
        let mut adapter = StoreAdapter::new(store, now);
        let validation = SamlValidationContext::new(now, ReplayPolicy::RequireCache(&mut adapter))
            .with_clock_skew(settings.clock_skew()?)
            .with_replay_retention(retention)
            .with_recipient_endpoint(sp_slo);
        let peer = context.sp.identity_provider(&context.idp);
        match input {
            MessageInput::Redirect(query) => peer
                .finish_logout(pending, validation)
                .redirect(query.to_string())?,
            MessageInput::Post(fields) => peer
                .finish_logout(pending, validation)
                .inbound(Inbound::post_pairs(fields.to_vec()))?,
        }
    };
    // Refuse an answer whose IssueInstant is older than the whole window in
    // which the replay cache can hold its ID. Then the same signed answer can
    // never be accepted again after the retention time.
    let max_age = settings
        .clock_skew_seconds
        .saturating_add(LOGOUT_REQUEST_MAX_AGE_SECONDS);
    let issued = OffsetDateTime::parse(completed.response().issue_instant().as_str(), &Rfc3339)
        .map(|value| value.unix_timestamp())
        .map_err(|_| {
            Error::Saml(SamlError::Invalid(
                "LogoutResponse IssueInstant is invalid".into(),
            ))
        })?;
    let now_seconds = now
        .duration_since(UNIX_EPOCH)
        .map(|value| value.as_secs())
        .unwrap_or(0);
    if issued < 0 || now_seconds.saturating_sub(issued as u64) > max_age {
        return Err(Error::Saml(SamlError::Invalid(
            "LogoutResponse IssueInstant is older than the allowed window".into(),
        )));
    }
    // Make the pending LogoutRequest ID single-use, like check_response does
    // for the pending AuthnRequest.
    let expires_at = now.checked_add(retention).unwrap_or(now);
    let key = format!("logout_request_id:{}", pending.request_id().as_str());
    match store.check_and_store(&key, expires_at) {
        Ok(()) => {}
        Err(StoreError::AlreadyUsed(_)) => return Err(Error::AlreadyUsed),
        Err(StoreError::Unavailable(reason)) => {
            return Err(Error::Saml(SamlError::replay_cache_unavailable(reason)));
        }
    }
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
    settings.check_idp_certs()?;
    let xml = message_xml(input, &["SAMLRequest"])?;
    let profile = profile_for(settings, xml.as_deref())?;
    let context = build_context(settings, false, now, profile)?;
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
        name_id_name_qualifier: request
            .name_id()
            .and_then(|value| value.name_qualifier())
            .map(str::to_string),
        name_id_sp_name_qualifier: request
            .name_id()
            .and_then(|value| value.sp_name_qualifier())
            .map(str::to_string),
        name_id_sp_provided_id: request
            .name_id()
            .and_then(|value| value.sp_provided_id())
            .map(str::to_string),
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
    let context = build_context(
        settings,
        false,
        now,
        saml_rs::XmlSignatureProfile::StrictRsaSha2,
    )?;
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

/// The largest raw-DEFLATE result accepted for a Redirect message, the same limit as saml-rs.
const MAX_DEFLATE_RAW_DECODE_BYTES: usize = 1024 * 1024;

/// The XML of a LogoutRequest or LogoutResponse, when its base64 can be read.
///
/// Reads the query the same way the library does (form decoding of names and
/// values, standard base64 without padding) and stops an inflate bomb at the
/// library's own size limit, so the scan sees the bytes that saml-rs checks.
fn message_xml(input: MessageInput<'_>, names: &[&str]) -> Result<Option<String>, Error> {
    match input {
        MessageInput::Post(fields) => {
            let Some(value) = fields
                .iter()
                .find(|(name, _)| names.contains(&name.as_str()))
                .map(|(_, value)| value.as_str())
            else {
                return Ok(None);
            };
            decode_message_base64(value)
        }
        MessageInput::Redirect(query) => {
            let raw = query.trim_start_matches('?');
            let Some(encoding) = single_query_value(raw, "SAMLEncoding") else {
                return Ok(None);
            };
            match encoding.as_deref() {
                None | Some("urn:oasis:names:tc:SAML:2.0:bindings:URL-Encoding:DEFLATE") => {}
                Some(_) => return Ok(None),
            }
            let Some(Some(value)) = single_query_value(raw, names[0]) else {
                return Ok(None);
            };
            let Some(bytes) = decode_message_base64_bytes(&value)? else {
                return Ok(None);
            };
            let mut out = Vec::new();
            let limit = MAX_DEFLATE_RAW_DECODE_BYTES.saturating_add(1) as u64;
            if std::io::Read::read_to_end(
                &mut std::io::Read::take(&mut flate2::read::DeflateDecoder::new(&bytes[..]), limit),
                &mut out,
            )
            .is_err()
            {
                return Ok(None);
            }
            if out.len() > MAX_DEFLATE_RAW_DECODE_BYTES {
                return Ok(None);
            }
            Ok(String::from_utf8(out).ok())
        }
    }
}

/// One raw query parameter, decoded the way `application/x-www-form-urlencoded`
/// reads it (`+` is a space, `%XX` is a byte, a bad escape stays as it is).
/// `None` when the parameter is absent or repeated.
fn single_query_value(query: &str, name: &str) -> Option<Option<String>> {
    let mut found: Option<String> = None;
    for segment in query.split('&').filter(|segment| !segment.is_empty()) {
        let (encoded_name, encoded_value) = segment.split_once('=').unwrap_or((segment, ""));
        if form_decode(encoded_name) != name.as_bytes() {
            continue;
        }
        if found.is_some() {
            return None;
        }
        found = Some(String::from_utf8(form_decode(encoded_value)).ok()?);
    }
    Some(found)
}

fn form_decode(encoded: &str) -> Vec<u8> {
    let mut bytes = encoded.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    while let Some((&byte, tail)) = bytes.split_first() {
        match byte {
            b'+' => decoded.push(b' '),
            b'%' => {
                if let [high, low, rest @ ..] = tail {
                    if let Some((high, low)) = hex_value(*high).zip(hex_value(*low)) {
                        decoded.push((high << 4) | low);
                        bytes = rest;
                        continue;
                    }
                }
                decoded.push(b'%');
            }
            _ => {
                let end = tail
                    .iter()
                    .position(|byte| matches!(byte, b'%' | b'+'))
                    .map_or(bytes.len(), |offset| offset + 1);
                decoded.extend_from_slice(&bytes[..end]);
                bytes = &bytes[end..];
                continue;
            }
        }
        bytes = tail;
    }
    decoded
}

fn hex_value(digit: u8) -> Option<u8> {
    char::from(digit)
        .to_digit(16)
        .and_then(|value| u8::try_from(value).ok())
}

/// Reads base64 the way saml-rs reads it: ASCII whitespace is ignored and the
/// padded standard alphabet is used when the compact text ends with `=`,
/// otherwise the unpadded standard alphabet. Used for both login responses
/// and logout messages so the scan sees the same bytes the library checks.
pub(crate) fn decode_message_base64_bytes(text: &str) -> Result<Option<Vec<u8>>, Error> {
    use base64::Engine as _;
    // The library's own 1 MiB decoded limit; check the encoded length before
    // allocating the decoded buffer.
    let max_bytes = XmlLimits::default().max_bytes;
    let max_encoded_len = max_bytes
        .saturating_add(2)
        .saturating_div(3)
        .saturating_mul(4);
    let normalized_len = text
        .bytes()
        .filter(|byte| !byte.is_ascii_whitespace())
        .count();
    if normalized_len > max_encoded_len {
        return Err(crate::limit_error(
            saml_rs::ResourceLimit::Base64DecodedBytes,
            max_bytes,
        ));
    }
    let mut compact = Vec::with_capacity(normalized_len);
    compact.extend(text.bytes().filter(|b| !b.is_ascii_whitespace()));
    let engine = if compact.last() == Some(&b'=') {
        &base64::engine::general_purpose::STANDARD
    } else {
        &base64::engine::general_purpose::STANDARD_NO_PAD
    };
    let Some(decoded) = engine.decode(&compact).ok() else {
        return Ok(None);
    };
    if decoded.len() > max_bytes {
        return Err(crate::limit_error(
            saml_rs::ResourceLimit::Base64DecodedBytes,
            max_bytes,
        ));
    }
    Ok(Some(decoded))
}

fn decode_message_base64(text: &str) -> Result<Option<String>, Error> {
    let Some(bytes) = decode_message_base64_bytes(text)? else {
        return Ok(None);
    };
    Ok(String::from_utf8(bytes).ok())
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

fn name_id_from_parts(
    value: &str,
    format: Option<&str>,
    name_qualifier: Option<&str>,
    sp_name_qualifier: Option<&str>,
    sp_provided_id: Option<&str>,
) -> NameId {
    let mut name_id = NameId::new(value);
    if let Some(uri) = format {
        name_id = name_id.with_format(name_id_format_from_uri(uri));
    }
    if let Some(qualifier) = name_qualifier {
        name_id = name_id.with_name_qualifier(qualifier);
    }
    if let Some(qualifier) = sp_name_qualifier {
        name_id = name_id.with_sp_name_qualifier(qualifier);
    }
    if let Some(id) = sp_provided_id {
        name_id = name_id.with_sp_provided_id(id);
    }
    name_id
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
