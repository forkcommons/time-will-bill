//! The rules of the salesman reports, as the old `app/models/salesman_email_mapping.py` and
//! `app/services/unpaid_hours_service.py`.

/// The old constructor: initials are stored trimmed and in capital letters.
pub fn normalize_initial(text: &str) -> String {
    text.trim().to_ascii_uppercase()
}

/// The old `SalesmanEmailMapping.get_email`: direct address first, then the pattern, then the
/// domain.
pub fn resolve_email(
    initial: &str,
    email_address: Option<&str>,
    email_pattern: Option<&str>,
    domain: Option<&str>,
) -> Option<String> {
    let clean = |value: Option<&str>| {
        value
            .map(str::trim)
            .filter(|v| !v.is_empty())
            .map(str::to_owned)
    };
    if let Some(address) = clean(email_address) {
        return Some(address);
    }
    if initial.is_empty() {
        return None;
    }
    if let Some(pattern) = clean(email_pattern) {
        return Some(pattern.replace("{value}", initial));
    }
    if let Some(domain) = clean(domain) {
        return Some(format!("{initial}@{domain}"));
    }
    None
}

/// The salesman initial of a client's custom field value, if it is set. As Python's truthiness
/// in the old program: an empty text, zero, false, null and empty lists or objects are unassigned.
pub fn initial_of(value: &serde_json::Value) -> Option<String> {
    let text = match value {
        serde_json::Value::Null => return None,
        serde_json::Value::Bool(false) => return None,
        serde_json::Value::Number(n) if n.as_f64() == Some(0.0) => return None,
        serde_json::Value::String(s) => s.clone(),
        serde_json::Value::Array(a) if a.is_empty() => return None,
        serde_json::Value::Object(o) if o.is_empty() => return None,
        other => other.to_string(),
    };
    let normalized = normalize_initial(&text);
    (!normalized.is_empty()).then_some(normalized)
}

/// Text safe to put in the HTML mail of a report.
pub fn html_escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            other => out.push(other),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_email_of_an_initial_follows_the_three_ways() {
        assert_eq!(
            resolve_email(
                "MM",
                Some(" mm@example.test "),
                Some("{value}@x"),
                Some("y")
            )
            .as_deref(),
            Some("mm@example.test")
        );
        assert_eq!(
            resolve_email("MM", None, Some("{value}@example.test"), Some("y")).as_deref(),
            Some("MM@example.test")
        );
        assert_eq!(
            resolve_email("MM", None, None, Some("example.test")).as_deref(),
            Some("MM@example.test")
        );
        assert_eq!(resolve_email("MM", None, None, None), None);
        assert_eq!(resolve_email("", None, None, Some("example.test")), None);
    }

    #[test]
    fn initials_are_in_capitals() {
        assert_eq!(normalize_initial(" mm "), "MM");
        assert_eq!(
            initial_of(&serde_json::json!(" pb ")).as_deref(),
            Some("PB")
        );
        assert_eq!(initial_of(&serde_json::json!("")), None);
        assert_eq!(initial_of(&serde_json::json!(null)), None);
        assert_eq!(initial_of(&serde_json::json!(0)), None);
        assert_eq!(initial_of(&serde_json::json!(false)), None);
        assert_eq!(initial_of(&serde_json::json!([])), None);
        assert_eq!(initial_of(&serde_json::json!({})), None);
    }

    #[test]
    fn html_keeps_text_safe() {
        assert_eq!(html_escape("<b>&\"'"), "&lt;b&gt;&amp;&quot;&#39;");
    }
}
