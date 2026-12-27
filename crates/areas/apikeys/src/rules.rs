//! Rules of API keys: which scopes exist, what a person may give to a key, and when a key is valid.

use std::collections::HashSet;

use serde::Serialize;
use ts_rs::TS;
use twb_core::{Error, Instant, Result, User};

/// One scope, as the screen shows it. `label` is English text; the screen translates it.
#[derive(Debug, Clone, Serialize, TS)]
pub struct ScopeOption {
    pub value: String,
    pub label: String,
}

const SCOPES: &[(&str, &str)] = &[
    ("*", "All scopes (administrators only)"),
    ("read:*", "Read access to all resources"),
    ("write:*", "Write access to all resources"),
    ("admin:*", "Administrative access to all resources"),
    ("admin:all", "Full administrative access"),
    ("read:projects", "View projects"),
    ("write:projects", "Create and change projects"),
    ("read:time_entries", "View time entries"),
    ("write:time_entries", "Create and change time entries"),
    ("read:invoices", "View bills and billing data"),
    ("write:invoices", "Create and change bills"),
    ("read:clients", "View clients"),
    ("write:clients", "Create and change clients"),
    ("read:tasks", "View tasks"),
    ("write:tasks", "Create and change tasks"),
    ("read:reports", "View reports"),
    ("write:reports", "Create and change reports"),
    ("read:deals", "View deals"),
    ("write:deals", "Create and change deals"),
    ("read:leads", "View leads"),
    ("write:leads", "Create and change leads"),
    ("read:contacts", "View contacts"),
    ("write:contacts", "Create and change contacts"),
    ("read:payments", "View payments"),
    ("write:payments", "Create and change payments"),
    ("read:expenses", "View expenses"),
    ("write:expenses", "Create and change expenses"),
    ("read:time_approvals", "View time approvals"),
    ("write:time_approvals", "Approve and reject time"),
    ("read:inventory", "View inventory"),
    ("write:inventory", "Change inventory"),
    ("read:comments", "View comments"),
    ("write:comments", "Create and change comments"),
    ("read:mileage", "View mileage"),
    ("write:mileage", "Create and change mileage"),
    ("read:per_diem", "View per diem"),
    ("write:per_diem", "Create and change per diem"),
    ("read:calendar", "View calendar events"),
    ("write:calendar", "Create and change calendar events"),
    ("read:budget_alerts", "View budget alerts"),
    (
        "write:budget_alerts",
        "Create and acknowledge budget alerts",
    ),
    ("read:recurring_invoices", "View recurring bills"),
    (
        "write:recurring_invoices",
        "Create and change recurring bills",
    ),
    ("read:users", "View people"),
    ("read:webhooks", "View webhooks"),
    ("write:webhooks", "Create and change webhooks"),
    ("read:ai", "Use the AI helper read context"),
    ("write:ai", "Chat with the AI helper and confirm actions"),
    ("read:filters", "View saved filters"),
    ("write:filters", "Create and change saved filters"),
    ("read:quotes", "View quotes"),
    ("write:quotes", "Create and change quotes"),
    ("portal:read", "Read the client portal"),
    ("portal:write", "Write for the client portal"),
    ("portal:all", "Full client portal access"),
];

/// Every scope the old program allowed, plus the scopes its screens offered and its doors needed.
pub fn scope_options() -> Vec<ScopeOption> {
    SCOPES
        .iter()
        .map(|(value, label)| ScopeOption {
            value: (*value).to_owned(),
            label: (*label).to_owned(),
        })
        .collect()
}

pub fn valid_scope(value: &str) -> bool {
    SCOPES.iter().any(|(name, _)| *name == value)
}

/// Splits a comma-separated text or a list into scope names, in order, without repeats.
pub fn split_scopes(raw: &str) -> Vec<String> {
    let mut seen = HashSet::new();
    raw.split([',', ' ', '\n', '\r', '\t'])
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .filter(|s| seen.insert((*s).to_owned()))
        .map(str::to_owned)
        .collect()
}

pub fn join_scopes(scopes: &[String]) -> String {
    split_scopes(&scopes.join(",")).join(",")
}

/// `validate_scopes` of the old service: the valid flag and the names that are not known.
pub fn validate_scopes(raw: &str) -> (bool, Vec<String>) {
    let invalid: Vec<String> = split_scopes(raw)
        .into_iter()
        .filter(|s| !valid_scope(s))
        .collect();
    (invalid.is_empty(), invalid)
}

/// `cap_scopes_for_user`: a non-admin key never carries an admin scope, and a client portal key
/// carries only read scopes.
pub fn cap_scopes_for_user(user: &User, raw: &str) -> String {
    let parts = split_scopes(raw);
    if parts.is_empty() {
        return String::new();
    }
    if user.is_admin {
        return parts.join(",");
    }
    let portal = user.portal_only || (user.client_portal_enabled && user.client_id.is_some());
    let capped: Vec<String> = parts
        .into_iter()
        .filter(|s| !(s == "admin:all" || s == "*" || s.starts_with("admin:")))
        .filter(|s| !portal || (s.starts_with("read:") && !s.starts_with("write:")))
        .collect();
    capped.join(",")
}

/// `scopes_allowed_for_token_owner`: checks the list and returns what may be stored.
/// Only an administrator may give an administrative scope, and a person who is not an
/// administrator may never make a key for an administrator.
pub fn scopes_allowed_for_token_owner(actor: &User, target: &User, raw: &str) -> Result<String> {
    let (valid, invalid) = validate_scopes(raw);
    if !valid {
        return Err(Error::field(
            "scopes",
            format!("Invalid scopes: {}", invalid.join(", ")),
        ));
    }
    let parts = split_scopes(raw);
    if parts.is_empty() {
        return Err(Error::field("scopes", "At least one scope is required"));
    }
    if !actor.is_admin
        && parts
            .iter()
            .any(|s| s == "admin:all" || s == "*" || s.starts_with("admin:"))
    {
        return Err(Error::field(
            "scopes",
            "Only admins can create tokens with admin scopes",
        ));
    }
    if !actor.is_admin && target.is_admin {
        return Err(Error::forbidden());
    }
    let capped = cap_scopes_for_user(target, raw);
    if capped.is_empty() {
        return Err(Error::field(
            "scopes",
            "No permitted scopes remain for this user",
        ));
    }
    Ok(capped)
}

/// The status the old screen showed: active, expired, or inactive.
pub fn token_status(is_active: bool, expires_at: Option<Instant>, now: Instant) -> &'static str {
    if expires_at.is_some_and(|at| at <= now) {
        "expired"
    } else if is_active {
        "active"
    } else {
        "inactive"
    }
}

/// The end of a key: none for no expiry (or days 0), else the number of days from now.
pub fn expires_at(now: Instant, days: Option<i64>) -> Option<Instant> {
    match days {
        Some(d) if d != 0 => Some(now.add_seconds(d.saturating_mul(86_400))),
        _ => None,
    }
}
