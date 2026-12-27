//! HTTP transports to Peppol access points (generic and native AS4) and Italian SDI intermediaries.

use std::fmt;
use std::io::Write;

use base64::Engine as _;
use flate2::Compression;
use flate2::write::GzEncoder;
use roxmltree::Document;
use twb_core::http::Request;
use twb_core::serde_json::{Value, json};
use twb_core::{App, http};

use crate::identifiers::{PeppolIdentifierError, validate_participant_identifiers};
use crate::util::sha256_hex;

pub const PEPPOL_INVOICE_DOCUMENT_TYPE: &str = "urn:oasis:names:specification:ubl:schema:xsd:Invoice-2::Invoice##urn:cen.eu:en16931:2017#compliant#urn:fdc:peppol.eu:2017:poacc:billing:3.0::2.1";
pub const PEPPOL_INVOICE_PROCESS: &str = "urn:fdc:peppol.eu:2017:poacc:billing:01:1.0";

#[derive(Debug, Clone)]
pub struct TransportError {
    pub message: String,
}

impl TransportError {
    pub fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
        }
    }
}

impl fmt::Display for TransportError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for TransportError {}

impl From<PeppolIdentifierError> for TransportError {
    fn from(e: PeppolIdentifierError) -> Self {
        TransportError::new(e.message)
    }
}

impl From<twb_core::Error> for TransportError {
    fn from(e: twb_core::Error) -> Self {
        TransportError::new(e.message)
    }
}

fn header_value<'a>(reply: &'a http::Reply, name: &str) -> Option<&'a str> {
    reply
        .headers
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case(name))
        .map(|(_, v)| v.as_str())
}

/// Send UBL to an access point via the generic JSON contract.
#[allow(clippy::too_many_arguments)]
pub async fn send_ubl_via_access_point(
    app: &App,
    ubl_xml: &str,
    recipient_endpoint_id: &str,
    recipient_scheme_id: &str,
    sender_endpoint_id: &str,
    sender_scheme_id: &str,
    document_id: &str,
    access_point_url: &str,
    access_point_token: Option<&str>,
    access_point_timeout_s: Option<f64>,
) -> Result<Value, TransportError> {
    let url = access_point_url.trim();
    if url.is_empty() {
        return Err(TransportError::new("PEPPOL_ACCESS_POINT_URL is not set"));
    }
    let body = json!({
        "recipient": {"endpoint_id": recipient_endpoint_id, "scheme_id": recipient_scheme_id},
        "sender": {"endpoint_id": sender_endpoint_id, "scheme_id": sender_scheme_id},
        "document": {
            "id": document_id,
            "type_id": PEPPOL_INVOICE_DOCUMENT_TYPE,
            "process_id": PEPPOL_INVOICE_PROCESS
        },
        "payload": {"ubl_xml": ubl_xml}
    });
    let mut req = Request::post(url).header("Content-Type", "application/json");
    if let Some(token) = access_point_token.map(str::trim).filter(|t| !t.is_empty()) {
        req = req.header("Authorization", format!("Bearer {token}"));
    }
    if let Some(seconds) = access_point_timeout_s
        && seconds > 0.0
    {
        req.timeout = Some(std::time::Duration::from_secs_f64(seconds));
    }
    let req = req.json(&body)?;
    let reply = app
        .send(req)
        .await
        .map_err(|e| TransportError::new(e.message))?;
    let content_type = header_value(&reply, "content-type")
        .unwrap_or("")
        .to_ascii_lowercase();
    let data: Value = if content_type.contains("application/json") {
        reply
            .json()
            .unwrap_or_else(|_| json!({"raw": reply.text()}))
    } else {
        json!({"raw": reply.text()})
    };
    if reply.status >= 400 {
        return Err(TransportError::new(format!(
            "Access point returned HTTP {}: {data}",
            reply.status
        )));
    }
    Ok(json!({"status_code": reply.status, "data": data}))
}

/// Generic HTTP JSON access point adapter.
#[derive(Debug, Clone)]
pub struct GenericTransport {
    pub access_point_url: String,
    pub access_point_token: Option<String>,
    pub timeout_s: f64,
}

impl GenericTransport {
    pub fn new(access_point_url: &str, access_point_token: Option<&str>, timeout_s: f64) -> Self {
        Self {
            access_point_url: access_point_url.trim().to_owned(),
            access_point_token: access_point_token
                .map(str::trim)
                .filter(|t| !t.is_empty())
                .map(str::to_owned),
            timeout_s,
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn send(
        &self,
        app: &App,
        ubl_xml: &str,
        sender_endpoint_id: &str,
        sender_scheme_id: &str,
        recipient_endpoint_id: &str,
        recipient_scheme_id: &str,
        document_id: &str,
    ) -> Result<Value, TransportError> {
        if self.access_point_url.is_empty() {
            return Err(TransportError::new("PEPPOL_ACCESS_POINT_URL is not set"));
        }
        validate_participant_identifiers(
            sender_endpoint_id,
            sender_scheme_id,
            recipient_endpoint_id,
            recipient_scheme_id,
        )?;
        send_ubl_via_access_point(
            app,
            ubl_xml,
            recipient_endpoint_id,
            recipient_scheme_id,
            sender_endpoint_id,
            sender_scheme_id,
            document_id,
            &self.access_point_url,
            self.access_point_token.as_deref(),
            Some(self.timeout_s),
        )
        .await
    }
}

fn percent_encode(text: &str) -> String {
    let mut out = String::new();
    for b in text.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// The default PEPPOL SML address.
pub fn default_sml_base_url() -> &'static str {
    "https://edelivery.tech.ec.europa.eu/edelivery-sml"
}

/// The SML base URL: the given one, else the PEPPOL directory.
pub fn get_sml_base_url(configured: Option<&str>) -> String {
    configured
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(default_sml_base_url())
        .trim_end_matches('/')
        .to_owned()
}

/// Build the DNS-style hostname of a participant (busdox/SML format).
pub fn participant_identifier_to_hostname(participant_id: &str, scheme_id: &str) -> String {
    fn safe(text: &str, fallback: &str) -> String {
        let cleaned: String = text
            .chars()
            .map(|c| {
                if c.is_ascii_alphanumeric() || c == '.' || c == '-' {
                    c
                } else {
                    '-'
                }
            })
            .collect();
        let trimmed = cleaned.trim_matches(['.', '-']).to_owned();
        if trimmed.is_empty() {
            fallback.to_owned()
        } else {
            trimmed
        }
    }
    format!(
        "{}.{}.iso6523-actorid-up.iso6523.org",
        safe(participant_id, "unknown"),
        safe(scheme_id, "0000")
    )
}

/// The native AS4 transport is experimental, as in the old program.
pub const NATIVE_TRANSPORT_EXPERIMENTAL: bool = true;

/// Resolve SMP URL for a participant from SML.
pub async fn get_smp_url(
    app: &App,
    participant_id: &str,
    scheme_id: &str,
    sml_base_url: Option<&str>,
) -> Result<String, TransportError> {
    let base = get_sml_base_url(sml_base_url);
    if base.is_empty() {
        return Err(TransportError::new(
            "PEPPOL_SML_URL is not set; required for native transport",
        ));
    }
    let actor_urn = format!("iso6523-actorid-up::{scheme_id}::{participant_id}");
    let url = format!("{base}/{}", percent_encode(&actor_urn));
    let req = Request::get(&url).header("Accept", "application/xml");
    let reply = app.send(req).await.map_err(|e| {
        TransportError::new(format!(
            "SML lookup failed for {scheme_id}:{participant_id}: {}",
            e.message
        ))
    })?;
    if !reply.ok() {
        return Err(TransportError::new(format!(
            "SML lookup failed for {scheme_id}:{participant_id}: HTTP {}",
            reply.status
        )));
    }
    let text = reply.text();
    let doc = Document::parse(&text)
        .map_err(|e| TransportError::new(format!("Invalid SML response XML: {e}")))?;
    let refs: Vec<_> = doc
        .descendants()
        .filter(|n| n.is_element() && n.tag_name().name() == "ServiceMetadataReference")
        .collect();
    if refs.is_empty() {
        return Err(TransportError::new(format!(
            "No ServiceMetadataReference in SML response for {scheme_id}:{participant_id}"
        )));
    }
    let first = refs[0];
    let mut href = first
        .attribute("href")
        .map(str::trim)
        .filter(|h| !h.is_empty())
        .map(str::to_owned);
    if href.is_none()
        && let Some(child) = first
            .children()
            .find(|c| c.is_element() && c.tag_name().name() == "href")
    {
        href = child
            .text()
            .map(str::trim)
            .filter(|h| !h.is_empty())
            .map(str::to_owned);
    }
    if href.is_none() {
        for child in first.children().filter(|c| c.is_element()) {
            if child.tag_name().name().to_lowercase().contains("href") {
                href = child
                    .text()
                    .map(str::trim)
                    .filter(|h| !h.is_empty())
                    .map(str::to_owned);
                break;
            }
        }
    }
    match href {
        Some(h) if h.starts_with("http") => Ok(h.trim_end_matches('/').to_owned()),
        _ => Err(TransportError::new(format!(
            "Invalid SMP href in SML response for {scheme_id}:{participant_id}"
        ))),
    }
}

/// Fetch recipient access point endpoint URL from SMP for the document and process.
pub async fn get_recipient_endpoint_url(
    app: &App,
    smp_url: &str,
    document_type_id: &str,
    process_id: &str,
) -> Result<String, TransportError> {
    let url = format!(
        "{}/services/{}/processes/{}",
        smp_url.trim_end_matches('/'),
        percent_encode(document_type_id),
        percent_encode(process_id)
    );
    let req = Request::get(&url).header("Accept", "application/xml");
    let reply = app
        .send(req)
        .await
        .map_err(|e| TransportError::new(format!("SMP endpoint lookup failed: {}", e.message)))?;
    if !reply.ok() {
        return Err(TransportError::new(format!(
            "SMP endpoint lookup failed: HTTP {}",
            reply.status
        )));
    }
    let text = reply.text();
    let doc = Document::parse(&text)
        .map_err(|e| TransportError::new(format!("Invalid SMP response XML: {e}")))?;
    if let Some(el) = doc
        .descendants()
        .find(|n| n.is_element() && n.tag_name().name() == "EndpointURI")
        && let Some(text) = el.text().map(str::trim).filter(|t| !t.is_empty())
    {
        return Ok(text.to_owned());
    }
    for el in doc.descendants().filter(|n| n.is_element()) {
        if let Some(text) = el.text().map(str::trim).filter(|t| t.starts_with("http")) {
            return Ok(text.to_owned());
        }
    }
    Err(TransportError::new("No endpoint URL found in SMP response"))
}

#[allow(clippy::too_many_arguments)]
fn soap_envelope(
    message_id: &str,
    sender_id: &str,
    sender_scheme: &str,
    recipient_id: &str,
    recipient_scheme: &str,
    document_id: &str,
    document_type_id: &str,
    timestamp: &str,
) -> String {
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
<soap:Envelope xmlns:soap=\"http://www.w3.org/2003/05/soap-envelope\"\n\
               xmlns:eb3=\"http://docs.oasis-open.org/ebxml-msg/ebms/v3.0/ns/core/200704/\">\n\
  <soap:Header>\n\
    <eb3:Messaging>\n\
      <eb3:UserMessage>\n\
        <eb3:MessageInfo>\n\
          <eb3:MessageId>{message_id}</eb3:MessageId>\n\
          <eb3:Timestamp>{timestamp}</eb3:Timestamp>\n\
        </eb3:MessageInfo>\n\
        <eb3:PartyInfo>\n\
          <eb3:From>\n\
            <eb3:PartyId type=\"{sender_scheme}\">{sender_id}</eb3:PartyId>\n\
            <eb3:Role>http://docs.oasis-open.org/ebxml-msg/ebms/v3.0/ns/core/200704/initiator</eb3:Role>\n\
          </eb3:From>\n\
          <eb3:To>\n\
            <eb3:PartyId type=\"{recipient_scheme}\">{recipient_id}</eb3:PartyId>\n\
            <eb3:Role>http://docs.oasis-open.org/ebxml-msg/ebms/v3.0/ns/core/200704/responder</eb3:Role>\n\
          </eb3:To>\n\
        </eb3:PartyInfo>\n\
        <eb3:CollaborationInfo>\n\
          <eb3:AgreementRef>urn:fdc:peppol.eu:2017:agreement</eb3:AgreementRef>\n\
          <eb3:Service type=\"bdxr-service\">urn:fdc:peppol.eu:2017:poacc:billing:01:1.0</eb3:Service>\n\
          <eb3:Action>dispatch</eb3:Action>\n\
          <eb3:ConversationId>{document_id}</eb3:ConversationId>\n\
        </eb3:CollaborationInfo>\n\
        <eb3:PayloadInfo>\n\
          <eb3:PartInfo href=\"cid:payload@peppol.eu\">\n\
            <eb3:Schema location=\"{document_type_id}\"/>\n\
            <eb3:PartProperties>\n\
              <eb3:Property name=\"MimeType\">application/xml</eb3:Property>\n\
              <eb3:Property name=\"CompressionType\">application/gzip</eb3:Property>\n\
            </eb3:PartProperties>\n\
          </eb3:PartInfo>\n\
        </eb3:PayloadInfo>\n\
      </eb3:UserMessage>\n\
    </eb3:Messaging>\n\
  </soap:Header>\n\
  <soap:Body/>\n\
</soap:Envelope>"
    )
}

/// Build an AS4 multipart/related message (SOAP + gzip-compressed payload).
pub fn build_as4_message(
    ubl_xml: &str,
    sender_endpoint_id: &str,
    sender_scheme_id: &str,
    recipient_endpoint_id: &str,
    recipient_scheme_id: &str,
    document_id: &str,
) -> Vec<u8> {
    let random = twb_core::auth::random_token().replace(['-', '_'], "");
    let message_id = format!("<{random}@peppol>");
    let timestamp = chrono::Utc::now().format("%Y-%m-%dT%H:%M:%SZ").to_string();
    let soap = soap_envelope(
        &message_id,
        sender_endpoint_id,
        sender_scheme_id,
        recipient_endpoint_id,
        recipient_scheme_id,
        document_id,
        PEPPOL_INVOICE_DOCUMENT_TYPE,
        &timestamp,
    );
    let mut encoder = GzEncoder::new(Vec::new(), Compression::default());
    encoder.write_all(ubl_xml.as_bytes()).expect("gzip");
    let payload = encoder.finish().expect("gzip");
    let boundary = "as4boundary";
    let mut result = Vec::new();
    result.extend_from_slice(
        format!(
            "--{boundary}\r\nContent-Type: application/soap+xml; charset=utf-8\r\nContent-ID: <root.message@peppol.eu>\r\n\r\n"
        )
        .as_bytes(),
    );
    result.extend_from_slice(soap.as_bytes());
    result.extend_from_slice(
        format!(
            "\r\n--{boundary}\r\nContent-Type: application/gzip\r\nContent-ID: <payload@peppol.eu>\r\nContent-Transfer-Encoding: binary\r\n\r\n"
        )
        .as_bytes(),
    );
    result.extend_from_slice(&payload);
    result.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
    result
}

/// POST an AS4 message to a recipient access point URL. With both a certificate file and its key
/// file the call uses the client certificate (mutual TLS).
pub async fn send_as4_message(
    app: &App,
    recipient_ap_url: &str,
    message_bytes: &[u8],
    timeout_s: f64,
    cert_path: Option<&str>,
    key_path: Option<&str>,
) -> Result<Value, TransportError> {
    let url = recipient_ap_url.trim().trim_end_matches('/');
    if !url.starts_with("http") {
        return Err(TransportError::new(
            "Recipient AP URL must be HTTP or HTTPS",
        ));
    }
    let mut req = Request::post(url)
        .header(
            "Content-Type",
            "multipart/related; boundary=as4boundary; type=application/soap+xml",
        )
        .header("Accept", "application/xml");
    if timeout_s > 0.0 {
        req.timeout = Some(std::time::Duration::from_secs_f64(timeout_s));
    }
    if let (Some(cert), Some(key)) = (cert_path, key_path)
        && let Some(certificate) = twb_core::http::ClientCertificate::from_files(cert, key)
            .map_err(|e| TransportError::new(e.message))?
    {
        req = req.client_certificate(certificate);
    }
    req.body = message_bytes.to_vec();
    let reply = app
        .send(req)
        .await
        .map_err(|e| TransportError::new(format!("AS4 send failed: {}", e.message)))?;
    if reply.status >= 400 {
        let text = reply.text();
        return Err(TransportError::new(format!(
            "Recipient AP returned {}: {}",
            reply.status,
            text.chars().take(2000).collect::<String>()
        )));
    }
    let mut result = json!({"status_code": reply.status});
    let text = reply.text();
    if text.contains("MessageId") {
        result["message_id"] = Value::String(text);
    }
    Ok(result)
}

/// Native PEPPOL: SML/SMP discovery + AS4 send. Experimental, as in the old program.
#[derive(Debug, Clone)]
pub struct NativePeppolTransport {
    pub sml_url: Option<String>,
    pub timeout_s: f64,
    pub cert_path: Option<String>,
    pub key_path: Option<String>,
}

impl NativePeppolTransport {
    #[allow(clippy::too_many_arguments)]
    pub async fn send(
        &self,
        app: &App,
        ubl_xml: &str,
        sender_endpoint_id: &str,
        sender_scheme_id: &str,
        recipient_endpoint_id: &str,
        recipient_scheme_id: &str,
        document_id: &str,
    ) -> Result<Value, TransportError> {
        validate_participant_identifiers(
            sender_endpoint_id,
            sender_scheme_id,
            recipient_endpoint_id,
            recipient_scheme_id,
        )?;
        let smp_url = get_smp_url(
            app,
            recipient_endpoint_id,
            recipient_scheme_id,
            self.sml_url.as_deref(),
        )
        .await
        .map_err(|e| TransportError::new(format!("SMP lookup failed: {}", e.message)))?;
        let recipient_ap_url = get_recipient_endpoint_url(
            app,
            &smp_url,
            PEPPOL_INVOICE_DOCUMENT_TYPE,
            PEPPOL_INVOICE_PROCESS,
        )
        .await
        .map_err(|e| {
            TransportError::new(format!("Recipient endpoint lookup failed: {}", e.message))
        })?;
        let message = build_as4_message(
            ubl_xml,
            sender_endpoint_id,
            sender_scheme_id,
            recipient_endpoint_id,
            recipient_scheme_id,
            document_id,
        );
        let result = send_as4_message(
            app,
            &recipient_ap_url,
            &message,
            self.timeout_s,
            self.cert_path.as_deref(),
            self.key_path.as_deref(),
        )
        .await
        .map_err(|e| TransportError::new(format!("AS4 send failed: {}", e.message)))?;
        Ok(
            json!({"status_code": result.get("status_code").and_then(Value::as_i64).unwrap_or(200), "data": result}),
        )
    }
}

/// Strip a trailing `/send` path to get the intermediary base URL.
pub fn sdi_bridge_base_url(transport_url: &str) -> String {
    let mut url = transport_url.trim().trim_end_matches('/').to_owned();
    if url.to_lowercase().ends_with("/send") {
        let new_len = url.len() - "/send".len();
        url.truncate(new_len);
    }
    url.trim_end_matches('/').to_owned()
}

/// HTTP adapter for a user-configured SDI intermediary.
#[derive(Debug, Clone)]
pub struct GenericSdiTransport {
    pub url: String,
    pub token: Option<String>,
    pub timeout: i64,
}

impl GenericSdiTransport {
    pub fn new(url: &str, token: Option<&str>, timeout: i64) -> Result<Self, TransportError> {
        let url = url.trim().to_owned();
        if url.is_empty() {
            return Err(TransportError::new("SDI transport URL is not configured"));
        }
        Ok(Self {
            url,
            token: token
                .map(str::trim)
                .filter(|t| !t.is_empty())
                .map(str::to_owned),
            timeout: if timeout <= 0 { 30 } else { timeout },
        })
    }

    fn headers(&self, json_body: bool) -> Vec<(String, String)> {
        let mut headers = vec![("Accept".to_owned(), "application/json".to_owned())];
        if json_body {
            headers.push(("Content-Type".to_owned(), "application/json".to_owned()));
        }
        if let Some(token) = &self.token {
            headers.push(("Authorization".to_owned(), format!("Bearer {token}")));
        }
        headers
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn send(
        &self,
        app: &App,
        filename: &str,
        formato: &str,
        codice_destinatario: &str,
        pec: Option<&str>,
        xml: &str,
        sha256: &str,
    ) -> Result<Value, TransportError> {
        let payload = json!({
            "filename": filename,
            "formato": formato,
            "recipient": {"codice_destinatario": codice_destinatario, "pec": pec},
            "xml_base64": base64::engine::general_purpose::STANDARD.encode(xml.as_bytes()),
            "sha256": sha256,
        });
        let mut req = Request::post(&self.url);
        for (k, v) in self.headers(true) {
            req = req.header(k, v);
        }
        req.timeout = Some(std::time::Duration::from_secs(self.timeout.max(1) as u64));
        let req = req.json(&payload)?;
        let reply = app.send(req).await.map_err(|e| {
            TransportError::new(format!("SDI transport request failed: {}", e.message))
        })?;
        if reply.status >= 400 {
            return Err(TransportError::new(format!(
                "SDI transport returned HTTP {}: {}",
                reply.status,
                reply.text().chars().take(500).collect::<String>()
            )));
        }
        let data: Value = reply
            .json()
            .map_err(|_| TransportError::new("SDI transport returned non-JSON response"))?;
        if !data.is_object() {
            return Err(TransportError::new(
                "SDI transport response must be a JSON object",
            ));
        }
        if data.get("message_id").is_none_or(Value::is_null)
            || data
                .get("message_id")
                .and_then(Value::as_str)
                .is_some_and(|s| s.is_empty())
        {
            return Err(TransportError::new(
                "SDI transport response missing message_id",
            ));
        }
        Ok(data)
    }

    pub async fn get_status(&self, app: &App, message_id: &str) -> Result<Value, TransportError> {
        let base = sdi_bridge_base_url(&self.url);
        let url = format!("{base}/message/{message_id}/status");
        let mut req = Request::get(&url);
        for (k, v) in self.headers(false) {
            req = req.header(k, v);
        }
        req.timeout = Some(std::time::Duration::from_secs(self.timeout.max(1) as u64));
        let reply = app.send(req).await.map_err(|e| {
            TransportError::new(format!("SDI status request failed: {}", e.message))
        })?;
        if reply.status >= 400 {
            return Err(TransportError::new(format!(
                "SDI status returned HTTP {}: {}",
                reply.status,
                reply.text().chars().take(500).collect::<String>()
            )));
        }
        let data: Value = reply
            .json()
            .map_err(|_| TransportError::new("SDI status returned non-JSON response"))?;
        if !data.is_object() {
            return Err(TransportError::new(
                "SDI status response must be a JSON object",
            ));
        }
        Ok(data)
    }
}

/// A SHA-256 of a text, re-exported for callers of the transport.
pub fn sha256(text: &str) -> String {
    sha256_hex(text)
}
