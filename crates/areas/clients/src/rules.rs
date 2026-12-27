//! The rules of clients and contacts, as app/models/client.py, contact.py and app/utils/permissions.py.

use serde::{Deserialize, Serialize};
use ts_rs::TS;
use twb_core::rusqlite::types::{
    FromSql, FromSqlError, FromSqlResult, ToSql, ToSqlOutput, ValueRef,
};
use twb_core::{Date, Error, Result, User};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
#[ts(rename = "ClientStatus")]
pub enum ClientStatus {
    Active,
    Inactive,
    /// The old program's data import and API schema allowed this status; it is not active.
    Archived,
}

impl ClientStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            ClientStatus::Active => "active",
            ClientStatus::Inactive => "inactive",
            ClientStatus::Archived => "archived",
        }
    }

    pub fn parse(text: &str) -> Result<ClientStatus> {
        match text.trim() {
            "active" => Ok(ClientStatus::Active),
            "inactive" => Ok(ClientStatus::Inactive),
            "archived" => Ok(ClientStatus::Archived),
            _ => Err(Error::field(
                "status",
                "Choose active, inactive or archived.",
            )),
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            ClientStatus::Active => "Active",
            ClientStatus::Inactive => "Inactive",
            ClientStatus::Archived => "Archived",
        }
    }
}

impl ToSql for ClientStatus {
    fn to_sql(&self) -> twb_core::rusqlite::Result<ToSqlOutput<'_>> {
        Ok(self.as_str().into())
    }
}

impl FromSql for ClientStatus {
    fn column_result(v: ValueRef<'_>) -> FromSqlResult<Self> {
        ClientStatus::parse(v.as_str()?).map_err(|e| FromSqlError::Other(Box::new(e)))
    }
}

/// The two statuses as the old `get_client_statuses` gives them.
pub fn statuses() -> Vec<(&'static str, &'static str)> {
    vec![
        (ClientStatus::Active.as_str(), ClientStatus::Active.label()),
        (
            ClientStatus::Inactive.as_str(),
            ClientStatus::Inactive.label(),
        ),
    ]
}

/// Trimmed text, or `None` when empty.
pub fn clean(text: &str) -> Option<String> {
    let t = text.trim();
    (!t.is_empty()).then(|| t.to_owned())
}

/// Trimmed text cut to `max` characters, as the old `sanitize_input(..., max_length=...)`.
pub fn clean_max(text: &str, max: usize) -> Option<String> {
    clean(text).map(|s| s.chars().take(max).collect())
}

pub fn clean_upper(text: &str) -> Option<String> {
    clean(text).map(|s| s.to_uppercase())
}

pub fn clean_upper_max(text: &str, max: usize) -> Option<String> {
    clean_max(text, max).map(|s| s.to_uppercase())
}

/// Two letters, as the old model cut country and provincia.
pub fn two_letters(text: &str) -> Option<String> {
    let s: String = text.trim().to_uppercase().chars().take(2).collect();
    (!s.is_empty()).then_some(s)
}

/// A plain check as the old validator: one @, a dot after it, no spaces.
pub fn valid_email(text: &str) -> bool {
    let t = text.trim();
    if t.len() > 254 || t.chars().any(char::is_whitespace) {
        return false;
    }
    let Some((local, domain)) = t.split_once('@') else {
        return false;
    };
    !local.is_empty() && !domain.is_empty() && domain.contains('.') && !domain.contains('@')
}

pub fn check_name(name: &str) -> Result<String> {
    let name = name.trim();
    if name.is_empty() {
        return Err(Error::field("name", "Client name is required"));
    }
    if name.chars().count() > 200 {
        return Err(Error::field(
            "name",
            "The name is too long (200 characters).",
        ));
    }
    Ok(name.to_owned())
}

pub fn check_email(email: Option<&str>) -> Result<Option<String>> {
    match email.map(str::trim).filter(|e| !e.is_empty()) {
        Some(e) if !valid_email(e) => Err(Error::field("email", "Invalid email address")),
        other => Ok(other.map(str::to_owned)),
    }
}

/// A reset day over 28 is taken and limited to 28, as the old client model did (a short month has
/// no 29th, 30th or 31st day).
pub fn check_reset_day(day: i64) -> Result<i64> {
    Ok(day.clamp(1, 28))
}

pub fn check_prepaid_hours(hours: Option<twb_core::Dec4>) -> Result<Option<twb_core::Dec4>> {
    match hours {
        Some(h) if h.is_negative() => Err(Error::field(
            "prepaid_hours_monthly",
            "Prepaid hours must be a positive number.",
        )),
        other => Ok(other),
    }
}

/// The custom domain as the old edit made it: no scheme, path or port.
pub fn normalize_domain(text: &str) -> Option<String> {
    let t = text.trim().to_lowercase();
    if t.is_empty() {
        return None;
    }
    let t = t.replace("https://", "").replace("http://", "");
    let host = t
        .split('/')
        .next()
        .unwrap_or("")
        .split(':')
        .next()
        .unwrap_or("")
        .trim()
        .to_owned();
    (!host.is_empty()).then_some(host)
}

/// Who may do what with a client, as app/utils/permissions.py.
pub fn can_create_client(user: &User) -> bool {
    user.is_admin || user.can("create_clients")
}

pub fn can_view_all_clients(user: &User) -> bool {
    user.is_admin || user.can_any(&["view_all_clients", "view_clients"])
}

pub fn can_edit_client(user: &User, created_by: Option<i64>) -> bool {
    user.is_admin
        || user.can_any(&["edit_all_clients", "edit_clients"])
        || (user.can("edit_own_clients") && created_by == Some(user.id))
}

pub fn can_delete_client(user: &User, created_by: Option<i64>) -> bool {
    user.is_admin
        || user.can_any(&["delete_all_clients", "delete_clients"])
        || (user.can("delete_own_clients") && created_by == Some(user.id))
}

pub fn has_any_edit_permission(user: &User) -> bool {
    user.is_admin || user.can_any(&["edit_clients", "edit_all_clients", "edit_own_clients"])
}

pub fn has_any_delete_permission(user: &User) -> bool {
    user.is_admin || user.can_any(&["delete_clients", "delete_all_clients", "delete_own_clients"])
}

/// The old `client_allows_billable`: a client is non-billable only when it is set that way.
pub fn client_allows_billable(client_billable: Option<bool>) -> bool {
    client_billable.unwrap_or(true)
}

/// The old `resolve_default_billable`: a non-billable client always wins; else an explicit request;
/// else the project; else the client; else true.
pub fn resolve_default_billable(
    client_billable: Option<bool>,
    project_billable: Option<bool>,
    requested: Option<bool>,
) -> bool {
    if !client_allows_billable(client_billable) {
        return false;
    }
    if let Some(r) = requested {
        return r;
    }
    if let Some(p) = project_billable {
        return p;
    }
    client_allows_billable(client_billable)
}

/// The old `enforce_project_billable`.
pub fn enforce_project_billable(client_billable: bool, project_billable: bool) -> bool {
    client_allows_billable(Some(client_billable)) && project_billable
}

/// The start of the prepaid cycle that holds `today`, reset on `reset_day` (1 to 28).
pub fn prepaid_month_start(today: Date, reset_day: i64) -> Date {
    let day = reset_day.clamp(1, 28) as u32;
    if today.day() >= day {
        Date::new(today.year(), today.month(), day).unwrap_or(today)
    } else {
        let (year, month) = if today.month() == 1 {
            (today.year() - 1, 12)
        } else {
            (today.year(), today.month() - 1)
        };
        Date::new(year, month, day).unwrap_or(today)
    }
}

/// A rendered URL of a link template, as LinkTemplate.render_url.
pub fn render_link_url(template: &str, value: &str) -> Option<String> {
    if value.is_empty() {
        return None;
    }
    if template.contains("{value}") {
        Some(template.replace("{value}", value))
    } else if template.contains("%value%") {
        Some(template.replace("%value%", value))
    } else {
        None
    }
}

/// The label of a legal entity: "Name · Country".
pub fn client_entity_label(legal_name: &str, country: Option<&str>) -> String {
    [Some(legal_name), country]
        .into_iter()
        .flatten()
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(" · ")
}

/// The old `should_send_email` of the portal notification preferences.
pub fn should_send_email(email_enabled: bool, kind: &str, pref: impl Fn(&str) -> bool) -> bool {
    email_enabled && pref(kind)
}

/// The file size text of an attachment ("12 B", "2.5 KB", "1.2 MB").
pub fn file_size_display(bytes: i64) -> String {
    if bytes < 1024 {
        format!("{bytes} B")
    } else if bytes < 1024 * 1024 {
        format!("{} KB", kb_of(bytes))
    } else {
        format!("{} MB", mb_of(bytes))
    }
}

/// Kilobytes with two decimals, without floats.
pub fn kb_of(bytes: i64) -> twb_core::Dec4 {
    let hundredths = (bytes as i128 * 100 + 512) / 1024;
    twb_core::Dec4::from_raw((hundredths * 100) as i64)
        .round_to(2)
        .unwrap_or(twb_core::Dec4::ZERO)
}

/// Megabytes with two decimals, without floats.
pub fn mb_of(bytes: i64) -> twb_core::Dec4 {
    let hundredths = (bytes as i128 * 100 + 524_288) / 1_048_576;
    twb_core::Dec4::from_raw((hundredths * 100) as i64)
        .round_to(2)
        .unwrap_or(twb_core::Dec4::ZERO)
}

/// The old `ClientAttachment.file_extension`.
pub fn file_extension(name: &str) -> String {
    match name.rsplit_once('.') {
        Some((_, ext)) => format!(".{}", ext.to_lowercase()),
        None => String::new(),
    }
}

pub fn is_image(name: &str) -> bool {
    matches!(
        file_extension(name).as_str(),
        ".jpg" | ".jpeg" | ".png" | ".gif" | ".webp" | ".svg"
    )
}

pub fn is_pdf(name: &str) -> bool {
    file_extension(name) == ".pdf"
}

pub fn is_document(name: &str) -> bool {
    matches!(
        file_extension(name).as_str(),
        ".doc" | ".docx" | ".txt" | ".rtf"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_is_cleaned_as_before() {
        assert_eq!(clean("  Acme  "), Some("Acme".to_owned()));
        assert_eq!(clean("   "), None);
        assert_eq!(two_letters(" at "), Some("AT".to_owned()));
        assert_eq!(two_letters("italy"), Some("IT".to_owned()));
        assert_eq!(
            normalize_domain("https://Portal.Acme.com:443/path"),
            Some("portal.acme.com".to_owned())
        );
        assert_eq!(normalize_domain("  "), None);
        assert!(valid_email("a@b.co"));
        assert!(!valid_email("a b@c.co"));
        assert!(!valid_email("nope"));
    }

    #[test]
    fn billable_rules_follow_the_old_program() {
        assert!(client_allows_billable(None));
        assert!(!client_allows_billable(Some(false)));
        // A non-billable client wins over an explicit request.
        assert!(!resolve_default_billable(
            Some(false),
            Some(true),
            Some(true)
        ));
        assert!(resolve_default_billable(
            Some(true),
            Some(false),
            Some(true)
        ));
        assert!(!resolve_default_billable(Some(true), Some(false), None));
        assert!(resolve_default_billable(Some(true), None, None));
        assert!(resolve_default_billable(None, None, None));
        assert!(!enforce_project_billable(false, true));
        assert!(enforce_project_billable(true, true));
    }

    #[test]
    fn the_prepaid_cycle_starts_on_the_reset_day() {
        let d = |s: &str| Date::parse(s).unwrap();
        assert_eq!(prepaid_month_start(d("2026-03-04"), 1), d("2026-03-01"));
        assert_eq!(prepaid_month_start(d("2026-03-04"), 10), d("2026-02-10"));
        assert_eq!(prepaid_month_start(d("2026-01-02"), 15), d("2025-12-15"));
        assert_eq!(prepaid_month_start(d("2026-03-10"), 10), d("2026-03-10"));
    }

    #[test]
    fn files_are_sized_and_typed_as_before() {
        assert_eq!(file_size_display(512), "512 B");
        assert_eq!(file_size_display(2048), "2 KB");
        assert_eq!(file_size_display(1024 * 1024 * 2), "2 MB");
        assert!(is_image("Photo.JPG"));
        assert!(is_pdf("doc.pdf"));
        assert!(is_document("letter.docx"));
        assert!(!is_document("sheet.xlsx"));
        assert_eq!(
            render_link_url("https://x.test/{value}", "42"),
            Some("https://x.test/42".to_owned())
        );
        assert_eq!(
            render_link_url("https://x.test/%value%", "42"),
            Some("https://x.test/42".to_owned())
        );
        assert_eq!(render_link_url("https://x.test/", "42"), None);
    }

    #[test]
    fn statuses_are_listed() {
        assert_eq!(statuses().len(), 2);
        assert_eq!(ClientStatus::Active.label(), "Active");
        assert_eq!(ClientStatus::Inactive.label(), "Inactive");
        assert_eq!(
            ClientStatus::parse("inactive").unwrap().as_str(),
            "inactive"
        );
        assert_eq!(
            ClientStatus::parse("archived").unwrap().as_str(),
            "archived"
        );
        assert_eq!(ClientStatus::Archived.label(), "Archived");
        assert_eq!(client_entity_label("Acme AG", Some("AT")), "Acme AG · AT");
        assert_eq!(client_entity_label("Acme AG", None), "Acme AG");
    }
}
