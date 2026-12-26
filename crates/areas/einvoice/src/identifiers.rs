//! PEPPOL participant identifier validation (scheme + endpoint ID).

use std::fmt;

pub const KNOWN_SCHEMES: &[&str] = &[
    "0007", "0088", "0060", "0130", "0184", "0190", "0191", "0192", "0193", "0195", "0196", "0198",
    "0199", "0200", "0201", "0202", "0204", "0208", "0209", "0210", "0211", "0212", "0213", "0215",
    "0216", "0218", "0219", "0220", "0221", "0222", "0223", "0224", "0225", "0226", "0227", "0228",
    "0229", "0230", "0231", "0232", "0233", "0234", "0235", "0236", "0237", "0238", "0239", "0240",
    "0241", "0242", "0243", "0244", "0245", "0246", "0247", "0248", "0249", "0250", "0251", "0252",
    "0253", "0254", "0255", "0256", "0257", "0258", "0259", "0260", "0261", "0262", "0263", "0264",
    "0265", "0266", "0267", "0268", "0269", "0270", "0271", "0272", "0273", "0274", "0275", "0276",
    "0277", "0278", "0279", "0280", "0281", "0282", "0283", "0284", "0285", "0286", "0287", "0288",
    "0289", "0290", "0291", "0292", "0293", "0294", "0295", "0296", "0297", "0298", "0299", "0300",
    "9915", "9925", "9933", "9944", "9950", "9952", "9954", "9955", "9956", "9957", "9958", "9959",
    "9960", "9961", "9962", "9963", "9964", "9965", "9966", "9967", "9968", "9969", "9970", "9971",
    "9972", "9973", "9974", "9975", "9976", "9977", "9978", "9979", "9980", "9981", "9982", "9983",
    "9984", "9985", "9986", "9987", "9988", "9989", "9990", "9991", "9992", "9993", "9994", "9995",
    "9996", "9997", "9998", "9999",
];

#[derive(Debug, Clone, PartialEq)]
pub struct PeppolIdentifierError {
    pub message: String,
    pub field: Option<String>,
}

impl PeppolIdentifierError {
    fn new(message: impl Into<String>, field: Option<&str>) -> Self {
        Self {
            message: message.into(),
            field: field.map(str::to_owned),
        }
    }
}

impl fmt::Display for PeppolIdentifierError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for PeppolIdentifierError {}

fn endpoint_pattern(text: &str) -> bool {
    !text.is_empty()
        && text
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.' | b':'))
}

/// Validate and return a normalized scheme ID.
pub fn validate_scheme_id(
    scheme_id: Option<&str>,
    field: &str,
) -> Result<String, PeppolIdentifierError> {
    let Some(raw) = scheme_id.map(str::trim).filter(|s| !s.is_empty()) else {
        return Err(PeppolIdentifierError::new(
            "Participant scheme ID is required",
            Some(field),
        ));
    };
    let all_digits = raw.bytes().all(|b| b.is_ascii_digit());
    if !all_digits && !KNOWN_SCHEMES.contains(&raw) && !(raw.chars().count() <= 10 && all_digits) {
        return Err(PeppolIdentifierError::new(
            "Invalid participant scheme ID: must be numeric or known scheme (e.g. 0088, 9915)",
            Some(field),
        ));
    }
    Ok(raw.to_owned())
}

/// Validate and return a normalized endpoint ID.
pub fn validate_endpoint_id(
    endpoint_id: Option<&str>,
    field: &str,
) -> Result<String, PeppolIdentifierError> {
    let Some(raw) = endpoint_id.map(str::trim).filter(|s| !s.is_empty()) else {
        return Err(PeppolIdentifierError::new(
            "Participant endpoint ID is required",
            Some(field),
        ));
    };
    if raw.chars().count() > 200 {
        return Err(PeppolIdentifierError::new(
            "Endpoint ID must be at most 200 characters",
            Some(field),
        ));
    }
    if !endpoint_pattern(raw) {
        return Err(PeppolIdentifierError::new(
            "Endpoint ID may only contain letters, digits, and _ - . :",
            Some(field),
        ));
    }
    Ok(raw.to_owned())
}

pub type ParticipantIds = ((String, String), (String, String));

/// Validate sender and recipient identifiers.
pub fn validate_participant_identifiers(
    sender_endpoint_id: &str,
    sender_scheme_id: &str,
    recipient_endpoint_id: &str,
    recipient_scheme_id: &str,
) -> Result<ParticipantIds, PeppolIdentifierError> {
    let s_ep = validate_endpoint_id(Some(sender_endpoint_id), "sender_endpoint_id")?;
    let s_sch = validate_scheme_id(Some(sender_scheme_id), "sender_scheme_id")?;
    let r_ep = validate_endpoint_id(Some(recipient_endpoint_id), "recipient_endpoint_id")?;
    let r_sch = validate_scheme_id(Some(recipient_scheme_id), "recipient_scheme_id")?;
    Ok(((s_ep, s_sch), (r_ep, r_sch)))
}
