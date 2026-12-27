#![allow(dead_code)]
use std::fmt::Write as _;
use std::io::Read;

use twb_core::Dec4;
use twb_core::axum::http::Method;
use twb_core::testing::{Client, Reply, TestApp};

pub async fn app() -> TestApp {
    TestApp::new(vec![
        twb_settings::area(),
        twb_users::area(),
        twb_apikeys::area(),
        twb_prices::area(),
        twb_clients::area(),
        twb_projects::area(),
        twb_tasks::area(),
        twb_notes::area(),
        twb_stock::area(),
        twb_bills::area(),
        twb_chat::area(),
        twb_time::area(),
        twb_expenses::area(),
        twb_exchange::area(),
    ])
    .await
}

pub fn d(text: &str) -> Dec4 {
    Dec4::parse(text).unwrap()
}

pub async fn upload(
    who: &Client,
    path: &str,
    field: &str,
    filename: &str,
    content_type: &str,
    bytes: &[u8],
    fields: &[(&str, &str)],
) -> Reply {
    let boundary = "----twbexchangetestboundary";
    let mut body = String::new();
    for (name, value) in fields {
        write!(
            body,
            "--{boundary}\r\nContent-Disposition: form-data; name=\"{name}\"\r\n\r\n{value}\r\n"
        )
        .unwrap();
    }
    write!(
        body,
        "--{boundary}\r\nContent-Disposition: form-data; name=\"{field}\"; filename=\"{filename}\"\r\nContent-Type: {content_type}\r\n\r\n"
    )
    .unwrap();
    let mut raw = body.into_bytes();
    raw.extend_from_slice(bytes);
    let ending = format!("\r\n--{boundary}--\r\n");
    raw.extend_from_slice(ending.as_bytes());
    who.send(
        Method::POST,
        path,
        &format!("multipart/form-data; boundary={boundary}"),
        raw,
    )
    .await
}

pub fn unzip_text(bytes: &[u8], wanted: &str) -> Option<String> {
    let mut archive = zip::ZipArchive::new(std::io::Cursor::new(bytes)).ok()?;
    let mut file = archive.by_name(wanted).ok()?;
    let mut text = String::new();
    file.read_to_string(&mut text).ok()?;
    Some(text)
}

pub fn xlsx_all_text(bytes: &[u8]) -> String {
    let mut archive = zip::ZipArchive::new(std::io::Cursor::new(bytes)).expect("xlsx zip");
    let mut out = String::new();
    for i in 0..archive.len() {
        let mut file = archive.by_index(i).unwrap();
        if file.name().ends_with(".xml") {
            let mut text = String::new();
            let _ = file.read_to_string(&mut text);
            out.push_str(&text);
        }
    }
    out
}

pub async fn seed_client_project(
    app: &TestApp,
    created_by: i64,
    client: &str,
    project: &str,
    rate: Option<Dec4>,
) -> (i64, i64) {
    let client = client.to_owned();
    let project = project.to_owned();
    app.write(move |tx| {
        let now = tx.now();
        tx.execute(
            "INSERT INTO clients (name, created_by, created_at, updated_at) VALUES (?1, ?2, ?3, ?3)",
            twb_core::rusqlite::params![client, created_by, now],
        )?;
        let cid = tx.last_insert_rowid();
        tx.execute(
            "INSERT INTO projects (name, client_id, hourly_rate, created_by, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?5)",
            twb_core::rusqlite::params![project, cid, rate, created_by, now],
        )?;
        let pid = tx.last_insert_rowid();
        Ok((cid, pid))
    })
    .await
}

#[allow(clippy::too_many_arguments)]
pub async fn seed_entry(
    app: &TestApp,
    user_id: i64,
    project_id: i64,
    client_id: Option<i64>,
    task_id: Option<i64>,
    work_date: &str,
    start: &str,
    end: &str,
    seconds: i64,
    billable: bool,
    rate: Option<Dec4>,
    cost: Option<Dec4>,
    tags: Option<&str>,
    notes: &str,
    paid: bool,
) -> i64 {
    let work_date = work_date.to_owned();
    let start = start.to_owned();
    let end = end.to_owned();
    let tags = tags.map(str::to_owned);
    let notes = notes.to_owned();
    app.write(move |tx| {
        let now = tx.now();
        tx.execute(
            "INSERT INTO time_entries (user_id, project_id, client_id, task_id, work_date, start_time, end_time,
                 duration_seconds, notes, tags, source, billable, billable_rate, cost_rate, paid, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, 'manual', ?11, ?12, ?13, ?14, ?15, ?15)",
            twb_core::rusqlite::params![
                user_id, project_id, client_id, task_id, work_date, start, end, seconds, notes, tags,
                billable, rate, cost, paid, now
            ],
        )?;
        Ok(tx.last_insert_rowid())
    })
    .await
}
