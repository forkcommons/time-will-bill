//! Who may see and change the prices of a project or a client.

use twb_core::rusqlite::{Connection, OptionalExtension};
use twb_core::{Error, Result, User};

/// The facts about a project that the price rules need to check access.
pub struct ProjectInfo {
    pub name: String,
    pub created_by: Option<i64>,
    pub is_fixed_fee: bool,
}

/// The project, when this person may see it; else "not found".
pub fn project_visible(c: &Connection, user: &User, id: i64) -> Result<ProjectInfo> {
    let row: Option<(String, Option<i64>, bool)> = c
        .query_row(
            "SELECT name, created_by, is_fixed_fee FROM projects WHERE id = ?1",
            [id],
            |x| Ok((x.get(0)?, x.get(1)?, x.get(2)?)),
        )
        .optional()?;
    let Some((name, created_by, is_fixed_fee)) = row else {
        return Err(Error::not_found("Project not found"));
    };
    if !user.scope(c)?.allows_project(id) {
        return Err(Error::not_found("Project not found"));
    }
    Ok(ProjectInfo {
        name,
        created_by,
        is_fixed_fee,
    })
}

/// The old rule: an admin, a project editor, or the owner with `edit_own_projects`.
pub fn can_edit(user: &User, created_by: Option<i64>) -> bool {
    user.is_admin
        || user.can_any(&["edit_projects", "edit_all_projects"])
        || (user.can("edit_own_projects") && created_by == Some(user.id))
}

/// The project, when this person may see it and change it.
pub fn project_editable(c: &Connection, user: &User, id: i64) -> Result<ProjectInfo> {
    let project = project_visible(c, user, id)?;
    if !can_edit(user, project.created_by) {
        return Err(Error::forbidden());
    }
    Ok(project)
}

/// For the old API: an owner may also change their project with a write token.
pub fn can_edit_api(user: &User, created_by: Option<i64>) -> bool {
    can_edit(user, created_by) || created_by == Some(user.id)
}
