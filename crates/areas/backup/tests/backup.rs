use std::io::{Cursor, Read, Write};
use std::time::{Duration, SystemTime};

use twb_core::axum::http::Method;
use twb_core::files::Rules;
use twb_core::rusqlite::{Connection, params};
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

fn multipart_with_key(backup_bytes: &[u8], secret_key: &[u8]) -> (String, Vec<u8>) {
    let boundary = "----twbtestkeyboundary";
    let mut body = Vec::new();
    write!(
        &mut body,
        "--{boundary}\r\nContent-Disposition: form-data; name=\"backup_file\"; filename=\"backup.zip\"\r\nContent-Type: application/zip\r\n\r\n"
    )
    .unwrap();
    body.extend_from_slice(backup_bytes);
    write!(
        &mut body,
        "\r\n--{boundary}\r\nContent-Disposition: form-data; name=\"secret_key\"; filename=\"secret.key\"\r\nContent-Type: application/octet-stream\r\n\r\n"
    )
    .unwrap();
    body.extend_from_slice(secret_key);
    write!(&mut body, "\r\n--{boundary}--\r\n").unwrap();
    (format!("multipart/form-data; boundary={boundary}"), body)
}

fn multipart_flag(backup_bytes: &[u8], without_key: bool) -> (String, Vec<u8>) {
    let boundary = "----twbtestflagboundary";
    let mut body = Vec::new();
    write!(
        &mut body,
        "--{boundary}\r\nContent-Disposition: form-data; name=\"backup_file\"; filename=\"backup.zip\"\r\nContent-Type: application/zip\r\n\r\n"
    )
    .unwrap();
    body.extend_from_slice(backup_bytes);
    if without_key {
        write!(
            &mut body,
            "\r\n--{boundary}\r\nContent-Disposition: form-data; name=\"without_key\"\r\n\r\n1"
        )
        .unwrap();
    }
    write!(&mut body, "\r\n--{boundary}--\r\n").unwrap();
    (format!("multipart/form-data; boundary={boundary}"), body)
}

async fn users_app() -> TestApp {
    TestApp::new(vec![twb_backup::area(), twb_users::area()]).await
}

#[tokio::test]
async fn a_backup_keeps_the_key_fingerprint_and_stops_on_another_key() {
    let app = users_app().await;
    let admin = app.admin().await;
    set_setting(&app, "company_name", "Old Office").await;
    let old_key = std::fs::read(app.app.data_dir().join("secret.key")).unwrap();
    assert_eq!(old_key.len(), 32);
    let sealed = app.read(|r| r.seal("open me")).await;
    let created = admin.post("/api/v1/backups", json!({})).await;
    assert_eq!(created.status, 201, "{}", created.json);
    let archive_path = std::path::PathBuf::from(created.json["backup_path"].as_str().unwrap());
    let archive = std::fs::read(&archive_path).unwrap();
    // The archive has the fingerprint, not the key itself.
    let names = zip_names(&archive);
    assert!(
        !names.iter().any(|n| n.ends_with("secret.key")),
        "{names:?}"
    );
    let manifest: Value = serde_json::from_str(&zip_text(&archive, "manifest.json")).unwrap();
    let fingerprint = manifest["secret_key_fingerprint"]
        .as_str()
        .unwrap()
        .to_owned();
    assert_eq!(fingerprint.len(), 64);
    assert_eq!(fingerprint, app.app.secret_key_fingerprint());

    // This computer now has another key.
    app.app.replace_secret_key(&[7u8; 32]).unwrap();
    set_setting(&app, "company_name", "New Office").await;
    let stopped = upload(&admin, "backup_file", "backup.zip", &archive).await;
    assert_eq!(stopped.status, 409, "{}", stopped.json);
    assert_eq!(stopped.json["code"], "secret_key_mismatch");
    let text = stopped.json.to_string().to_lowercase();
    assert!(text.contains("second step of sign-in"), "{text}");
    assert!(text.contains("stored keys of services"), "{text}");
    assert_eq!(setting(&app, "company_name").await, "New Office");

    // With the old secret.key file the restore goes on and the old key works again.
    let (content_type, body) = multipart_with_key(&archive, &old_key);
    let restored = admin
        .send(Method::POST, "/api/v1/backups/restore", &content_type, body)
        .await;
    assert_eq!(restored.status, 200, "{}", restored.json);
    assert_eq!(restored.json["success"], true);
    assert_eq!(restored.json["restore_code"], Value::Null);
    assert_eq!(app.app.secret_key_fingerprint(), fingerprint);
    assert_eq!(setting(&app, "company_name").await, "Old Office");
    assert_eq!(app.read(move |r| r.unseal(&sealed)).await, "open me");

    // A wrong key file is refused.
    app.app.replace_secret_key(&[9u8; 32]).unwrap();
    let before_key = app.app.secret_key_fingerprint();
    let (content_type, body) = multipart_with_key(&archive, &[1u8; 32]);
    let wrong = admin
        .send(Method::POST, "/api/v1/backups/restore", &content_type, body)
        .await;
    assert_eq!(wrong.status, 400, "{}", wrong.json);
    assert_eq!(app.app.secret_key_fingerprint(), before_key);
}

#[tokio::test]
async fn going_on_without_the_key_keeps_the_second_step_and_gives_a_one_time_code() {
    let app = users_app().await;
    let admin = app.admin().await;
    set_setting(&app, "company_name", "Before Backup").await;
    // A person with the second step, a service key (mail password) and an API key.
    let id = admin
        .post(
            "/api/v1/users",
            json!({"username": "two", "password": "a-test-password", "role": "user"}),
        )
        .await;
    assert_eq!(id.status, 201, "{}", id.json);
    let two_id = id.json["user"]["id"].as_i64().unwrap();
    let two = app
        .anonymous()
        .post(
            "/api/v1/auth/login",
            json!({"username": "two", "password": "a-test-password"}),
        )
        .await;
    assert_eq!(two.status, 200, "{}", two.json);
    let cookie = two.headers["set-cookie"]
        .to_str()
        .unwrap()
        .split(';')
        .next()
        .unwrap()
        .to_owned();
    let two_client = app.anonymous().with_header("cookie", cookie);
    let status = two_client.get("/api/v1/profile/2fa").await;
    assert_eq!(status.status, 200, "{}", status.json);
    let secret = status.json["secret"].as_str().unwrap().to_owned();
    let code = twb_users::totp::code_at(
        &twb_users::totp::base32_decode(&secret).unwrap(),
        (twb_core::Instant::parse("2026-03-04T10:00:00Z")
            .unwrap()
            .unix()
            / 30) as u64,
    )
    .unwrap();
    let enabled = two_client
        .post(
            "/api/v1/profile/2fa",
            json!({"action": "enable", "code": code}),
        )
        .await;
    assert_eq!(enabled.status, 200, "{}", enabled.json);
    let admin_id = admin.user_id;
    app.write(move |tx| {
        tx.set_setting("mail_password", "smtp-secret")?;
        twb_core::auth::create_api_token(tx, admin_id, "service key", &["read:projects"], None)?;
        Ok(())
    })
    .await;
    let created = admin.post("/api/v1/backups", json!({})).await;
    assert_eq!(created.status, 201, "{}", created.json);
    let archive = std::fs::read(created.json["backup_path"].as_str().unwrap()).unwrap();

    // Restore on a computer with another key, going on without the old key.
    app.app.replace_secret_key(&[5u8; 32]).unwrap();
    let (content_type, body) = multipart_flag(&archive, true);
    let restored = admin
        .send(Method::POST, "/api/v1/backups/restore", &content_type, body)
        .await;
    assert_eq!(restored.status, 200, "{}", restored.json);
    let restore_code = restored.json["restore_code"]
        .as_str()
        .expect("a one-time code")
        .to_owned();
    assert_eq!(restore_code.len(), 14, "{restore_code}");
    let enter: Vec<String> = restored.json["enter_again"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap().to_owned())
        .collect();
    assert!(enter.iter().any(|s| s == "Mail password"), "{enter:?}");
    assert!(enter.iter().any(|s| s == "API keys"), "{enter:?}");
    // The service key is empty now, and the API key is off.
    assert_eq!(app.read(|r| r.secret_setting("mail_password")).await, "");
    let active_tokens: i64 = app
        .read(|r| {
            Ok(r.query_row(
                "SELECT count(*) FROM api_tokens WHERE is_active = 1",
                [],
                |x| x.get(0),
            )?)
        })
        .await;
    assert_eq!(active_tokens, 0);
    // The second step stays on: the password alone is not enough.
    let alone = app
        .anonymous()
        .post(
            "/api/v1/auth/login",
            json!({"username": "two", "password": "a-test-password"}),
        )
        .await;
    assert_eq!(alone.status, 200);
    assert_eq!(alone.json, json!({"second_step": true}));
    // The administrator's one-time code signs the person in.
    let signed_in = app
        .anonymous()
        .post(
            "/api/v1/auth/login",
            json!({"username": "two", "password": "a-test-password", "code": restore_code}),
        )
        .await;
    assert_eq!(signed_in.status, 200, "{}", signed_in.json);
    assert!(signed_in.headers.contains_key("set-cookie"));
    let cookie = signed_in.headers["set-cookie"]
        .to_str()
        .unwrap()
        .split(';')
        .next()
        .unwrap()
        .to_owned();
    let person = app.anonymous().with_header("cookie", cookie);
    let me = person.get("/api/v1/me").await;
    assert_eq!(me.json["user"]["two_factor_setup_required"], true);
    let blocked = person.get("/api/v1/profile").await;
    assert_eq!(blocked.status, 403, "{}", blocked.json);
    assert_eq!(blocked.json["code"], "two_factor_setup_required");
    // They set up the second step again.
    let status = person.get("/api/v1/profile/2fa").await;
    assert_eq!(status.status, 200, "{}", status.json);
    assert_eq!(status.json["enabled"], false);
    let new_secret = status.json["secret"].as_str().unwrap().to_owned();
    let new_code = twb_users::totp::code_at(
        &twb_users::totp::base32_decode(&new_secret).unwrap(),
        (twb_core::Instant::parse("2026-03-04T10:00:00Z")
            .unwrap()
            .unix()
            / 30) as u64,
    )
    .unwrap();
    let enabled = person
        .post(
            "/api/v1/profile/2fa",
            json!({"action": "enable", "code": new_code}),
        )
        .await;
    assert_eq!(enabled.status, 200, "{}", enabled.json);
    let me = person.get("/api/v1/me").await;
    assert_eq!(me.json["user"]["two_factor_setup_required"], false);
    assert_eq!(person.get("/api/v1/profile").await.status, 200);
    let _ = two_id;
}

#[tokio::test]
async fn an_administrator_downloads_the_secret_key_only_with_the_password() {
    let app = users_app().await;
    let admin = app.admin().await;
    let id = admin.user_id;
    let hash = twb_core::auth::hash_password("a-test-password").unwrap();
    app.write(move |tx| {
        tx.execute(
            "UPDATE users SET password_hash = ?1 WHERE id = ?2",
            (hash, id),
        )?;
        Ok(())
    })
    .await;
    let signed = app
        .anonymous()
        .post(
            "/api/v1/auth/login",
            json!({"username": admin.username, "password": "a-test-password"}),
        )
        .await;
    assert_eq!(signed.status, 200, "{}", signed.json);
    let cookie = signed.headers["set-cookie"]
        .to_str()
        .unwrap()
        .split(';')
        .next()
        .unwrap()
        .to_owned();
    let admin = app.anonymous().with_header("cookie", cookie);
    let wrong = admin
        .post("/api/v1/backups/secret-key", json!({"password": "not-it"}))
        .await;
    assert_eq!(wrong.status, 400, "{}", wrong.json);
    assert!(wrong.json["fields"]["password"].is_string());
    let member = app.member().await;
    assert_eq!(
        member
            .post(
                "/api/v1/backups/secret-key",
                json!({"password": "a-test-password"})
            )
            .await
            .status,
        403
    );
    let ok = admin
        .post(
            "/api/v1/backups/secret-key",
            json!({"password": "a-test-password"}),
        )
        .await;
    assert_eq!(ok.status, 200, "{}", ok.json);
    assert_eq!(ok.json["filename"], "secret.key");
    use base64::Engine;
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(ok.json["content_base64"].as_str().unwrap())
        .unwrap();
    let on_disk = std::fs::read(app.app.data_dir().join("secret.key")).unwrap();
    assert_eq!(bytes, on_disk);
    assert_eq!(bytes.len(), 32);
}

#[tokio::test]
async fn restore_files_left_by_a_crash_are_swept() {
    let app = app().await;
    let admin = app.admin().await;
    let dir = twb_backup::store::backup_dir(&app.app).await.unwrap();
    let orphan = dir.join("restore_orphan.zip");
    std::fs::write(&orphan, b"left over").unwrap();
    let staging = app.app.data_dir().join(".restore-orphan");
    std::fs::create_dir_all(&staging).unwrap();
    let removed = twb_backup::store::sweep_restore_leftovers(&app.app, None, None)
        .await
        .unwrap();
    assert!(removed >= 2, "{removed}");
    assert!(!orphan.exists());
    assert!(!staging.exists());

    // A failed upload leaves neither a restore_*.zip nor a side folder behind.
    let bad = upload(&admin, "backup_file", "broken.zip", b"not a zip").await;
    assert_eq!(bad.status, 400, "{}", bad.json);
    let left: Vec<String> = std::fs::read_dir(&dir)
        .unwrap()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| n.to_lowercase().starts_with("restore_"))
        .collect();
    assert!(left.is_empty(), "{left:?}");
    let stages: Vec<String> = std::fs::read_dir(app.app.data_dir())
        .unwrap()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| n.starts_with(".restore-"))
        .collect();
    assert!(stages.is_empty(), "{stages:?}");
}

#[tokio::test]
async fn a_failure_at_any_step_of_a_restore_keeps_the_old_data_working() {
    let app = app().await;
    let admin = app.admin().await;
    set_setting(&app, "company_name", "Backup State").await;
    let kept_file = app
        .app
        .files()
        .save("notes", "in-backup.txt", b"backup file", Rules::DOCUMENTS)
        .await
        .unwrap();
    let created = admin.post("/api/v1/backups", json!({})).await;
    assert_eq!(created.status, 201, "{}", created.json);
    let archive_path = std::path::PathBuf::from(created.json["backup_path"].as_str().unwrap());
    let archive = std::fs::read(&archive_path).unwrap();
    let old_key = std::fs::read(app.app.data_dir().join("secret.key")).unwrap();

    // The live state is now different from the backup.
    set_setting(&app, "company_name", "Live State").await;
    let live_file = app
        .app
        .files()
        .save("notes", "live.txt", b"live file", Rules::DOCUMENTS)
        .await
        .unwrap();

    let live_path = live_file.path.clone();
    async fn check_live(app: &TestApp, path: &str) {
        assert_eq!(setting(app, "company_name").await, "Live State");
        assert_eq!(app.app.files().read(path).await.unwrap(), b"live file");
    }

    for step in [
        twb_backup::store::RestoreStep::Prepare,
        twb_backup::store::RestoreStep::ExtractFiles,
        twb_backup::store::RestoreStep::SwapFiles,
        twb_backup::store::RestoreStep::SwapDatabase,
    ] {
        let result = twb_backup::store::restore_from_file_with(
            &app.app,
            "backup.zip",
            &archive_path,
            twb_backup::store::RestoreOptions::default(),
            Some(step),
        )
        .await;
        assert!(result.is_err(), "{step:?} must fail");
        check_live(&app, &live_path).await;
        let left: Vec<String> = std::fs::read_dir(app.app.data_dir())
            .unwrap()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .filter(|n| n.starts_with(".restore-") || n.starts_with(".files-old-"))
            .collect();
        assert!(left.is_empty(), "{step:?} left {left:?}");
    }

    // With another key: a failure at the key swap keeps the old data too.
    app.app.replace_secret_key(&[6u8; 32]).unwrap();
    let new_fp = app.app.secret_key_fingerprint();
    let options = twb_backup::store::RestoreOptions {
        secret_key: Some(old_key.clone()),
        without_key: false,
    };
    let result = twb_backup::store::restore_from_file_with(
        &app.app,
        "backup.zip",
        &archive_path,
        options.clone(),
        Some(twb_backup::store::RestoreStep::SwapKey),
    )
    .await;
    assert!(result.is_err());
    check_live(&app, &live_path).await;
    assert_eq!(app.app.secret_key_fingerprint(), new_fp);

    // Going on without the key: a failure before the service keys are marked keeps old data.
    let options = twb_backup::store::RestoreOptions {
        secret_key: None,
        without_key: true,
    };
    let result = twb_backup::store::restore_from_file_with(
        &app.app,
        "backup.zip",
        &archive_path,
        options,
        Some(twb_backup::store::RestoreStep::MarkServices),
    )
    .await;
    assert!(result.is_err());
    check_live(&app, &live_path).await;
    assert_eq!(app.app.secret_key_fingerprint(), new_fp);

    // A normal restore with the backup's key still works and brings the backup state back.
    app.app.replace_secret_key(&old_key).unwrap();
    let done = twb_backup::store::restore_from_file(&app.app, "backup.zip", &archive_path).await;
    assert!(done.is_ok(), "{:?}", done.err().map(|e| e.message));
    assert_eq!(setting(&app, "company_name").await, "Backup State");
    assert_eq!(
        app.app.files().read(&kept_file.path).await.unwrap(),
        b"backup file"
    );
    // Files of the live state that the archive did not have stay.
    assert_eq!(
        app.app.files().read(&live_file.path).await.unwrap(),
        b"live file"
    );
    let _ = archive;
}

#[tokio::test]
async fn an_unreadable_free_space_stops_the_action() {
    let err = twb_backup::store::free_bytes(std::path::Path::new(
        "Z:\\definitely-not-a-real-drive\\and\\folder",
    ));
    if cfg!(windows) {
        assert!(err.is_err(), "a missing drive has no free space to read");
    }
    // A folder that does not exist is an error on every system.
    let err = twb_backup::store::free_bytes(std::path::Path::new(
        "/definitely/not/a/real/folder/for/twb",
    ));
    assert!(err.is_err());
}

#[tokio::test]
async fn a_company_sign_in_office_downloads_the_secret_key_after_a_fresh_sign_in() {
    let sign_in = twb_core::Area::new("sign_in_method").settings(&[twb_core::Setting::text(
        "auth_method",
        "oidc",
        "Sign-in method",
    )]);
    let app = TestApp::new(vec![twb_backup::area(), twb_users::area(), sign_in]).await;
    let admin = app.admin().await;
    let id = admin.user_id;
    let hash = twb_core::auth::hash_password("a-test-password").unwrap();
    app.write(move |tx| {
        tx.execute(
            "UPDATE users SET password_hash = ?1, auth_provider = 'local' WHERE id = ?2",
            (hash, id),
        )?;
        Ok(())
    })
    .await;
    // The account signed in at 10:00 through the company sign-in.
    let first_token = app
        .write(move |tx| twb_core::auth::create_session(tx, id, false))
        .await;
    let signed_in = app
        .anonymous()
        .with_header(
            "cookie",
            format!("{}={first_token}", twb_core::auth::SESSION_COOKIE),
        )
        .with_header("x-twb", "1");

    // Ten minutes later the old sign-in is not fresh: the local password does not open the door.
    app.set_now("2026-03-04T10:10:00Z");
    let stale = signed_in
        .post(
            "/api/v1/backups/secret-key",
            json!({"password": "a-test-password"}),
        )
        .await;
    assert_eq!(stale.status, 403, "{}", stale.json);
    assert_eq!(stale.json["code"], "fresh_sign_in_required");
    assert!(!stale.json["content_base64"].is_string());

    // A fresh sign-in at that moment works without a password.
    let token = app
        .write(move |tx| twb_core::auth::create_session(tx, id, false))
        .await;
    let fresh = app
        .anonymous()
        .with_header(
            "cookie",
            format!("{}={token}", twb_core::auth::SESSION_COOKIE),
        )
        .with_header("x-twb", "1");
    let ok = fresh.post("/api/v1/backups/secret-key", json!({})).await;
    assert_eq!(ok.status, 200, "{}", ok.json);
    assert_eq!(ok.json["filename"], "secret.key");
    assert!(ok.json["content_base64"].is_string());

    // Five minutes after the sign-in it is too old again.
    app.set_now("2026-03-04T10:16:00Z");
    let old = fresh.post("/api/v1/backups/secret-key", json!({})).await;
    assert_eq!(old.status, 403, "{}", old.json);
    assert_eq!(old.json["code"], "fresh_sign_in_required");
}

async fn service_app() -> TestApp {
    TestApp::new(vec![
        twb_backup::area(),
        twb_users::area(),
        twb_links::area(),
        twb_calsync::area(),
    ])
    .await
}

#[tokio::test]
async fn service_screens_say_enter_again_after_a_restore_without_the_key() {
    let app = service_app().await;
    let admin = app.admin().await;
    let admin_id = admin.user_id;
    let now = "2026-03-04T10:00:00Z";
    let (integration_id, calendar_id, gateway_id) = app
        .write(move |tx| {
            let sealed_secret = tx.seal("slack-secret")?;
            let config =
                json!({"sync_invoices": true, "webhook_secret": sealed_secret}).to_string();
            tx.execute(
                "INSERT INTO integrations (name, provider, is_global, is_active, config,
                     last_sync_status, last_error, created_at, updated_at)
                 VALUES ('Slack', 'slack', 1, 1, ?1, 'success', 'old error', ?2, ?2)",
                params![config, now],
            )?;
            let integration_id = tx.last_insert_rowid();
            let access = tx.seal("access-token")?;
            tx.execute(
                "INSERT INTO integration_credentials (integration_id, access_token, refresh_token,
                     token_type, created_at, updated_at)
                 VALUES (?1, ?2, ?3, 'Bearer', ?4, ?4)",
                params![integration_id, access, access, now],
            )?;
            let calendar_token = tx.seal("calendar-token")?;
            tx.execute(
                "INSERT INTO calendar_integrations (user_id, provider, access_token, refresh_token,
                     sync_settings, is_active, last_sync_status, created_at, updated_at)
                 VALUES (?1, 'google', ?2, ?2, '{}', 1, 'success', ?3, ?3)",
                params![admin_id, calendar_token, now],
            )?;
            let calendar_id = tx.last_insert_rowid();
            let gateway_config = tx.seal(&json!({"api_key": "sk_test"}).to_string())?;
            tx.execute(
                "INSERT INTO payment_gateways (name, provider, config, is_active, is_test_mode,
                     created_at, updated_at)
                 VALUES ('Stripe', 'stripe', ?1, 1, 1, ?2, ?2)",
                params![gateway_config, now],
            )?;
            let gateway_id = tx.last_insert_rowid();
            Ok((integration_id, calendar_id, gateway_id))
        })
        .await;

    let created = admin.post("/api/v1/backups", json!({})).await;
    assert_eq!(created.status, 201, "{}", created.json);
    let archive = std::fs::read(created.json["backup_path"].as_str().unwrap()).unwrap();

    app.app.replace_secret_key(&[5u8; 32]).unwrap();
    let (content_type, body) = multipart_flag(&archive, true);
    let restored = admin
        .send(Method::POST, "/api/v1/backups/restore", &content_type, body)
        .await;
    assert_eq!(restored.status, 200, "{}", restored.json);
    let enter: Vec<String> = restored.json["enter_again"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap().to_owned())
        .collect();
    assert!(
        enter.iter().any(|s| s == "Service connections"),
        "{enter:?}"
    );
    assert!(
        enter.iter().any(|s| s == "Calendar connections"),
        "{enter:?}"
    );
    assert!(enter.iter().any(|s| s == "Payment gateways"), "{enter:?}");

    // The secrets of the services cannot be opened any more, so they are empty and the rows wait.
    let (config, active, status, last_error): (String, i64, Option<String>, Option<String>) =
        app.read(move |r| {
            Ok(r.query_row(
                "SELECT config, is_active, last_sync_status, last_error FROM integrations WHERE id = ?1",
                [integration_id],
                |x| Ok((x.get(0)?, x.get(1)?, x.get(2)?, x.get(3)?)),
            )?)
        })
        .await;
    let parsed: Value = serde_json::from_str(&config).unwrap();
    assert_eq!(parsed["sync_invoices"], true);
    assert_eq!(parsed["webhook_secret"], "");
    assert_eq!(active, 0);
    assert_eq!(status.as_deref(), Some("enter_again"));
    assert_eq!(last_error, None);
    let (access, refresh): (Option<String>, Option<String>) = app
        .read(move |r| {
            Ok(r.query_row(
                "SELECT access_token, refresh_token FROM integration_credentials
                 WHERE integration_id = ?1 ORDER BY id LIMIT 1",
                [integration_id],
                |x| Ok((x.get(0)?, x.get(1)?)),
            )?)
        })
        .await;
    assert_eq!(access, None);
    assert_eq!(refresh, None);
    let (cal_access, cal_active, cal_status): (String, i64, Option<String>) = app
        .read(move |r| {
            Ok(r.query_row(
                "SELECT access_token, is_active, last_sync_status FROM calendar_integrations WHERE id = ?1",
                [calendar_id],
                |x| Ok((x.get(0)?, x.get(1)?, x.get(2)?)),
            )?)
        })
        .await;
    assert_eq!(cal_access, "");
    assert_eq!(cal_active, 0);
    assert_eq!(cal_status.as_deref(), Some("enter_again"));
    let (gateway_config, gateway_active): (String, i64) = app
        .read(move |r| {
            Ok(r.query_row(
                "SELECT config, is_active FROM payment_gateways WHERE id = ?1",
                [gateway_id],
                |x| Ok((x.get(0)?, x.get(1)?)),
            )?)
        })
        .await;
    assert_eq!(gateway_config, "{}");
    assert_eq!(gateway_active, 0);

    // The service screens answer without an error and say "enter again".
    let detail = admin
        .get(&format!("/api/v1/integrations/{integration_id}"))
        .await;
    assert_eq!(detail.status, 200, "{}", detail.json);
    assert_eq!(
        detail.json["integration"]["last_sync_status"],
        "enter_again"
    );
    assert_eq!(detail.json["integration"]["is_active"], false);
    assert_eq!(
        detail.json["credentials"]["has_access_token"], false,
        "{}",
        detail.json
    );
    let list = admin.get("/api/v1/integrations").await;
    assert_eq!(list.status, 200, "{}", list.json);
    let health = admin.get("/api/v1/integrations/health").await;
    assert_eq!(health.status, 200, "{}", health.json);
    let manage = admin.get("/api/v1/integrations/slack/manage").await;
    assert_eq!(manage.status, 200, "{}", manage.json);
    let calendar = admin
        .get(&format!("/api/v1/calendar-integrations/{calendar_id}"))
        .await;
    assert_eq!(calendar.status, 200, "{}", calendar.json);
    assert_eq!(
        calendar.json["integration"]["last_sync_status"],
        "enter_again"
    );
    assert_eq!(calendar.json["integration"]["is_active"], false);
    let calendars = admin.get("/api/v1/calendar-integrations").await;
    assert_eq!(calendars.status, 200, "{}", calendars.json);
}
