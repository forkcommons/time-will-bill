//! One-use storage supplied by the caller.
//!
//! The old program gets single use from python3-saml's per-process state. A
//! new program runs more than one worker and keeps its database, so the
//! caller gives a store here: a SQLite table, for example.

use std::collections::HashMap;
use std::time::SystemTime;

use saml_rs::{ReplayCache, ReplayKey, SamlError};

/// Why a one-use store could not record a key.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StoreError {
    /// The key is already in the store and has not expired. The string is the
    /// key that collided.
    AlreadyUsed(String),
    /// The store could not be reached or is full.
    Unavailable(String),
}

/// A caller-owned store of single-use SAML keys.
///
/// The key is a short namespaced string, for example `response_id:_abc`,
/// `assertion_id:_def`, `logout_request_id:_ghi`. A store must reject a key
/// that is still present and store a new key until `expires_at`. A key whose
/// `expires_at` is not after now may be dropped.
pub trait OneUseStore {
    /// Reject a live duplicate, otherwise store `key` until `expires_at`.
    fn check_and_store(&mut self, key: &str, expires_at: SystemTime) -> Result<(), StoreError>;

    /// Check and store several keys as one action where the store can do it.
    ///
    /// The default checks and stores them in order. A key that is already
    /// present is a duplicate.
    fn check_and_store_many(&mut self, entries: &[(&str, SystemTime)]) -> Result<(), StoreError> {
        for (key, expires_at) in entries {
            self.check_and_store(key, *expires_at)?;
        }
        Ok(())
    }
}

/// A ready store in memory, for a single process and for tests.
///
/// State is lost on restart. Use a database-backed store when more than one
/// worker or process checks replies.
pub struct MemoryStore {
    entries: HashMap<String, SystemTime>,
    clock: Box<dyn Fn() -> SystemTime + Send + Sync>,
    max_entries: Option<usize>,
}

impl std::fmt::Debug for MemoryStore {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MemoryStore")
            .field("stored", &self.entries.len())
            .field("max_entries", &self.max_entries)
            .finish()
    }
}

impl Default for MemoryStore {
    fn default() -> Self {
        Self::new()
    }
}

impl MemoryStore {
    /// An empty store that reads the system clock.
    pub fn new() -> Self {
        Self::with_clock(SystemTime::now)
    }

    /// An empty store that always reads `now`, for a fixed test clock.
    pub fn at_fixed(now: SystemTime) -> Self {
        Self::with_clock(move || now)
    }

    /// An empty store with a caller-supplied clock.
    pub fn with_clock(clock: impl Fn() -> SystemTime + Send + Sync + 'static) -> Self {
        Self {
            entries: HashMap::new(),
            clock: Box::new(clock),
            max_entries: None,
        }
    }

    /// Cap the number of live keys. Zero refuses every new live key.
    pub fn with_max_entries(mut self, max_entries: usize) -> Self {
        self.max_entries = Some(max_entries);
        self
    }

    fn prune(&mut self, now: SystemTime) {
        self.entries.retain(|_, expires_at| *expires_at > now);
    }
}

impl OneUseStore for MemoryStore {
    fn check_and_store(&mut self, key: &str, expires_at: SystemTime) -> Result<(), StoreError> {
        let now = (self.clock)();
        self.prune(now);
        if self.entries.contains_key(key) {
            return Err(StoreError::AlreadyUsed(key.to_string()));
        }
        if let Some(max) = self.max_entries {
            if self.entries.len() >= max {
                return Err(StoreError::Unavailable("memory store is full".into()));
            }
        }
        self.entries.insert(key.to_string(), expires_at);
        Ok(())
    }

    fn check_and_store_many(&mut self, entries: &[(&str, SystemTime)]) -> Result<(), StoreError> {
        let now = (self.clock)();
        self.prune(now);
        for (key, _) in entries {
            if self.entries.contains_key(*key) {
                return Err(StoreError::AlreadyUsed((*key).to_string()));
            }
        }
        if let Some(max) = self.max_entries {
            if self.entries.len() + entries.len() > max {
                return Err(StoreError::Unavailable("memory store is full".into()));
            }
        }
        for (key, expires_at) in entries {
            self.entries.insert((*key).to_string(), *expires_at);
        }
        Ok(())
    }
}

/// Adapter from our small store trait to saml-rs's replay cache.
pub(crate) struct StoreAdapter<'a> {
    store: &'a mut dyn OneUseStore,
    now: SystemTime,
}

impl<'a> StoreAdapter<'a> {
    pub(crate) fn new(store: &'a mut dyn OneUseStore, now: SystemTime) -> Self {
        Self { store, now }
    }
}

impl ReplayCache for StoreAdapter<'_> {
    fn check_and_store(&mut self, key: ReplayKey, expires_at: SystemTime) -> Result<(), SamlError> {
        let cache_key = key.cache_key();
        match self.store.check_and_store(&cache_key, expires_at) {
            Ok(()) => Ok(()),
            Err(StoreError::AlreadyUsed(_)) => Err(SamlError::ReplayDetected { key }),
            Err(StoreError::Unavailable(reason)) => {
                Err(SamlError::replay_cache_unavailable(reason))
            }
        }
    }

    fn check_and_store_sso(
        &mut self,
        response: (ReplayKey, SystemTime),
        assertions: Vec<(ReplayKey, SystemTime)>,
    ) -> Result<(), SamlError> {
        let fallback_key = response.0.clone();
        let keys: Vec<(String, SystemTime, ReplayKey)> = assertions
            .into_iter()
            .chain(std::iter::once(response))
            .map(|(key, expires_at)| (key.cache_key(), expires_at, key))
            .collect();
        let entries: Vec<(&str, SystemTime)> = keys
            .iter()
            .map(|(key, expires_at, _)| (key.as_str(), *expires_at))
            .collect();
        match self.store.check_and_store_many(&entries) {
            Ok(()) => Ok(()),
            Err(StoreError::AlreadyUsed(collided)) => {
                let key = keys
                    .into_iter()
                    .find(|(cache_key, _, _)| *cache_key == collided)
                    .map(|(_, _, key)| key)
                    .unwrap_or(fallback_key);
                Err(SamlError::ReplayDetected { key })
            }
            Err(StoreError::Unavailable(reason)) => {
                Err(SamlError::replay_cache_unavailable(reason))
            }
        }
    }

    fn check_and_store_live(
        &mut self,
        key: ReplayKey,
        expires_at: SystemTime,
    ) -> Result<(), SamlError> {
        if expires_at <= self.now {
            return Err(SamlError::replay_expired());
        }
        self.check_and_store(key, expires_at)
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    fn at(seconds: u64) -> SystemTime {
        SystemTime::UNIX_EPOCH + Duration::from_secs(1_800_000_000 + seconds)
    }

    #[test]
    fn memory_store_rejects_a_live_duplicate() {
        let now = at(0);
        let mut store = MemoryStore::at_fixed(now);
        let expires = now + Duration::from_secs(300);
        assert_eq!(store.check_and_store("assertion_id:_a", expires), Ok(()));
        assert_eq!(
            store.check_and_store("assertion_id:_a", expires),
            Err(StoreError::AlreadyUsed("assertion_id:_a".to_string()))
        );
    }

    #[test]
    fn memory_store_forgets_expired_keys() {
        let now = at(0);
        let mut store = MemoryStore::at_fixed(now);
        // A key whose expiry is not after now is not live.
        assert_eq!(store.check_and_store("k", now), Ok(()));
        assert_eq!(store.check_and_store("k", now), Ok(()));
    }

    #[test]
    fn memory_store_many_is_all_or_nothing() {
        let now = at(0);
        let mut store = MemoryStore::at_fixed(now);
        let expires = now + Duration::from_secs(300);
        assert_eq!(store.check_and_store("a", expires), Ok(()));
        assert_eq!(
            store.check_and_store_many(&[("b", expires), ("a", expires)]),
            Err(StoreError::AlreadyUsed("a".to_string()))
        );
        assert_eq!(store.check_and_store("b", expires), Ok(()));
    }

    #[test]
    fn full_memory_store_reports_unavailable() {
        let now = at(0);
        let mut store = MemoryStore::at_fixed(now).with_max_entries(1);
        let expires = now + Duration::from_secs(300);
        assert_eq!(store.check_and_store("a", expires), Ok(()));
        assert!(matches!(
            store.check_and_store("b", expires),
            Err(StoreError::Unavailable(_))
        ));
    }
}
