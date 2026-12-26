//! The doors of backups, restore and the old migration wizard stubs.
//! Old doors: /admin/backups, /admin/backup/create, /admin/backup/download/<filename>,
//! /admin/backup/delete/<filename>, /admin/restore, /api/backup/restore, /api/migration/wizard/*.

use serde::Deserialize;
use twb_core::axum::http::StatusCode;
use twb_core::axum::response::Response;
use twb_core::serde_json::{Value, json};
use twb_core::{Ctx, Error, Json, Path, Query, Result, Upload};

use crate::store::{
    self, BackupCreated, BackupListReply, DataBackupCreated, DeleteReply, RestoreReply,
    WizardStartReply,
};

#[derive(Debug, Default, Deserialize)]
pub struct BackupQuery {
    page: Option<u32>,
    per_page: Option<u32>,
    q: Option<String>,
    sort: Option<String>,
}

/// `GET /api/v1/backups`: the backups on disk.
pub async fn list(c: Ctx, Query(query): Query<BackupQuery>) -> Result<Json<BackupListReply>> {
    let _user = c.user()?;
    let reply = store::list(
        &c.app,
        query.page.unwrap_or(1),
        query.per_page.unwrap_or(25),
        query.q.as_deref(),
        query.sort.as_deref(),
    )
    .await?;
    Ok(Json(reply))
}

/// `POST /api/v1/backups`: create a full backup archive.
pub async fn create(c: Ctx) -> Result<(StatusCode, Json<BackupCreated>)> {
    let _user = c.user()?;
    let created = store::create_archive(&c.app).await?;
    Ok((StatusCode::CREATED, Json(created)))
}

/// `POST /api/v1/backups/json`: create the old JSON data backup.
pub async fn create_json(c: Ctx) -> Result<(StatusCode, Json<DataBackupCreated>)> {
    let user = c.user()?;
    let created = store::create_data_backup(&c.app, &user).await?;
    Ok((StatusCode::CREATED, Json(created)))
}

/// `GET /api/v1/backups/{filename}/download`: download a backup file.
pub async fn download(c: Ctx, Path(filename): Path<String>) -> Result<Response> {
    let _user = c.user()?;
    let bytes = store::read_backup(&c.app, &filename).await?;
    twb_core::files::download(bytes, &filename)
}

/// `DELETE /api/v1/backups/{filename}`: delete a backup file.
pub async fn delete(c: Ctx, Path(filename): Path<String>) -> Result<Json<DeleteReply>> {
    let _user = c.user()?;
    Ok(Json(store::delete(&c.app, &filename).await?))
}

/// `POST /api/v1/backups/{filename}/restore`: restore from a backup in the backup folder.
pub async fn restore_existing(c: Ctx, Path(filename): Path<String>) -> Result<Json<RestoreReply>> {
    let _user = c.user()?;
    Ok(Json(store::restore_existing(&c.app, &filename).await?))
}

/// `POST /api/v1/backups/restore`: restore from an uploaded backup archive (`backup_file` or `file`).
pub async fn restore_upload(c: Ctx, upload: Upload) -> Result<Json<RestoreReply>> {
    let _user = c.user()?;
    let file = upload
        .files
        .iter()
        .find(|f| f.field == "backup_file" || f.field == "file")
        .or_else(|| upload.files.first())
        .ok_or_else(|| Error::invalid("No backup file provided"))?;
    if file.name.trim().is_empty() {
        return Err(Error::invalid("No file selected"));
    }
    let reply = store::restore_upload(&c.app, &file.name, &file.bytes).await?;
    Ok(Json(reply))
}

/// `POST /api/v1/migration/wizard/start` (old stub of the migration wizard).
pub async fn wizard_start(c: Ctx, Json(body): Json<Value>) -> Result<Json<WizardStartReply>> {
    let user = c.user()?;
    if !body.is_object() {
        return Err(Error::invalid("No data provided"));
    }
    let source = body
        .get("source")
        .and_then(Value::as_str)
        .map(str::trim)
        .unwrap_or_default();
    if !["toggl", "harvest", "csv"].contains(&source) {
        return Err(Error::invalid("Invalid source"));
    }
    let wizard_id = format!("wizard_{}_{}", user.id, c.app.now().unix());
    Ok(Json(WizardStartReply {
        success: true,
        wizard_id,
        next_step: "credentials".to_owned(),
        message: format!("Migration wizard started for {source}"),
    }))
}

/// `POST /api/v1/migration/wizard/{wizard_id}/preview` (old stub: no sample rows yet).
pub async fn wizard_preview(c: Ctx, Path(_wizard_id): Path<String>) -> Result<Json<Value>> {
    let _user = c.user()?;
    Ok(Json(json!({
        "success": true,
        "preview": {"sample_entries": [], "total_count": 0, "date_range": {}},
    })))
}

/// `POST /api/v1/migration/wizard/{wizard_id}/execute` (old stub).
pub async fn wizard_execute(c: Ctx, Path(_wizard_id): Path<String>) -> Result<Json<Value>> {
    let _user = c.user()?;
    Ok(Json(json!({
        "success": true,
        "message": "Migration started",
        "import_id": Value::Null,
    })))
}
