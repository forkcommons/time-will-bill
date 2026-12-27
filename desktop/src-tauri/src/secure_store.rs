//! Secure credential storage backed by the OS keychain (`keyring`) with an
//! explicit key allowlist and an in-memory implementation for unit tests.

use std::collections::HashMap;
use std::sync::Mutex;

const SERVICE_NAME: &str = "org.forkcommons.timewillbill.desktop";

pub const ALLOWED_STORE_KEYS: &[&str] = &[
    "server_url",
    "api_token",
    "api_token_server_url",
    "username",
    "theme_mode",
    "locale",
    "auto_sync",
    "sync_interval",
    "minimize_to_tray",
    "global_shortcuts",
    "activity_tracker_enabled",
    "activity_tracker_interval_sec",
    "activity_tracker_exclusions",
    "activity_tracker_retention_days",
];

pub fn is_allowed_key(key: &str) -> bool {
    ALLOWED_STORE_KEYS.contains(&key)
}

pub trait SecretStore: Send + Sync {
    fn get(&self, key: &str) -> Result<Option<String>, String>;
    fn set(&self, key: &str, value: &str) -> Result<(), String>;
    fn delete(&self, key: &str) -> Result<(), String>;
    fn clear(&self) -> Result<(), String>;
}

pub struct KeyringStore;

impl KeyringStore {
    fn entry(key: &str) -> Result<keyring::Entry, String> {
        if !is_allowed_key(key) {
            return Err(format!("disallowed store key: {key}"));
        }
        keyring::Entry::new(SERVICE_NAME, key).map_err(|e| format!("keyring error: {e}"))
    }
}

impl SecretStore for KeyringStore {
    fn get(&self, key: &str) -> Result<Option<String>, String> {
        let entry = Self::entry(key)?;
        match entry.get_password() {
            Ok(v) => Ok(Some(v)),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(e) => Err(format!("keyring read failed: {e}")),
        }
    }

    fn set(&self, key: &str, value: &str) -> Result<(), String> {
        let entry = Self::entry(key)?;
        entry
            .set_password(value)
            .map_err(|e| format!("keyring write failed: {e}"))
    }

    fn delete(&self, key: &str) -> Result<(), String> {
        let entry = Self::entry(key)?;
        match entry.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(e) => Err(format!("keyring delete failed: {e}")),
        }
    }

    fn clear(&self) -> Result<(), String> {
        for key in ALLOWED_STORE_KEYS {
            let _ = self.delete(key);
        }
        Ok(())
    }
}

#[derive(Default)]
pub struct MemoryStore {
    data: Mutex<HashMap<String, String>>,
}

impl SecretStore for MemoryStore {
    fn get(&self, key: &str) -> Result<Option<String>, String> {
        if !is_allowed_key(key) {
            return Err(format!("disallowed store key: {key}"));
        }
        let guard = self.data.lock().map_err(|_| "lock poisoned".to_owned())?;
        Ok(guard.get(key).cloned())
    }

    fn set(&self, key: &str, value: &str) -> Result<(), String> {
        if !is_allowed_key(key) {
            return Err(format!("disallowed store key: {key}"));
        }
        let mut guard = self.data.lock().map_err(|_| "lock poisoned".to_owned())?;
        guard.insert(key.to_owned(), value.to_owned());
        Ok(())
    }

    fn delete(&self, key: &str) -> Result<(), String> {
        if !is_allowed_key(key) {
            return Err(format!("disallowed store key: {key}"));
        }
        let mut guard = self.data.lock().map_err(|_| "lock poisoned".to_owned())?;
        guard.remove(key);
        Ok(())
    }

    fn clear(&self) -> Result<(), String> {
        let mut guard = self.data.lock().map_err(|_| "lock poisoned".to_owned())?;
        guard.clear();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn enforces_allowlist_and_round_trips_values() {
        let store = MemoryStore::default();
        assert!(store.set("api_token", "tt_secret").is_ok());
        assert_eq!(
            store.get("api_token").unwrap(),
            Some("tt_secret".to_owned())
        );
        assert!(store.set("evil_key", "bad").is_err());
        assert!(store.get("evil_key").is_err());
        store.delete("api_token").unwrap();
        assert_eq!(store.get("api_token").unwrap(), None);
        store.set("server_url", "http://127.0.0.1:8088").unwrap();
        store.clear().unwrap();
        assert_eq!(store.get("server_url").unwrap(), None);
    }
}
