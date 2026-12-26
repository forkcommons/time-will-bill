use std::io::{Cursor, Read, Write};
use std::time::{Duration, SystemTime};

use twb_core::axum::http::Method;
use twb_core::files::Rules;
use twb_core::rusqlite::Connection;
use twb_core::serde_json::{Value, json};
use twb_core::testing::{Client, TestApp};
use twb_core::{Dec4, User};

async fn app() -> TestApp {
    TestApp::new(vec![twb_backup::area()]).await
}

async fn set_setting(app: &TestApp, key: &'static str, value: &str) {
    let value = value.to_owned();
    app.write(move |tx| tx.set_setting(key, &value)).await;
}

async fn setting(app: &TestApp, key: &'static str) -> String {
    app.read(move |r| r.setting::<String>(key)).await
}

fn multipart(field: &str, filename: &str, bytes: &[u8]) -> (String, Vec<u8>) {
    let boundary = "----twbtestboundary";
    let mut body = Vec::new();
    write!(
        &mut body,
        "--{boundary}\r\nContent-Disposition: form-data; name=\"{field}\"; filename=\"{filename}\"\r\nContent-Type: application/zip\r\n\r\n"
    )
    .unwrap();
    body.extend_from_slice(bytes);
    write!(&mut body, "\r\n--{boundary}--\r\n").unwrap();
    (format!("multipart/form-data; boundary={boundary}"), body)
}

async fn upload(
    who: &Client,
    field: &str,
    filename: &str,
    bytes: &[u8],
) -> twb_core::testing::Reply {
    let (content_type, body) = multipart(field, filename, bytes);
    who.send(Method::POST, "/api/v1/backups/restore", &content_type, body)
        .await
}

fn zip_names(bytes: &[u8]) -> Vec<String> {
    let mut archive = zip::ZipArchive::new(Cursor::new(bytes)).expect("zip");
    (0..archive.len())
        .map(|i| archive.by_index(i).unwrap().name().to_owned())
        .collect()
}

fn zip_text(bytes: &[u8], name: &str) -> String {
    let mut archive = zip::ZipArchive::new(Cursor::new(bytes)).expect("zip");
    let mut entry = archive.by_name(name).expect("entry");
    let mut text = String::new();
    entry.read_to_string(&mut text).unwrap();
    text
}

#[tokio::test]
async fn a_backup_holds_the_database_settings_and_files_and_can_be_downloaded() {
    let app = app().await;
    let admin = app.admin().await;
    let member = app.member().await;
    set_setting(&app, "company_name", "Backup Office").await;
    let stored = app
        .app
        .files()
        .save("notes", "hello.txt", b"hello world", Rules::DOCUMENTS)
        .await
        .unwrap();

    let created = admin.post("/api/v1/backups", json!({})).await;
    assert_eq!(created.status, 201, "{}", created.json);
    assert_eq!(created.json["success"], true);
    let filename = created.json["filename"].as_str().unwrap().to_owned();
    assert!(filename.starts_with("timewillbill_backup_"), "{filename}");
    assert!(filename.ends_with(".zip"));
    assert_eq!(created.json["backup_name"], filename);
    assert_eq!(created.json["message"], "Backup created successfully");
    assert!(created.json["backup_size"].as_i64().unwrap() > 0);
    assert_eq!(
        created.json["download_url"],
        format!("/api/v1/backups/{filename}/download")
    );
    let path = created.json["backup_path"].as_str().unwrap().to_owned();
    assert!(std::path::Path::new(&path).is_file());

    let listed = admin.get("/api/v1/backups").await;
    assert_eq!(listed.status, 200, "{}", listed.json);
    assert_eq!(listed.json["total"], 1);
    assert_eq!(listed.json["backups"][0]["filename"], filename);
    assert_eq!(listed.json["backups"][0]["name"], filename);
    assert_eq!(
        listed.json["backups"][0]["size"],
        created.json["backup_size"]
    );
    assert!(
        listed.json["backups_dir"]
            .as_str()
            .unwrap()
            .ends_with("backups")
    );
    assert_eq!(listed.json["retention_days"], 30);
    let searched = admin.get("/api/v1/backups?q=zzzz").await;
    assert_eq!(searched.json["total"], 0);

    let download = admin
        .get(&format!("/api/v1/backups/{filename}/download"))
        .await;
    assert_eq!(download.status, 200);
    assert_eq!(
        download.headers.get("content-type").unwrap(),
        "application/zip"
    );
    assert!(download.body.starts_with(b"PK"));
    let names = zip_names(&download.body);
    assert!(names.contains(&"manifest.json".to_owned()), "{names:?}");
    assert!(names.contains(&"db.sqlite".to_owned()), "{names:?}");
    assert!(names.contains(&"settings.json".to_owned()), "{names:?}");
    assert!(
        names.contains(&format!("files/{}", stored.path)),
        "{names:?}"
    );
    let manifest: Value = serde_json::from_str(&zip_text(&download.body, "manifest.json")).unwrap();
    assert_eq!(manifest["db_type"], "sqlite");
    assert!(manifest["created_at"].is_string());
    assert!(manifest.get("alembic_revision").is_some());
    assert!(manifest.get("app_version").is_some());
    let settings: Value = serde_json::from_str(&zip_text(&download.body, "settings.json")).unwrap();
    assert_eq!(settings["company_name"], "Backup Office");

    assert_eq!(member.get("/api/v1/backups").await.status, 403);
    assert_eq!(member.post("/api/v1/backups", json!({})).await.status, 403);
    assert_eq!(
        member
            .get(&format!("/api/v1/backups/{filename}/download"))
            .await
            .status,
        403
    );
    assert_eq!(
        member
            .delete(&format!("/api/v1/backups/{filename}"))
            .await
            .status,
        403
    );
    assert_eq!(
        member
            .post(&format!("/api/v1/backups/{filename}/restore"), json!({}))
            .await
            .status,
        403
    );
    assert_eq!(app.anonymous().get("/api/v1/backups").await.status, 401);

    assert_eq!(
        admin
            .get("/api/v1/backups/missing.zip/download")
            .await
            .status,
        404
    );
    assert_eq!(
        admin
            .get("/api/v1/backups/readme.txt/download")
            .await
            .status,
        400
    );
    assert_eq!(
        admin.delete("/api/v1/backups/missing.zip").await.status,
        404
    );
    assert_eq!(admin.delete("/api/v1/backups/readme.txt").await.status, 400);

    let removed = admin.delete(&format!("/api/v1/backups/{filename}")).await;
    assert_eq!(removed.status, 200, "{}", removed.json);
    assert_eq!(removed.json["success"], true);
    assert!(!std::path::Path::new(&path).exists());
    assert_eq!(admin.get("/api/v1/backups").await.json["total"], 0);
}

#[tokio::test]
async fn the_json_data_backup_has_the_rows_and_keeps_secrets_out() {
    let app = app().await;
    let admin = app.admin().await;
    let member = app.member().await;
    let now = "2026-03-04T10:00:00Z";
    app.write(move |tx| {
        tx.execute(
            "INSERT INTO clients (name, default_hourly_rate, created_at, updated_at) VALUES ('Client One', ?1, ?2, ?2)",
            twb_core::rusqlite::params![Dec4::from_raw(1_000_000), now],
        )?;
        Ok(())
    })
    .await;
    let created = admin.post("/api/v1/backups/json", json!({})).await;
    assert_eq!(created.status, 201, "{}", created.json);
    assert_eq!(created.json["success"], true);
    let filename = created.json["filename"].as_str().unwrap().to_owned();
    assert!(filename.starts_with("backup_"));
    assert!(filename.ends_with(".json"));
    assert!(created.json["record_count"].as_i64().unwrap() >= 2);
    assert!(created.json["file_size"].as_i64().unwrap() > 0);
    let download = admin
        .get(&format!("/api/v1/backups/{filename}/download"))
        .await;
    assert_eq!(download.status, 200);
    let data: Value = serde_json::from_slice(&download.body).unwrap();
    assert_eq!(data["backup_info"]["created_by"], admin.username);
    assert_eq!(data["backup_info"]["version"], "1.0");
    let users = data["users"].as_array().unwrap();
    assert!(users.iter().any(|u| u["username"] == admin.username));
    for user in users {
        assert!(user.get("password_hash").is_none());
        assert!(user.get("two_factor_secret").is_none());
    }
    let clients = data["clients"].as_array().unwrap();
    assert_eq!(clients.len(), 1);
    assert_eq!(clients[0]["name"], "Client One");
    assert_eq!(clients[0]["default_hourly_rate"], 100);
    assert!(data["weekly_goals"].is_array());
    assert!(data["calendar_events"].is_array());
    assert_eq!(
        member.post("/api/v1/backups/json", json!({})).await.status,
        403
    );
}

#[tokio::test]
async fn restore_brings_back_the_database_and_the_files() {
    let app = app().await;
    let admin = app.admin().await;
    set_setting(&app, "company_name", "Before Backup").await;
    let old_file = app
        .app
        .files()
        .save("notes", "hello.txt", b"hello world", Rules::DOCUMENTS)
        .await
        .unwrap();
    let created = admin.post("/api/v1/backups", json!({})).await;
    assert_eq!(created.status, 201, "{}", created.json);
    let filename = created.json["filename"].as_str().unwrap().to_owned();

    set_setting(&app, "company_name", "After Backup").await;
    app.app.files().delete(&old_file.path).await.unwrap();
    let extra = app
        .app
        .files()
        .save("notes", "keep.txt", b"keep me", Rules::DOCUMENTS)
        .await
        .unwrap();

    let restored = admin
        .post(&format!("/api/v1/backups/{filename}/restore"), json!({}))
        .await;
    assert_eq!(restored.status, 200, "{}", restored.json);
    assert_eq!(restored.json["success"], true);
    assert_eq!(restored.json["message"], "Backup restored successfully");

    assert_eq!(setting(&app, "company_name").await, "Before Backup");
    assert_eq!(
        app.app.files().read(&old_file.path).await.unwrap(),
        b"hello world"
    );
    assert_eq!(app.app.files().read(&extra.path).await.unwrap(), b"keep me");
    let me = admin.get("/api/v1/me").await;
    assert_eq!(me.status, 200, "{}", me.json);
    assert_eq!(me.json["settings"]["office_name"], "Before Backup");
    let db = app.app.database_path().parent().unwrap().to_path_buf();
    let safety = std::fs::read_dir(&db)
        .unwrap()
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().starts_with("twb.db.bak_"))
        .count();
    assert!(safety >= 1, "a safety copy of the database must be kept");

    // An uploaded archive restores the same state through the `backup_file` field.
    set_setting(&app, "company_name", "Changed Again").await;
    let archive = std::fs::read(created.json["backup_path"].as_str().unwrap()).unwrap();
    let uploaded = upload(&admin, "backup_file", "my-backup.zip", &archive).await;
    assert_eq!(uploaded.status, 200, "{}", uploaded.json);
    assert_eq!(uploaded.json["success"], true);
    assert_eq!(
        uploaded.json["statistics"]["message"],
        "Backup restored successfully"
    );
    assert_eq!(setting(&app, "company_name").await, "Before Backup");

    let via_file = upload(&admin, "file", "other.zip", &archive).await;
    assert_eq!(via_file.status, 200, "{}", via_file.json);
    assert_eq!(setting(&app, "company_name").await, "Before Backup");

    let wrong = upload(&admin, "backup_file", "notes.txt", b"not a zip").await;
    assert_eq!(wrong.status, 400, "{}", wrong.json);
    let missing = admin.post("/api/v1/backups/restore", json!({})).await;
    assert_eq!(missing.status, 400, "{}", missing.json);
    assert_eq!(
        admin
            .post("/api/v1/backups/missing.zip/restore", json!({}))
            .await
            .status,
        404
    );
    assert_eq!(
        admin
            .post("/api/v1/backups/readme.txt/restore", json!({}))
            .await
            .status,
        400
    );
}

#[tokio::test]
async fn a_foreign_or_damaged_database_is_not_restored() {
    let app = app().await;
    let admin = app.admin().await;
    set_setting(&app, "company_name", "Live Data").await;

    // A database from another program (no schema_migrations), packed as db.sqlite.
    let foreign = app.app.data_dir().join("foreign.sqlite");
    {
        let conn = Connection::open(&foreign).unwrap();
        conn.execute_batch("CREATE TABLE note (id INTEGER PRIMARY KEY, text TEXT);")
            .unwrap();
    }
    let foreign_bytes = std::fs::read(&foreign).unwrap();
    let mut zip_bytes = Vec::new();
    {
        let mut zw = zip::ZipWriter::new(Cursor::new(&mut zip_bytes));
        let opts = zip::write::SimpleFileOptions::default();
        zw.start_file("manifest.json", opts).unwrap();
        zw.write_all(b"{\"db_type\":\"sqlite\"}").unwrap();
        zw.start_file("db.sqlite", opts).unwrap();
        zw.write_all(&foreign_bytes).unwrap();
        zw.finish().unwrap();
    }
    let reply = upload(&admin, "backup_file", "old.zip", &zip_bytes).await;
    assert_eq!(reply.status, 400, "{}", reply.json);
    assert_eq!(setting(&app, "company_name").await, "Live Data");

    // A ZIP without db.sqlite is refused as before.
    let mut no_db = Vec::new();
    {
        let mut zw = zip::ZipWriter::new(Cursor::new(&mut no_db));
        let opts = zip::write::SimpleFileOptions::default();
        zw.start_file("manifest.json", opts).unwrap();
        zw.write_all(b"{}").unwrap();
        zw.finish().unwrap();
    }
    let reply = upload(&admin, "backup_file", "nodb.zip", &no_db).await;
    assert_eq!(reply.status, 400, "{}", reply.json);
    assert!(reply.json["error"].as_str().unwrap().contains("db.sqlite"));

    let not_zip = upload(&admin, "backup_file", "broken.zip", b"plain text").await;
    assert_eq!(not_zip.status, 400, "{}", not_zip.json);
    assert_eq!(setting(&app, "company_name").await, "Live Data");
}

#[tokio::test]
async fn settings_and_the_daily_job_make_and_prune_backups() {
    let app = app().await;
    let admin = app.admin().await;
    let member = app.member().await;

    let defaults = admin.get("/api/v1/settings/backup_settings").await;
    assert_eq!(defaults.status, 200, "{}", defaults.json);
    assert_eq!(defaults.json["backup_retention_days"], 30);
    assert_eq!(defaults.json["backup_time"], "02:00");
    assert_eq!(defaults.json["backup_folder"], "");
    assert_eq!(
        member.get("/api/v1/settings/backup_settings").await.status,
        403
    );

    let saved = admin
        .put(
            "/api/v1/settings/backup_settings",
            json!({"backup_retention_days": 7, "backup_time": "09:30", "backup_folder": "custom_backups"}),
        )
        .await;
    assert_eq!(saved.status, 200, "{}", saved.json);
    assert_eq!(saved.json["backup_retention_days"], 7);
    assert_eq!(saved.json["backup_time"], "09:30");
    assert_eq!(saved.json["backup_folder"], "custom_backups");
    let bad = admin
        .put(
            "/api/v1/settings/backup_settings",
            json!({"backup_retention_days": "many"}),
        )
        .await;
    assert_eq!(bad.status, 400, "{}", bad.json);
    assert!(bad.json["fields"]["backup_retention_days"].is_string());

    let custom = admin.post("/api/v1/backups", json!({})).await;
    assert_eq!(custom.status, 201, "{}", custom.json);
    assert!(
        custom.json["backup_path"]
            .as_str()
            .unwrap()
            .contains("custom_backups")
    );
    assert!(app.app.data_dir().join("custom_backups").is_dir());
    let listed = admin.get("/api/v1/backups").await;
    assert_eq!(listed.json["retention_days"], 7);
    assert_eq!(listed.json["total"], 1);

    // The daily job runs once a day, not before the setting time.
    set_setting(&app, "backup_folder", "").await;
    set_setting(&app, "backup_time", "09:00").await;
    set_setting(&app, "backup_retention_days", "30").await;
    app.set_now("2026-03-04T10:00:00Z");
    app.run_job("scheduled_backup").await;
    let dir = twb_backup::store::backup_dir(&app.app).await.unwrap();
    let count = |dir: &std::path::Path| {
        std::fs::read_dir(dir)
            .map(|entries| {
                entries
                    .flatten()
                    .filter(|e| {
                        let name = e.file_name().to_string_lossy().into_owned();
                        name.starts_with("timewillbill_backup_") && name.ends_with(".zip")
                    })
                    .count()
            })
            .unwrap_or(0)
    };
    assert_eq!(count(&dir), 1);
    app.run_job("scheduled_backup").await;
    assert_eq!(count(&dir), 1, "one backup a day");

    app.set_now("2026-03-05T10:00:00Z");
    app.run_job("scheduled_backup").await;
    assert_eq!(count(&dir), 2);

    // Before the backup time on a new day: nothing.
    app.set_now("2026-03-06T08:00:00Z");
    app.run_job("scheduled_backup").await;
    assert_eq!(count(&dir), 2);

    // An old archive past retention is removed; a recent one stays.
    let old = dir.join("timewillbill_backup_20200101_000000.zip");
    std::fs::write(&old, b"old").unwrap();
    let clock_unix = 1_772_791_200i64; // 2026-03-06T10:00:00Z
    let older = SystemTime::UNIX_EPOCH + Duration::from_secs((clock_unix - 40 * 86_400) as u64);
    std::fs::OpenOptions::new()
        .write(true)
        .open(&old)
        .unwrap()
        .set_modified(older)
        .unwrap();
    let recent = dir.join("timewillbill_backup_20260305_100000.zip");
    assert!(recent.is_file());
    let recent_time = SystemTime::UNIX_EPOCH + Duration::from_secs((clock_unix - 86_400) as u64);
    std::fs::OpenOptions::new()
        .write(true)
        .open(&recent)
        .unwrap()
        .set_modified(recent_time)
        .unwrap();

    app.set_now("2026-03-06T10:00:00Z");
    app.run_job("scheduled_backup").await;
    assert!(!old.exists(), "the old archive must be pruned");
    assert!(recent.is_file(), "an archive inside retention stays");
    assert_eq!(count(&dir), 3);
}

#[tokio::test]
async fn stored_paths_stay_in_the_folder_and_old_roles_still_work() {
    let app = app().await;
    let admin = app.admin().await;
    let files = app.app.files();
    for bad in ["../secret.key", "/etc/passwd", "notes/../../x", "C:/x", ""] {
        assert!(files.path(bad).is_err(), "{bad}");
    }
    assert!(files.path("notes/one.txt").is_ok());

    let uid = app
        .write(|tx| {
            tx.execute(
                "INSERT INTO users (username, email, role, created_at) VALUES ('legacy', 'legacy@example.test', 'user', ?1)",
                [tx.now()],
            )?;
            Ok(tx.last_insert_rowid())
        })
        .await;
    let user = app.read(move |r| Ok(User::load(r, uid)?.unwrap())).await;
    assert!(!user.is_admin);
    assert!(user.can("view_own_time_entries"));
    assert!(!user.can("manage_backups"));
    let other = admin.user_id;
    let admin_user = app.read(move |r| Ok(User::load(r, other)?.unwrap())).await;
    assert!(admin_user.can("manage_backups"));
}

#[tokio::test]
async fn the_empty_migration_wizard_doors_are_gone() {
    let app = app().await;
    let admin = app.admin().await;
    // The old wizard was an empty shell. Its real work is the move-in from Harvest (area harvest).
    for path in [
        "/api/v1/migration/wizard/start",
        "/api/v1/migration/wizard/wizard_1/preview",
        "/api/v1/migration/wizard/wizard_1/execute",
    ] {
        assert_eq!(
            admin.post(path, json!({"source": "toggl"})).await.status,
            404
        );
    }
}

#[tokio::test]
async fn a_restore_upload_larger_than_20_mb_is_streamed_to_disk() {
    let app = app().await;
    let admin = app.admin().await;
    let created = admin.post("/api/v1/backups", json!({})).await;
    assert_eq!(created.status, 201, "{}", created.json);
    let download = admin
        .get(created.json["download_url"].as_str().unwrap())
        .await;
    assert_eq!(download.status, 200);
    // A real backup with one more file of 21 MB, stored without compression.
    let mut target = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let opts =
        zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    {
        let mut source = zip::ZipArchive::new(Cursor::new(&download.body)).expect("zip");
        for i in 0..source.len() {
            let mut entry = source.by_index(i).expect("entry");
            if !entry.is_file() {
                continue;
            }
            let name = entry.name().to_owned();
            let mut data = Vec::new();
            entry.read_to_end(&mut data).expect("read");
            target.start_file(name, opts).expect("start");
            target.write_all(&data).expect("write");
        }
    }
    let mut big = vec![0u8; 21 * 1024 * 1024];
    let mut x: u64 = 0x9E37_79B9_7F4A_7C15;
    for chunk in big.chunks_mut(8) {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        let bytes = x.to_le_bytes();
        chunk.copy_from_slice(&bytes[..chunk.len()]);
    }
    target
        .start_file("files/big-test-file.bin", opts)
        .expect("start");
    target.write_all(&big).expect("write");
    let huge = target.finish().unwrap().into_inner();
    assert!(huge.len() > 20 * 1024 * 1024, "{}", huge.len());

    let reply = upload(&admin, "backup_file", "big-backup.zip", &huge).await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    assert_eq!(reply.json["success"], true);
    // The upload is streamed to disk and then removed; the big file is back in the data folder.
    let files = app.app.data_dir().join("files");
    assert!(files.join("big-test-file.bin").is_file());
    let backups = app.app.data_dir().join("backups");
    let left: Vec<_> = std::fs::read_dir(&backups)
        .unwrap()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| n.starts_with("restore_"))
        .collect();
    assert!(left.is_empty(), "{left:?}");
}
