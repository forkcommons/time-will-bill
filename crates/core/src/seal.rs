//! Secrets in the database are sealed with a key that lies beside it, in the data folder.

use std::io::Write;
use std::path::Path;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use chacha20poly1305::aead::{Aead, AeadCore, OsRng};
use chacha20poly1305::{KeyInit, XChaCha20Poly1305, XNonce};
use hmac::{Hmac, Mac};
use rand::RngCore;
use sha2::{Digest, Sha256};

use crate::error::{Error, Result};

const PREFIX: &str = "sealed:v1:";

#[derive(Clone)]
pub struct Sealer([u8; 32]);

pub(crate) fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

impl Sealer {
    /// The key as raw bytes, for the fingerprint and for a copy to keep elsewhere.
    pub fn from_bytes(key: [u8; 32]) -> Sealer {
        Sealer(key)
    }

    /// A short name for this key: a hash of the key, not the key. A backup keeps it, so that a
    /// restore can tell whether the same key is here.
    pub fn fingerprint(&self) -> String {
        hex(&Sha256::digest(self.0))
    }

    /// The fingerprint of the bytes of a `secret.key` file.
    pub fn fingerprint_of(bytes: &[u8]) -> String {
        hex(&Sha256::digest(bytes))
    }

    /// Reads `<dir>/secret.key`; makes it on the first start.
    pub fn load_or_create(dir: &Path) -> Result<Sealer> {
        let path = dir.join("secret.key");
        let mut key = [0u8; 32];
        rand::thread_rng().fill_bytes(&mut key);
        let mut options = std::fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        match options.open(&path) {
            Ok(mut f) => {
                f.write_all(&key)?;
                f.sync_all()?;
                Ok(Sealer(key))
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                let bytes = std::fs::read(&path)?;
                bytes.try_into().map(Sealer).map_err(|_| {
                    Error::internal(format!(
                        "{} is damaged: it must have 32 bytes",
                        path.display()
                    ))
                })
            }
            Err(e) => Err(e.into()),
        }
    }

    pub fn seal(&self, text: &str) -> Result<String> {
        let nonce = XChaCha20Poly1305::generate_nonce(&mut OsRng);
        let sealed = XChaCha20Poly1305::new(&self.0.into())
            .encrypt(&nonce, text.as_bytes())
            .map_err(|_| Error::internal("sealing failed"))?;
        let mut all = nonce.to_vec();
        all.extend(sealed);
        Ok(format!("{PREFIX}{}", STANDARD.encode(all)))
    }

    /// Text without the seal mark is returned as it is (a value from before it was sealed).
    pub fn open(&self, stored: &str) -> Result<String> {
        let Some(data) = stored.strip_prefix(PREFIX) else {
            return Ok(stored.to_owned());
        };
        let bad = || {
            Error::internal(
                "a sealed value cannot be opened: the key file does not fit the database",
            )
        };
        let data = STANDARD.decode(data).map_err(|_| bad())?;
        if data.len() < 24 {
            return Err(bad());
        }
        let (nonce, sealed) = data.split_at(24);
        let text = XChaCha20Poly1305::new(&self.0.into())
            .decrypt(XNonce::from_slice(nonce), sealed)
            .map_err(|_| bad())?;
        String::from_utf8(text).map_err(|_| bad())
    }

    /// A keyed hash, hex. For values that are looked up but must not be readable, and for signed links.
    pub fn mac(&self, data: &str) -> String {
        let mut mac =
            <Hmac<Sha256> as Mac>::new_from_slice(&self.0).expect("HMAC takes any key length");
        mac.update(data.as_bytes());
        hex(&mac.finalize().into_bytes())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sealed_value_opens_only_with_the_same_key() {
        let a = Sealer([1; 32]);
        let sealed = a.seal("hello").unwrap();
        assert!(!sealed.contains("hello"));
        assert_ne!(sealed, a.seal("hello").unwrap());
        assert_eq!(a.open(&sealed).unwrap(), "hello");
        assert!(Sealer([2; 32]).open(&sealed).is_err());
        assert_eq!(a.open("plain").unwrap(), "plain");
    }
}
