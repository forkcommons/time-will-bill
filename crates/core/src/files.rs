//! Uploaded files: in the data folder, outside everything that is served as a page. The name on disk is
//! random; the kind is checked by the ending and by the first bytes.

use std::path::{Component, Path, PathBuf};

use axum::body::Body;
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::Response;

use crate::auth::random_token;
use crate::error::{Error, Result};
use crate::private;

/// What an upload may be.
#[derive(Debug, Clone, Copy)]
pub struct Rules {
    pub max_bytes: usize,
    pub extensions: &'static [&'static str],
}

impl Rules {
    pub const IMAGES: Rules = Rules {
        max_bytes: 5 * 1024 * 1024,
        extensions: &["png", "jpg", "jpeg", "gif", "webp"],
    };
    pub const DOCUMENTS: Rules = Rules {
        max_bytes: 10 * 1024 * 1024,
        extensions: &[
            "png", "jpg", "jpeg", "gif", "webp", "pdf", "txt", "csv", "doc", "docx", "xls", "xlsx",
            "odt", "ods", "zip",
        ],
    };
}

#[derive(Debug, Clone)]
pub struct Stored {
    /// Relative to the file folder; store this in the database.
    pub path: String,
    /// The name the person gave, made safe.
    pub name: String,
    pub size: u64,
    pub mime: &'static str,
}

/// The last part of the name without characters that a system cannot take.
pub fn safe_name(name: &str) -> String {
    let base = name.rsplit(['/', '\\']).next().unwrap_or("");
    let clean: String = base
        .chars()
        .map(|c| {
            if c.is_control() || "<>:\"|?*".contains(c) {
                '_'
            } else {
                c
            }
        })
        .collect();
    let clean = clean.trim_matches([' ', '.']);
    let mut cut: String = clean.chars().take(120).collect();
    if let Some((_, ext)) = clean.rsplit_once('.')
        && clean.chars().count() > 120
        && ext.len() <= 8
    {
        cut = format!("{}.{ext}", clean.chars().take(110).collect::<String>());
    }
    if cut.is_empty() {
        "file".to_owned()
    } else {
        cut
    }
}

fn extension(name: &str) -> String {
    name.rsplit_once('.')
        .map(|(_, e)| e.to_ascii_lowercase())
        .unwrap_or_default()
}

fn mime_of(ext: &str) -> &'static str {
    match ext {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "svg" => "image/svg+xml",
        "pdf" => "application/pdf",
        "txt" => "text/plain; charset=utf-8",
        "csv" => "text/csv; charset=utf-8",
        "json" => "application/json",
        "xml" => "application/xml",
        "zip" => "application/zip",
        "doc" => "application/msword",
        "docx" => "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
        "xls" => "application/vnd.ms-excel",
        "xlsx" => "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
        "odt" => "application/vnd.oasis.opendocument.text",
        "ods" => "application/vnd.oasis.opendocument.spreadsheet",
        _ => "application/octet-stream",
    }
}

fn content_fits(ext: &str, b: &[u8]) -> bool {
    match ext {
        "png" => b.starts_with(b"\x89PNG\r\n\x1a\n"),
        "jpg" | "jpeg" => b.starts_with(b"\xff\xd8\xff"),
        "gif" => b.starts_with(b"GIF87a") || b.starts_with(b"GIF89a"),
        "webp" => b.len() > 12 && b.starts_with(b"RIFF") && &b[8..12] == b"WEBP",
        "pdf" => b.starts_with(b"%PDF-"),
        "zip" | "docx" | "xlsx" | "odt" | "ods" => {
            b.starts_with(b"PK\x03\x04") || b.starts_with(b"PK\x05\x06")
        }
        "doc" | "xls" => b.starts_with(b"\xd0\xcf\x11\xe0"),
        "txt" | "csv" | "json" | "xml" | "svg" => !b.contains(&0),
        _ => true,
    }
}

#[derive(Debug, Clone)]
pub struct Files {
    root: PathBuf,
}

impl Files {
    pub(crate) fn new(root: PathBuf) -> Files {
        Files { root }
    }

    /// The full path of a stored file. A path that leaves the folder is "not found".
    pub fn path(&self, relative: &str) -> Result<PathBuf> {
        let p = Path::new(relative);
        let inside = !relative.is_empty()
            && !relative.contains(['\\', ':'])
            && p.components().all(|c| matches!(c, Component::Normal(_)));
        if inside {
            Ok(self.root.join(p))
        } else {
            Err(Error::not_found("The file was not found."))
        }
    }

    /// Checks and writes an upload into `<folder>/`. `folder` is fixed text of your area.
    pub async fn save(
        &self,
        folder: &'static str,
        original: &str,
        bytes: &[u8],
        rules: Rules,
    ) -> Result<Stored> {
        let name = safe_name(original);
        let ext = extension(&name);
        if !rules.extensions.contains(&ext.as_str()) {
            return Err(Error::field(
                "file",
                format!(
                    "This kind of file is not allowed. Allowed: {}.",
                    rules.extensions.join(", ")
                ),
            ));
        }
        if bytes.len() > rules.max_bytes {
            return Err(Error::field(
                "file",
                format!(
                    "The file is larger than {} MB.",
                    rules.max_bytes / (1024 * 1024)
                ),
            ));
        }
        if bytes.is_empty() || !content_fits(&ext, bytes) {
            return Err(Error::field(
                "file",
                "The content of the file does not fit its ending.",
            ));
        }
        let path = format!("{folder}/{}.{ext}", &random_token()[..32]);
        let full = self.path(&path)?;
        private::folder(&self.root)?;
        private::folder(&self.root.join(folder))?;
        let mut file = tokio::fs::OpenOptions::from(private::new_file())
            .truncate(true)
            .open(full)
            .await?;
        tokio::io::AsyncWriteExt::write_all(&mut file, bytes).await?;
        tokio::io::AsyncWriteExt::flush(&mut file).await?;
        Ok(Stored {
            path,
            name,
            size: bytes.len() as u64,
            mime: mime_of(&ext),
        })
    }

    pub async fn read(&self, relative: &str) -> Result<Vec<u8>> {
        tokio::fs::read(self.path(relative)?)
            .await
            .map_err(|e| match e.kind() {
                std::io::ErrorKind::NotFound => Error::not_found("The file was not found."),
                _ => e.into(),
            })
    }

    pub async fn delete(&self, relative: &str) -> Result<()> {
        match tokio::fs::remove_file(self.path(relative)?).await {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.into()),
            _ => Ok(()),
        }
    }

    /// The reply that gives a stored file to the browser, under `name`.
    pub async fn download(&self, relative: &str, name: &str) -> Result<Response> {
        let bytes = self.read(relative).await?;
        download(bytes, name)
    }
}

/// A download reply. Pictures and PDFs may be shown in the page; all else is saved.
pub fn download(bytes: Vec<u8>, name: &str) -> Result<Response> {
    let name = safe_name(name);
    let ext = extension(&name);
    let show = matches!(
        ext.as_str(),
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "pdf"
    );
    let ascii: String = name
        .chars()
        .map(|c| {
            if c.is_ascii_graphic() && c != '"' && c != '\\' || c == ' ' {
                c
            } else {
                '_'
            }
        })
        .collect();
    let encoded: String = name
        .bytes()
        .map(|b| {
            if b.is_ascii_alphanumeric() || b"-._".contains(&b) {
                (b as char).to_string()
            } else {
                format!("%{b:02X}")
            }
        })
        .collect();
    let disposition = format!(
        "{}; filename=\"{ascii}\"; filename*=UTF-8''{encoded}",
        if show { "inline" } else { "attachment" }
    );
    Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, mime_of(&ext))
        .header(
            header::CONTENT_DISPOSITION,
            HeaderValue::from_str(&disposition).map_err(Error::internal)?,
        )
        .header(header::X_CONTENT_TYPE_OPTIONS, "nosniff")
        .header(header::CACHE_CONTROL, "private, no-store")
        .body(Body::from(bytes))
        .map_err(Error::internal)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_made_safe() {
        assert_eq!(safe_name("../../etc/passwd"), "passwd");
        assert_eq!(safe_name("C:\\a\\b<c>.pdf"), "b_c_.pdf");
        assert_eq!(safe_name("..."), "file");
        assert_eq!(safe_name(&format!("{}.pdf", "a".repeat(300))).len(), 114);
    }

    #[tokio::test]
    async fn uploads_are_checked_and_stay_inside_the_folder() {
        let dir = std::env::temp_dir().join(format!("twb-files-{}", std::process::id()));
        let files = Files::new(dir.clone());
        let png = b"\x89PNG\r\n\x1a\nrest";
        let stored = files
            .save("logos", "My Logo.PNG", png, Rules::IMAGES)
            .await
            .unwrap();
        assert!(stored.path.starts_with("logos/") && stored.path.ends_with(".png"));
        assert_eq!(files.read(&stored.path).await.unwrap(), png);
        assert!(
            files
                .save("logos", "a.exe", png, Rules::IMAGES)
                .await
                .is_err()
        );
        assert!(
            files
                .save("logos", "a.png", b"<html>", Rules::IMAGES)
                .await
                .is_err()
        );
        let small = Rules {
            max_bytes: 3,
            ..Rules::IMAGES
        };
        assert!(files.save("logos", "a.png", png, small).await.is_err());
        for bad in ["../secret.key", "/etc/passwd", "logos/../../x", "C:/x", ""] {
            assert!(files.path(bad).is_err(), "{bad}");
        }
        files.delete(&stored.path).await.unwrap();
        assert!(files.read(&stored.path).await.is_err());
        let _ = std::fs::remove_dir_all(dir);
    }
}
