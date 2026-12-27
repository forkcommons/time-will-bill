//! Comments on projects, tasks and quotes, their replies, attachments and mention notices.

use serde::Serialize;
use ts_rs::TS;
use twb_core::files::Stored;
use twb_core::rusqlite::types::Value as Sql;
use twb_core::rusqlite::{OptionalExtension, Row, params, params_from_iter};
use twb_core::{
    Audience, Change, Error, Instant, Mail, Reader, Result, Tx, User, serde_json::json,
};

use crate::rules;

#[derive(Debug, Clone, Serialize, TS)]
pub struct CommentAttachment {
    pub id: i64,
    pub comment_id: i64,
    pub filename: String,
    pub original_filename: String,
    pub file_size: i64,
    pub file_size_display: String,
    pub mime_type: Option<String>,
    pub uploaded_by: i64,
    pub uploader: Option<String>,
    pub uploaded_at: Instant,
    pub file_extension: String,
    pub is_image: bool,
    pub is_pdf: bool,
    pub is_document: bool,
    pub download_url: String,
}

#[derive(Debug, Clone)]
pub struct AttachmentRecord {
    pub attachment: CommentAttachment,
    pub file_path: String,
}

/// One comment as old `Comment.to_dict`.
#[derive(Debug, Clone, Serialize, TS)]
pub struct Comment {
    pub id: i64,
    pub content: String,
    pub project_id: Option<i64>,
    pub task_id: Option<i64>,
    pub quote_id: Option<i64>,
    pub user_id: Option<i64>,
    pub client_contact_id: Option<i64>,
    pub author: Option<String>,
    pub author_full_name: Option<String>,
    pub created_at: Instant,
    pub updated_at: Instant,
    pub parent_id: Option<i64>,
    pub is_reply: bool,
    pub reply_count: i64,
    pub target_type: String,
    pub target_name: String,
    pub is_internal: bool,
    pub is_client_comment: bool,
    pub attachments: Vec<CommentAttachment>,
}

const SELECT: &str =
    "SELECT c.id, c.content, c.project_id, c.task_id, c.quote_id, c.user_id, c.client_contact_id,
    u.username, u.full_name, ct.first_name, ct.last_name,
    p.name, t.name, q.title,
    c.created_at, c.updated_at, c.parent_id, c.is_internal, c.is_client_comment,
    (SELECT count(*) FROM comments r WHERE r.parent_id = c.id)
 FROM comments c
 LEFT JOIN users u ON u.id = c.user_id
 LEFT JOIN contacts ct ON ct.id = c.client_contact_id
 LEFT JOIN projects p ON p.id = c.project_id
 LEFT JOIN tasks t ON t.id = c.task_id
 LEFT JOIN quotes q ON q.id = c.quote_id";

fn read_comment(row: &Row) -> twb_core::rusqlite::Result<Comment> {
    let project_id: Option<i64> = row.get(2)?;
    let task_id: Option<i64> = row.get(3)?;
    let quote_id: Option<i64> = row.get(4)?;
    let username: Option<String> = row.get(7)?;
    let full_name: Option<String> = row.get(8)?;
    let first: Option<String> = row.get(9)?;
    let last: Option<String> = row.get(10)?;
    let project_name: Option<String> = row.get(11)?;
    let task_name: Option<String> = row.get(12)?;
    let quote_title: Option<String> = row.get(13)?;
    let (author, author_full_name) = match (username, first, last) {
        (Some(name), _, _) => {
            let full = full_name.filter(|f| !f.is_empty());
            (Some(name), full)
        }
        (None, first, last) => {
            let joined = format!("{} {}", first.unwrap_or_default(), last.unwrap_or_default())
                .trim()
                .to_owned();
            if joined.is_empty() {
                (None, None)
            } else {
                (Some(joined.clone()), Some(joined))
            }
        }
    };
    let (target_type, target_name) = if project_id.is_some() {
        ("project", project_name)
    } else if task_id.is_some() {
        ("task", task_name)
    } else if quote_id.is_some() {
        ("quote", quote_title)
    } else {
        ("unknown", None)
    };
    let parent_id: Option<i64> = row.get(16)?;
    Ok(Comment {
        id: row.get(0)?,
        content: row.get(1)?,
        project_id,
        task_id,
        quote_id,
        user_id: row.get(5)?,
        client_contact_id: row.get(6)?,
        author,
        author_full_name,
        created_at: row.get(14)?,
        updated_at: row.get(15)?,
        parent_id,
        is_reply: parent_id.is_some(),
        reply_count: row.get(19)?,
        target_type: target_type.to_owned(),
        target_name: target_name.unwrap_or_else(|| "Unknown".to_owned()),
        is_internal: row.get(17)?,
        is_client_comment: row.get(18)?,
        attachments: Vec::new(),
    })
}

fn read_attachment(r: &Reader, row: &Row) -> twb_core::rusqlite::Result<AttachmentRecord> {
    let original: String = row.get(3)?;
    let bytes: i64 = row.get(4)?;
    let ext = rules::file_extension(&original);
    let id: i64 = row.get(0)?;
    Ok(AttachmentRecord {
        file_path: row.get(7)?,
        attachment: CommentAttachment {
            id,
            comment_id: row.get(1)?,
            filename: row.get(2)?,
            original_filename: original,
            file_size: bytes,
            file_size_display: rules::file_size_display(bytes),
            mime_type: row.get(5)?,
            uploaded_by: row.get(6)?,
            uploader: r
                .query_row(
                    "SELECT username FROM users WHERE id = ?1",
                    [row.get::<_, i64>(6)?],
                    |u| u.get(0),
                )
                .optional()?,
            uploaded_at: row.get(8)?,
            file_extension: ext.clone(),
            is_image: rules::is_image(&ext),
            is_pdf: rules::is_pdf(&ext),
            is_document: rules::is_document(&ext),
            download_url: rules::download_url(id),
        },
    })
}

const ATTACHMENT_COLUMNS: &str = "id, comment_id, filename, original_filename, file_size, mime_type, uploaded_by, file_path, uploaded_at";

pub fn attachments_of(r: &Reader, comment_id: i64) -> Result<Vec<CommentAttachment>> {
    let mut q = r.prepare(&format!(
        "SELECT {ATTACHMENT_COLUMNS} FROM comment_attachments WHERE comment_id = ?1 ORDER BY uploaded_at ASC, id ASC"
    ))?;
    let rows = q.query_map([comment_id], |row| read_attachment(r, row))?;
    let mut out = Vec::new();
    for row in rows {
        out.push(row?.attachment);
    }
    Ok(out)
}

fn fill_attachments(r: &Reader, comments: &mut [Comment]) -> Result<()> {
    for c in comments {
        c.attachments = attachments_of(r, c.id)?;
    }
    Ok(())
}

pub fn get(r: &Reader, id: i64) -> Result<Comment> {
    let mut c = r
        .query_row(&format!("{SELECT} WHERE c.id = ?1"), [id], read_comment)
        .optional()?
        .ok_or_else(|| Error::not_found("Comment not found"))?;
    c.attachments = attachments_of(r, id)?;
    Ok(c)
}

/// The projects, tasks and people a comment belongs to, for access checks.
pub fn can_access(
    r: &Reader,
    user: &User,
    project_id: Option<i64>,
    task_id: Option<i64>,
    quote_id: Option<i64>,
) -> Result<bool> {
    if user.is_admin {
        return Ok(true);
    }
    let scope = user.scope(r)?;
    if let Some(id) = project_id {
        return Ok(scope.allows_project(id));
    }
    if let Some(id) = task_id {
        let project: Option<i64> = r
            .query_row("SELECT project_id FROM tasks WHERE id = ?1", [id], |x| {
                x.get(0)
            })
            .optional()?
            .flatten();
        return Ok(project.is_none_or(|p| scope.allows_project(p)));
    }
    if let Some(id) = quote_id {
        let found: Option<(Option<i64>, i64)> = r
            .query_row(
                "SELECT project_id, created_by FROM quotes WHERE id = ?1",
                [id],
                |x| Ok((x.get(0)?, x.get(1)?)),
            )
            .optional()?;
        return Ok(match found {
            Some((_, created_by)) if created_by == user.id => true,
            Some((Some(p), _)) => scope.allows_project(p),
            _ => false,
        });
    }
    Ok(false)
}

pub fn can_edit(comment: &Comment, user: &User) -> bool {
    user.is_admin || comment.user_id == Some(user.id)
}

pub struct TargetQuery {
    pub project_id: Option<i64>,
    pub task_id: Option<i64>,
    pub quote_id: Option<i64>,
    pub include_replies: bool,
    pub include_internal: bool,
}

/// A target that exists and that `user` may see. `not_found` for one that does not exist or is hidden.
pub fn check_target(
    r: &Reader,
    user: &User,
    project_id: Option<i64>,
    task_id: Option<i64>,
    quote_id: Option<i64>,
) -> Result<()> {
    if let Some(id) = project_id {
        let exists: Option<i64> = r
            .query_row("SELECT id FROM projects WHERE id = ?1", [id], |x| x.get(0))
            .optional()?;
        if exists.is_none() {
            return Err(Error::not_found("Project not found"));
        }
    } else if let Some(id) = task_id {
        let exists: Option<i64> = r
            .query_row("SELECT id FROM tasks WHERE id = ?1", [id], |x| x.get(0))
            .optional()?;
        if exists.is_none() {
            return Err(Error::not_found("Task not found"));
        }
    } else if let Some(id) = quote_id {
        let exists: Option<i64> = r
            .query_row("SELECT id FROM quotes WHERE id = ?1", [id], |x| x.get(0))
            .optional()?;
        if exists.is_none() {
            return Err(Error::not_found("Quote not found"));
        }
    }
    if !can_access(r, user, project_id, task_id, quote_id)? {
        return Err(Error::not_found("Comment not found"));
    }
    Ok(())
}

pub fn list(r: &Reader, user: &User, target: TargetQuery) -> Result<Vec<Comment>> {
    check_target(r, user, target.project_id, target.task_id, target.quote_id)?;
    let mut filter = String::new();
    let mut values: Vec<Sql> = Vec::new();
    if let Some(id) = target.project_id {
        filter.push_str(" AND c.project_id = ?");
        values.push(Sql::Integer(id));
    } else if let Some(id) = target.task_id {
        filter.push_str(" AND c.task_id = ?");
        values.push(Sql::Integer(id));
    } else if let Some(id) = target.quote_id {
        filter.push_str(" AND c.quote_id = ?");
        values.push(Sql::Integer(id));
        if !target.include_internal {
            filter.push_str(" AND c.is_internal = 0");
        }
    }
    if !target.include_replies {
        filter.push_str(" AND c.parent_id IS NULL");
    }
    let mut q = r.prepare(&format!(
        "{SELECT} WHERE 1=1{filter} ORDER BY c.created_at ASC, c.id ASC"
    ))?;
    let mut out: Vec<Comment> = q
        .query_map(params_from_iter(&values), read_comment)?
        .collect::<twb_core::rusqlite::Result<_>>()?;
    fill_attachments(r, &mut out)?;
    Ok(out)
}

pub fn recent(r: &Reader, user: &User, limit: i64) -> Result<Vec<Comment>> {
    let scope = user.scope(r)?;
    let condition = format!(
        "({} OR {} OR {})",
        scope.projects("c.project_id"),
        scope.projects("t.project_id"),
        scope.projects("q.project_id")
    );
    let mut q = r.prepare(&format!(
        "{SELECT} WHERE {condition} ORDER BY c.created_at DESC, c.id DESC LIMIT ?1"
    ))?;
    let mut out: Vec<Comment> = q
        .query_map([limit.max(0)], read_comment)?
        .collect::<twb_core::rusqlite::Result<_>>()?;
    fill_attachments(r, &mut out)?;
    Ok(out)
}

pub fn by_user(r: &Reader, user_id: i64, limit: Option<i64>) -> Result<Vec<Comment>> {
    let limit = limit.filter(|n| *n > 0).unwrap_or(-1);
    let mut q = r.prepare(&format!(
        "{SELECT} WHERE c.user_id = ?1 ORDER BY c.created_at DESC, c.id DESC LIMIT ?2"
    ))?;
    let mut out: Vec<Comment> = q
        .query_map(params![user_id, limit], read_comment)?
        .collect::<twb_core::rusqlite::Result<_>>()?;
    fill_attachments(r, &mut out)?;
    Ok(out)
}

pub fn replies(r: &Reader, parent_id: i64) -> Result<Vec<Comment>> {
    let mut q = r.prepare(&format!(
        "{SELECT} WHERE c.parent_id = ?1 ORDER BY c.created_at ASC, c.id ASC"
    ))?;
    let mut out: Vec<Comment> = q
        .query_map([parent_id], read_comment)?
        .collect::<twb_core::rusqlite::Result<_>>()?;
    fill_attachments(r, &mut out)?;
    Ok(out)
}

pub struct NewComment {
    pub content: String,
    pub project_id: Option<i64>,
    pub task_id: Option<i64>,
    pub quote_id: Option<i64>,
    pub parent_id: Option<i64>,
    pub is_internal: Option<bool>,
}

fn clean(content: &str) -> Result<String> {
    let text = content.trim();
    if text.is_empty() {
        return Err(Error::field("content", "Comment content cannot be empty"));
    }
    Ok(text.to_owned())
}

/// Who is told on the live screens about a change of this comment: the people who may see
/// the project it belongs to (a quote without a project: its maker).
fn comment_audience(
    r: &Reader,
    project_id: Option<i64>,
    task_id: Option<i64>,
    quote_id: Option<i64>,
) -> Result<Audience> {
    if let Some(id) = project_id {
        return Ok(Audience::new().project(id));
    }
    if let Some(id) = task_id {
        let project: Option<i64> = r
            .query_row("SELECT project_id FROM tasks WHERE id = ?1", [id], |x| {
                x.get(0)
            })
            .optional()?
            .flatten();
        if let Some(project) = project {
            return Ok(Audience::new().project(project));
        }
    }
    if let Some(id) = quote_id {
        let found: Option<(Option<i64>, i64)> = r
            .query_row(
                "SELECT project_id, created_by FROM quotes WHERE id = ?1",
                [id],
                |x| Ok((x.get(0)?, x.get(1)?)),
            )
            .optional()?;
        if let Some((Some(project), _)) = found {
            return Ok(Audience::new().project(project));
        }
        if let Some((None, created_by)) = found {
            return Ok(Audience::new().user(created_by));
        }
    }
    Ok(Audience::new())
}

/// Adds a comment of a client contact on the client's project (the old portal comment route).
/// No office person wrote it, so it is shown to the client and not internal.
pub fn create_client_comment(
    tx: &Tx,
    project_id: i64,
    contact_id: i64,
    content: &str,
    project_name: &str,
) -> Result<(i64, Instant)> {
    let now = tx.now();
    tx.execute(
        "INSERT INTO comments (content, project_id, client_contact_id, is_internal, is_client_comment,
             created_at, updated_at) VALUES (?1, ?2, ?3, 0, 1, ?4, ?4)",
        params![content, project_id, contact_id, now],
    )?;
    let id = tx.last_insert_rowid();
    tx.log(
        Change::created("comment", id, project_name)
            .describe(format!("Added a comment on project \"{project_name}\"")),
    )?;
    Ok((id, now))
}

/// Removes the comments of a deleted project (project delete hook; notes owns `comments`).
pub fn delete_for_project(tx: &Tx, project_id: i64) -> Result<()> {
    tx.execute("DELETE FROM comments WHERE project_id = ?1", [project_id])?;
    Ok(())
}

pub fn create(tx: &Tx, user: &User, new: NewComment) -> Result<Comment> {
    let content = clean(&new.content)?;
    let targets = [
        new.project_id.is_some(),
        new.task_id.is_some(),
        new.quote_id.is_some(),
    ]
    .into_iter()
    .filter(|x| *x)
    .count();
    if targets == 0 {
        return Err(Error::invalid(
            "Comment must be associated with a project, task, or quote",
        ));
    }
    if targets > 1 {
        return Err(Error::invalid(
            "Comment cannot be associated with multiple targets",
        ));
    }
    check_target(tx, user, new.project_id, new.task_id, new.quote_id)?;
    if let Some(parent_id) = new.parent_id {
        let parent: Option<(Option<i64>, Option<i64>, Option<i64>)> = tx
            .query_row(
                "SELECT project_id, task_id, quote_id FROM comments WHERE id = ?1",
                [parent_id],
                |x| Ok((x.get(0)?, x.get(1)?, x.get(2)?)),
            )
            .optional()?;
        let Some((pp, pt, pq)) = parent else {
            return Err(Error::not_found("Parent comment not found"));
        };
        let same = (new.project_id.is_some() && pp == new.project_id)
            || (new.task_id.is_some() && pt == new.task_id)
            || (new.quote_id.is_some() && pq == new.quote_id);
        if !same {
            return Err(Error::field("parent_id", "Invalid parent comment"));
        }
    }
    let now = tx.now();
    tx.execute(
        "INSERT INTO comments (content, project_id, task_id, quote_id, user_id, client_contact_id,
             is_internal, is_client_comment, created_at, updated_at, parent_id)
         VALUES (?1, ?2, ?3, ?4, ?5, NULL, ?6, 0, ?7, ?7, ?8)",
        params![
            content,
            new.project_id,
            new.task_id,
            new.quote_id,
            user.id,
            new.is_internal.unwrap_or(true),
            now,
            new.parent_id
        ],
    )?;
    let comment = get(tx, tx.last_insert_rowid())?;
    tx.log(
        Change::created("comment", comment.id, &comment.target_name)
            .describe(format!(
                "Added a comment on {} \"{}\"",
                comment.target_type, comment.target_name
            ))
            .after(&comment),
    )?;
    let audience = comment_audience(tx, comment.project_id, comment.task_id, comment.quote_id)?;
    tx.event_for(
        "comment.created",
        json!({
            "id": comment.id,
            "user_id": user.id,
            "project_id": comment.project_id,
            "task_id": comment.task_id,
            "quote_id": comment.quote_id,
            "target_type": comment.target_type,
        }),
        &audience,
    )?;
    notify_mentions(tx, &comment, user)?;
    Ok(comment)
}

pub fn update(tx: &Tx, user: &User, id: i64, content: &str) -> Result<Comment> {
    let old = get(tx, id)?;
    if !can_edit(&old, user) {
        return Err(Error::forbidden());
    }
    let text = clean(content)?;
    tx.execute(
        "UPDATE comments SET content = ?1, updated_at = ?2 WHERE id = ?3",
        params![text, tx.now(), id],
    )?;
    let comment = get(tx, id)?;
    tx.log(
        Change::updated("comment", id, &comment.target_name)
            .before(&old)
            .after(&comment),
    )?;
    let audience = comment_audience(tx, comment.project_id, comment.task_id, comment.quote_id)?;
    tx.event_for(
        "comment.updated",
        json!({
            "id": id,
            "user_id": user.id,
            "project_id": comment.project_id,
            "task_id": comment.task_id,
            "quote_id": comment.quote_id,
        }),
        &audience,
    )?;
    Ok(comment)
}

/// Delete the comment. With replies the text is cleared and the row stays. Returns the files to remove.
pub fn delete(tx: &Tx, user: &User, id: i64) -> Result<Vec<String>> {
    let old = get(tx, id)?;
    if !can_edit(&old, user) {
        return Err(Error::forbidden());
    }
    let mut files = Vec::new();
    if old.reply_count > 0 {
        tx.execute(
            "UPDATE comments SET content = '[Comment deleted]', updated_at = ?1 WHERE id = ?2",
            params![tx.now(), id],
        )?;
        let cleared = get(tx, id)?;
        tx.log(
            Change::updated("comment", id, &cleared.target_name)
                .describe("Comment deleted; replies kept")
                .before(&old)
                .after(&cleared),
        )?;
    } else {
        let mut q =
            tx.prepare("SELECT file_path FROM comment_attachments WHERE comment_id = ?1")?;
        files = q
            .query_map([id], |x| x.get(0))?
            .collect::<twb_core::rusqlite::Result<_>>()?;
        drop(q);
        tx.execute("DELETE FROM comments WHERE id = ?1", [id])?;
        tx.log(Change::deleted("comment", id, &old.target_name).before(&old))?;
    }
    let audience = comment_audience(tx, old.project_id, old.task_id, old.quote_id)?;
    tx.event_for(
        "comment.deleted",
        json!({
            "id": id,
            "user_id": user.id,
            "project_id": old.project_id,
            "task_id": old.task_id,
            "quote_id": old.quote_id,
        }),
        &audience,
    )?;
    Ok(files)
}

pub fn add_attachment(
    tx: &Tx,
    comment_id: i64,
    uploaded_by: i64,
    stored: &Stored,
) -> Result<CommentAttachment> {
    let filename = stored
        .path
        .rsplit('/')
        .next()
        .unwrap_or(&stored.path)
        .to_owned();
    tx.execute(
        "INSERT INTO comment_attachments (comment_id, filename, original_filename, file_path, file_size,
             mime_type, uploaded_by, uploaded_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
        params![
            comment_id,
            filename,
            stored.name,
            stored.path,
            stored.size as i64,
            stored.mime,
            uploaded_by,
            tx.now()
        ],
    )?;
    let id = tx.last_insert_rowid();
    let mut q = tx.prepare(&format!(
        "SELECT {ATTACHMENT_COLUMNS} FROM comment_attachments WHERE id = ?1"
    ))?;
    let record = q.query_row([id], |row| read_attachment(tx, row))?;
    drop(q);
    tx.log(
        Change::created("comment_attachment", id, &stored.name)
            .describe(format!("Added attachment \"{}\"", stored.name)),
    )?;
    Ok(record.attachment)
}

pub fn attachment(r: &Reader, id: i64) -> Result<AttachmentRecord> {
    let mut q = r.prepare(&format!(
        "SELECT {ATTACHMENT_COLUMNS} FROM comment_attachments WHERE id = ?1"
    ))?;
    let record = q
        .query_row([id], |row| read_attachment(r, row))
        .optional()?
        .ok_or_else(|| Error::not_found("Attachment not found"))?;
    Ok(record)
}

/// The comment of an attachment, so the caller can check who may see or change it.
pub fn attachment_comment(r: &Reader, attachment_id: i64) -> Result<(AttachmentRecord, Comment)> {
    let record = attachment(r, attachment_id)?;
    let comment = get(r, record.attachment.comment_id)?;
    Ok((record, comment))
}

/// Remove the attachment row. Returns the file path to remove from the disk.
pub fn delete_attachment(tx: &Tx, user: &User, id: i64) -> Result<String> {
    let (record, comment) = attachment_comment(tx, id)?;
    if !can_edit(&comment, user) {
        return Err(Error::forbidden());
    }
    tx.execute("DELETE FROM comment_attachments WHERE id = ?1", [id])?;
    tx.log(
        Change::deleted(
            "comment_attachment",
            id,
            &record.attachment.original_filename,
        )
        .before(&record.attachment),
    )?;
    Ok(record.file_path)
}

struct MentionedUser {
    full_name: Option<String>,
    username: String,
    email: Option<String>,
}

/// Tell every teammate named with `@name` in a task comment by mail, as the old mention notice did.
fn notify_mentions(tx: &Tx, comment: &Comment, actor: &User) -> Result<()> {
    let handles = rules::extract_mention_usernames(&comment.content);
    if handles.is_empty() {
        return Ok(());
    }
    let names: Vec<&str> = handles.iter().map(String::as_str).collect();
    let marks = vec!["?"; names.len()].join(",");
    let mut q = tx.prepare(&format!(
        "SELECT id, username, full_name, email, email_notifications, notification_task_comments
         FROM users WHERE twb_lower(username) IN ({marks}) AND is_active = 1 AND id <> ?"
    ))?;
    let mut values: Vec<Sql> = names.iter().map(|h| Sql::Text((*h).to_owned())).collect();
    values.push(Sql::Integer(actor.id));
    let people: Vec<(i64, MentionedUser, bool, bool)> = q
        .query_map(params_from_iter(&values), |row| {
            Ok((
                row.get::<_, i64>(0)?,
                MentionedUser {
                    username: row.get(1)?,
                    full_name: row.get(2)?,
                    email: row.get(3)?,
                },
                row.get::<_, bool>(4)?,
                row.get::<_, bool>(5)?,
            ))
        })?
        .collect::<twb_core::rusqlite::Result<_>>()?;
    drop(q);
    let base: String = tx.setting("app_base_url")?;
    let link = match (comment.task_id, comment.project_id, comment.quote_id) {
        (Some(id), _, _) => format!("/tasks/{id}"),
        (_, Some(id), _) => format!("/projects/{id}"),
        (_, _, Some(id)) => format!("/quotes/{id}"),
        _ => String::new(),
    };
    let url = if base.trim().is_empty() || link.is_empty() {
        link
    } else {
        format!("{}{link}", base.trim_end_matches('/'))
    };
    let actor_name = actor.display_name();
    for (person_id, person, mail_on, task_comments) in people {
        // A mention only tells someone who may see the project, task or quote of the comment.
        let Some(target_user) = User::load(tx, person_id)? else {
            continue;
        };
        if !can_access(
            tx,
            &target_user,
            comment.project_id,
            comment.task_id,
            comment.quote_id,
        )? {
            continue;
        }
        let Some(email) = person.email.filter(|e| !e.is_empty()) else {
            continue;
        };
        if !mail_on {
            continue;
        }
        if comment.task_id.is_some() && !task_comments {
            continue;
        }
        let display = person
            .full_name
            .as_deref()
            .map(str::trim)
            .filter(|n| !n.is_empty())
            .unwrap_or(&person.username);
        let subject = format!(
            "You were mentioned in a comment on: {}",
            comment.target_name
        );
        let view = if url.is_empty() {
            String::new()
        } else {
            format!("\nView: {url}\n")
        };
        let text = format!(
            "Hello {display},\n\n{actor_name} mentioned you in a comment on {} \"{}\".\n\nComment:\n{}\n\n{}: {}\n{view}\n---\nTime Will Bill - Time Tracking & Project Management\n",
            comment.target_type,
            comment.target_name,
            comment.content,
            comment.target_type,
            comment.target_name
        );
        let mail = Mail::to(email, subject, text);
        tx.mail(&mail)?;
    }
    Ok(())
}

/// The people to tell by browser push about an `@name` mention, and the note to send.
/// (Old `notify_mentioned_users`: every active named person, never the author.)
pub fn mention_push(
    r: &twb_core::Reader,
    comment: &Comment,
    actor_name: &str,
) -> Result<Option<serde_json::Value>> {
    let handles = rules::extract_mention_usernames(&comment.content);
    if handles.is_empty() {
        return Ok(None);
    }
    let names: Vec<&str> = handles.iter().map(String::as_str).collect();
    let marks = vec!["?"; names.len()].join(",");
    let mut values: Vec<Sql> = names.iter().map(|h| Sql::Text((*h).to_owned())).collect();
    values.push(Sql::Integer(comment.user_id.unwrap_or(-1)));
    let mut q = r.prepare(&format!(
        "SELECT id FROM users WHERE twb_lower(username) IN ({marks}) AND is_active = 1 AND id <> ?"
    ))?;
    let mut people: Vec<i64> = q
        .query_map(params_from_iter(&values), |row| row.get(0))?
        .collect::<twb_core::rusqlite::Result<_>>()?;
    drop(q);
    people.sort_unstable();
    people.dedup();
    // Only people who may see the project, task or quote of the comment.
    let mut allowed = Vec::new();
    for id in people {
        let Some(target) = User::load(r, id)? else {
            continue;
        };
        if can_access(
            r,
            &target,
            comment.project_id,
            comment.task_id,
            comment.quote_id,
        )? {
            allowed.push(id);
        }
    }
    let people = allowed;
    if people.is_empty() {
        return Ok(None);
    }
    let link = match (comment.task_id, comment.project_id, comment.quote_id) {
        (Some(id), _, _) => format!("/tasks/{id}"),
        (_, Some(id), _) => format!("/projects/{id}"),
        (_, _, Some(id)) => format!("/quotes/{id}"),
        _ => String::new(),
    };
    let note = rules::build_mention_note(
        actor_name,
        &comment.content,
        comment.id,
        &comment.target_type,
        &comment.target_name,
        (!link.is_empty()).then_some(link),
    );
    Ok(Some(serde_json::json!({
        "users": people,
        "note": note,
    })))
}
