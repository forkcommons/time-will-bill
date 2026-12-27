//! The rules of comments, attachments, custom fields, link templates and mentions, as the old program.

use std::collections::{BTreeMap, BTreeSet};

use serde::Serialize;
use twb_core::serde_json::Value;

/// The kinds of thing a custom field can be attached to, as `ALLOWED_CUSTOM_FIELD_ENTITY_TYPES`.
pub const ENTITY_TYPES: [&str; 4] = ["client", "project", "task", "time_entry"];

pub fn valid_entity_type(text: &str) -> bool {
    ENTITY_TYPES.contains(&text)
}

/// Letters, numbers and underscores only, with at least one letter or number.
pub fn valid_field_key(key: &str) -> bool {
    !key.is_empty()
        && key.chars().any(|c| c.is_alphanumeric())
        && key.chars().all(|c| c.is_alphanumeric() || c == '_')
}

/// The lowercase ending of a file name, with the dot, as `os.path.splitext(name)[1].lower()`.
pub fn file_extension(name: &str) -> String {
    let base = name.rsplit(['/', '\\']).next().unwrap_or(name);
    match base.rfind('.') {
        // A name that starts with a dot and has no other dot has no ending.
        Some(i) if i > 0 && base[..i].chars().any(|c| c != '.') => base[i..].to_ascii_lowercase(),
        _ => String::new(),
    }
}

pub fn is_image(extension: &str) -> bool {
    matches!(
        extension,
        ".jpg" | ".jpeg" | ".png" | ".gif" | ".webp" | ".svg"
    )
}

pub fn is_pdf(extension: &str) -> bool {
    extension == ".pdf"
}

pub fn is_document(extension: &str) -> bool {
    matches!(
        extension,
        ".doc" | ".docx" | ".txt" | ".rtf" | ".xls" | ".xlsx"
    )
}

/// Python's `str(round(value, 2))`: at most two decimals and always at least one.
fn py_round2(value: f64) -> String {
    let rounded = (value * 100.0).round() / 100.0;
    let mut text = format!("{rounded:.2}");
    while text.ends_with('0') && !text.ends_with(".0") {
        text.pop();
    }
    if let Some((whole, frac)) = text.split_once('.')
        && frac.is_empty()
    {
        text = format!("{whole}.0");
    }
    text
}

pub fn file_size_kb(bytes: i64) -> String {
    py_round2(bytes as f64 / 1024.0)
}

pub fn file_size_mb(bytes: i64) -> String {
    py_round2(bytes as f64 / (1024.0 * 1024.0))
}

pub fn file_size_display(bytes: i64) -> String {
    if bytes < 1024 {
        format!("{bytes} B")
    } else if bytes < 1024 * 1024 {
        format!("{} KB", file_size_kb(bytes))
    } else {
        format!("{} MB", file_size_mb(bytes))
    }
}

/// The download address of a comment attachment.
pub fn download_url(id: i64) -> String {
    format!("/api/v1/comments/attachments/{id}/download")
}

/// Render a link template with a field value. Supports `{value}` and `%value%`.
pub fn render_url(url_template: &str, field_value: Option<&str>) -> Option<String> {
    let value = field_value?;
    if value.is_empty() {
        return None;
    }
    if url_template.contains("{value}") {
        Some(url_template.replace("{value}", value))
    } else if url_template.contains("%value%") {
        Some(url_template.replace("%value%", value))
    } else {
        None
    }
}

/// A safe attachment URL or path, or `None` when it is rejected (old `sanitize_attachment_url`).
pub fn sanitize_attachment_url(url: Option<&str>) -> Option<String> {
    let url = url?;
    let candidate = url.trim();
    if candidate.is_empty() || candidate.chars().count() > 2000 {
        return None;
    }
    let lowered = candidate.to_ascii_lowercase();
    if lowered.starts_with("file:") || candidate.starts_with("\\\\") || candidate.contains('\0') {
        return None;
    }
    // Split off a scheme the way urllib.parse.urlparse does.
    let scheme_end = candidate.find(':').filter(|&i| {
        let scheme = &candidate[..i];
        !scheme.is_empty()
            && scheme
                .chars()
                .next()
                .is_some_and(|c| c.is_ascii_alphabetic())
            && scheme
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'))
    });
    if let Some(end) = scheme_end {
        let scheme = candidate[..end].to_ascii_lowercase();
        if scheme == "http" || scheme == "https" {
            let rest = &candidate[end + 1..];
            // A web address needs "//" and a host, as urllib.parse.urlparse saw it.
            let Some(after_slashes) = rest.strip_prefix("//") else {
                return None;
            };
            let authority = after_slashes.split(['/', '?', '#']).next().unwrap_or("");
            if authority.contains('@') {
                return None;
            }
            let host = authority
                .strip_prefix('[')
                .and_then(|h| h.split(']').next())
                .or_else(|| authority.split(':').next())
                .unwrap_or("");
            if host.is_empty() {
                return None;
            }
            return Some(candidate.to_owned());
        }
        return None;
    }
    let path = candidate
        .split(['?', '#'])
        .next()
        .unwrap_or("")
        .replace('\\', "/");
    if path.starts_with('/') || path.starts_with('~') {
        return None;
    }
    let parts: Vec<&str> = path
        .split('/')
        .filter(|p| !p.is_empty() && *p != ".")
        .collect();
    if parts.is_empty() || parts.contains(&"..") {
        return None;
    }
    let normalized = parts.join("/");
    let allowed = [
        "uploads/",
        "static/uploads/",
        "app/static/uploads/",
        "api/",
        "team-chat/",
        "chat/",
    ];
    if allowed.iter().any(|p| normalized.starts_with(p)) {
        Some(normalized)
    } else {
        None
    }
}

/// The usernames mentioned with `@name` in a comment, lowercased, as `_MENTION_RE`.
pub fn extract_mention_usernames(content: &str) -> BTreeSet<String> {
    let chars: Vec<char> = content.chars().collect();
    let mut found = BTreeSet::new();
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '@' {
            let before_ok = i == 0
                || !(chars[i - 1].is_alphanumeric()
                    || matches!(chars[i - 1], '_' | '.' | '@' | '-'));
            if before_ok {
                let mut j = i + 1;
                if j < chars.len() && chars[j].is_ascii_alphanumeric() {
                    let start = j;
                    while j < chars.len()
                        && (chars[j].is_ascii_alphanumeric() || matches!(chars[j], '.' | '_' | '-'))
                    {
                        j += 1;
                    }
                    let raw: String = chars[start..j].iter().collect();
                    let handle = raw.trim_end_matches(['.', '-', '_']);
                    if !handle.is_empty() {
                        found.insert(handle.to_ascii_lowercase());
                    }
                    i = j;
                    continue;
                }
            }
        }
        i += 1;
    }
    found
}

/// Build the push/socket payload for a mention notification (old `_build_note`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct MentionNote {
    pub kind: String,
    pub title: String,
    pub message: String,
    #[serde(rename = "type")]
    pub r#type: String,
    pub action: Option<String>,
    pub comment_id: i64,
    pub target_type: String,
}

pub fn build_mention_note(
    actor_name: &str,
    content: &str,
    comment_id: i64,
    target_type: &str,
    target_name: &str,
    url: Option<String>,
) -> MentionNote {
    let actor_name = if actor_name.trim().is_empty() {
        "Someone"
    } else {
        actor_name
    };
    let snippet_full = content.trim();
    let snippet: String = if snippet_full.chars().count() > 140 {
        let head: String = snippet_full.chars().take(137).collect();
        format!("{head}…")
    } else {
        snippet_full.to_owned()
    };
    let where_part = if !target_name.is_empty() && target_name != "Unknown" {
        format!(" in {target_name}")
    } else {
        String::new()
    };
    MentionNote {
        kind: "mention".to_owned(),
        title: format!("{actor_name} mentioned you"),
        message: format!("{actor_name} mentioned you{where_part}: {snippet}"),
        r#type: "info".to_owned(),
        action: url,
        comment_id,
        target_type: target_type.to_owned(),
    }
}

/// The text Python would use for a JSON value, uppercased and trimmed, for comparing custom fields.
fn compare_text(value: &Value) -> String {
    let text = match value {
        Value::Null => "none".to_owned(),
        Value::Bool(b) => b.to_string(),
        Value::Number(n) => n.to_string(),
        Value::String(s) => s.clone(),
        other => other.to_string(),
    };
    text.trim().to_uppercase()
}

/// Whether a client's custom fields match every pair of the filter, ignoring case and spaces around.
/// A missing field does not match. An empty filter matches everything, as the old helper.
pub fn matches_custom_fields(
    custom_fields: Option<&Value>,
    filter: &BTreeMap<String, Value>,
) -> bool {
    if filter.is_empty() {
        return true;
    }
    let Some(Value::Object(map)) = custom_fields else {
        return false;
    };
    filter.iter().all(|(key, wanted)| match map.get(key) {
        Some(found) => compare_text(found) == compare_text(wanted),
        None => false,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use twb_core::serde_json::json;

    #[test]
    fn file_helpers_show_the_old_text() {
        assert_eq!(file_extension("Report.PDF"), ".pdf");
        assert_eq!(file_extension("archive.tar.gz"), ".gz");
        assert_eq!(file_extension(".hidden"), "");
        assert!(is_image(".webp"));
        assert!(is_pdf(".pdf"));
        assert!(is_document(".xlsx"));
        assert!(!is_document(".pdf"));
        assert_eq!(file_size_display(512), "512 B");
        assert_eq!(file_size_display(1024), "1.0 KB");
        assert_eq!(file_size_display(1536), "1.5 KB");
        assert_eq!(file_size_display(1024 * 1024), "1.0 MB");
        assert_eq!(file_size_display(1024 * 1024 * 3 / 2), "1.5 MB");
        assert_eq!(download_url(7), "/api/v1/comments/attachments/7/download");
    }

    #[test]
    fn link_templates_render_both_placeholders() {
        assert_eq!(
            render_url("https://erp.example.test/c/{value}", Some("D-42")),
            Some("https://erp.example.test/c/D-42".to_owned())
        );
        assert_eq!(
            render_url("https://erp.example.test/c/%value%", Some("D-42")),
            Some("https://erp.example.test/c/D-42".to_owned())
        );
        assert_eq!(
            render_url("https://erp.example.test/c/{value}", Some("")),
            None
        );
        assert_eq!(render_url("https://erp.example.test/c/{value}", None), None);
        assert_eq!(
            render_url("https://erp.example.test/no-placeholder", Some("x")),
            None
        );
    }

    #[test]
    fn attachment_urls_are_kept_safe() {
        for good in [
            "https://files.example.test/a.pdf",
            "http://files.example.test/a.pdf",
            "uploads/chat_attachments/a.pdf",
            "static/uploads/a.png",
            "api/files/a.txt",
            "team-chat/a.png",
        ] {
            assert!(sanitize_attachment_url(Some(good)).is_some(), "{good}");
        }
        for bad in [
            "",
            "file:///etc/passwd",
            "\\\\host\\share\\a",
            "https://user:pass@files.example.test/a",
            "https://",
            "javascript:alert(1)",
            "/etc/passwd",
            "~/a.png",
            "uploads/../secret",
            "other/a.png",
            "uploads/\0a.png",
        ] {
            assert_eq!(sanitize_attachment_url(Some(bad)), None, "{bad}");
        }
        assert_eq!(sanitize_attachment_url(None), None);
    }

    #[test]
    fn mentions_skip_email_addresses_and_trim_punctuation() {
        let found = extract_mention_usernames("Hi @Ann.B and a@b.com, ask @bob-! and @carl_99.");
        assert_eq!(
            found.into_iter().collect::<Vec<_>>(),
            ["ann.b", "bob", "carl_99"]
        );
        assert!(extract_mention_usernames("no one here").is_empty());
    }

    #[test]
    fn a_mention_note_has_the_old_shape() {
        let long = "x".repeat(150);
        let note = build_mention_note(
            "Ann",
            &long,
            9,
            "task",
            "Write the report",
            Some("/tasks/4".to_owned()),
        );
        assert_eq!(note.kind, "mention");
        assert_eq!(note.title, "Ann mentioned you");
        assert_eq!(note.r#type, "info");
        assert_eq!(note.comment_id, 9);
        assert_eq!(note.target_type, "task");
        assert_eq!(note.action.as_deref(), Some("/tasks/4"));
        assert!(
            note.message
                .starts_with("Ann mentioned you in Write the report: ")
        );
        assert!(note.message.ends_with('…'));
        let short = build_mention_note("Ann", " hello ", 1, "project", "Unknown", None);
        assert_eq!(short.message, "Ann mentioned you: hello");
    }

    #[test]
    fn custom_field_filters_match_ignoring_case_and_spaces() {
        let fields = json!({"salesman": " MM ", "region": "North"});
        let mut filter = BTreeMap::new();
        filter.insert("salesman".to_owned(), json!("mm"));
        assert!(matches_custom_fields(Some(&fields), &filter));
        filter.insert("region".to_owned(), json!("south"));
        assert!(!matches_custom_fields(Some(&fields), &filter));
        assert!(!matches_custom_fields(None, &filter));
        assert!(matches_custom_fields(None, &BTreeMap::new()));
        assert!(valid_entity_type("time_entry"));
        assert!(!valid_entity_type("invoice"));
        assert!(valid_field_key("debtor_number"));
        assert!(!valid_field_key("_"));
        assert!(!valid_field_key("has space"));
    }
}
