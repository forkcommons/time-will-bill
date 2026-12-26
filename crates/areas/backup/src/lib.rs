//! Full data backup and restore: ZIP archives with the database, settings and uploads, the JSON
//! data backup, the backup folder and the daily `scheduled_backup` job.

pub mod api;
pub mod rules;
pub mod store;

use twb_core::{Area, Job, Need, Setting};

pub fn area() -> Area {
    Area::new("backup")
        .routes(|r| {
            r.get("/api/v1/backups", Need::perm("manage_backups"), api::list)
                .post("/api/v1/backups", Need::perm("manage_backups"), api::create)
                .post(
                    "/api/v1/backups/json",
                    Need::perm("manage_backups"),
                    api::create_json,
                )
                .post(
                    "/api/v1/backups/restore",
                    Need::perm("manage_backups"),
                    api::restore_upload,
                )
                .get(
                    "/api/v1/backups/{filename}/download",
                    Need::perm("manage_backups"),
                    api::download,
                )
                .delete(
                    "/api/v1/backups/{filename}",
                    Need::perm("manage_backups"),
                    api::delete,
                )
                .post(
                    "/api/v1/backups/{filename}/restore",
                    Need::perm("manage_backups"),
                    api::restore_existing,
                )
                .post(
                    "/api/v1/migration/wizard/start",
                    Need::signed_in().module("import_export"),
                    api::wizard_start,
                )
                .post(
                    "/api/v1/migration/wizard/{wizard_id}/preview",
                    Need::signed_in().module("import_export"),
                    api::wizard_preview,
                )
                .post(
                    "/api/v1/migration/wizard/{wizard_id}/execute",
                    Need::signed_in().module("import_export"),
                    api::wizard_execute,
                )
        })
        .settings(&[
            Setting::int("backup_retention_days", "30", "Backup Retention (Days)")
                .changed_by("manage_settings"),
            Setting::text("backup_time", "02:00", "Backup Time (HH:MM)")
                .changed_by("manage_settings"),
            Setting::text("backup_folder", "", "Backup Folder").changed_by("manage_settings"),
        ])
        .settings_page(
            "backup_settings",
            &["backup_retention_days", "backup_time", "backup_folder"],
        )
        .job(Job::every(
            "scheduled_backup",
            60,
            store::run_scheduled_backup,
        ))
}

twb_core::export_types!(
    "backup",
    store::BackupFile,
    store::BackupListReply,
    store::BackupCreated,
    store::DataBackupCreated,
    store::DeleteReply,
    store::RestoreStatistics,
    store::RestoreReply,
    store::WizardStartReply,
);
