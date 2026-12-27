//! Every name used with `Tx::in_tx` or `Tx::project_delete` has a listener in the full program.

use std::path::{Path, PathBuf};

use twb_core::rusqlite::params;
use twb_core::serde_json::json;
use twb_core::testing::TestApp;

fn source_files(dir: &mut Vec<PathBuf>, path: &Path) {
    if path.is_dir() {
        for entry in std::fs::read_dir(path).unwrap() {
            let path = entry.unwrap().path();
            let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
            if path.is_dir() && name == "target" {
                continue;
            }
            source_files(dir, &path);
        }
        return;
    }
    if path.extension().and_then(|e| e.to_str()) != Some("rs") {
        return;
    }
    let parts: Vec<&str> = path
        .components()
        .filter_map(|c| c.as_os_str().to_str())
        .collect();
    if parts
        .iter()
        .any(|p| *p == "tests" || *p == "benches" || *p == "examples")
    {
        return;
    }
    if path.file_name().and_then(|n| n.to_str()) == Some("testing.rs") {
        return;
    }
    dir.push(path.to_path_buf());
}

/// Blanks Rust comments, keeping offsets and line breaks; strings stay as they are.
fn without_comments(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    let blank = |c: char| if c == '\n' { '\n' } else { ' ' };
    while i < chars.len() {
        let c = chars[i];
        if c == '/' && i + 1 < chars.len() && chars[i + 1] == '/' {
            while i < chars.len() && chars[i] != '\n' {
                out.push(' ');
                i += 1;
            }
        } else if c == '/' && i + 1 < chars.len() && chars[i + 1] == '*' {
            let mut depth = 1;
            out.push(' ');
            out.push(' ');
            i += 2;
            while i < chars.len() && depth > 0 {
                if chars[i] == '/' && i + 1 < chars.len() && chars[i + 1] == '*' {
                    depth += 1;
                    out.push(' ');
                    out.push(' ');
                    i += 2;
                } else if chars[i] == '*' && i + 1 < chars.len() && chars[i + 1] == '/' {
                    depth -= 1;
                    out.push(' ');
                    out.push(' ');
                    i += 2;
                } else {
                    out.push(blank(chars[i]));
                    i += 1;
                }
            }
        } else if c == '"' {
            out.push(c);
            i += 1;
            while i < chars.len() {
                out.push(chars[i]);
                if chars[i] == '\\' && i + 1 < chars.len() {
                    i += 1;
                    out.push(chars[i]);
                } else if chars[i] == '"' {
                    i += 1;
                    break;
                }
                i += 1;
            }
        } else if c == '\'' {
            // A character literal ('x', '\n') or a lifetime ('a); skip it so a quote in it is no string.
            if i + 2 < chars.len() && chars[i + 1] != '\\' && chars[i + 2] == '\'' {
                out.push(' ');
                out.push(' ');
                out.push(' ');
                i += 3;
            } else if i + 3 < chars.len() && chars[i + 1] == '\\' && chars[i + 3] == '\'' {
                for _ in 0..4 {
                    out.push(' ');
                }
                i += 4;
            } else {
                out.push(c);
                i += 1;
            }
        } else {
            out.push(c);
            i += 1;
        }
    }
    out
}

/// The string literal names given to `tx.in_tx` or `tx.project_delete` in this source.
fn call_names(text: &str, call: &str) -> Vec<(String, usize)> {
    let mut names = Vec::new();
    let bytes = text.as_bytes();
    let mut from = 0;
    while let Some(found) = text[from..].find(call) {
        let start = from + found;
        let line = text[..start].matches('\n').count() + 1;
        let mut i = start + call.len();
        let skip = |i: &mut usize| {
            while *i < bytes.len() && bytes[*i].is_ascii_whitespace() {
                *i += 1;
            }
        };
        skip(&mut i);
        if i < bytes.len() && bytes[i] == b'(' {
            i += 1;
            skip(&mut i);
            if i < bytes.len() && bytes[i] == b'"' {
                let s = i + 1;
                let mut j = s;
                while j < bytes.len() && bytes[j] != b'"' {
                    if bytes[j] == b'\\' {
                        j += 1;
                    }
                    j += 1;
                }
                names.push((text[s..j.min(text.len())].to_owned(), line));
                from = j + 1;
                continue;
            }
            names.push(("<not a string literal>".to_owned(), line));
        }
        from = start + call.len();
    }
    names
}

#[twb_core::tokio::test]
async fn every_in_tx_and_project_delete_name_used_in_the_code_has_a_listener() {
    let root = PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."));
    let mut files = Vec::new();
    source_files(&mut files, &root.join("crates"));
    let mut checked = 0;
    let app = TestApp::new(twb_server::areas()).await;
    let registry = app.app.registry();
    for path in files {
        let text = std::fs::read_to_string(&path).unwrap();
        let masked = without_comments(&text);
        let rel = path
            .strip_prefix(&root)
            .unwrap_or(&path)
            .to_string_lossy()
            .replace('\\', "/");
        for (name, line) in call_names(&masked, "tx.in_tx") {
            checked += 1;
            assert!(
                registry.has_in_tx_listener(&name),
                "{rel}:{line}: in_tx name {name} has no listener in the full program"
            );
        }
        for (name, line) in call_names(&masked, "tx.project_delete") {
            checked += 1;
            assert!(
                registry.has_project_delete_hook(&name),
                "{rel}:{line}: project_delete name {name} has no listener in the full program"
            );
        }
    }
    assert!(checked >= 10, "checked only {checked} delegated writes");
}

#[twb_core::tokio::test]
async fn a_client_update_without_the_projects_area_fails_and_rolls_the_client_back() {
    let app = TestApp::new(vec![twb_clients::area()]).await;
    let admin = app.admin().await;
    let id = app
        .write(|tx| {
            let now = tx.now();
            tx.execute(
                "INSERT INTO clients (name, billable, status, created_at, updated_at)
                 VALUES ('Harbour', 1, 'active', ?1, ?1)",
                [now],
            )?;
            Ok(tx.last_insert_rowid())
        })
        .await;
    let reply = admin
        .put(&format!("/api/v1/clients/{id}"), json!({"billable": false}))
        .await;
    assert_eq!(reply.status, 500, "{}", reply.json);
    let billable: i64 = app
        .read(move |r| {
            Ok(
                r.query_row("SELECT billable FROM clients WHERE id = ?1", [id], |x| {
                    x.get(0)
                })?,
            )
        })
        .await;
    assert_eq!(billable, 1, "the client write was rolled back");
}

#[twb_core::tokio::test]
async fn a_project_delete_without_the_notes_area_fails_and_leaves_the_rows() {
    let app = TestApp::new(vec![
        twb_projects::area(),
        twb_prices::area(),
        twb_tasks::area(),
        twb_bills::area(),
        twb_chat::area(),
        twb_stock::area(),
    ])
    .await;
    let admin = app.admin().await;
    let client_id = app
        .write(|tx| {
            let now = tx.now();
            tx.execute(
                "INSERT INTO clients (name, billable, status, created_at, updated_at)
                 VALUES ('Harbour', 1, 'active', ?1, ?1)",
                [now],
            )?;
            Ok(tx.last_insert_rowid())
        })
        .await;
    let created = admin
        .post(
            "/api/v1/projects",
            json!({"name": "Harbour lease", "client_id": client_id}),
        )
        .await;
    assert_eq!(created.status, 201, "{}", created.json);
    let project_id = created.json["project"]["id"].as_i64().unwrap();
    app.write(move |tx| {
        let now = tx.now();
        tx.execute(
            "INSERT INTO comments (content, project_id, created_at, updated_at)
             VALUES ('A note', ?1, ?2, ?2)",
            params![project_id, now],
        )?;
        Ok(())
    })
    .await;
    let reply = admin
        .post(&format!("/api/v1/projects/{project_id}/delete"), json!({}))
        .await;
    assert_eq!(reply.status, 500, "{}", reply.json);
    let (projects, comments): (i64, i64) = app
        .read(move |r| {
            Ok((
                r.query_row(
                    "SELECT count(*) FROM projects WHERE id = ?1",
                    [project_id],
                    |x| x.get(0),
                )?,
                r.query_row(
                    "SELECT count(*) FROM comments WHERE project_id = ?1",
                    [project_id],
                    |x| x.get(0),
                )?,
            ))
        })
        .await;
    assert_eq!((projects, comments), (1, 1), "the delete was rolled back");
}

#[twb_core::tokio::test]
async fn erasing_a_person_without_the_purging_areas_fails_and_rolls_back() {
    let app = TestApp::new(vec![twb_users::area()]).await;
    let admin = app.admin().await;
    let made = admin
        .post(
            "/api/v1/users",
            json!({"username": "worker", "password": "a-test-password", "role": "user"}),
        )
        .await;
    assert_eq!(made.status, 201, "{}", made.json);
    let id = made.json["user"]["id"].as_i64().unwrap();
    app.write(move |tx| {
        let now = tx.now();
        tx.execute(
            "INSERT INTO user_cost_rates (user_id, cost_rate, start_date, created_at, updated_at)
             VALUES (?1, 1000000, NULL, ?2, ?2)",
            params![id, now],
        )?;
        Ok(())
    })
    .await;
    let reply = admin
        .post(
            &format!("/api/v1/users/{id}/erase"),
            json!({"reason": "asked"}),
        )
        .await;
    assert_eq!(reply.status, 500, "{}", reply.json);
    let (username, rates): (String, i64) = app
        .read(move |r| {
            Ok((
                r.query_row("SELECT username FROM users WHERE id = ?1", [id], |x| {
                    x.get(0)
                })?,
                r.query_row(
                    "SELECT count(*) FROM user_cost_rates WHERE user_id = ?1",
                    [id],
                    |x| x.get(0),
                )?,
            ))
        })
        .await;
    assert_eq!(username, "worker", "the person write was rolled back");
    assert_eq!(rates, 1, "the cost rows were not lost");
}

#[twb_core::tokio::test]
async fn starting_a_timer_from_a_template_without_the_templates_area_fails() {
    let app = TestApp::new(vec![
        twb_time::area(),
        twb_approvals::area(),
        twb_settings::area(),
    ])
    .await;
    let member = app.member().await;
    let user_id = member.user_id;
    let template = app
        .write(move |tx| {
            let now = tx.now();
            tx.execute(
                "INSERT INTO clients (name, status, billable, created_at, updated_at)
                 VALUES ('Alpha', 'active', 1, ?1, ?1)",
                [now],
            )?;
            let client = tx.last_insert_rowid();
            tx.execute(
                "INSERT INTO projects (name, client_id, billable, status, created_at, updated_at)
                 VALUES ('Alpha work', ?1, 1, 'active', ?2, ?2)",
                params![client, now],
            )?;
            let project = tx.last_insert_rowid();
            tx.execute(
                "INSERT INTO time_entry_templates (user_id, name, project_id, billable, created_at, updated_at)
                 VALUES (?1, 'Daily', ?2, 1, ?3, ?3)",
                params![user_id, project, now],
            )?;
            Ok(tx.last_insert_rowid())
        })
        .await;
    let reply = member
        .post("/api/v1/timer/start", json!({"template_id": template}))
        .await;
    assert_eq!(reply.status, 500, "{}", reply.json);
    let (entries, uses): (i64, i64) = app
        .read(move |r| {
            Ok((
                r.query_row("SELECT count(*) FROM time_entries", [], |x| x.get(0))?,
                r.query_row(
                    "SELECT usage_count FROM time_entry_templates WHERE id = ?1",
                    [template],
                    |x| x.get(0),
                )?,
            ))
        })
        .await;
    assert_eq!((entries, uses), (0, 0), "the timer start was rolled back");
}

#[twb_core::tokio::test]
async fn saving_the_slack_attendance_config_without_the_links_area_fails_and_keeps_the_row() {
    let app = TestApp::new(vec![
        twb_settings::area(),
        twb_approvals::area(),
        twb_workday::area(),
        twb_belgium::area(),
    ])
    .await;
    let admin = app.admin().await;
    let id = app
        .write(|tx| {
            let now = tx.now();
            tx.execute(
                "INSERT INTO integrations (name, provider, is_global, is_active, config, created_at, updated_at)
                 VALUES ('Slack Attendance', 'slack_attendance', 1, 0, '{}', ?1, ?1)",
                [now],
            )?;
            Ok(tx.last_insert_rowid())
        })
        .await;
    let reply = admin
        .post(
            "/api/integrations/slack-attendance/config",
            json!({"bot_token": "xoxb-test-token", "signing_secret": "test-signing-secret"}),
        )
        .await;
    assert_eq!(reply.status, 500, "{}", reply.json);
    let (config, active): (String, i64) = app
        .read(move |r| {
            Ok(r.query_row(
                "SELECT coalesce(config, ''), is_active FROM integrations WHERE id = ?1",
                [id],
                |x| Ok((x.get(0)?, x.get(1)?)),
            )?)
        })
        .await;
    assert_eq!(
        (config.as_str(), active),
        ("{}", 0),
        "the row was not changed"
    );
}
