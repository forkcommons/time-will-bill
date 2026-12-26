//! The data folder is for the user of the program alone. On Unix folders get 0700 and files 0600; on
//! Windows the folder is in the profile of the user, which others cannot read.

use std::path::Path;

/// Makes the folder (when new) and closes it to others.
pub(crate) fn folder(path: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(path)?;
    close(path, 0o700);
    Ok(())
}

/// Options for a new file that only this user can read.
pub(crate) fn new_file() -> std::fs::OpenOptions {
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    options
}

/// Closes what an older start left open. Only what the program keeps there: the chosen folder may hold
/// other things too.
pub(crate) fn tighten(data: &Path) {
    let Ok(entries) = std::fs::read_dir(data) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if ["files", "logs", "backups"].contains(&name.as_str()) {
            tree(&entry.path());
        } else if ["twb.db", "secret.key", "setup."]
            .iter()
            .any(|start| name.starts_with(start))
        {
            close(&entry.path(), 0o600);
        }
    }
}

/// A link is left alone: it may lead anywhere.
fn tree(path: &Path) {
    let Ok(kind) = std::fs::symlink_metadata(path) else {
        return;
    };
    if kind.is_dir() {
        close(path, 0o700);
        if let Ok(entries) = std::fs::read_dir(path) {
            entries.flatten().for_each(|e| tree(&e.path()));
        }
    } else if kind.is_file() {
        close(path, 0o600);
    }
}

#[cfg(unix)]
fn close(path: &Path, mode: u32) {
    use std::os::unix::fs::PermissionsExt;
    if let Err(e) = std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode)) {
        tracing::warn!("cannot close {} to other users: {e}", path.display());
    }
}

#[cfg(not(unix))]
fn close(_: &Path, _: u32) {}
