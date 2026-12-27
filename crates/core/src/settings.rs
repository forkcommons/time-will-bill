//! Typed settings. An area declares them; reading or writing a key that nobody declared is an error.
//!
//! A key that is a column of the old `settings` table (office) or `users` table (person) lives there, so
//! the old names stay. Other keys live in `core_settings` / `core_person_settings`.

use rusqlite::OptionalExtension;
use rusqlite::types::Value as Sql;
use serde::Serialize;

use crate::db::{Change, Reader, Tx};
use crate::dec::{Dec4, is_currency};
use crate::error::{Error, Result};
use crate::time::zone;

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Bool,
    Int,
    Dec,
    Text,
    /// The name of a time zone, like `Europe/Rome`. Empty only when the default is empty.
    TimeZone,
    /// A currency code of ISO 4217, like `EUR`. Empty only when the default is empty.
    Currency,
    /// One of the listed values.
    Choice(&'static [&'static str]),
    /// Sealed in the database, never sent back to a screen.
    Secret,
}

#[derive(Debug, Clone, Copy, Serialize)]
pub struct Setting {
    pub key: &'static str,
    pub kind: Kind,
    pub default: &'static str,
    pub label: &'static str,
    /// Each person has an own value and changes it alone.
    pub person: bool,
    /// The permission that may change an office setting.
    pub changed_by: &'static str,
    /// Sent to every signed-in screen in `GET /api/v1/me`.
    pub public: bool,
    /// Only an administrator may change this setting. A settings page that holds only such
    /// settings is for administrators only.
    pub admin_only: bool,
    /// The smallest and largest value of a whole number.
    pub range: Option<(i64, i64)>,
}

impl Setting {
    const fn new(
        key: &'static str,
        kind: Kind,
        default: &'static str,
        label: &'static str,
    ) -> Self {
        Self {
            key,
            kind,
            default,
            label,
            person: false,
            changed_by: "manage_settings",
            public: false,
            admin_only: false,
            range: None,
        }
    }

    pub const fn bool(key: &'static str, default: bool, label: &'static str) -> Self {
        Self::new(
            key,
            Kind::Bool,
            if default { "true" } else { "false" },
            label,
        )
    }

    pub const fn int(key: &'static str, default: &'static str, label: &'static str) -> Self {
        Self::new(key, Kind::Int, default, label)
    }

    pub const fn dec(key: &'static str, default: &'static str, label: &'static str) -> Self {
        Self::new(key, Kind::Dec, default, label)
    }

    pub const fn text(key: &'static str, default: &'static str, label: &'static str) -> Self {
        Self::new(key, Kind::Text, default, label)
    }

    pub const fn timezone(key: &'static str, default: &'static str, label: &'static str) -> Self {
        Self::new(key, Kind::TimeZone, default, label)
    }

    pub const fn currency(key: &'static str, default: &'static str, label: &'static str) -> Self {
        Self::new(key, Kind::Currency, default, label)
    }

    /// For a whole number: the values that are allowed, both ends included.
    pub const fn range(mut self, smallest: i64, largest: i64) -> Self {
        self.range = Some((smallest, largest));
        self
    }

    pub const fn choice(
        key: &'static str,
        choices: &'static [&'static str],
        default: &'static str,
        label: &'static str,
    ) -> Self {
        Self::new(key, Kind::Choice(choices), default, label)
    }

    pub const fn secret(key: &'static str, label: &'static str) -> Self {
        Self::new(key, Kind::Secret, "", label)
    }

    pub const fn person(mut self) -> Self {
        self.person = true;
        self
    }

    pub const fn changed_by(mut self, permission: &'static str) -> Self {
        self.changed_by = permission;
        self
    }

    pub const fn public(mut self) -> Self {
        self.public = true;
        self
    }

    /// Only an administrator may see and change this setting.
    pub const fn admin_only(mut self) -> Self {
        self.admin_only = true;
        self
    }
}

pub trait FromSetting: Sized {
    fn from_setting(text: &str) -> Option<Self>;
}

impl FromSetting for String {
    fn from_setting(t: &str) -> Option<Self> {
        Some(t.to_owned())
    }
}
impl FromSetting for bool {
    fn from_setting(t: &str) -> Option<Self> {
        match t {
            "true" | "1" => Some(true),
            "false" | "0" | "" => Some(false),
            _ => None,
        }
    }
}
impl FromSetting for i64 {
    fn from_setting(t: &str) -> Option<Self> {
        t.trim().parse().ok()
    }
}
impl FromSetting for Dec4 {
    fn from_setting(t: &str) -> Option<Self> {
        Dec4::parse(t).ok()
    }
}

fn unknown(key: &str) -> Error {
    Error::internal(format!("setting {key} is not declared"))
}

/// The sign-in method the office chose. `local` when no area declares `auth_method`.
pub fn sign_in_method(r: &Reader) -> Result<&'static str> {
    if !r.registry().settings.contains_key("auth_method") {
        return Ok("local");
    }
    let raw: String = r.setting("auth_method")?;
    Ok(match raw.trim().to_ascii_lowercase().as_str() {
        "none" => "none",
        "oidc" => "oidc",
        "ldap" => "ldap",
        "saml" => "saml",
        "both" => "both",
        "all" => "all",
        _ => "local",
    })
}

/// True when the office allows a local password to sign in (`local`, `both`, `all`).
/// Company sign-in only (`oidc`, `saml`, `ldap`) and `none` do not.
pub fn local_password_allowed(r: &Reader) -> Result<bool> {
    Ok(matches!(sign_in_method(r)?, "local" | "both" | "all"))
}

fn from_column(kind: Kind, v: Sql) -> Option<String> {
    match v {
        Sql::Null => None,
        Sql::Integer(i) => Some(match kind {
            Kind::Bool => (i != 0).to_string(),
            Kind::Dec => Dec4::from_raw(i).to_string(),
            _ => i.to_string(),
        }),
        Sql::Real(f) => Some(f.to_string()),
        Sql::Text(s) => Some(s),
        Sql::Blob(_) => None,
    }
}

impl Reader<'_> {
    fn spec(&self, key: &str, person: bool) -> Result<Setting> {
        self.shared
            .registry
            .settings
            .get(key)
            .copied()
            .filter(|s| s.person == person)
            .ok_or_else(|| unknown(key))
    }

    fn stored(&self, spec: &Setting, user_id: Option<i64>) -> Result<Option<String>> {
        let r = &self.shared.registry;
        let value = match user_id {
            None if r.settings_columns.contains(spec.key) => self
                .query_row(
                    &format!("SELECT \"{}\" FROM settings ORDER BY id LIMIT 1", spec.key),
                    [],
                    |row| row.get::<_, Sql>(0),
                )
                .optional()?
                .and_then(|v| from_column(spec.kind, v)),
            None => self
                .query_row(
                    "SELECT value FROM core_settings WHERE key = ?1",
                    [spec.key],
                    |row| row.get(0),
                )
                .optional()?,
            Some(id) if r.user_columns.contains(spec.key) => self
                .query_row(
                    &format!("SELECT \"{}\" FROM users WHERE id = ?1", spec.key),
                    [id],
                    |row| row.get::<_, Sql>(0),
                )
                .optional()?
                .and_then(|v| from_column(spec.kind, v)),
            Some(id) => self
                .query_row(
                    "SELECT value FROM core_person_settings WHERE user_id = ?1 AND key = ?2",
                    (id, spec.key),
                    |row| row.get(0),
                )
                .optional()?,
        };
        Ok(value)
    }

    fn typed<T: FromSetting>(spec: &Setting, stored: Option<String>) -> Result<T> {
        let text = stored.unwrap_or_else(|| spec.default.to_owned());
        // A value of the wrong type stops the action; it does not fall back to the default.
        T::from_setting(&text).ok_or_else(|| {
            Error::internal(format!(
                "setting {} has a value of the wrong type",
                spec.key
            ))
        })
    }

    /// An office setting as `String`, `bool`, `i64` or `Dec4`.
    pub fn setting<T: FromSetting>(&self, key: &str) -> Result<T> {
        let spec = self.spec(key, false)?;
        Self::typed(&spec, self.stored(&spec, None)?)
    }

    /// The setting of one person.
    pub fn person_setting<T: FromSetting>(&self, user_id: i64, key: &str) -> Result<T> {
        let spec = self.spec(key, true)?;
        Self::typed(&spec, self.stored(&spec, Some(user_id))?)
    }

    /// A sealed office setting, opened. Empty when not set.
    pub fn secret_setting(&self, key: &str) -> Result<String> {
        let spec = self.spec(key, false)?;
        self.unseal(&self.stored(&spec, None)?.unwrap_or_default())
    }
}

fn check(spec: &Setting, value: &str) -> Result<String> {
    let wrong = |m: &str| Error::field(spec.key, m);
    Ok(match spec.kind {
        Kind::Bool => bool::from_setting(value)
            .ok_or_else(|| wrong("Choose yes or no."))?
            .to_string(),
        Kind::Int => {
            let number = i64::from_setting(value).ok_or_else(|| wrong("Enter a whole number."))?;
            if let Some((smallest, largest)) = spec.range
                && !(smallest..=largest).contains(&number)
            {
                return Err(wrong(&format!(
                    "Enter a number from {smallest} to {largest}."
                )));
            }
            number.to_string()
        }
        Kind::TimeZone | Kind::Currency if value.trim().is_empty() && spec.default.is_empty() => {
            String::new()
        }
        Kind::TimeZone => {
            zone(value).map_err(|e| wrong(&e.message))?;
            value.trim().to_owned()
        }
        Kind::Currency => {
            let code = value.trim().to_ascii_uppercase();
            if !is_currency(&code) {
                return Err(wrong("Enter a currency code, like EUR or USD."));
            }
            code
        }
        Kind::Dec => Dec4::parse(value)
            .map_err(|e| wrong(&e.message))?
            .to_string(),
        Kind::Choice(list) if !list.contains(&value) => {
            return Err(wrong("Choose one of the list."));
        }
        _ => value.to_owned(),
    })
}

/// Tells the hooks that an office setting changed (or, with an empty key, that the program
/// opened and the settings are loaded). A hook that fails or panics changes nothing.
pub(crate) fn notify_settings_changed(tx: &Tx, key: &str) {
    if let Some(hook) = tx
        .registry()
        .hooks
        .as_ref()
        .and_then(|h| h.settings_changed)
    {
        let called = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| hook(tx, key)));
        if called.is_err() {
            tracing::warn!("settings hook failed");
        }
    }
}

impl Tx<'_> {
    fn store(&self, spec: &Setting, user_id: Option<i64>, value: &str) -> Result<()> {
        let r = &self.shared.registry;
        let column = if user_id.is_some() {
            &r.user_columns
        } else {
            &r.settings_columns
        };
        let typed = || -> Result<Sql> {
            Ok(match spec.kind {
                Kind::Bool => Sql::Integer((value == "true") as i64),
                Kind::Int => Sql::Integer(value.parse().map_err(Error::internal)?),
                Kind::Dec => Sql::Integer(Dec4::parse(value)?.raw()),
                _ => Sql::Text(value.to_owned()),
            })
        };
        match user_id {
            None if column.contains(spec.key) => {
                self.execute(
                    &format!("UPDATE settings SET \"{}\" = ?1, updated_at = ?2", spec.key),
                    rusqlite::params![typed()?, self.now()],
                )?;
            }
            None => {
                self.execute(
                    "INSERT INTO core_settings (key, value) VALUES (?1, ?2) ON CONFLICT (key) DO UPDATE SET value = excluded.value",
                    (spec.key, value),
                )?;
            }
            Some(id) if column.contains(spec.key) => {
                self.execute(
                    &format!("UPDATE users SET \"{}\" = ?1 WHERE id = ?2", spec.key),
                    rusqlite::params![typed()?, id],
                )?;
            }
            Some(id) => {
                self.execute(
                    "INSERT INTO core_person_settings (user_id, key, value) VALUES (?1, ?2, ?3)
                     ON CONFLICT (user_id, key) DO UPDATE SET value = excluded.value",
                    (id, spec.key, value),
                )?;
            }
        }
        Ok(())
    }

    /// Changes an office setting and logs it. The caller has checked `Setting::changed_by`.
    /// A secret is sealed; an empty text removes it.
    pub fn set_setting(&self, key: &str, value: &str) -> Result<()> {
        let spec = self.spec(key, false)?;
        let new = check(&spec, value)?;
        let old = self
            .stored(&spec, None)?
            .unwrap_or_else(|| spec.default.to_owned());
        let secret = spec.kind == Kind::Secret;
        let stored = if secret && !new.is_empty() {
            self.seal(&new)?
        } else {
            new.clone()
        };
        self.store(&spec, None, &stored)?;
        crate::perf::apply_setting(self.instance_id(), spec.key, &new);
        notify_settings_changed(self, spec.key);
        if spec.key == "app_base_url" {
            *self
                .shared
                .app_base_url
                .lock()
                .unwrap_or_else(|e| e.into_inner()) = new.clone();
        }
        let shown = |v: &str| {
            if secret {
                "[hidden]".to_owned()
            } else {
                v.to_owned()
            }
        };
        // A price or a cost stands under its own name, so that whoever shows the log can hide it
        // from people who may not see it (`hide_money`).
        let r = &self.shared.registry;
        let under = if r.all_price_keys.contains(spec.key) || r.all_cost_keys.contains(spec.key) {
            spec.key
        } else {
            "value"
        };
        self.log(
            Change::updated("setting", 0, spec.key)
                .before(&serde_json::json!({ under: shown(&old) }))
                .after(&serde_json::json!({ under: shown(&new) })),
        )
    }

    pub fn set_person_setting(&self, user_id: i64, key: &str, value: &str) -> Result<()> {
        let spec = self.spec(key, true)?;
        let new = check(&spec, value)?;
        self.store(&spec, Some(user_id), &new)
    }
}
