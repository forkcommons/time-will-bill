//! Modules: whole parts of the program that the office, or a role, can switch off.

use std::collections::BTreeSet;

pub use crate::module_data::MODULES;

#[derive(Debug, Clone, Copy, serde::Serialize)]
pub struct Module {
    pub id: &'static str,
    pub name: &'static str,
    pub description: &'static str,
    pub category: &'static str,
    pub default_enabled: bool,
    pub requires_admin: bool,
    /// Switched off for others, admins keep it.
    pub admin_only_when_disabled: bool,
    pub depends_on: &'static [&'static str],
}

pub fn module(id: &str) -> Option<&'static Module> {
    MODULES.iter().find(|m| m.id == id)
}

/// What decides whether a person has a module.
pub struct Who<'a> {
    pub is_admin: bool,
    pub is_super_admin: bool,
    /// The hidden modules of each role of the person.
    pub hidden_by_role: &'a [BTreeSet<String>],
}

/// The same rules as the old program: core is always on; a module hidden by all roles is off (not for
/// super admins); dependencies count; `disabled` is the office setting `disabled_module_ids`.
pub fn is_enabled(id: &str, disabled: &BTreeSet<String>, who: &Who) -> bool {
    let Some(m) = module(id) else { return false };
    if m.category == "core" {
        return true;
    }
    if m.requires_admin && !who.is_admin {
        return false;
    }
    if !who.is_super_admin
        && !who.hidden_by_role.is_empty()
        && who.hidden_by_role.iter().all(|h| h.contains(id))
    {
        return false;
    }
    if !m.depends_on.iter().all(|d| is_enabled(d, disabled, who)) {
        return false;
    }
    if disabled.contains(id) {
        return m.admin_only_when_disabled && who.is_admin;
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn switched_off_modules_and_what_depends_on_them_are_off() {
        let none: [BTreeSet<String>; 0] = [];
        let member = Who {
            is_admin: false,
            is_super_admin: false,
            hidden_by_role: &none,
        };
        let admin = Who {
            is_admin: true,
            is_super_admin: false,
            hidden_by_role: &none,
        };
        let off: BTreeSet<String> = ["projects".into(), "clients".into()].into();
        // projects is core: it cannot be switched off.
        assert!(is_enabled("projects", &off, &member));
        assert!(is_enabled("clients", &off, &admin));
        assert!(!is_enabled("clients", &off, &member));
        assert!(!is_enabled("quotes", &off, &member));
        assert!(!is_enabled("no_such_module", &off, &admin));
        let hidden = [BTreeSet::from(["weekly_goals".to_owned()])];
        let person = Who {
            is_admin: false,
            is_super_admin: false,
            hidden_by_role: &hidden,
        };
        assert!(!is_enabled("weekly_goals", &BTreeSet::new(), &person));
        let boss = Who {
            is_admin: true,
            is_super_admin: true,
            hidden_by_role: &hidden,
        };
        assert!(is_enabled("weekly_goals", &BTreeSet::new(), &boss));
    }
}
