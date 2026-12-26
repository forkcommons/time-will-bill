//! The signed-in person, the permissions, and which rows the person may see. The rules are those of the
//! old program (app/models/user.py).

use std::collections::BTreeSet;

use rusqlite::{Connection, OptionalExtension};

use crate::error::{Error, Result};

#[derive(Debug, Clone)]
pub struct User {
    pub id: i64,
    pub username: String,
    pub full_name: Option<String>,
    pub email: Option<String>,
    /// The old role column: "admin" or "user".
    pub role: String,
    pub is_admin: bool,
    pub is_super_admin: bool,
    pub roles: Vec<String>,
    pub permissions: BTreeSet<String>,
    pub hidden_modules_by_role: Vec<BTreeSet<String>>,
    pub client_id: Option<i64>,
    pub client_portal_enabled: bool,
    pub portal_only: bool,
    pub timezone: Option<String>,
    /// 0 = Sunday, 1 = Monday.
    pub week_start_day: i64,
    pub language: Option<String>,
    pub theme: Option<String>,
}

/// The ids, or `None` for all rows.
pub type Ids = Option<Vec<i64>>;

fn ids(c: &Connection, sql: &str, p: impl rusqlite::Params) -> Result<Vec<i64>> {
    let mut q = c.prepare(sql)?;
    let rows = q.query_map(p, |r| r.get(0))?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

fn column_in(column: &str, ids: &Ids) -> String {
    match ids {
        None => "1=1".to_owned(),
        Some(v) if v.is_empty() => "0=1".to_owned(),
        Some(v) => format!(
            "{column} IN ({})",
            v.iter().map(i64::to_string).collect::<Vec<_>>().join(",")
        ),
    }
}

impl User {
    /// `None` when there is no such person.
    pub fn load(c: &Connection, id: i64) -> Result<Option<User>> {
        let found = c
            .query_row(
                "SELECT id, username, full_name, email, role, client_id, client_portal_enabled, portal_only,
                        timezone, week_start_day, preferred_language, theme_preference
                 FROM users WHERE id = ?1",
                [id],
                |r| {
                    Ok(User {
                        id: r.get(0)?,
                        username: r.get(1)?,
                        full_name: r.get(2)?,
                        email: r.get(3)?,
                        role: r.get(4)?,
                        client_id: r.get(5)?,
                        client_portal_enabled: r.get(6)?,
                        portal_only: r.get(7)?,
                        timezone: r.get(8)?,
                        week_start_day: r.get(9)?,
                        language: r.get(10)?,
                        theme: r.get(11)?,
                        is_admin: false,
                        is_super_admin: false,
                        roles: Vec::new(),
                        permissions: BTreeSet::new(),
                        hidden_modules_by_role: Vec::new(),
                    })
                },
            )
            .optional()?;
        let Some(mut user) = found else {
            return Ok(None);
        };
        {
            let mut q = c.prepare(
                "SELECT r.name, r.hidden_module_ids FROM user_roles ur JOIN roles r ON r.id = ur.role_id
                 WHERE ur.user_id = ?1 ORDER BY ur.assigned_at, r.id",
            )?;
            let rows = q.query_map([id], |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, Option<String>>(1)?))
            })?;
            for row in rows {
                let (name, hidden) = row?;
                user.roles.push(name);
                user.hidden_modules_by_role.push(
                    hidden
                        .and_then(|h| serde_json::from_str(&h).ok())
                        .unwrap_or_default(),
                );
            }
        }
        user.is_admin = user.role == "admin"
            || user
                .roles
                .iter()
                .any(|r| r == "admin" || r == "super_admin");
        user.is_super_admin = user.roles.iter().any(|r| r == "super_admin");
        // As the old program: an old "admin" without roles may do all; others without roles get the role
        // of the old column.
        let sql = if !user.roles.is_empty() {
            "SELECT p.name FROM user_roles ur JOIN role_permissions rp ON rp.role_id = ur.role_id
             JOIN permissions p ON p.id = rp.permission_id WHERE ur.user_id = ?1"
        } else if user.role == "admin" {
            "SELECT name FROM permissions WHERE ?1 IS NOT NULL"
        } else {
            "SELECT p.name FROM users u JOIN roles r ON r.name = u.role
             JOIN role_permissions rp ON rp.role_id = r.id JOIN permissions p ON p.id = rp.permission_id
             WHERE u.id = ?1"
        };
        let mut q = c.prepare(sql)?;
        user.permissions = q
            .query_map([id], |r| r.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        drop(q);
        Ok(Some(user))
    }

    pub fn display_name(&self) -> &str {
        match self.full_name.as_deref().map(str::trim) {
            Some(n) if !n.is_empty() => n,
            _ => &self.username,
        }
    }

    pub fn can(&self, permission: &str) -> bool {
        self.permissions.contains(permission)
    }

    pub fn can_any(&self, permissions: &[&str]) -> bool {
        permissions.iter().any(|p| self.can(p))
    }

    /// 403 without the permission.
    pub fn require(&self, permission: &str) -> Result<()> {
        if self.can(permission) {
            Ok(())
        } else {
            Err(Error::forbidden())
        }
    }

    pub fn see_prices(&self) -> bool {
        self.can("see_prices")
    }

    pub fn see_costs(&self) -> bool {
        self.can("see_costs")
    }

    fn portal_client(&self) -> bool {
        self.client_portal_enabled && self.client_id.is_some()
    }

    /// Limited to assigned clients.
    fn restricted(&self) -> bool {
        self.roles.iter().any(|r| r == "subcontractor")
    }

    fn assigned_clients(&self, c: &Connection) -> Result<Vec<i64>> {
        ids(
            c,
            "SELECT client_id FROM user_clients WHERE user_id = ?1 ORDER BY client_id",
            [self.id],
        )
    }

    /// The clients this person may see.
    pub fn client_ids(&self, c: &Connection) -> Result<Ids> {
        if self.is_admin {
            return Ok(None);
        }
        if self.portal_client() {
            return Ok(Some(self.client_id.into_iter().collect()));
        }
        if self.restricted() {
            return self.assigned_clients(c).map(Some);
        }
        if self.can_any(&["view_all_clients", "view_clients"]) {
            return Ok(None);
        }
        if self.can("view_own_clients") {
            return ids(c, "SELECT id FROM clients WHERE created_by = ?1", [self.id]).map(Some);
        }
        Ok(Some(Vec::new()))
    }

    /// The projects whose pages this person may open.
    pub fn project_ids(&self, c: &Connection) -> Result<Ids> {
        if self.is_admin {
            return Ok(None);
        }
        let of_clients = |clients: &Ids| -> Result<Ids> {
            match clients {
                None => Ok(None),
                list => ids(
                    c,
                    &format!(
                        "SELECT id FROM projects WHERE {}",
                        column_in("client_id", list)
                    ),
                    [],
                )
                .map(Some),
            }
        };
        if self.portal_client() || self.restricted() {
            return of_clients(&self.client_ids(c)?);
        }
        if self.can_any(&["view_all_projects", "view_projects"]) {
            return of_clients(&self.client_ids(c)?);
        }
        if self.can("view_own_projects") {
            return ids(
                c,
                "SELECT id FROM projects WHERE created_by = ?1",
                [self.id],
            )
            .map(Some);
        }
        Ok(Some(Vec::new()))
    }

    /// The projects this person may log time on: a worker logs time on the projects of the office.
    pub fn time_project_ids(&self, c: &Connection) -> Result<Ids> {
        if self.is_admin
            || (!self.portal_client() && !self.restricted() && self.can("create_time_entries"))
        {
            return Ok(None);
        }
        self.project_ids(c)
    }

    /// Which rows this person may see, ready for SQL.
    pub fn scope(&self, c: &Connection) -> Result<Scope> {
        Ok(Scope {
            user_id: self.id,
            is_admin: self.is_admin,
            clients: self.client_ids(c)?,
            projects: self.project_ids(c)?,
        })
    }
}

/// SQL conditions for the rows of one person. They hold only numbers, so they are safe to put in SQL;
/// the column name is fixed text of your code.
#[derive(Debug, Clone)]
pub struct Scope {
    pub user_id: i64,
    pub is_admin: bool,
    pub clients: Ids,
    pub projects: Ids,
}

impl Scope {
    /// Rows of the person only.
    pub fn own(&self, column: &'static str) -> String {
        format!("{column} = {}", self.user_id)
    }

    /// All rows when `all` is true (usually `user.can("view_all_...")`), else the own rows.
    pub fn own_or_all(&self, column: &'static str, all: bool) -> String {
        if all {
            "1=1".to_owned()
        } else {
            self.own(column)
        }
    }

    /// Rows of the clients the person may see.
    pub fn clients(&self, column: &'static str) -> String {
        column_in(column, &self.clients)
    }

    /// Rows of the projects the person may see.
    pub fn projects(&self, column: &'static str) -> String {
        column_in(column, &self.projects)
    }

    pub fn allows_client(&self, id: i64) -> bool {
        self.clients.as_ref().is_none_or(|v| v.contains(&id))
    }

    pub fn allows_project(&self, id: i64) -> bool {
        self.projects.as_ref().is_none_or(|v| v.contains(&id))
    }
}
