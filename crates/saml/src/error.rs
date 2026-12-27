//! Errors returned by this crate.

use saml_rs::SamlError;

/// A SAML setting is missing or wrong, or a SAML message failed a check.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// The settings do not form a usable SAML configuration.
    #[error("SAML settings are not valid: {0}")]
    Settings(String),
    /// A SAML message failed a check (signature, audience, time, replay, ...).
    #[error("SAML check failed: {0}")]
    Saml(#[from] SamlError),
    /// A reply without a pending request arrived, and IdP-initiated login is
    /// turned off.
    #[error("IdP-initiated login is not allowed")]
    IdpInitiatedNotAllowed,
    /// The pending login request (its `ID` / `InResponseTo`) was already
    /// completed once.
    #[error("the login request was already used")]
    AlreadyUsed,
    /// A message exceeded one of the library's XML or decryption limits
    /// before the tree scanner or the decryptor ran.
    #[error("{limit} limit exceeded (maximum {maximum})")]
    Limit {
        /// Limit that stopped reading.
        limit: saml_rs::ResourceLimit,
        /// Largest value the limit accepts.
        maximum: usize,
    },
}

impl Error {
    /// True when a reply or message was already used (replay).
    pub fn is_replay(&self) -> bool {
        matches!(
            self,
            Self::AlreadyUsed | Self::Saml(SamlError::ReplayDetected { .. })
        )
    }
}
