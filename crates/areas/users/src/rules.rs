//! The rules of the old program for people, roles and profile settings (app/models/user.py,
//! app/routes/auth.py, app/routes/user.py, app/utils/role_assignment.py).

use twb_core::modules::module;
use twb_core::{Error, Reader, Result, User, time::zone};

pub const ADMIN_ROLES: [&str; 2] = ["admin", "super_admin"];

pub const LANGUAGES: [&str; 11] = [
    "en", "nl", "de", "fr", "it", "fi", "es", "pt", "no", "ar", "he",
];
pub const DATE_FORMATS: [&str; 4] = ["YYYY-MM-DD", "MM/DD/YYYY", "DD/MM/YYYY", "DD.MM.YYYY"];
pub const ROUNDING_MINUTES: [i64; 6] = [1, 5, 10, 15, 30, 60];
pub const ROUNDING_METHODS: [&str; 4] = ["nearest", "up", "down", "boundary"];
pub const ROUNDING_MINIMUM: [i64; 6] = [0, 5, 10, 15, 30, 60];

pub fn clean_username(text: &str) -> String {
    text.trim().to_lowercase()
}

pub fn check_username(name: &str) -> Result<()> {
    let fits = !name.is_empty()
        && name.len() <= 100
        && name
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b"._-".contains(&b));
    if fits {
        Ok(())
    } else {
        Err(Error::field(
            "username",
            "Use letters, digits, dot, dash or underscore.",
        ))
    }
}

pub fn clean_option(text: &str) -> Option<String> {
    let t = text.trim();
    if t.is_empty() {
        None
    } else {
        Some(t.to_owned())
    }
}

pub fn check_email(email: &str) -> Result<()> {
    let ok = email.len() <= 200
        && email.contains('@')
        && !email.contains(char::is_whitespace)
        && !email.starts_with('@')
        && !email.ends_with('@');
    if ok {
        Ok(())
    } else {
        Err(Error::field(
            "email",
            "Enter an e-mail address, like name@example.com.",
        ))
    }
}

pub fn check_time_of_day(text: &str) -> bool {
    let Some((h, m)) = text.split_once(':') else {
        return false;
    };
    let digits = !h.is_empty() && h.len() <= 2 && m.len() == 2;
    digits
        && h.chars().all(|c| c.is_ascii_digit())
        && m.chars().all(|c| c.is_ascii_digit())
        && h.parse::<u32>().is_ok_and(|v| v <= 23)
        && m.parse::<u32>().is_ok_and(|v| v <= 59)
}

pub fn check_hex_color(text: &str) -> bool {
    text.len() == 7 && text.starts_with('#') && text[1..].chars().all(|c| c.is_ascii_hexdigit())
}

pub fn check_timezone(name: &str) -> Result<()> {
    zone(name)
        .map(|_| ())
        .map_err(|_| Error::field("timezone", "Invalid timezone selected"))
}

/// `Ok(false)`: the actor may not give this role to somebody. Only a super admin gives admin roles.
pub fn user_can_assign_role(actor: &User, role_name: &str) -> Result<()> {
    let name = role_name.trim();
    if name.is_empty() {
        return Err(Error::field("role", "A role is required"));
    }
    if ADMIN_ROLES.contains(&name) && !actor.is_super_admin {
        return Err(Error::conflict(format!(
            "Only Super Admins can assign the {name} role"
        )));
    }
    Ok(())
}

/// The roles that the actor may give to somebody.
pub fn assignable_role_names(actor: &User, all: &[String]) -> Vec<String> {
    if actor.is_super_admin {
        return all.to_vec();
    }
    all.iter()
        .filter(|r| !ADMIN_ROLES.contains(&r.as_str()))
        .cloned()
        .collect()
}

/// A manager (edit_users without being an admin) may not reset the password of an admin.
pub fn user_can_reset_password_for(actor: &User, target: &User) -> Result<()> {
    if target.is_super_admin && !actor.is_super_admin {
        return Err(Error::conflict(
            "Only Super Admins can reset a Super Admin password",
        ));
    }
    if target.is_admin && !actor.is_admin {
        return Err(Error::conflict("Only admins can reset an admin password"));
    }
    Ok(())
}

/// `ADMIN_USERNAMES` of the office setting, default "admin".
pub fn admin_usernames(r: &Reader) -> Vec<String> {
    if !r.registry().settings.contains_key("admin_usernames") {
        return vec!["admin".to_owned()];
    }
    r.setting::<String>("admin_usernames")
        .unwrap_or_else(|_| "admin".to_owned())
        .split(',')
        .map(clean_username)
        .filter(|u| !u.is_empty())
        .collect()
}

pub fn is_configured_admin_username(r: &Reader, username: &str) -> bool {
    admin_usernames(r).contains(&clean_username(username))
}

/// A rename into a reserved admin name is refused; the same name is no change.
pub fn claims_admin_username(r: &Reader, new_username: &str, current_username: &str) -> bool {
    is_configured_admin_username(r, new_username)
        && clean_username(new_username) != clean_username(current_username)
}

/// The modules that a role form may hide: not core, and real modules only.
pub fn sanitize_hidden_modules(ids: &[String]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for id in ids {
        let Some(m) = module(id) else { continue };
        if m.category == "core" {
            continue;
        }
        if !out.contains(id) {
            out.push(id.clone());
        }
    }
    out
}

pub fn check_password_format(password: &str) -> Result<()> {
    if password.chars().count() < 8 {
        return Err(Error::field(
            "new_password",
            "Password must be at least 8 characters long.",
        ));
    }
    Ok(())
}

pub fn password_pair(new_password: &str, confirm: &str) -> Result<()> {
    check_password_format(new_password)?;
    if new_password != confirm {
        return Err(Error::field("confirm_password", "Passwords do not match."));
    }
    Ok(())
}

pub fn status_of(
    now: twb_core::Instant,
    last_seen: Option<twb_core::Instant>,
    last_login: Option<twb_core::Instant>,
) -> &'static str {
    let Some(reference) = last_seen.or(last_login) else {
        return "offline";
    };
    let age = now.seconds_since(reference);
    if age <= 300 {
        "online"
    } else if age <= 1800 {
        "away"
    } else {
        "offline"
    }
}
