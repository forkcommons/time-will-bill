//! Rules that the settings area keeps: module presets and dependencies, the mail setup check, version
//! numbers, template text and the time of the daily reminder.

use std::collections::BTreeSet;

use twb_core::modules::{self, Module};

const SOLO: &[&str] = &[
    "auth",
    "main",
    "projects",
    "timer",
    "tasks",
    "clients",
    "reports",
    "invoices",
    "payments",
    "expenses",
    "saved_filters",
    "import_export",
    "weekly_goals",
    "time_entry_templates",
    "timesheet",
];

const TEAM_EXTRA: &[&str] = &[
    "calendar",
    "kanban",
    "gantt",
    "issues",
    "activity_feed",
    "team_chat",
    "time_approvals",
    "workday",
    "project_templates",
    "recurring_tasks",
    "recurring_invoices",
    "quotes",
    "analytics",
    "budget_alerts",
    "client_portal",
];

const COMPLIANCE_EXTRA: &[&str] = &[
    "invoice_approvals",
    "custom_reports",
    "scheduled_reports",
    "mileage",
    "per_diem",
    "workflows",
    "integrations",
];

const OFFICE_EXTRA: &[&str] = &[
    "budget_alerts",
    "calendar",
    "contacts",
    "quotes",
    "recurring_invoices",
    "time_approvals",
];

pub struct Preset {
    pub value: &'static str,
    pub label: &'static str,
    pub description: &'static str,
}

pub const PRESETS: &[Preset] = &[
    Preset {
        value: "office",
        label: "A small office",
        description: "Time, clients, projects, estimates, invoices, expenses, approvals and reports. No warehouse or sales tools.",
    },
    Preset {
        value: "solo",
        label: "Focus mode (just me)",
        description: "Timer-first: track time, Focus/Pomodoro sessions, weekly goals, projects, clients, and invoices. Hides CRM, inventory, and team tools.",
    },
    Preset {
        value: "team",
        label: "A team or agency",
        description: "Adds planning, collaboration and approvals: calendar, Kanban, Gantt, chat and quotes.",
    },
    Preset {
        value: "compliance",
        label: "We have compliance or audit needs",
        description: "Adds approval chains, scheduled and custom reports, mileage, per diem and workflows.",
    },
    Preset {
        value: "everything",
        label: "Show me everything",
        description: "Enable every module, including CRM, inventory and kiosk. You can switch things off later.",
    },
];

fn contains(list: &[&str], id: &str) -> bool {
    list.contains(&id)
}

fn allowed_in_preset(preset: &str, id: &str) -> bool {
    let office =
        SOLO.iter().any(|m| *m != "weekly_goals" && *m == id) || contains(OFFICE_EXTRA, id);
    let team = contains(SOLO, id) || contains(TEAM_EXTRA, id);
    let compliance =
        contains(SOLO, id) || contains(TEAM_EXTRA, id) || contains(COMPLIANCE_EXTRA, id);
    match preset {
        "office" => office,
        "solo" => contains(SOLO, id),
        "team" => team,
        "compliance" => compliance,
        "everything" => true,
        _ => true,
    }
}

fn dependents(id: &str) -> Vec<&'static Module> {
    modules::MODULES
        .iter()
        .filter(|m| m.depends_on.contains(&id))
        .collect()
}

/// Like the old program: can this module be switched off without breaking another one that stays on?
/// Gives the modules that depend on it and are not switched off too.
pub fn check_disable(id: &str, disabled: &[String]) -> (bool, Vec<&'static Module>) {
    let Some(module) = modules::module(id) else {
        return (true, Vec::new());
    };
    if module.category == "core" {
        return (false, Vec::new());
    }
    let affected: Vec<&'static Module> = dependents(id)
        .into_iter()
        .filter(|d| !disabled.iter().any(|x| x == d.id))
        .collect();
    (affected.is_empty(), affected)
}

/// The module ids switched off for a preset. Core modules and modules that another turned-on module
/// needs always stay on. An unknown preset, or "everything", switches nothing off.
pub fn disabled_for_preset(preset: &str) -> Vec<String> {
    if !PRESETS.iter().any(|p| p.value == preset) || preset == "everything" {
        return Vec::new();
    }
    let mut disabled: Vec<String> = modules::MODULES
        .iter()
        .filter(|m| !allowed_in_preset(preset, m.id))
        .map(|m| m.id.to_owned())
        .collect();
    let mut changed = true;
    while changed {
        changed = false;
        for id in disabled.clone() {
            let (can, _) = check_disable(&id, &disabled);
            if !can {
                disabled.retain(|x| x != &id);
                changed = true;
            }
        }
    }
    disabled.sort();
    disabled
}

/// The error texts when a list of modules may not be switched off, as the old form gave them.
pub fn validate_disabled(disabled: &[String]) -> Vec<String> {
    let mut errors = Vec::new();
    for id in disabled {
        let (can, affected) = check_disable(id, disabled);
        if !can && !affected.is_empty() {
            let name = modules::module(id).map_or(id.as_str(), |m| m.name);
            let names: Vec<&str> = affected.iter().map(|m| m.name).collect();
            errors.push(format!(
                "Cannot disable '{name}' because the following modules depend on it: {}",
                names.join(", ")
            ));
        }
    }
    errors
}

/// Six hex digits after a `#`, as the old theme picker required.
pub fn valid_accent(text: &str) -> bool {
    let t = text.trim();
    t.len() == 7 && t.starts_with('#') && t[1..].bytes().all(|b| b.is_ascii_hexdigit())
}

/// The accent colour of a theme, or the own colour of the person when it is valid.
pub fn theme_accent(theme: &str, accent: &str) -> String {
    let theme_accent = match theme {
        "ocean" => "#0ea5e9",
        "forest" => "#16a34a",
        "sunset" => "#ea580c",
        "lavender" => "#7c3aed",
        "rose" => "#e11d48",
        "slate" => "#475569",
        "high-contrast" => "#000000",
        _ => "#1B4D89",
    };
    if valid_accent(accent) {
        accent.trim().to_owned()
    } else {
        theme_accent.to_owned()
    }
}

fn hex_rgb(hex: &str) -> Option<(f64, f64, f64)> {
    let t = hex.trim();
    if !valid_accent(t) {
        return None;
    }
    let byte = |a: usize| u8::from_str_radix(&t[a..a + 2], 16).ok().map(f64::from);
    Some((byte(1)?, byte(3)?, byte(5)?))
}

fn rgb_hex((r, g, b): (f64, f64, f64)) -> String {
    let part = |v: f64| v.round().clamp(0.0, 255.0) as u8;
    format!("#{:02x}{:02x}{:02x}", part(r), part(g), part(b))
}

/// WCAG relative luminance of an sRGB colour.
fn luminance((r, g, b): (f64, f64, f64)) -> f64 {
    let lin = |v: f64| {
        let c = v / 255.0;
        if c <= 0.03928 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * lin(r) + 0.7152 * lin(g) + 0.0722 * lin(b)
}

fn toward(rgb: (f64, f64, f64), target: f64, factor: f64) -> (f64, f64, f64) {
    let f = factor.clamp(0.0, 1.0);
    (
        rgb.0 + (target - rgb.0) * f,
        rgb.1 + (target - rgb.1) * f,
        rgb.2 + (target - rgb.2) * f,
    )
}

/// An accent that keeps good contrast: dark enough to read on light pages, light enough on dark
/// pages. The returned colour is for the mode: `dark_mode` false = light pages.
pub fn readable_accent(base: &str, dark_mode: bool) -> String {
    let Some(rgb) = hex_rgb(base) else {
        return if dark_mode { "#8ab4f0" } else { "#1b4d89" }.to_owned();
    };
    for step in 0..=40 {
        let f = step as f64 / 40.0 * 0.9;
        let mixed = if dark_mode {
            toward(rgb, 255.0, f)
        } else {
            toward(rgb, 0.0, f)
        };
        let l = luminance(mixed);
        if (dark_mode && l >= 0.30) || (!dark_mode && l <= 0.13) {
            return rgb_hex(mixed);
        }
    }
    if dark_mode {
        "#ffffff".to_owned()
    } else {
        "#000000".to_owned()
    }
}

/// The colour of the primary button while the pointer is on it.
fn accent_strong(base: &str, dark_mode: bool) -> String {
    let Some(rgb) = hex_rgb(base) else {
        return base.to_owned();
    };
    let mixed = if dark_mode {
        toward(rgb, 255.0, 0.2)
    } else {
        toward(rgb, 0.0, 0.2)
    };
    rgb_hex(mixed)
}

/// The sidebar colours of the built-in themes (the old `BUILT_IN_THEMES` vars).
fn theme_rail(theme: &str) -> Option<(&'static str, &'static str, &'static str, &'static str)> {
    match theme {
        "ocean" => Some(("#0c4a6e", "#e0f2fe", "#bae6fd", "#0369a1")),
        "forest" => Some(("#14532d", "#dcfce7", "#bbf7d0", "#15803d")),
        "sunset" => Some(("#431407", "#ffedd5", "#fed7aa", "#9a3412")),
        "lavender" => Some(("#2e1065", "#ede9fe", "#ddd6fe", "#5b21b6")),
        "rose" => Some(("#4c0519", "#ffe4e6", "#fecdd3", "#9f1239")),
        "slate" => Some(("#0f172a", "#e2e8f0", "#cbd5e1", "#334155")),
        "high-contrast" => Some(("#000000", "#ffffff", "#ffffff", "#333333")),
        _ => None,
    }
}

/// The CSS variables of the look of a person. The `--twb-*` names are used by `tokens.css`, so the
/// look works on every screen in light and dark: the accent is darkened for light pages and
/// lightened for dark pages until links and buttons keep a contrast of at least 4.5.
pub fn theme_vars(
    theme: &str,
    accent: &str,
    sidebar: &str,
    font: &str,
    radius: &str,
) -> Vec<(&'static str, String)> {
    let base = theme_accent(theme, accent);
    let radius_px = match radius {
        "none" => "0px",
        "full" => "999px",
        _ => "8px",
    };
    let font_size = match font {
        "sm" => "14px",
        "lg" => "18px",
        _ => "16px",
    };
    let sidebar_width = match sidebar {
        "compact" => "12rem",
        "minimal" => "8rem",
        _ => "15rem",
    };
    let mut vars: Vec<(&'static str, String)> = vec![
        ("--twb-accent-light", readable_accent(&base, false)),
        ("--twb-accent-dark", readable_accent(&base, true)),
        ("--twb-accent-strong-light", accent_strong(&base, false)),
        ("--twb-accent-strong-dark", accent_strong(&base, true)),
        ("--twb-on-accent-light", "#ffffff".to_owned()),
        ("--twb-on-accent-dark", "#0b1626".to_owned()),
        ("--radius", radius_px.to_owned()),
        ("--twb-font-size", font_size.to_owned()),
        ("--twb-sidebar-width", sidebar_width.to_owned()),
    ];
    if let Some((rail, text, muted, active)) = theme_rail(theme) {
        vars.extend([
            ("--twb-rail", rail.to_owned()),
            ("--twb-rail-text", text.to_owned()),
            ("--twb-rail-muted", muted.to_owned()),
            ("--twb-rail-active", active.to_owned()),
        ]);
    }
    vars
}

/// Plain check of an e-mail address, as the old code did before sending.
pub fn valid_email(text: &str) -> bool {
    let t = text.trim();
    !t.is_empty()
        && !t.contains(char::is_whitespace)
        && match t.split_once('@') {
            Some((name, domain)) => {
                !name.is_empty() && domain.contains('.') && !domain.ends_with('.')
            }
            None => false,
        }
}

pub struct MailSetup {
    pub server: String,
    pub port: i64,
    pub username: String,
    pub password_set: bool,
    pub use_tls: bool,
    pub use_ssl: bool,
    pub default_sender: String,
}

/// The same checks as `check_email_configuration` of the old program.
pub fn check_email(m: &MailSetup) -> (bool, Vec<String>, Vec<String>) {
    let mut errors = Vec::new();
    let mut warnings = Vec::new();
    if m.server.trim().is_empty() || m.server == "localhost" {
        errors.push("Mail server not configured or set to localhost".to_owned());
    }
    if m.default_sender.trim().is_empty() || m.default_sender == "noreply@timetracker.local" {
        warnings
            .push("Default sender email should be configured with a real email address".to_owned());
    }
    if m.use_tls && m.use_ssl {
        errors.push("Cannot use both TLS and SSL. Choose one.".to_owned());
    }
    if m.username.trim().is_empty() && m.server != "localhost" && m.server != "127.0.0.1" {
        warnings.push("MAIL_USERNAME not set (may be required for authentication)".to_owned());
    }
    if !m.password_set && !m.username.trim().is_empty() {
        warnings.push("MAIL_PASSWORD not set but MAIL_USERNAME is configured".to_owned());
    }
    let configured = !m.server.trim().is_empty() && m.server != "localhost" && errors.is_empty();
    (configured, errors, warnings)
}

/// A version as numbers: "1.2.3" and "v1.2" are fine. A suffix after '-' or '+' is kept apart so that
/// 1.2.3 is newer than 1.2.3-beta.
#[derive(Debug, PartialEq)]
pub struct Version {
    pub parts: Vec<u64>,
    pub suffix: String,
    pub text: String,
}

/// Strips spaces and a leading "v". `None` when it does not look like a version.
pub fn parse_version(raw: &str) -> Option<Version> {
    let s = raw.trim();
    let s = s
        .strip_prefix('v')
        .or_else(|| s.strip_prefix('V'))
        .unwrap_or(s)
        .trim();
    if s.is_empty() {
        return None;
    }
    let (core, suffix) = match s.find(['-', '+']) {
        Some(at) => (&s[..at], s[at..].to_owned()),
        None => (s, String::new()),
    };
    let parts: Vec<&str> = core.split('.').collect();
    if parts.is_empty() || parts.len() > 4 {
        return None;
    }
    let mut nums = Vec::new();
    for p in parts {
        if p.is_empty() || !p.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        nums.push(p.parse::<u64>().ok()?);
    }
    Some(Version {
        parts: nums,
        suffix,
        text: s.to_owned(),
    })
}

/// The text of the old `normalize_version_tag`.
pub fn normalize_version(raw: &str) -> Option<String> {
    parse_version(raw).map(|v| v.text)
}

/// True when both are versions and `latest` is newer than `current`.
pub fn is_upgrade(current: &str, latest: &str) -> bool {
    let (Some(c), Some(l)) = (parse_version(current), parse_version(latest)) else {
        return false;
    };
    let width = c.parts.len().max(l.parts.len());
    for i in 0..width {
        let a = c.parts.get(i).copied().unwrap_or(0);
        let b = l.parts.get(i).copied().unwrap_or(0);
        if a != b {
            return b > a;
        }
    }
    // Same numbers: a plain release is newer than one with a suffix.
    match (c.suffix.is_empty(), l.suffix.is_empty()) {
        (true, true) | (true, false) => false,
        (false, true) => true,
        (false, false) => l.suffix > c.suffix,
    }
}

/// Replaces the variables of an e-mail template (the ones the old editor offered) and leaves unknown
/// ones as they are. Not a template engine: no code runs.
pub fn render_template(template: &str, vars: &[(&str, &str)]) -> String {
    let mut out = template.to_owned();
    for (name, value) in vars {
        for spaced in [format!("{{{{ {name} }}}}"), format!("{{{{{name}}}}}")] {
            out = out.replace(&spaced, value);
        }
    }
    out
}

/// Wraps a template's CSS in `<style>` and puts it into the HTML as the old mail code did.
pub fn with_css(mut html: String, css: Option<&str>) -> String {
    if let Some(css) = css.map(str::trim).filter(|c| !c.is_empty()) {
        let block = if css.starts_with("<style") {
            css.to_owned()
        } else {
            format!("<style>\n{css}\n</style>")
        };
        if !html.contains("<style>") && !html.contains("</style>") {
            if html.contains("</head>") {
                html = html.replace("</head>", &format!("{block}\n</head>"));
            } else if html.contains("<body>") {
                html = html.replace("<body>", &format!("{block}\n<body>"));
            } else {
                html = format!("{block}\n{html}");
            }
        }
    }
    let trimmed = html.trim();
    if !trimmed.starts_with("<!DOCTYPE") && !trimmed.contains("<html") {
        html = format!(
            "<!DOCTYPE html>\n<html>\n<head>\n    <meta charset=\"UTF-8\">\n</head>\n<body>\n{html}\n</body>\n</html>"
        );
    }
    html
}

/// "HH:MM" into hour and minute.
pub fn parse_time(text: &str) -> Option<(u32, u32)> {
    let (h, m) = text.trim().split_once(':')?;
    let hour: u32 = h.parse().ok()?;
    let minute: u32 = m.parse().ok()?;
    (hour < 24 && minute < 60).then_some((hour, minute))
}

/// The ids of the modules that are on for a person, as `GET /api/v1/me` and `GET /api/v1/info` list them.
pub fn enabled_modules(disabled: &BTreeSet<String>, who: &modules::Who) -> Vec<&'static str> {
    modules::MODULES
        .iter()
        .map(|m| m.id)
        .filter(|id| modules::is_enabled(id, disabled, who))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_compare_by_number() {
        assert_eq!(normalize_version(" v1.2.3 ").as_deref(), Some("1.2.3"));
        assert_eq!(normalize_version("1.2"), Some("1.2".to_owned()));
        assert!(normalize_version("banana").is_none());
        assert!(is_upgrade("1.2.3", "1.3.0"));
        assert!(!is_upgrade("1.3.0", "1.2.9"));
        assert!(!is_upgrade("1.2.3", "1.2.3"));
        assert!(is_upgrade("1.2.3-beta", "1.2.3"));
    }

    #[test]
    fn a_preset_never_switches_off_a_module_another_one_needs() {
        let off = disabled_for_preset("office");
        assert!(off.contains(&"leads".to_owned()));
        assert!(!off.contains(&"projects".to_owned()));
        assert!(!off.contains(&"tasks".to_owned()));
        assert!(disabled_for_preset("everything").is_empty());
        assert!(disabled_for_preset("nonsense").is_empty());
        let mut bad: Vec<String> = modules::MODULES
            .iter()
            .filter(|m| m.id != "projects" && m.category != "core")
            .map(|m| m.id.to_owned())
            .collect();
        bad.push("projects".to_owned());
        // projects is core: its own check says no, but nothing depends on it being off.
        assert!(validate_disabled(&bad).is_empty());
        let only_clients = vec!["clients".to_owned()];
        assert!(!validate_disabled(&only_clients).is_empty());
        let lead = vec!["leads".to_owned()];
        assert!(validate_disabled(&lead).is_empty());
    }

    #[test]
    fn the_mail_check_follows_the_old_rules() {
        let good = MailSetup {
            server: "smtp.example.test".into(),
            port: 587,
            username: "me".into(),
            password_set: false,
            use_tls: true,
            use_ssl: false,
            default_sender: "office@example.test".into(),
        };
        assert!(valid_email("ann@example.test"));
        assert!(!valid_email("ann"));
        assert!(!valid_email("ann@"));
        assert!(!valid_email("two words@example.test"));
        let (ok, errors, warnings) = check_email(&good);
        assert!(ok);
        assert!(errors.is_empty());
        assert_eq!(warnings.len(), 1);
        let both = MailSetup {
            use_ssl: true,
            ..good
        };
        let (ok, errors, _) = check_email(&both);
        assert!(!ok && errors.iter().any(|e| e.contains("both TLS and SSL")));
    }

    #[test]
    fn the_theme_variables_are_built() {
        assert!(valid_accent("#1b4d89"));
        assert!(!valid_accent("blue"));
        assert!(!valid_accent("#12345"));
        let vars = theme_vars("ocean", "", "compact", "lg", "full");
        let get = |name: &str| {
            vars.iter()
                .find(|(n, _)| *n == name)
                .map(|(_, v)| v.as_str())
        };
        assert_eq!(get("--radius"), Some("999px"));
        assert_eq!(get("--twb-font-size"), Some("18px"));
        assert_eq!(get("--twb-sidebar-width"), Some("12rem"));
        assert_eq!(get("--twb-rail"), Some("#0c4a6e"));
        // The accent keeps good contrast on light and on dark pages.
        let light = get("--twb-accent-light").unwrap();
        let dark = get("--twb-accent-dark").unwrap();
        assert_ne!(light, dark);
        assert!(
            luminance(hex_rgb(light).unwrap()) <= 0.13,
            "light accent is too light: {light}"
        );
        assert!(
            luminance(hex_rgb(dark).unwrap()) >= 0.30,
            "dark accent is too dark: {dark}"
        );
        // An own accent colour wins when it is right, and is ignored when it is not.
        assert_eq!(theme_accent("ocean", "#123456"), "#123456");
        assert_eq!(theme_accent("ocean", "red"), "#0ea5e9");
        let own = theme_vars("ocean", "#123456", "default", "base", "default");
        assert!(
            own.iter()
                .any(|(_, v)| v == "#123456" || *v == readable_accent("#123456", false))
        );
        assert_eq!(readable_accent("#123456", false), "#123456");
    }

    #[test]
    fn the_template_keeps_unknown_variables() {
        let text = "Hello {{ invoice.client_name }}, total {{invoice.total_amount}} {{ unknown }}";
        let out = render_template(
            text,
            &[
                ("invoice.client_name", "Ann"),
                ("invoice.total_amount", "12.50"),
            ],
        );
        assert_eq!(out, "Hello Ann, total 12.50 {{ unknown }}");
        assert!(with_css("<p>x</p>".into(), Some("p { color: red; }")).contains("<style>"));
    }
}
