//! The rules of the old program for languages (app/config.py, app/routes/main.py,
//! app/routes/user.py, app/utils/context_processors.py).

use twb_core::{Reader, Result, User};

/// The languages of the old program, in the old order, with their own names.
pub const LANGUAGES: &[(&str, &str)] = &[
    ("en", "English"),
    ("nl", "Nederlands"),
    ("de", "Deutsch"),
    ("fr", "Français"),
    ("it", "Italiano"),
    ("fi", "Suomi"),
    ("es", "Español"),
    ("pt", "Português"),
    ("no", "Norsk"),
    ("ar", "العربية"),
    ("he", "עברית"),
];

pub const LANGUAGE_CODES: [&str; 11] = [
    "en", "nl", "de", "fr", "it", "fi", "es", "pt", "no", "ar", "he",
];

/// The choice list of the person setting: empty means "the default of the office".
pub const LANGUAGE_CHOICES: [&str; 12] = [
    "", "en", "nl", "de", "fr", "it", "fi", "es", "pt", "no", "ar", "he",
];

/// The languages that are written from right to left.
pub const RTL_LANGUAGES: &[&str] = &["ar", "he"];

/// The language files of the screens in `web/src/lang`. English is the key text itself.
/// Norwegian is one file (`no.json`); `nb` uses it.
pub const TRANSLATION_FILES: &[&str] = &[
    "ar", "de", "en", "es", "fi", "fr", "he", "it", "nl", "no", "pt",
];

/// The language of a code, in small letters, when the old program knew it.
pub fn valid_code(text: &str) -> Option<&'static str> {
    let code = text.trim().to_ascii_lowercase();
    LANGUAGE_CODES.iter().copied().find(|c| *c == code)
}

/// The name of a language as its own people write it.
pub fn label(code: &str) -> Option<&'static str> {
    LANGUAGES
        .iter()
        .find(|(c, _)| *c == code)
        .map(|(_, name)| *name)
}

/// Right to left.
pub fn is_rtl(code: &str) -> bool {
    RTL_LANGUAGES.contains(&code)
}

/// The default language of the office. An unknown stored value falls back to English.
pub fn default_locale(r: &Reader) -> Result<String> {
    let stored: String = r.setting("default_locale")?;
    Ok(valid_code(&stored).unwrap_or("en").to_owned())
}

/// The language of a person: the own choice, else the default of the office.
pub fn current_locale(r: &Reader, user: &User) -> Result<String> {
    if let Some(code) = user.language.as_deref().and_then(valid_code) {
        return Ok(code.to_owned());
    }
    default_locale(r)
}

/// A path back to the same page. Only a path on this program, never another host.
pub fn safe_redirect_target(
    referer: Option<&str>,
    host: Option<&str>,
    base: &str,
    fallback: &str,
) -> String {
    let Some(raw) = referer.map(str::trim).filter(|s| !s.is_empty()) else {
        return fallback.to_owned();
    };
    if raw.contains(['\r', '\n']) {
        return fallback.to_owned();
    }
    if raw.starts_with('/') && !raw.starts_with("//") && !raw.starts_with("/\\") {
        return raw.to_owned();
    }
    let Ok(url) = url::Url::parse(raw) else {
        return fallback.to_owned();
    };
    if !matches!(url.scheme(), "http" | "https") {
        return fallback.to_owned();
    }
    let some_host = url.host_str();
    let same_request_host = host
        .map(|h| {
            // The header may carry a port; the host part alone decides.
            let name = if let Some(rest) = h.strip_prefix('[') {
                rest.split(']').next().unwrap_or(h)
            } else {
                h.split(':').next().unwrap_or(h)
            };
            some_host.is_some_and(|u| u.eq_ignore_ascii_case(name))
        })
        .unwrap_or(false);
    let same_base_host = url::Url::parse(base)
        .ok()
        .and_then(|b| b.host_str().map(str::to_owned))
        .is_some_and(|b| some_host.is_some_and(|u| u.eq_ignore_ascii_case(&b)));
    if same_request_host || same_base_host {
        let mut path = url.path().to_owned();
        if let Some(q) = url.query() {
            path.push('?');
            path.push_str(q);
        }
        if path.starts_with('/') {
            return path;
        }
    }
    fallback.to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_language_list_and_rtl_set_match_the_old_program() {
        assert_eq!(
            LANGUAGE_CODES.to_vec(),
            vec![
                "en", "nl", "de", "fr", "it", "fi", "es", "pt", "no", "ar", "he"
            ]
        );
        assert_eq!(label("en"), Some("English"));
        assert_eq!(label("ar"), Some("العربية"));
        assert_eq!(valid_code(" DE "), Some("de"));
        assert_eq!(valid_code("nb"), None);
        for code in ["ar", "he"] {
            assert!(is_rtl(code));
        }
        for code in ["en", "de", "fr", "es", "nl", "it", "fi", "pt", "no"] {
            assert!(!is_rtl(code), "{code}");
        }
    }

    #[test]
    fn a_redirect_stays_on_this_program() {
        assert_eq!(
            safe_redirect_target(Some("/projects?x=1"), Some("localhost"), "", "/"),
            "/projects?x=1"
        );
        assert_eq!(
            safe_redirect_target(
                Some("https://office.example/a/b"),
                Some("office.example"),
                "",
                "/"
            ),
            "/a/b"
        );
        assert_eq!(
            safe_redirect_target(
                Some("https://office.example/a"),
                Some("other.example"),
                "https://office.example",
                "/"
            ),
            "/a"
        );
        assert_eq!(
            safe_redirect_target(
                Some("https://evil.example/a"),
                Some("office.example"),
                "",
                "/"
            ),
            "/"
        );
        assert_eq!(
            safe_redirect_target(Some("//evil.example/a"), Some("office.example"), "", "/"),
            "/"
        );
        assert_eq!(
            safe_redirect_target(None, Some("office.example"), "", "/"),
            "/"
        );
    }
}
