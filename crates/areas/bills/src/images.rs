//! Decorative pictures placed on a bill page (millimetres from the top-left).

use serde::Serialize;
use ts_rs::TS;
use twb_core::rusqlite::{OptionalExtension, params};
use twb_core::{Dec4, Error, Instant, Reader, Result, Tx};

#[derive(Debug, Clone, Serialize, TS)]
pub struct Image {
    pub id: i64,
    pub invoice_id: i64,
    pub filename: String,
    pub original_filename: String,
    #[serde(skip)]
    #[ts(skip)]
    pub file_path: String,
    pub file_size: i64,
    pub mime_type: Option<String>,
    pub position_x: Dec4,
    pub position_y: Dec4,
    pub width: Option<Dec4>,
    pub height: Option<Dec4>,
    pub opacity: Dec4,
    pub z_index: i64,
    pub uploaded_by: i64,
    pub uploaded_at: Instant,
    pub file_extension: String,
    pub is_image: bool,
    pub file_size_display: String,
    pub file_size_kb: f64,
    pub file_size_mb: f64,
}

const COLUMNS: &str =
    "i.id, i.invoice_id, i.filename, i.original_filename, i.file_path, i.file_size,
    i.mime_type, i.position_x, i.position_y, i.width, i.height, i.opacity, i.z_index, i.uploaded_by,
    i.uploaded_at";

fn read(row: &twb_core::rusqlite::Row) -> twb_core::rusqlite::Result<Image> {
    let original: String = row.get(3)?;
    let file_extension = original
        .rsplit_once('.')
        .map(|(_, e)| format!(".{}", e.to_ascii_lowercase()))
        .unwrap_or_default();
    let is_image = matches!(
        file_extension.as_str(),
        ".jpg" | ".jpeg" | ".png" | ".gif" | ".webp" | ".svg"
    );
    let file_size: i64 = row.get(5)?;
    let kb = ((file_size as f64 / 1024.0) * 100.0).round() / 100.0;
    let mb = ((file_size as f64 / (1024.0 * 1024.0)) * 100.0).round() / 100.0;
    let display = if file_size < 1024 {
        format!("{file_size} B")
    } else if file_size < 1024 * 1024 {
        format!("{kb} KB")
    } else {
        format!("{mb} MB")
    };
    Ok(Image {
        id: row.get(0)?,
        invoice_id: row.get(1)?,
        filename: row.get(2)?,
        original_filename: original,
        file_path: row.get(4)?,
        file_size: row.get(5)?,
        mime_type: row.get(6)?,
        position_x: row.get(7)?,
        position_y: row.get(8)?,
        width: row.get(9)?,
        height: row.get(10)?,
        opacity: row.get(11)?,
        z_index: row.get(12)?,
        uploaded_by: row.get(13)?,
        uploaded_at: row.get(14)?,
        file_extension,
        is_image,
        file_size_display: display,
        file_size_kb: kb,
        file_size_mb: mb,
    })
}

/// All pictures of a bill, by layer and then by the time they were put on.
pub fn list(r: &Reader, invoice: i64) -> Result<Vec<Image>> {
    let mut q = r.prepare(&format!(
        "SELECT {COLUMNS} FROM invoice_images i WHERE i.invoice_id = ?1 ORDER BY i.z_index ASC, i.uploaded_at ASC, i.id ASC"
    ))?;
    let rows = q.query_map([invoice], read)?;
    Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
}

pub fn get(r: &Reader, invoice: i64, id: i64) -> Result<Image> {
    r.query_row(
        &format!("SELECT {COLUMNS} FROM invoice_images i WHERE i.id = ?1 AND i.invoice_id = ?2"),
        params![id, invoice],
        read,
    )
    .optional()?
    .ok_or_else(|| Error::not_found("Image not found."))
}

pub struct NewImage {
    pub filename: String,
    pub original_filename: String,
    pub file_path: String,
    pub file_size: i64,
    pub mime_type: Option<String>,
    pub position_x: Dec4,
    pub position_y: Dec4,
    pub width: Option<Dec4>,
    pub height: Option<Dec4>,
    pub opacity: Dec4,
    pub z_index: i64,
}

pub fn create(tx: &Tx, invoice: i64, user: i64, new: &NewImage) -> Result<Image> {
    tx.execute(
        "INSERT INTO invoice_images (invoice_id, filename, original_filename, file_path, file_size, mime_type,
           position_x, position_y, width, height, opacity, z_index, uploaded_by, uploaded_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14)",
        params![
            invoice,
            new.filename,
            new.original_filename,
            new.file_path,
            new.file_size,
            new.mime_type,
            new.position_x,
            new.position_y,
            new.width,
            new.height,
            new.opacity,
            new.z_index,
            user,
            tx.now()
        ],
    )?;
    let id = tx.last_insert_rowid();
    tx.log(
        twb_core::Change::created("invoice_image", id, &new.original_filename)
            .describe(format!("Image put on invoice {invoice}")),
    )?;
    get(tx, invoice, id)
}

pub struct ImageChange {
    pub position_x: Option<Dec4>,
    pub position_y: Option<Dec4>,
    pub width: Option<Option<Dec4>>,
    pub height: Option<Option<Dec4>>,
    pub opacity: Option<Dec4>,
    pub z_index: Option<i64>,
}

pub fn update(tx: &Tx, invoice: i64, id: i64, change: &ImageChange) -> Result<Image> {
    let old = get(tx, invoice, id)?;
    let position_x = change.position_x.unwrap_or(old.position_x);
    let position_y = change.position_y.unwrap_or(old.position_y);
    let width = change.width.unwrap_or(old.width);
    let height = change.height.unwrap_or(old.height);
    let opacity = change.opacity.unwrap_or(old.opacity);
    let z_index = change.z_index.unwrap_or(old.z_index);
    tx.execute(
        "UPDATE invoice_images SET position_x = ?1, position_y = ?2, width = ?3, height = ?4,
           opacity = ?5, z_index = ?6 WHERE id = ?7 AND invoice_id = ?8",
        params![
            position_x, position_y, width, height, opacity, z_index, id, invoice
        ],
    )?;
    get(tx, invoice, id)
}

pub fn delete(tx: &Tx, invoice: i64, id: i64) -> Result<Image> {
    let old = get(tx, invoice, id)?;
    tx.execute(
        "DELETE FROM invoice_images WHERE id = ?1 AND invoice_id = ?2",
        [id, invoice],
    )?;
    tx.log(
        twb_core::Change::deleted("invoice_image", id, &old.original_filename)
            .describe(format!("Image taken off invoice {invoice}")),
    )?;
    Ok(old)
}
