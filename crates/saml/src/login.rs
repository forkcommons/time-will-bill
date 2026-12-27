//! Service provider metadata, AuthnRequest (Redirect and POST), and the
//! check of a SAML Response.

use std::collections::BTreeMap;
use std::time::{Duration, SystemTime};

use saml_rs::{
    AttributeValue, Inbound, Outbound, PendingAuthnRequest, PendingAuthnRequestSnapshot,
    RelayState, SamlError, SsoSession,
};

use crate::error::Error;
use crate::settings::Settings;
use crate::store::{OneUseStore, StoreAdapter, StoreError};
use crate::{build_context, build_sp, check_encrypted_content, profile_for};

/// How an AuthnRequest or LogoutRequest goes to the identity provider.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum RequestBinding {
    /// HTTP-Redirect: a browser redirect to a signed or unsigned URL.
    #[default]
    Redirect,
    /// HTTP-POST: an auto-submitting form.
    Post,
}

/// A message to send to the browser or the identity provider.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Delivery {
    /// Redirect the browser to this URL.
    Redirect {
        /// Complete URL, with the SAML parameters.
        url: String,
    },
    /// Send an HTML form that POSTs these fields to `action`.
    Post {
        /// Form action URL.
        action: String,
        /// Hidden form fields, in order.
        fields: Vec<(String, String)>,
    },
}

/// Options for [`start_login`].
#[derive(Debug, Clone, Default)]
pub struct LoginOptions {
    /// Redirect (the old program's way) or POST.
    pub binding: RequestBinding,
    /// Sign the AuthnRequest. The old program sent it unsigned.
    pub sign: bool,
    /// RelayState to return. The old program put the `next` URL here. SAML
    /// Bindings limits RelayState to 80 UTF-8 bytes; for a longer `next` URL,
    /// keep it in the server-side session and send a short key here.
    pub relay_state: Option<String>,
}

/// An AuthnRequest ready to send, plus the pending request to save in the
/// browser's server-side session and pass to [`check_response`].
pub struct StartedLogin {
    /// Save this for the ACS request. [`StartedLogin::snapshot`] gives a
    /// serializable form.
    pub pending: PendingAuthnRequest,
    /// Redirect URL or POST form.
    pub delivery: Delivery,
}

impl std::fmt::Debug for StartedLogin {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("StartedLogin")
            .field("request_id", &self.pending.request_id().as_str())
            .field("delivery", &self.delivery)
            .finish()
    }
}

impl StartedLogin {
    /// Stored form of the pending request (serializable with `serde`).
    pub fn snapshot(&self) -> PendingAuthnRequestSnapshot {
        self.pending.snapshot()
    }
}

/// Service provider metadata XML for the IdP administrator.
///
/// It has the same entity ID, ACS URL, email NameID format, and assertion
/// signature flag as the old program's python3-saml metadata.
pub fn sp_metadata(settings: &Settings, now: SystemTime) -> Result<String, Error> {
    let (sp, _acs, _slo) = build_sp(
        settings,
        settings.sign_authn_requests,
        now,
        saml_rs::XmlSignatureProfile::StrictRsaSha2,
    )?;
    Ok(sp.metadata_xml().to_string())
}

/// Make a SAML 2.0 AuthnRequest (Redirect or POST, signed or not).
pub fn start_login(
    settings: &Settings,
    options: &LoginOptions,
    now: SystemTime,
) -> Result<StartedLogin, Error> {
    let context = build_context(
        settings,
        options.sign,
        now,
        saml_rs::XmlSignatureProfile::StrictRsaSha2,
    )?;
    let peer = context.sp.identity_provider(&context.idp);
    let mut login = peer.login();
    if let Some(state) = &options.relay_state {
        login = login.relay_state(RelayState::try_new(state.clone())?);
    }
    let started = match options.binding {
        RequestBinding::Redirect => login.redirect()?,
        RequestBinding::Post => login.post()?,
    };
    let delivery = delivery_of(&started.outbound, options.binding)?;
    Ok(StartedLogin {
        pending: started.pending,
        delivery,
    })
}

/// The values taken from a checked Response.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoginResult {
    /// `NameID` text, when the assertion has one.
    pub name_id: Option<String>,
    /// `NameID` format URI, when present.
    pub name_id_format: Option<String>,
    /// `NameID` `NameQualifier`, when present.
    pub name_id_name_qualifier: Option<String>,
    /// `NameID` `SPNameQualifier`, when present.
    pub name_id_sp_name_qualifier: Option<String>,
    /// `NameID` `SPProvidedID`, when present.
    pub name_id_sp_provided_id: Option<String>,
    /// Issuer from the verified assertion. It equals `SAML_IDP_ENTITY_ID`.
    pub issuer: String,
    /// Response `ID`.
    pub response_id: String,
    /// Assertion `ID` of the consumed assertion.
    pub assertion_id: String,
    /// `InResponseTo` of the response, when present.
    pub in_response_to: Option<String>,
    /// Audiences from all `AudienceRestriction` elements, in order.
    pub audiences: Vec<String>,
    /// All `SessionIndex` values, in order. Save one for logout.
    pub session_indexes: Vec<String>,
    /// Attributes by name, values in order.
    pub attributes: BTreeMap<String, Vec<String>>,
    /// Earliest `SessionNotOnOrAfter`, when present.
    pub session_not_on_or_after: Option<SystemTime>,
    /// RelayState returned with the response, when present.
    pub relay_state: Option<String>,
}

impl LoginResult {
    /// Map the attributes the way the old `saml_acs` route did.
    pub fn claims(&self) -> Claims {
        claims_from(self)
    }
}

/// User fields mapped from a login the way the old `saml_acs` route mapped
/// them (first matching attribute name wins).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Claims {
    /// Subject key: NameID, else e-mail, else empty.
    pub subject: String,
    /// Verified issuer.
    pub issuer: String,
    /// E-mail, lowercased and trimmed; `None` when empty.
    pub email: Option<String>,
    /// Given name (first of `givenName`, `firstName`, WS-Fed claim).
    pub given_name: String,
    /// Family name (first of `sn`, `surname`, `lastName`, WS-Fed claim).
    pub family_name: String,
    /// Full name: `displayName`, else given + family.
    pub full_name: Option<String>,
    /// Groups from `memberOf`, else `groups`.
    pub groups: Vec<String>,
}

/// Check the SAMLResponse posted to `/auth/saml/acs`.
///
/// `pending` is the saved [`StartedLogin::pending`] for SP-initiated login.
/// Pass `None` only for IdP-initiated login; it is accepted when
/// [`Settings::allow_idp_initiated`] is true, and then `InResponseTo` must be
/// absent.
///
/// `fields` must hold every form field the browser posted, including
/// `RelayState` and repeated names, in order.
///
/// The store is asked to record the Response ID and Assertion ID until they
/// expire. A second use of the same reply returns [`Error::is_replay`] true.
pub fn check_response(
    settings: &Settings,
    pending: Option<&PendingAuthnRequest>,
    fields: &[(String, String)],
    store: &mut dyn OneUseStore,
    now: SystemTime,
) -> Result<LoginResult, Error> {
    settings.check_idp_certs()?;
    let xml = response_xml(fields);
    let profile = profile_for(xml.as_deref())?;
    check_encrypted_content(settings, xml.as_deref())?;
    let context = build_context(settings, false, now, profile)?;
    let mut adapter = StoreAdapter::new(store, now);
    let peer = context.sp.identity_provider(&context.idp);
    let skew = settings.clock_skew()?;
    let input = Inbound::post_pairs(fields.to_vec());
    let session = match pending {
        Some(pending) => {
            let session = peer
                .finish_login(pending)
                .recipient_endpoint(context.acs.clone())
                .clock_skew(skew)
                .inbound(input, &mut adapter)?;
            // The caller's session must also remove the pending request; the
            // store makes its ID single-use even if the session did not.
            let retention = Duration::from_secs(settings.clock_skew_seconds.saturating_add(300));
            let expires_at = now.checked_add(retention).unwrap_or(now);
            let key = format!("authn_request_id:{}", pending.request_id().as_str());
            match store.check_and_store(&key, expires_at) {
                Ok(()) => {}
                Err(StoreError::AlreadyUsed(_)) => return Err(Error::AlreadyUsed),
                Err(StoreError::Unavailable(reason)) => {
                    return Err(Error::Saml(SamlError::replay_cache_unavailable(reason)));
                }
            }
            session
        }
        None => {
            if !settings.allow_idp_initiated {
                return Err(Error::IdpInitiatedNotAllowed);
            }
            peer.accept_unsolicited_login()
                .recipient_endpoint(context.acs.clone())
                .clock_skew(skew)
                .inbound(input, &mut adapter)?
        }
    };
    Ok(login_result_from(&session))
}

/// The XML of a POSTed SAMLResponse, when its base64 can be read.
fn response_xml(fields: &[(String, String)]) -> Option<String> {
    let value = fields
        .iter()
        .find(|(name, _)| name == "SAMLResponse")
        .map(|(_, value)| value.as_str())?;
    decode_base64_text(value)
}

fn decode_base64_text(text: &str) -> Option<String> {
    use base64::Engine as _;
    let compact: String = text.chars().filter(|c| !c.is_whitespace()).collect();
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(&compact)
        .or_else(|_| base64::engine::general_purpose::URL_SAFE.decode(&compact))
        .ok()?;
    String::from_utf8(bytes).ok()
}

fn login_result_from(session: &SsoSession) -> LoginResult {
    let name_id = session.name_id();
    let name_id_format = name_id
        .and_then(|name_id| name_id.format())
        .map(|format| format.as_uri().to_string());
    let audiences = session
        .audience_restrictions()
        .iter()
        .flat_map(|restriction| restriction.audiences().iter())
        .map(|audience| audience.as_str().to_string())
        .collect();
    let mut attributes: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for attribute in session.attributes().iter() {
        let entry = attributes.entry(attribute.name().to_string()).or_default();
        for value in attribute.values() {
            match value {
                AttributeValue::Text(text) => entry.push(text.clone()),
                AttributeValue::NameId(name_id) => entry.push(name_id.value().to_string()),
                _ => {}
            }
        }
    }
    LoginResult {
        name_id: name_id.map(|value| value.value().to_string()),
        name_id_format,
        name_id_name_qualifier: name_id
            .and_then(|value| value.name_qualifier())
            .map(str::to_string),
        name_id_sp_name_qualifier: name_id
            .and_then(|value| value.sp_name_qualifier())
            .map(str::to_string),
        name_id_sp_provided_id: name_id
            .and_then(|value| value.sp_provided_id())
            .map(str::to_string),
        issuer: session.issuer().as_str().to_string(),
        response_id: session.response_id().as_str().to_string(),
        assertion_id: session.assertion_id().as_str().to_string(),
        in_response_to: session
            .in_response_to()
            .map(|value| value.as_str().to_string()),
        audiences,
        session_indexes: session
            .session_indexes()
            .map(|index| index.as_str().to_string())
            .collect(),
        attributes,
        session_not_on_or_after: session.session_not_on_or_after(),
        relay_state: session
            .relay_state()
            .map(|value| value.as_str().to_string()),
    }
}

fn claims_from(result: &LoginResult) -> Claims {
    const EMAIL_KEYS: &[&str] = &[
        "email",
        "mail",
        "Email",
        "http://schemas.xmlsoap.org/ws/2005/05/identity/claims/emailaddress",
    ];
    const GIVEN_KEYS: &[&str] = &[
        "givenName",
        "firstName",
        "http://schemas.xmlsoap.org/ws/2005/05/identity/claims/givenname",
    ];
    const FAMILY_KEYS: &[&str] = &[
        "sn",
        "surname",
        "lastName",
        "http://schemas.xmlsoap.org/ws/2005/05/identity/claims/surname",
    ];
    const DISPLAY_KEYS: &[&str] = &[
        "displayName",
        "cn",
        "http://schemas.microsoft.com/identity/claims/displayname",
    ];

    let email = first_attribute(&result.attributes, EMAIL_KEYS)
        .filter(|value| !value.is_empty())
        .or_else(|| result.name_id.clone())
        .map(|value| value.trim().to_lowercase())
        .filter(|value| !value.is_empty());
    let given_name = first_attribute(&result.attributes, GIVEN_KEYS).unwrap_or_default();
    let family_name = first_attribute(&result.attributes, FAMILY_KEYS).unwrap_or_default();
    let display = first_attribute(&result.attributes, DISPLAY_KEYS).unwrap_or_default();
    let full_name = if !display.is_empty() {
        Some(display)
    } else {
        let joined = [given_name.as_str(), family_name.as_str()]
            .into_iter()
            .filter(|part| !part.is_empty())
            .collect::<Vec<_>>()
            .join(" ");
        let trimmed = joined.trim();
        (!trimmed.is_empty()).then(|| trimmed.to_string())
    };
    let groups = result
        .attributes
        .get("memberOf")
        .filter(|values| !values.is_empty())
        .or_else(|| result.attributes.get("groups"))
        .cloned()
        .unwrap_or_default();
    let subject = result
        .name_id
        .clone()
        .filter(|value| !value.is_empty())
        .or_else(|| email.clone())
        .unwrap_or_default();

    Claims {
        subject,
        issuer: result.issuer.clone(),
        email,
        given_name,
        family_name,
        full_name,
        groups,
    }
}

fn first_attribute(attributes: &BTreeMap<String, Vec<String>>, keys: &[&str]) -> Option<String> {
    for key in keys {
        if let Some(first) = attributes.get(*key).and_then(|values| values.first()) {
            return Some(first.clone());
        }
    }
    None
}

/// Turn a saml-rs outbound message into a redirect URL or POST form.
pub(crate) fn delivery_of<M>(
    outbound: &Outbound<M>,
    binding: RequestBinding,
) -> Result<Delivery, Error> {
    match binding {
        RequestBinding::Redirect => Ok(Delivery::Redirect {
            url: outbound.redirect_url()?.to_string(),
        }),
        RequestBinding::Post => {
            let form = outbound.post_form()?;
            Ok(Delivery::Post {
                action: form.action().as_str().to_string(),
                fields: form
                    .fields()
                    .iter()
                    .map(|field| (field.name().to_string(), field.value().to_string()))
                    .collect(),
            })
        }
    }
}
