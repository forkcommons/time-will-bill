//! Attachments and milestones of a project.

use serde::Serialize;
use serde_json::json;
use ts_rs::TS;
use twb_core::rusqlite::{Connection, OptionalExtension, params};
use twb_core::{Audience, Change, Date, Error, Instant, Reader, Result, Tx, User};

use crate::rules;
use crate::store;

// ---------------------------------------------------------------------------
// Attachments (records; the files themselves live in the data folder)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, TS)]
pub struct Attachment {
    pub id: i64,
    pub project_id: i64,
    pub filename: String,
    pub original_filename: String,
    pub file_size: i64,
    pub file_size_display: String,
    pub mime_type: Option<String>,
    pub description: Option<String>,
    pub is_visible_to_client: bool,
    pub uploaded_by: i64,
    pub uploader: Option<String>,
    pub uploaded_at: Instant,
    pub file_extension: String,
    pub is_image: bool,
    pub is_pdf: bool,
    pub is_document: bool,
    pub download_url: String,
}

const ATTACHMENT_COLUMNS: &str =
    "a.id, a.project_id, a.filename, a.original_filename, a.file_size, a.mime_type,
    a.description, a.is_visible_to_client, a.uploaded_by, u.username, a.uploaded_at";

const ATTACHMENT_FROM: &str = "project_attachments a LEFT JOIN users u ON u.id = a.uploaded_by";

fn read_attachment(x: &twb_core::rusqlite::Row) -> twb_core::rusqlite::Result<Attachment> {
    let original: String = x.get(3)?;
    let size: i64 = x.get(4)?;
    let display = rules::file_size_display(size)
        .map_err(|e| twb_core::rusqlite::Error::ToSqlConversionFailure(Box::new(e)))?;
    let id: i64 = x.get(0)?;
    Ok(Attachment {
        id,
        project_id: x.get(1)?,
        filename: x.get(2)?,
        file_extension: rules::extension_of(&original),
        is_image: rules::is_image(&original),
        is_pdf: rules::is_pdf(&original),
        is_document: rules::is_document(&original),
        original_filename: original,
        file_size: size,
        file_size_display: display,
        mime_type: x.get(5)?,
        description: x.get(6)?,
        is_visible_to_client: x.get(7)?,
        uploaded_by: x.get(8)?,
        uploader: x.get(9)?,
        uploaded_at: x.get(10)?,
        download_url: format!("/api/v1/projects/attachments/{id}/download"),
    })
}

pub fn list_attachments(r: &Reader, project_id: i64) -> Result<Vec<Attachment>> {
    let mut q = r.prepare(&format!(
        "SELECT {ATTACHMENT_COLUMNS} FROM {ATTACHMENT_FROM} WHERE a.project_id = ?1
         ORDER BY a.uploaded_at DESC, a.id DESC"
    ))?;
    let rows = q.query_map([project_id], read_attachment)?;
    Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
}

pub fn find_attachment(c: &Connection, id: i64) -> Result<Option<Attachment>> {
    Ok(c.query_row(
        &format!("SELECT {ATTACHMENT_COLUMNS} FROM {ATTACHMENT_FROM} WHERE a.id = ?1"),
        [id],
        read_attachment,
    )
    .optional()?)
}

pub fn attachment_path(c: &Connection, id: i64) -> Result<Option<(i64, String, String)>> {
    Ok(c.query_row(
        "SELECT project_id, file_path, original_filename FROM project_attachments WHERE id = ?1",
        [id],
        |x| Ok((x.get(0)?, x.get(1)?, x.get(2)?)),
    )
    .optional()?)
}

pub struct NewAttachment<'a> {
    pub filename: &'a str,
    pub original_filename: &'a str,
    pub file_path: &'a str,
    pub file_size: i64,
    pub mime_type: Option<&'a str>,
    pub description: Option<String>,
    pub is_visible_to_client: bool,
}

pub fn insert_attachment(
    tx: &Tx,
    user: &User,
    project_id: i64,
    new: NewAttachment<'_>,
) -> Result<Attachment> {
    let raw = store::visible(tx, user, project_id)?;
    if !store::can_edit(user, raw.created_by) {
        return Err(Error::forbidden());
    }
    let now = tx.now();
    tx.execute(
        "INSERT INTO project_attachments (project_id, filename, original_filename, file_path, file_size,
             mime_type, description, is_visible_to_client, uploaded_by, uploaded_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
        params![
            project_id,
            new.filename,
            new.original_filename,
            new.file_path,
            new.file_size,
            new.mime_type,
            rules::clean_text(new.description),
            new.is_visible_to_client,
            user.id,
            now,
        ],
    )?;
    let id = tx.last_insert_rowid();
    let attachment =
        find_attachment(tx, id)?.ok_or_else(|| Error::internal("attachment not saved"))?;
    tx.log(
        Change::created("project_attachment", id, new.original_filename.to_owned())
            .after(&attachment),
    )?;
    tx.event_for(
        "project.attachment.uploaded",
        json!({"id": attachment.id, "project_id": project_id, "attachment_id": attachment.id}),
        &Audience::new().project(project_id),
    )?;
    Ok(attachment)
}

pub fn delete_attachment(tx: &Tx, user: &User, id: i64) -> Result<(i64, String)> {
    let item = find_attachment(tx, id)?.ok_or_else(|| Error::not_found("Attachment not found"))?;
    let raw = store::visible(tx, user, item.project_id)?;
    if !(user.is_admin || store::can_edit(user, raw.created_by)) {
        return Err(Error::forbidden());
    }
    let path = tx
        .query_row(
            "SELECT file_path FROM project_attachments WHERE id = ?1",
            [id],
            |x| x.get::<_, String>(0),
        )
        .optional()?
        .unwrap_or_default();
    tx.execute("DELETE FROM project_attachments WHERE id = ?1", [id])?;
    tx.log(Change::deleted("project_attachment", id, &item.original_filename).before(&item))?;
    tx.event_for(
        "project.attachment.deleted",
        json!({"id": id, "project_id": item.project_id, "attachment_id": id}),
        &Audience::new().project(item.project_id),
    )?;
    Ok((item.project_id, path))
}

// ---------------------------------------------------------------------------
// Milestones (the old projects API reads and makes them)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, TS)]
pub struct Milestone {
    pub id: i64,
    pub project_id: i64,
    pub name: String,
    pub description: Option<String>,
    pub due_date: Option<Date>,
    pub status: String,
    pub created_by: Option<i64>,
    pub created_at: Instant,
    pub updated_at: Instant,
    pub is_overdue: bool,
}

pub fn list_milestones(r: &Reader, project_id: i64, today: Date) -> Result<Vec<Milestone>> {
    let mut q = r.prepare(
        "SELECT id, project_id, name, description, due_date, status, created_by, created_at, updated_at
         FROM milestones WHERE project_id = ?1
         ORDER BY (due_date IS NULL) ASC, due_date ASC, name ASC",
    )?;
    let rows = q.query_map([project_id], |x| {
        let due_date: Option<Date> = x.get(4)?;
        let status: String = x.get(5)?;
        let is_overdue = due_date.is_some_and(|d| d < today) && status != "completed";
        Ok(Milestone {
            id: x.get(0)?,
            project_id: x.get(1)?,
            name: x.get(2)?,
            description: x.get(3)?,
            due_date,
            status,
            created_by: x.get(6)?,
            created_at: x.get(7)?,
            updated_at: x.get(8)?,
            is_overdue,
        })
    })?;
    Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
}

pub fn create_milestone(
    tx: &Tx,
    user: &User,
    project_id: i64,
    body: &serde_json::Value,
) -> Result<Milestone> {
    let raw = store::visible(tx, user, project_id)?;
    let name = body
        .get("name")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| Error::field("name", "Name is required"))?
        .to_owned();
    let due_date = match body.get("due_date") {
        None | Some(serde_json::Value::Null) => None,
        Some(serde_json::Value::String(text)) if text.trim().is_empty() => None,
        Some(serde_json::Value::String(text)) => {
            Some(Date::parse(text.trim()).map_err(|_| Error::field("due_date", "Invalid date"))?)
        }
        _ => return Err(Error::field("due_date", "Invalid date")),
    };
    let description = rules::clean_text(
        body.get("description")
            .and_then(|v| v.as_str())
            .map(str::to_owned),
    );
    let status = body
        .get("status")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("upcoming")
        .to_owned();
    let now = tx.now();
    tx.execute(
        "INSERT INTO milestones (project_id, name, description, due_date, status, created_by, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?7)",
        params![project_id, name, description, due_date, status, user.id, now],
    )?;
    let id = tx.last_insert_rowid();
    let list = list_milestones(tx, project_id, tx.today()?)?;
    let milestone = list
        .into_iter()
        .find(|m| m.id == id)
        .ok_or_else(|| Error::internal("milestone not saved"))?;
    tx.log(
        Change::created("milestone", id, &raw.name)
            .describe(format!(
                "Added milestone \"{}\" to \"{}\"",
                milestone.name, raw.name
            ))
            .after(&milestone),
    )?;
    Ok(milestone)
}
