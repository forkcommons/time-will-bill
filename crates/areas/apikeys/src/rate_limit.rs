//! Per-key API rate limits: 100 calls a minute and 1000 an hour by default, as the old program.
//!
//! Core checks every call of an API key before a handler runs, with these limits. This module keeps
//! the old diagnostic helpers (`consume_api_token_rate_limit`, `check_token_rate_limit`) and reads the
//! declared settings for areas or tests that need the numbers.

use std::collections::HashMap;
use std::sync::Mutex;

use twb_core::{Instant, Reader, Result};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    pub per_minute: i64,
    pub per_hour: i64,
}

impl Limits {
    pub fn from_reader(r: &Reader) -> Result<Limits> {
        Ok(Limits {
            per_minute: r.setting::<i64>("api_token_rate_limit_per_minute")?.max(1),
            per_hour: r.setting::<i64>("api_token_rate_limit_per_hour")?.max(1),
        })
    }
}

/// The table `consume_api_token_rate_limit` of the old program returned.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RateLimitInfo {
    pub limit_minute: i64,
    pub limit_hour: i64,
    pub remaining_minute: i64,
    pub remaining_hour: i64,
    pub retry_after_seconds: Option<i64>,
}

/// The table `check_token_rate_limit` returned.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CheckInfo {
    pub allowed: bool,
    pub remaining: i64,
    pub remaining_hour: i64,
    pub reset_at: Instant,
}

#[derive(Debug, Clone, Copy)]
struct Bucket {
    minute_epoch: i64,
    minute_count: i64,
    hour_epoch: i64,
    hour_count: i64,
}

/// The process-local counter of the old program, with a fixed minute and hour window.
pub struct RateLimiter {
    limits: Limits,
    buckets: Mutex<HashMap<i64, Bucket>>,
}

impl RateLimiter {
    pub fn new(limits: Limits) -> RateLimiter {
        RateLimiter {
            limits,
            buckets: Mutex::new(HashMap::new()),
        }
    }

    pub fn limits(&self) -> Limits {
        self.limits
    }

    /// Counts one call of this key. `allowed` is false when this call goes over a limit.
    pub fn consume(&self, token_id: i64, now: Instant) -> (bool, RateLimitInfo) {
        let seconds = now.unix();
        let minute_epoch = seconds.div_euclid(60);
        let hour_epoch = seconds.div_euclid(3600);
        let per_minute = self.limits.per_minute;
        let per_hour = self.limits.per_hour;
        let mut all = self
            .buckets
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        // Drop old windows, so that a long run does not keep keys that stopped calling.
        all.retain(|_, b| b.hour_epoch == hour_epoch);
        let bucket = all.entry(token_id).or_insert(Bucket {
            minute_epoch,
            minute_count: 0,
            hour_epoch,
            hour_count: 0,
        });
        if bucket.minute_epoch != minute_epoch {
            bucket.minute_epoch = minute_epoch;
            bucket.minute_count = 0;
        }
        if bucket.hour_epoch != hour_epoch {
            bucket.hour_epoch = hour_epoch;
            bucket.hour_count = 0;
        }
        bucket.minute_count += 1;
        bucket.hour_count += 1;
        let (minute_count, hour_count) = (bucket.minute_count, bucket.hour_count);
        if minute_count > per_minute {
            return (
                false,
                RateLimitInfo {
                    limit_minute: per_minute,
                    limit_hour: per_hour,
                    remaining_minute: 0,
                    remaining_hour: (per_hour - hour_count).max(0),
                    retry_after_seconds: Some((60 - seconds.rem_euclid(60)).max(1)),
                },
            );
        }
        if hour_count > per_hour {
            return (
                false,
                RateLimitInfo {
                    limit_minute: per_minute,
                    limit_hour: per_hour,
                    remaining_minute: (per_minute - minute_count).max(0),
                    remaining_hour: 0,
                    retry_after_seconds: Some((3600 - seconds.rem_euclid(3600)).max(1)),
                },
            );
        }
        (
            true,
            RateLimitInfo {
                limit_minute: per_minute,
                limit_hour: per_hour,
                remaining_minute: (per_minute - minute_count).max(0),
                remaining_hour: (per_hour - hour_count).max(0),
                retry_after_seconds: None,
            },
        )
    }

    /// `check_token_rate_limit`: consumes one call and reports what is left.
    pub fn check(&self, token_id: i64, now: Instant) -> CheckInfo {
        let (allowed, info) = self.consume(token_id, now);
        CheckInfo {
            allowed,
            remaining: info.remaining_minute,
            remaining_hour: info.remaining_hour,
            reset_at: now.add_seconds(3600),
        }
    }
}
