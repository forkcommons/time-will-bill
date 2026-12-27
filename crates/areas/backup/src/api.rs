//! The doors of backups and restore.
//! Old doors: /admin/backups, /admin/backup/create, /admin/backup/download/<filename>,
//! /admin/backup/delete/<filename>, /admin/restore, /api/backup/restore.

use serde::Deserialize;
use twb_core::axum::body::to_bytes;
use twb_core::axum::extract::{FromRequest, Multipart, Request};
use twb_core::axum::http::StatusCode;
use twb_core::axum::response::Response;
use twb_core::serde_json::Value;
use twb_core::web::Upload;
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

/// The secret key choice of a restore: the old `secret.key` file, or go on without it.
async fn read_options(req: Request) -> Result<store::RestoreOptions> {
    let is_form = req
        .headers()
        .get("content-type")
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.to_ascii_lowercase().starts_with("multipart/form-data"));
    if is_form {
        let upload = <Upload as FromRequest<()>>::from_request(req, &()).await?;
        let without_key = upload.fields.get("without_key").is_some_and(|v| {
            matches!(
                v.trim().to_ascii_lowercase().as_str(),
                "1" | "true" | "yes" | "on"
            )
        });
        let secret_key = upload
            .files
            .iter()
            .find(|f| f.field == "secret_key" && !f.bytes.is_empty() && f.bytes.len() <= 1024)
            .map(|f| f.bytes.clone());
        return Ok(store::RestoreOptions {
            secret_key,
            without_key,
        });
    }
    let bytes = to_bytes(req.into_body(), 1024 * 1024)
        .await
        .map_err(|_| Error::invalid("The body could not be read."))?;
    if bytes.is_empty() {
        return Ok(store::RestoreOptions::default());
    }
    let value: Value = serde_json::from_slice(&bytes)
        .map_err(|_| Error::invalid("The body is not valid JSON."))?;
    let without_key = value
        .get("without_key")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    Ok(store::RestoreOptions {
        secret_key: None,
        without_key,
    })
}

/// `POST /api/v1/backups/{filename}/restore`: restore from a backup in the backup folder.
pub async fn restore_existing(
    c: Ctx,
    Path(filename): Path<String>,
    req: Request,
) -> Result<Json<RestoreReply>> {
    let _user = c.user()?;
    let options = read_options(req).await?;
    Ok(Json(
        store::restore_existing_with(&c.app, &filename, options).await?,
    ))
}

/// How old a sign-in may be for the secret key download of an office with company sign-in only.
const SECRET_KEY_FRESH_SIGN_IN_SECONDS: i64 = 300;

/// `POST /api/v1/backups/secret-key`: an administrator downloads `secret.key` after typing the
/// local password again. For an office with company sign-in only (or a person without a local
/// password) a fresh sign-in takes the place of the password. Keep the key in another place: a
/// backup holds only its fingerprint.
pub async fn secret_key(c: Ctx, Json(input): Json<Value>) -> Result<Json<Value>> {
    let user = c.user()?;
    let id = user.id;
    let password = input
        .get("password")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned();
    let (hash, provider, local_allowed) = c
        .read(move |r| {
            let (hash, provider): (Option<String>, String) = r.query_row(
                "SELECT password_hash, auth_provider FROM users WHERE id = ?1",
                [id],
                |x| Ok((x.get(0)?, x.get(1)?)),
            )?;
            Ok((
                hash,
                provider,
                twb_core::settings::local_password_allowed(r)?,
            ))
        })
        .await?;
    let use_password =
        local_allowed && provider == "local" && hash.as_deref().is_some_and(|h| !h.is_empty());
    if use_password {
        let ok = twb_core::tokio::task::spawn_blocking(move || {
            twb_core::auth::verify_password(&password, hash.as_deref())
        })
        .await
        .map_err(Error::internal)?;
        if !ok {
            return Err(Error::field("password", "The password is not right."));
        }
    } else {
        let fresh = c.session_created_at.is_some_and(|started| {
            c.app.now().seconds_since(started) <= SECRET_KEY_FRESH_SIGN_IN_SECONDS
        });
        if !fresh {
            return Err(Error::new(
                StatusCode::FORBIDDEN,
                "fresh_sign_in_required",
                "Sign out and sign in again through your company sign-in, then download secret.key right away.",
            ));
        }
    }
    let path = c.app.data_dir().join("secret.key");
    let bytes = std::fs::read(&path)
        .map_err(|_| Error::internal("secret.key is missing or cannot be read"))?;
    use base64::Engine;
    Ok(Json(serde_json::json!({
        "filename": "secret.key",
        "content_base64": base64::engine::general_purpose::STANDARD.encode(bytes),
    })))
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
    // Without the free space the upload does not start.
    let free = store::free_bytes(&dir)?;
    let db_size = std::fs::metadata(c.app.database_path())
        .map(|m| m.len())
        .unwrap_or(0);
    let reserve = db_size.saturating_mul(2).saturating_add(32 * 1024 * 1024);
    let limit = free.saturating_sub(reserve);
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
    // The upload file goes away at every end, also a failed one.
    struct TempRestoreFile(std::path::PathBuf);
    impl Drop for TempRestoreFile {
        fn drop(&mut self) {
            let _ = std::fs::remove_file(&self.0);
        }
    }
    let _temp_guard = TempRestoreFile(temp.clone());
    let read = async {
        let mut form = Multipart::from_request(req, &())
            .await
            .map_err(|_| Error::invalid("The upload could not be read."))?;
        let mut chosen: Option<String> = None;
        let mut secret_key: Option<Vec<u8>> = None;
        let mut without_key = false;
        while let Some(mut field) = form
            .next_field()
            .await
            .map_err(|_| Error::invalid("The upload could not be read."))?
        {
            let field_name = field.name().unwrap_or_default().to_owned();
            if field_name == "without_key" {
                let text = field.text().await.unwrap_or_default();
                without_key = matches!(
                    text.trim().to_ascii_lowercase().as_str(),
                    "1" | "true" | "yes" | "on"
                );
                continue;
            }
            if field_name == "secret_key" {
                let bytes = field.bytes().await.unwrap_or_default();
                if !bytes.is_empty() && bytes.len() <= 1024 {
                    secret_key = Some(bytes.to_vec());
                }
                continue;
            }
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
        }
        Ok::<Option<(String, Option<Vec<u8>>, bool)>, Error>(
            chosen.map(|name| (name, secret_key, without_key)),
        )
    }
    .await;
    let (file_name, secret_key, without_key) =
        read?.ok_or_else(|| Error::invalid("No backup file provided"))?;
    let options = store::RestoreOptions {
        secret_key,
        without_key,
    };
    let reply = store::restore_from_file_with(&c.app, &file_name, &temp, options, None).await;
    Ok(Json(reply?))
}
