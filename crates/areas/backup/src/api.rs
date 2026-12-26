//! The doors of backups and restore.
//! Old doors: /admin/backups, /admin/backup/create, /admin/backup/download/<filename>,
//! /admin/backup/delete/<filename>, /admin/restore, /api/backup/restore.

use serde::Deserialize;
use twb_core::axum::extract::{FromRequest, Multipart, Request};
use twb_core::axum::http::StatusCode;
use twb_core::axum::response::Response;
use twb_core::{Ctx, Error, Json, Path, Query, Result};

use crate::store::{
    self, BackupCreated, BackupListReply, DataBackupCreated, DeleteReply, RestoreReply,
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
/// The upload is streamed to disk, so it can be larger than 20 MB; its size is limited by the free
/// space of the disk.
pub async fn restore_upload(c: Ctx, req: Request) -> Result<Json<RestoreReply>> {
    let _user = c.user()?;
    let dir = store::backup_dir(&c.app).await?;
    let too_big = || {
        Error::new(
            StatusCode::PAYLOAD_TOO_LARGE,
            "too_large",
            "There is not enough free space on the disk for this backup.",
        )
    };
    // Keep room for the database, its safety copy and the files that come back.
    let free = store::free_bytes(&dir);
    let db_size = std::fs::metadata(c.app.database_path())
        .map(|m| m.len())
        .unwrap_or(0);
    let reserve = db_size.saturating_mul(2).saturating_add(32 * 1024 * 1024);
    let limit = free.map(|f| f.saturating_sub(reserve)).unwrap_or(u64::MAX);
    if limit == 0 {
        return Err(too_big());
    }
    if let Some(length) = req
        .headers()
        .get("content-length")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.parse::<u64>().ok())
        && length > limit.saturating_add(1024 * 1024)
    {
        return Err(too_big());
    }
    let suffix: String = twb_core::auth::random_token()
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .take(16)
        .collect();
    let temp = dir.join(format!("restore_{suffix}.zip"));
    let read = async {
        let mut form = Multipart::from_request(req, &())
            .await
            .map_err(|_| Error::invalid("The upload could not be read."))?;
        let mut chosen: Option<String> = None;
        while let Some(mut field) = form
            .next_field()
            .await
            .map_err(|_| Error::invalid("The upload could not be read."))?
        {
            let field_name = field.name().unwrap_or_default().to_owned();
            let Some(file_name) = field.file_name().map(str::to_owned) else {
                continue;
            };
            if file_name.trim().is_empty() {
                continue;
            }
            let preferred = field_name == "backup_file" || field_name == "file";
            if chosen.is_some() && !preferred {
                continue;
            }
            let mut out = std::fs::File::create(&temp).map_err(Error::internal)?;
            let mut written: u64 = 0;
            while let Some(chunk) = field
                .chunk()
                .await
                .map_err(|_| Error::invalid("The upload could not be read."))?
            {
                written = written.saturating_add(chunk.len() as u64);
                if written > limit {
                    return Err(too_big());
                }
                std::io::Write::write_all(&mut out, &chunk).map_err(Error::internal)?;
            }
            chosen = Some(file_name);
            if preferred {
                break;
            }
        }
        Ok::<Option<String>, Error>(chosen)
    }
    .await;
    let chosen = match read {
        Ok(chosen) => chosen,
        Err(e) => {
            let _ = std::fs::remove_file(&temp);
            return Err(e);
        }
    };
    let Some(file_name) = chosen else {
        let _ = std::fs::remove_file(&temp);
        return Err(Error::invalid("No backup file provided"));
    };
    let reply = store::restore_from_file(&c.app, &file_name, &temp).await;
    let _ = std::fs::remove_file(&temp);
    Ok(Json(reply?))
}
