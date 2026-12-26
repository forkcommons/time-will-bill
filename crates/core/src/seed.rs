//! Puts permissions, roles and the settings row in place. A permission is given to a role only when the
//! permission or the role is new, so that what the office took away stays away.

use std::collections::BTreeSet;

use rusqlite::OptionalExtension;

use crate::db::Tx;
use crate::error::Result;
use crate::seed_data::ROLES;

pub(crate) fn seed(tx: &Tx) -> Result<()> {
    let now = tx.now();
    let mut new_permissions = BTreeSet::new();
    for p in tx.registry().permissions.values() {
        let added = tx.execute(
            "INSERT OR IGNORE INTO permissions (name, description, category, created_at) VALUES (?1, ?2, ?3, ?4)",
            (p.name, p.description, p.category, now),
        )?;
        if added == 1 {
            new_permissions.insert(p.name);
        }
    }
    for (role, description, permissions) in ROLES {
        let found: Option<i64> = tx
            .query_row("SELECT id FROM roles WHERE name = ?1", [role], |r| r.get(0))
            .optional()?;
        let (id, new_role) = match found {
            Some(id) => (id, false),
            None => {
                tx.execute(
                    "INSERT INTO roles (name, description, is_system_role, created_at, updated_at) VALUES (?1, ?2, 1, ?3, ?3)",
                    (role, description, now),
                )?;
                (tx.last_insert_rowid(), true)
            }
        };
        // The roles of the old program, and what areas add to them.
        let of_areas = tx
            .registry()
            .permissions
            .values()
            .filter(|p| *role == "super_admin" || p.roles.contains(role))
            .map(|p| p.name);
        for name in permissions.iter().copied().chain(of_areas) {
            if new_role || new_permissions.contains(name) {
                tx.execute(
                    "INSERT OR IGNORE INTO role_permissions (role_id, permission_id, created_at)
                     SELECT ?1, id, ?3 FROM permissions WHERE name = ?2",
                    (id, name, now),
                )?;
            }
        }
    }
    let settings: i64 = tx.query_row("SELECT count(*) FROM settings", [], |r| r.get(0))?;
    if settings == 0 {
        tx.execute(
            "INSERT INTO settings (created_at, updated_at, allow_self_register) VALUES (?1, ?1, 0)",
            [now],
        )?;
    }
    // The hooks hear that the office settings are loaded (an empty key).
    crate::settings::notify_settings_changed(tx, "");
    Ok(())
}
