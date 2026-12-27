use std::collections::BTreeMap;

use twb_core::axum::http::Method;
use twb_core::serde_json::{Map, Value, json};
use twb_core::testing::{Client, TestApp};

const COMMENTS: &str = "/api/v1/comments";
const DEFINITIONS: &str = "/api/v1/custom-field-definitions";
const TEMPLATES: &str = "/api/v1/link-templates";

async fn app() -> TestApp {
    // Clients owns its table: it removes a deleted custom field from clients through the event.
    TestApp::new(vec![twb_notes::area(), twb_clients::area()]).await
}

struct Seeded {
    client: i64,
    project: i64,
    task: i64,
    quote: i64,
}

/// One client, project, task and quote, made by `owner` so that owner and admin may see them.
async fn seed(app: &TestApp, owner: i64) -> Seeded {
    app.write(move |tx| {
        let now = tx.now();
        tx.execute(
            "INSERT INTO clients (name, status, created_by, created_at, updated_at) VALUES ('Example Client', 'active', ?1, ?2, ?2)",
            (owner, now),
        )?;
        let client = tx.last_insert_rowid();
        tx.execute(
            "INSERT INTO projects (name, client_id, status, created_by, created_at, updated_at) VALUES ('Harbour lease', ?1, 'active', ?2, ?3, ?3)",
            (client, owner, now),
        )?;
        let project = tx.last_insert_rowid();
        tx.execute(
            "INSERT INTO tasks (project_id, name, status, priority, created_by, created_at, updated_at) VALUES (?1, 'Check the annexes', 'todo', 'medium', ?2, ?3, ?3)",
            (project, owner, now),
        )?;
        let task = tx.last_insert_rowid();
        tx.execute(
            "INSERT INTO quotes (quote_number, client_id, title, created_by, created_at, updated_at) VALUES ('Q-1', ?1, 'Lease draft', ?2, ?3, ?3)",
            (client, owner, now),
        )?;
        let quote = tx.last_insert_rowid();
        Ok(Seeded {
            client,
            project,
            task,
            quote,
        })
    })
    .await
}

async fn post_comment(who: &Client, body: Value) -> i64 {
    let reply = who.post(COMMENTS, body).await;
    assert_eq!(reply.status, 201, "{}", reply.json);
    reply.json["comment"]["id"].as_i64().unwrap()
}

fn multipart(filename: &str, mime: &str, bytes: &[u8]) -> (String, Vec<u8>) {
    let boundary = "----twbtestboundary";
    let mut body = Vec::new();
    body.extend_from_slice(
        format!(
            "--{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"{filename}\"\r\nContent-Type: {mime}\r\n\r\n"
        )
        .as_bytes(),
    );
    body.extend_from_slice(bytes);
    body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
    (format!("multipart/form-data; boundary={boundary}"), body)
}

const PNG: &[u8] = b"\x89PNG\r\n\x1a\nrest";

#[tokio::test]
async fn comments_attach_to_one_project_task_or_quote() {
    let app = app().await;
    let ann = app.manager().await;
    let ids = seed(&app, ann.user_id).await;

    let project = post_comment(
        &ann,
        json!({"content": "  Please review  ", "project_id": ids.project}),
    )
    .await;
    let task = post_comment(&ann, json!({"content": "Task note", "task_id": ids.task})).await;
    let quote = post_comment(
        &ann,
        json!({"content": "Quote note", "quote_id": ids.quote, "is_internal": false}),
    )
    .await;
    let reply = post_comment(
        &ann,
        json!({"content": "A reply", "project_id": ids.project, "parent_id": project}),
    )
    .await;

    let one = ann.get(&format!("{COMMENTS}/{project}")).await;
    assert_eq!(one.status, 200, "{}", one.json);
    let c = &one.json["comment"];
    assert_eq!(c["content"], "Please review");
    assert_eq!(c["target_type"], "project");
    assert_eq!(c["target_name"], "Harbour lease");
    assert_eq!(c["author"], ann.username);
    assert_eq!(c["user_id"], ann.user_id);
    assert_eq!(c["reply_count"], 1);
    assert_eq!(c["is_reply"], false);
    assert_eq!(c["is_internal"], true);
    assert_eq!(c["is_client_comment"], false);
    assert_eq!(c["attachments"], json!([]));

    let reply_json = ann.get(&format!("{COMMENTS}/{reply}")).await.json;
    assert_eq!(reply_json["comment"]["is_reply"], true);
    assert_eq!(reply_json["comment"]["parent_id"], project);

    let task_json = ann.get(&format!("{COMMENTS}/{task}")).await.json;
    assert_eq!(task_json["comment"]["target_type"], "task");
    assert_eq!(task_json["comment"]["target_name"], "Check the annexes");
    let quote_json = ann.get(&format!("{COMMENTS}/{quote}")).await.json;
    assert_eq!(quote_json["comment"]["target_type"], "quote");
    assert_eq!(quote_json["comment"]["target_name"], "Lease draft");
    assert_eq!(quote_json["comment"]["is_internal"], false);

    let all = ann
        .get(&format!("{COMMENTS}?project_id={}", ids.project))
        .await;
    assert_eq!(all.status, 200, "{}", all.json);
    assert_eq!(all.json["comments"].as_array().unwrap().len(), 2);
    let top = ann
        .get(&format!(
            "{COMMENTS}?project_id={}&include_replies=false",
            ids.project
        ))
        .await;
    assert_eq!(top.json["comments"].as_array().unwrap().len(), 1);
    let task_list = ann.get(&format!("{COMMENTS}?task_id={}", ids.task)).await;
    assert_eq!(task_list.json["comments"][0]["id"], task);
    let quote_internal = ann
        .get(&format!(
            "{COMMENTS}?quote_id={}&include_internal=false",
            ids.quote
        ))
        .await;
    assert_eq!(quote_internal.json["comments"][0]["id"], quote);
    let quote_only_internal = ann
        .get(&format!(
            "{COMMENTS}?quote_id={}&include_internal=true",
            ids.quote
        ))
        .await;
    assert_eq!(
        quote_only_internal.json["comments"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
}

#[tokio::test]
async fn a_comment_needs_content_and_exactly_one_target() {
    let app = app().await;
    let ann = app.manager().await;
    let ids = seed(&app, ann.user_id).await;

    for (body, field) in [
        (
            json!({"content": "   ", "project_id": ids.project}),
            "content",
        ),
        (json!({"content": "No target"}), ""),
        (
            json!({"content": "Two", "project_id": ids.project, "task_id": ids.task}),
            "",
        ),
    ] {
        let reply = ann.post(COMMENTS, body.clone()).await;
        assert_eq!(reply.status, 400, "{body}: {}", reply.json);
        assert_eq!(reply.json["code"], "validation_error");
        if !field.is_empty() {
            assert!(
                reply.json["fields"][field].is_string(),
                "{body}: {}",
                reply.json
            );
        }
    }
    assert_eq!(
        ann.post(COMMENTS, json!({"content": "x", "project_id": 9999}))
            .await
            .status,
        404
    );
    let parent = post_comment(
        &ann,
        json!({"content": "Parent", "project_id": ids.project}),
    )
    .await;
    assert_eq!(
        ann.post(
            COMMENTS,
            json!({"content": "Bad reply", "task_id": ids.task, "parent_id": parent})
        )
        .await
        .status,
        400
    );
    assert_eq!(
        ann.post(
            COMMENTS,
            json!({"content": "Missing parent", "project_id": ids.project, "parent_id": 9999})
        )
        .await
        .status,
        404
    );
    assert_eq!(
        ann.get(&format!("{COMMENTS}?project_id=9999")).await.status,
        404
    );
    assert_eq!(ann.get(COMMENTS).await.status, 400);
    assert_eq!(
        ann.get(&format!(
            "{COMMENTS}?project_id={}&task_id={}",
            ids.project, ids.task
        ))
        .await
        .status,
        400
    );
    assert_eq!(
        ann.get(&format!("{COMMENTS}/{parent}")).await.json["comment"]["content"],
        "Parent"
    );
}

#[tokio::test]
async fn a_comment_is_seen_only_in_its_project_scope() {
    let app = app().await;
    let ann = app.manager().await;
    let member = app.member().await;
    let ids = seed(&app, ann.user_id).await;
    let comment = post_comment(
        &ann,
        json!({"content": "Internal note", "project_id": ids.project}),
    )
    .await;

    // The member may only see own projects; this project belongs to ann.
    assert_eq!(
        member.get(&format!("{COMMENTS}/{comment}")).await.status,
        404
    );
    assert_eq!(
        member
            .get(&format!("{COMMENTS}?project_id={}", ids.project))
            .await
            .status,
        404
    );
    assert_eq!(
        member
            .post(
                COMMENTS,
                json!({"content": "Hello", "project_id": ids.project})
            )
            .await
            .status,
        404
    );
    let recent = member.get(&format!("{COMMENTS}/recent?limit=10")).await;
    assert_eq!(recent.json["comments"], json!([]));
    let member_own = app.manager().await;
    let seen = member_own.get(&format!("{COMMENTS}/{comment}")).await;
    assert_eq!(seen.status, 200);
    let mine = ann.get(&format!("{COMMENTS}/recent?limit=10")).await;
    assert!(mine.json["comments"].as_array().unwrap().len() == 1);
}

#[tokio::test]
async fn only_the_author_or_an_admin_edits_and_deletes_a_comment() {
    let app = app().await;
    let ann = app.manager().await;
    let bob = app.manager().await;
    let admin = app.admin().await;
    let ids = seed(&app, ann.user_id).await;
    let id = post_comment(
        &ann,
        json!({"content": "First words", "project_id": ids.project}),
    )
    .await;

    assert_eq!(bob.get(&format!("{COMMENTS}/{id}")).await.status, 200);
    assert_eq!(
        bob.put(&format!("{COMMENTS}/{id}"), json!({"content": "Mine now"}))
            .await
            .status,
        403
    );
    assert_eq!(bob.delete(&format!("{COMMENTS}/{id}")).await.status, 403);

    let changed = ann
        .put(
            &format!("{COMMENTS}/{id}"),
            json!({"content": "  Second words "}),
        )
        .await;
    assert_eq!(changed.status, 200, "{}", changed.json);
    assert_eq!(changed.json["comment"]["content"], "Second words");
    assert_eq!(
        ann.patch(&format!("{COMMENTS}/{id}"), json!({"content": "Third"}))
            .await
            .json["comment"]["content"],
        "Third"
    );
    assert_eq!(
        ann.put(&format!("{COMMENTS}/{id}"), json!({"content": "  "}))
            .await
            .status,
        400
    );
    let edited = admin
        .put(&format!("{COMMENTS}/{id}"), json!({"content": "By admin"}))
        .await;
    assert_eq!(edited.status, 200);
    assert_eq!(admin.delete(&format!("{COMMENTS}/{id}")).await.status, 200);
    assert_eq!(ann.get(&format!("{COMMENTS}/{id}")).await.status, 404);

    let names: Vec<String> = app.events().await.into_iter().map(|(n, _)| n).collect();
    assert_eq!(names[0], "comment.created");
    assert_eq!(names[names.len() - 1], "comment.deleted");
    assert!(names.iter().any(|n| n == "comment.updated"));
    let actions: Vec<String> = app
        .read(|r| {
            let mut q = r.prepare(
                "SELECT action FROM audit_logs WHERE entity_type = 'comment' ORDER BY id",
            )?;
            let rows = q.query_map([], |x| x.get(0))?;
            Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
        })
        .await;
    assert_eq!(
        actions,
        ["created", "updated", "updated", "updated", "deleted"]
    );
}

#[tokio::test]
async fn a_comment_with_replies_is_cleared_and_the_others_are_removed() {
    let app = app().await;
    let ann = app.manager().await;
    let ids = seed(&app, ann.user_id).await;
    let parent = post_comment(
        &ann,
        json!({"content": "Parent", "project_id": ids.project}),
    )
    .await;
    let reply = post_comment(
        &ann,
        json!({"content": "Reply", "project_id": ids.project, "parent_id": parent}),
    )
    .await;
    assert_eq!(
        ann.delete(&format!("{COMMENTS}/{parent}")).await.status,
        200
    );
    let cleared = ann.get(&format!("{COMMENTS}/{parent}")).await;
    assert_eq!(cleared.status, 200);
    assert_eq!(cleared.json["comment"]["content"], "[Comment deleted]");
    assert_eq!(cleared.json["comment"]["reply_count"], 1);
    assert_eq!(ann.get(&format!("{COMMENTS}/{reply}")).await.status, 200);
    assert_eq!(ann.delete(&format!("{COMMENTS}/{reply}")).await.status, 200);
    assert_eq!(ann.get(&format!("{COMMENTS}/{reply}")).await.status, 404);
}

#[tokio::test]
async fn comments_can_be_found_by_recent_and_by_author() {
    let app = app().await;
    let ann = app.manager().await;
    let bob = app.manager().await;
    let ids = seed(&app, ann.user_id).await;
    let first = post_comment(
        &ann,
        json!({"content": "From ann", "project_id": ids.project}),
    )
    .await;
    let second = post_comment(&bob, json!({"content": "From bob", "task_id": ids.task})).await;
    let recent = ann.get(&format!("{COMMENTS}/recent?limit=1")).await;
    assert_eq!(recent.status, 200, "{}", recent.json);
    assert_eq!(recent.json["comments"].as_array().unwrap().len(), 1);
    let all = ann.get(&format!("{COMMENTS}/recent?limit=10")).await;
    assert_eq!(all.json["comments"].as_array().unwrap().len(), 2);
    let mine = ann.get(&format!("{COMMENTS}/user/{}", ann.user_id)).await;
    assert_eq!(mine.status, 200);
    assert_eq!(mine.json["comments"].as_array().unwrap().len(), 1);
    assert_eq!(mine.json["comments"][0]["id"], first);
    assert_eq!(
        ann.get(&format!("{COMMENTS}/user/{}", bob.user_id))
            .await
            .status,
        403
    );
    let admin = app.admin().await;
    let seen = admin
        .get(&format!("{COMMENTS}/user/{}?limit=1", bob.user_id))
        .await;
    assert_eq!(seen.status, 200);
    assert_eq!(seen.json["comments"][0]["id"], second);
}

#[tokio::test]
async fn attachments_are_checked_kept_downloaded_and_removed() {
    let app = app().await;
    let ann = app.manager().await;
    let bob = app.manager().await;
    let member = app.member().await;
    let ids = seed(&app, ann.user_id).await;
    let comment = post_comment(
        &ann,
        json!({"content": "See the picture", "project_id": ids.project}),
    )
    .await;

    let (kind, body) = multipart("Photo.PNG", "image/png", PNG);
    let uploaded = ann
        .send(
            Method::POST,
            &format!("{COMMENTS}/{comment}/attachments"),
            &kind,
            body,
        )
        .await;
    assert_eq!(uploaded.status, 201, "{}", uploaded.json);
    let att = &uploaded.json["attachment"];
    let attachment_id = att["id"].as_i64().unwrap();
    assert_eq!(att["original_filename"], "Photo.PNG");
    assert_eq!(att["file_size"], PNG.len() as i64);
    assert_eq!(att["file_size_display"], format!("{} B", PNG.len()));
    assert_eq!(att["file_extension"], ".png");
    assert_eq!(att["is_image"], true);
    assert_eq!(att["is_pdf"], false);
    assert_eq!(att["is_document"], false);
    assert_eq!(att["uploader"], ann.username);
    assert_eq!(
        att["download_url"],
        format!("/api/v1/comments/attachments/{attachment_id}/download")
    );

    let seen = ann.get(&format!("{COMMENTS}/{comment}")).await;
    assert_eq!(
        seen.json["comment"]["attachments"]
            .as_array()
            .unwrap()
            .len(),
        1
    );

    let download = ann
        .get(&format!(
            "/api/v1/comments/attachments/{attachment_id}/download"
        ))
        .await;
    assert_eq!(download.status, 200);
    assert_eq!(download.body, PNG);
    assert_eq!(
        download
            .headers
            .get("content-type")
            .and_then(|v| v.to_str().ok()),
        Some("image/png")
    );

    for (name, bytes, expected) in [
        ("bad.exe", PNG, "file"),
        ("wrong.png", b"<html>not a png".as_slice(), "file"),
        ("empty.txt", b"".as_slice(), "file"),
    ] {
        let (kind, body) = multipart(name, "application/octet-stream", bytes);
        let refused = ann
            .send(
                Method::POST,
                &format!("{COMMENTS}/{comment}/attachments"),
                &kind,
                body,
            )
            .await;
        assert_eq!(refused.status, 400, "{name}: {}", refused.json);
        assert!(
            refused.json["fields"][expected].is_string(),
            "{name}: {}",
            refused.json
        );
    }
    let (kind, _body) = multipart("Photo.PNG", "image/png", PNG);
    let no_file = ann
        .send(
            Method::POST,
            &format!("{COMMENTS}/{comment}/attachments"),
            &kind,
            b"--x--".to_vec(),
        )
        .await;
    assert_eq!(no_file.status, 400);
    let (kind, body) = multipart("Photo.PNG", "image/png", PNG);
    assert_eq!(
        bob.send(
            Method::POST,
            &format!("{COMMENTS}/{comment}/attachments"),
            &kind,
            body
        )
        .await
        .status,
        403
    );
    let (kind, body) = multipart("Photo.PNG", "image/png", PNG);
    assert_eq!(
        member
            .send(
                Method::POST,
                &format!("{COMMENTS}/{comment}/attachments"),
                &kind,
                body
            )
            .await
            .status,
        404
    );
    assert_eq!(
        member
            .get(&format!(
                "/api/v1/comments/attachments/{attachment_id}/download"
            ))
            .await
            .status,
        404
    );
    assert_eq!(
        bob.delete(&format!("/api/v1/comments/attachments/{attachment_id}"))
            .await
            .status,
        403
    );
    let removed = ann
        .delete(&format!("/api/v1/comments/attachments/{attachment_id}"))
        .await;
    assert_eq!(removed.status, 200, "{}", removed.json);
    assert_eq!(
        ann.get(&format!(
            "/api/v1/comments/attachments/{attachment_id}/download"
        ))
        .await
        .status,
        404
    );

    // A file is removed when its comment is deleted.
    let (kind, body) = multipart("notes.txt", "text/plain", b"hello");
    let second = ann
        .send(
            Method::POST,
            &format!("{COMMENTS}/{comment}/attachments"),
            &kind,
            body,
        )
        .await;
    let second_id = second.json["attachment"]["id"].as_i64().unwrap();
    assert_eq!(
        ann.delete(&format!("{COMMENTS}/{comment}")).await.status,
        200
    );
    assert_eq!(
        ann.get(&format!(
            "/api/v1/comments/attachments/{second_id}/download"
        ))
        .await
        .status,
        404
    );
}

#[tokio::test]
async fn mentions_are_noticed_by_mail_once() {
    let app = app().await;
    let ann = app.manager().await;
    let bob = app.manager().await;
    let ids = seed(&app, ann.user_id).await;
    let bob_id = bob.user_id;
    app.write(move |tx| {
        tx.execute(
            "UPDATE users SET email = 'bob@example.test' WHERE id = ?1",
            [bob_id],
        )?;
        Ok(())
    })
    .await;

    let mention = format!("@{} please look", bob.username);
    post_comment(&ann, json!({"content": mention, "task_id": ids.task})).await;
    let mails = app.mails().await;
    assert_eq!(mails.len(), 1, "{mails:?}");
    assert_eq!(mails[0].to, ["bob@example.test"]);
    assert!(
        mails[0].subject.contains("Check the annexes"),
        "{}",
        mails[0].subject
    );
    assert!(mails[0].text.contains("please look"), "{}", mails[0].text);

    // Bob turned task comment mail off.
    app.write(move |tx| {
        tx.execute(
            "UPDATE users SET notification_task_comments = 0 WHERE id = ?1",
            [bob_id],
        )?;
        Ok(())
    })
    .await;
    post_comment(&ann, json!({"content": mention, "task_id": ids.task})).await;
    assert_eq!(app.mails().await.len(), 1);

    // A project mention still goes out (only task comments use the task switch).
    post_comment(&ann, json!({"content": mention, "project_id": ids.project})).await;
    assert_eq!(app.mails().await.len(), 2);

    // Turning all mail off stops it.
    app.write(move |tx| {
        tx.execute(
            "UPDATE users SET email_notifications = 0 WHERE id = ?1",
            [bob_id],
        )?;
        Ok(())
    })
    .await;
    post_comment(&ann, json!({"content": mention, "project_id": ids.project})).await;
    assert_eq!(app.mails().await.len(), 2);

    // Mentioning yourself does nothing.
    post_comment(
        &ann,
        json!({"content": format!("@{} note", ann.username), "project_id": ids.project}),
    )
    .await;
    assert_eq!(app.mails().await.len(), 2);
    assert!(ids.client > 0);
}

#[tokio::test]
async fn tags_are_the_distinct_tags_of_the_person() {
    let app = app().await;
    let ann = app.member().await;
    let bob = app.member().await;
    let ann_id = ann.user_id;
    let bob_id = bob.user_id;
    app.write(move |tx| {
        let insert = |user: i64, tags: Option<&str>, updated: &str| -> twb_core::Result<()> {
            tx.execute(
                "INSERT INTO time_entries (user_id, work_date, start_time, end_time, duration_seconds, tags, created_at, updated_at)
                 VALUES (?1, '2026-03-02', '2026-03-02T08:00:00Z', '2026-03-02T09:00:00Z', 3600, ?2, ?3, ?3)",
                twb_core::rusqlite::params![user, tags, updated],
            )?;
            Ok(())
        };
        insert(ann_id, Some("travel, meeting"), "2026-03-04T09:00:00Z")?;
        insert(ann_id, Some("meeting, admin"), "2026-03-03T09:00:00Z")?;
        insert(ann_id, Some("  "), "2026-03-02T09:00:00Z")?;
        insert(ann_id, None, "2026-03-02T08:00:00Z")?;
        insert(bob_id, Some("other"), "2026-03-04T09:00:00Z")?;
        Ok(())
    })
    .await;
    let reply = ann.get("/api/v1/tags").await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    assert_eq!(reply.json["tags"], json!(["admin", "meeting", "travel"]));
    let two = ann.get("/api/v1/tags?limit=2").await;
    assert_eq!(two.json["tags"], json!(["meeting", "travel"]));
    assert_eq!(
        ann.get("/api/v1/tags?limit=1000").await.json["tags"]
            .as_array()
            .unwrap()
            .len(),
        3
    );
    let bob_tags = bob.get("/api/v1/tags").await;
    assert_eq!(bob_tags.json["tags"], json!(["other"]));
    assert_eq!(app.anonymous().get("/api/v1/tags").await.status, 401);
}

#[tokio::test]
async fn custom_field_definitions_are_managed_by_settings_permission() {
    let app = app().await;
    let admin = app.admin().await;
    let member = app.member().await;
    let manager = app.manager().await;

    let created = admin
        .post(
            DEFINITIONS,
            json!({"field_key": "debtor_number", "label": "Debtor Number", "description": "ERP id", "entity_type": "Client", "is_mandatory": true, "order": 2}),
        )
        .await;
    assert_eq!(created.status, 201, "{}", created.json);
    let id = created.json["definition"]["id"].as_i64().unwrap();
    assert_eq!(created.json["definition"]["entity_type"], "client");
    assert_eq!(created.json["definition"]["is_active"], true);
    let second = admin
        .post(
            DEFINITIONS,
            json!({"field_key": "cost_center", "label": "Cost centre", "order": 1}),
        )
        .await;
    let second_id = second.json["definition"]["id"].as_i64().unwrap();

    let listed = admin.get(DEFINITIONS).await;
    assert_eq!(listed.status, 200, "{}", listed.json);
    assert_eq!(listed.json["total"], 2);
    assert_eq!(listed.json["items"][0]["field_key"], "cost_center");
    assert_eq!(listed.json["definitions"], listed.json["items"]);
    assert_eq!(listed.json["items"][1]["client_count"], 0);
    let filtered = admin
        .get(&format!(
            "{DEFINITIONS}?entity_type=client&active=true&q=debtor"
        ))
        .await;
    assert_eq!(filtered.json["total"], 1);
    assert_eq!(
        admin
            .get(&format!("{DEFINITIONS}?sort=-field_key"))
            .await
            .json["items"][0]["field_key"],
        "debtor_number"
    );

    let changed = admin
        .put(
            &format!("{DEFINITIONS}/{id}"),
            json!({"label": "Debtor no.", "is_active": false, "order": 5, "is_mandatory": false}),
        )
        .await;
    assert_eq!(changed.status, 200, "{}", changed.json);
    assert_eq!(changed.json["definition"]["label"], "Debtor no.");
    assert_eq!(changed.json["definition"]["is_active"], false);
    assert_eq!(changed.json["definition"]["order"], 5);
    assert_eq!(changed.json["definition"]["entity_type"], "client");

    // Wrong input.
    for (body, field) in [
        (json!({"field_key": "", "label": "x"}), "field_key"),
        (json!({"field_key": "bad key", "label": "x"}), "field_key"),
        (json!({"field_key": "ok_key", "label": " "}), "label"),
        (
            json!({"field_key": "ok_key", "label": "x", "entity_type": "invoice"}),
            "entity_type",
        ),
    ] {
        let refused = admin.post(DEFINITIONS, body.clone()).await;
        assert_eq!(refused.status, 400, "{body}: {}", refused.json);
        assert!(
            refused.json["fields"][field].is_string(),
            "{body}: {}",
            refused.json
        );
    }
    let duplicate = admin
        .post(
            DEFINITIONS,
            json!({"field_key": "cost_center", "label": "Again"}),
        )
        .await;
    assert_eq!(duplicate.status, 409, "{}", duplicate.json);
    assert_eq!(
        admin
            .put(
                &format!("{DEFINITIONS}/{second_id}"),
                json!({"field_key": "debtor_number"})
            )
            .await
            .status,
        409
    );
    assert_eq!(admin.get(&format!("{DEFINITIONS}/9999")).await.status, 404);
    assert_eq!(
        admin.delete(&format!("{DEFINITIONS}/9999")).await.status,
        404
    );

    // Who may manage them.
    assert_eq!(member.get(DEFINITIONS).await.status, 403);
    assert_eq!(
        member
            .post(DEFINITIONS, json!({"field_key": "x", "label": "X"}))
            .await
            .status,
        403
    );
    assert_eq!(manager.get(DEFINITIONS).await.status, 403);
    let admin_key = app.api_key(&admin, &["admin:all"]).await;
    assert_eq!(admin_key.get(DEFINITIONS).await.status, 200);
    let other_key = app.api_key(&admin, &["read:comments"]).await;
    assert_eq!(other_key.get(DEFINITIONS).await.status, 403);

    // Deleting removes the filled value from clients and counts them.
    let client_fields = r#"{"debtor_number":"D-1","keep":"yes"}"#.to_owned();
    app.write(move |tx| {
        let now = tx.now();
        tx.execute(
            "INSERT INTO clients (name, status, custom_fields, created_at, updated_at) VALUES ('Filled Client', 'active', ?1, ?2, ?2)",
            (client_fields, now),
        )?;
        Ok(())
    })
    .await;
    let before = admin.get(&format!("{DEFINITIONS}/{id}")).await;
    assert_eq!(before.json["definition"]["client_count"], 1);
    let deleted = admin.delete(&format!("{DEFINITIONS}/{id}")).await;
    assert_eq!(deleted.status, 200, "{}", deleted.json);
    assert_eq!(deleted.json["removed_from_clients"], 1);
    assert_eq!(admin.get(&format!("{DEFINITIONS}/{id}")).await.status, 404);
    let fields: String = app
        .read(|r| {
            Ok(r.query_row(
                "SELECT custom_fields FROM clients WHERE name = 'Filled Client'",
                [],
                |x| x.get(0),
            )?)
        })
        .await;
    assert_eq!(fields, r#"{"keep":"yes"}"#);
}

#[tokio::test]
async fn custom_fields_apply_and_read_back() {
    let app = app().await;
    let admin = app.admin().await;
    for body in [
        json!({"field_key": "debtor_number", "label": "Debtor Number", "entity_type": "client", "is_mandatory": true, "order": 2}),
        json!({"field_key": "region", "label": "Region", "entity_type": "client", "order": 1}),
        json!({"field_key": "inactive", "label": "Old", "entity_type": "client", "is_active": false}),
        json!({"field_key": "salesman", "label": "Salesman", "entity_type": "client"}),
        json!({"field_key": "sprint", "label": "Sprint", "entity_type": "project"}),
    ] {
        assert_eq!(admin.post(DEFINITIONS, body).await.status, 201);
    }
    let client_fields = r#"{"salesman":"MM","region":"north"}"#.to_owned();
    app.write(move |tx| {
        let now = tx.now();
        for (name, fields) in [
            ("Alpha", Some(client_fields.clone())),
            ("Beta", Some(r#"{"salesman":"jj"}"#.to_owned())),
        ] {
            tx.execute(
                "INSERT INTO clients (name, status, custom_fields, created_at, updated_at) VALUES (?1, 'active', ?2, ?3, ?3)",
                (name, fields, now),
            )?;
        }
        Ok(())
    })
    .await;

    let (defs, mandatory, by_key, region, project_defs, client_mm, filtered) = app
        .read(|r| {
            let defs = twb_notes::custom_fields::for_entity(r, "")?;
            let mandatory = twb_notes::custom_fields::mandatory(r)?;
            let by_key = twb_notes::custom_fields::by_key(r, "salesman")?;
            let region = twb_notes::custom_fields::by_key(r, "region")?;
            let project_defs = twb_notes::custom_fields::active(r, Some("project"))?;
            let alpha: i64 =
                r.query_row("SELECT id FROM clients WHERE name = 'Alpha'", [], |x| {
                    x.get(0)
                })?;
            let mut filter = BTreeMap::new();
            filter.insert("salesman".to_owned(), json!("mm"));
            let client_mm = twb_notes::custom_fields::client_matches(r, alpha, &filter)?;
            let mut fields = BTreeMap::new();
            fields.insert(alpha, json!({"salesman":"MM","region":"north"}));
            let entries = vec![
                (Some(alpha), "alpha"),
                (None, "none"),
                (Some(999), "missing"),
            ];
            let filtered =
                twb_notes::custom_fields::filter_by_custom_fields(entries, &fields, &filter);
            Ok((
                defs,
                mandatory,
                by_key,
                region,
                project_defs,
                client_mm,
                filtered,
            ))
        })
        .await;
    assert_eq!(
        defs.iter()
            .map(|d| d.field_key.as_str())
            .collect::<Vec<_>>(),
        ["salesman", "region", "debtor_number"]
    );
    assert_eq!(mandatory.len(), 1);
    assert_eq!(mandatory[0].field_key, "debtor_number");
    assert_eq!(by_key.unwrap().label, "Salesman");
    assert!(region.is_some());
    assert_eq!(defs.len(), 3);
    assert_eq!(project_defs[0].field_key, "sprint");
    assert!(client_mm);
    assert_eq!(filtered, vec!["alpha"]);

    let defs = app
        .read(|r| twb_notes::custom_fields::for_entity(r, "client"))
        .await;
    let keys = twb_notes::custom_fields::definitions_by_key(&defs);
    assert_eq!(keys.len(), 3);

    // Values on an entity from a form and from a payload.
    let mut entity = Map::new();
    entity.insert("other".to_owned(), json!("kept"));
    let mut form = BTreeMap::new();
    form.insert("custom_field_region".to_owned(), "  south ".to_owned());
    let missing = twb_notes::custom_fields::apply_from_form(&mut entity, &defs, &form, true);
    assert_eq!(missing.as_deref(), Some("Debtor Number"));
    form.insert("custom_field_debtor_number".to_owned(), "D-9".to_owned());
    assert_eq!(
        twb_notes::custom_fields::apply_from_form(&mut entity, &defs, &form, true),
        None
    );
    assert_eq!(
        twb_notes::custom_fields::form_value(&form, "region"),
        "south"
    );
    assert_eq!(entity["region"], "south");
    assert_eq!(entity["debtor_number"], "D-9");
    assert_eq!(entity["other"], "kept");
    twb_notes::custom_fields::apply_from_dict(&mut entity, Some(&json!({"region": "west"})), true);
    assert_eq!(entity["region"], "west");
    assert_eq!(entity["debtor_number"], "D-9");
    twb_notes::custom_fields::apply_from_dict(&mut entity, Some(&json!({"only": "x"})), false);
    assert_eq!(entity.len(), 1);
    assert_eq!(entity["only"], "x");
    assert_eq!(twb_notes::custom_fields::serialize_for_api(&entity), entity);

    // The matching client ids helper.
    let mut filter = BTreeMap::new();
    filter.insert("salesman".to_owned(), json!("MM"));
    let ids = app
        .read(move |r| twb_notes::custom_fields::matching_clients(r, &filter))
        .await;
    assert_eq!(ids.len(), 1);
    let empty_filter = BTreeMap::new();
    let all = app
        .read(move |r| twb_notes::custom_fields::matching_clients(r, &empty_filter))
        .await;
    assert_eq!(all.len(), 2);
}

#[tokio::test]
async fn link_templates_validate_and_render() {
    let app = app().await;
    let admin = app.admin().await;
    let member = app.member().await;

    let created = admin
        .post(
            TEMPLATES,
            json!({"name": "  ERP System Link ", "url_template": "https://erp.example.test/customer/%value%", "field_key": "debtor_number", "description": "Open the customer", "order": 2}),
        )
        .await;
    assert_eq!(created.status, 201, "{}", created.json);
    let id = created.json["link_template"]["id"].as_i64().unwrap();
    assert_eq!(created.json["link_template"]["name"], "ERP System Link");
    assert_eq!(
        created.json["link_template"]["icon"],
        "fas fa-external-link-alt"
    );
    assert_eq!(created.json["link_template"]["is_active"], true);
    let second = admin
        .post(
            TEMPLATES,
            json!({"name": "Second", "url_template": "https://erp.example.test/{value}", "field_key": "debtor_number", "icon": "fas fa-link", "is_active": false, "order": 1}),
        )
        .await;
    let second_id = second.json["link_template"]["id"].as_i64().unwrap();

    let listed = admin.get(TEMPLATES).await;
    assert_eq!(listed.status, 200, "{}", listed.json);
    assert_eq!(listed.json["total"], 2);
    assert_eq!(listed.json["items"][0]["name"], "Second");
    let only_active = admin
        .get(&format!("{TEMPLATES}?active=true&field_key=debtor_number"))
        .await;
    assert_eq!(only_active.json["total"], 1);
    assert_eq!(only_active.json["items"][0]["id"], id);

    let changed = admin
        .patch(
            &format!("{TEMPLATES}/{id}"),
            json!({"name": "Renamed", "icon": "", "order": 0}),
        )
        .await;
    assert_eq!(changed.status, 200, "{}", changed.json);
    assert_eq!(changed.json["link_template"]["name"], "Renamed");
    assert_eq!(
        changed.json["link_template"]["icon"],
        "fas fa-external-link-alt"
    );

    for (body, field) in [
        (
            json!({"name": "", "url_template": "https://x/{value}", "field_key": "k"}),
            "name",
        ),
        (
            json!({"name": "N", "url_template": "", "field_key": "k"}),
            "url_template",
        ),
        (
            json!({"name": "N", "url_template": "https://x/no-placeholder", "field_key": "k"}),
            "url_template",
        ),
        (
            json!({"name": "N", "url_template": "https://x/{value}", "field_key": ""}),
            "field_key",
        ),
    ] {
        let refused = admin.post(TEMPLATES, body.clone()).await;
        assert_eq!(refused.status, 400, "{body}: {}", refused.json);
        assert!(
            refused.json["fields"][field].is_string(),
            "{body}: {}",
            refused.json
        );
    }
    assert_eq!(member.get(TEMPLATES).await.status, 403);
    assert_eq!(
        member
            .post(
                TEMPLATES,
                json!({"name": "N", "url_template": "https://x/{value}", "field_key": "k"})
            )
            .await
            .status,
        403
    );
    assert_eq!(admin.get(&format!("{TEMPLATES}/9999")).await.status, 404);
    assert_eq!(admin.delete(&format!("{TEMPLATES}/9999")).await.status, 404);

    // The public helpers used by client, project and time screens.
    let (active, rendered, absent) = app
        .read(move |r| {
            let active = twb_notes::link_templates::active(r, Some("debtor_number"))?;
            let template = twb_notes::link_templates::get(r, id)?;
            let rendered = twb_notes::link_templates::render_url(&template, Some("D-42"));
            let absent = twb_notes::link_templates::render_url(&template, Some(""));
            Ok((active, rendered, absent))
        })
        .await;
    assert_eq!(active.len(), 1);
    assert_eq!(active[0].name, "Renamed");
    assert_eq!(
        rendered.as_deref(),
        Some("https://erp.example.test/customer/D-42")
    );
    assert_eq!(absent, None);

    assert_eq!(
        admin
            .delete(&format!("{TEMPLATES}/{second_id}"))
            .await
            .status,
        200
    );
    assert_eq!(admin.delete(&format!("{TEMPLATES}/{id}")).await.status, 200);
    assert_eq!(admin.get(TEMPLATES).await.json["total"], 0);
}

#[tokio::test]
async fn the_person_setting_keeps_the_other_employers_note() {
    let app = app().await;
    let ann = app.member().await;
    let id = ann.user_id;
    let start: String = app
        .read(move |r| r.person_setting(id, "other_employers_note"))
        .await;
    assert_eq!(start, "");
    app.write(move |tx| tx.set_person_setting(id, "other_employers_note", "  part-time  "))
        .await;
    let saved: String = app
        .read(move |r| r.person_setting(id, "other_employers_note"))
        .await;
    assert_eq!(saved, "  part-time  ");
    let stored: String = app
        .read(move |r| {
            Ok(r.query_row(
                "SELECT other_employers_note FROM users WHERE id = ?1",
                [id],
                |x| x.get(0),
            )?)
        })
        .await;
    assert_eq!(stored, "  part-time  ");
}

#[tokio::test]
async fn comments_need_sign_in_and_api_key_scope() {
    let app = app().await;
    let ann = app.manager().await;
    let ids = seed(&app, ann.user_id).await;
    assert_eq!(
        app.anonymous()
            .get(&format!("{COMMENTS}?project_id={}", ids.project))
            .await
            .status,
        401
    );
    let reader = app.api_key(&ann, &["read:comments"]).await;
    assert_eq!(
        reader
            .get(&format!("{COMMENTS}?project_id={}", ids.project))
            .await
            .status,
        200
    );
    assert_eq!(
        reader
            .post(COMMENTS, json!({"content": "x", "project_id": ids.project}))
            .await
            .status,
        403
    );
    let writer = app.api_key(&ann, &["write:comments"]).await;
    let made = writer
        .post(
            COMMENTS,
            json!({"content": "By key", "project_id": ids.project}),
        )
        .await;
    assert_eq!(made.status, 201, "{}", made.json);
    assert_eq!(
        writer
            .get(&format!("{COMMENTS}?project_id={}", ids.project))
            .await
            .status,
        403
    );
    let other = app.api_key(&ann, &["read:projects"]).await;
    assert_eq!(
        other
            .get(&format!("{COMMENTS}?project_id={}", ids.project))
            .await
            .status,
        403
    );
    assert_eq!(
        ann.clone()
            .without_header("x-twb")
            .post(
                COMMENTS,
                json!({"content": "No header", "project_id": ids.project})
            )
            .await
            .status,
        403
    );
}

#[tokio::test]
async fn comment_events_go_only_to_people_who_may_see_the_project() {
    let app = app().await;
    let admin = app.admin().await;
    let seeded = seed(&app, admin.user_id).await;
    post_comment(
        &admin,
        json!({"content": "Hello", "project_id": seeded.project}),
    )
    .await;
    let project = seeded.project;
    let aud: String = app
        .read(move |r| {
            Ok(r.query_row(
                "SELECT audience FROM core_events WHERE name = 'comment.created' ORDER BY id DESC LIMIT 1",
                [],
                |x| x.get(0),
            )?)
        })
        .await;
    let audience: Value = serde_json::from_str(&aud).expect("an audience");
    assert_eq!(audience["project_id"], json!(project), "{audience}");
}

#[tokio::test]
async fn a_named_person_in_a_comment_gets_a_browser_push_message() {
    use std::sync::{Arc, Mutex};
    use twb_core::axum::Router;
    use twb_core::axum::body::Bytes;
    use twb_core::axum::extract::State;
    use twb_core::axum::http::{HeaderMap, StatusCode};
    use twb_core::axum::response::{IntoResponse, Response};
    use twb_core::axum::routing::post;

    async fn push(
        State(calls): State<Arc<Mutex<Vec<HeaderMap>>>>,
        headers: HeaderMap,
        _body: Bytes,
    ) -> Response {
        calls.lock().unwrap().push(headers);
        StatusCode::CREATED.into_response()
    }

    let app = app().await;
    let ann = app.member().await;
    // Bob may open the project: a mention only tells someone who may see it.
    let bob = app.manager().await;
    let seeded = seed(&app, ann.user_id).await;
    let calls = Arc::new(Mutex::new(Vec::new()));
    let router = Router::new()
        .route("/push/{id}", post(push))
        .with_state(calls.clone());
    app.stand_in(router).await;
    app.write(twb_core::push::ensure_keys).await;
    let bob_id = bob.user_id;
    app.write(move |tx| {
        tx.execute(
            "INSERT INTO push_subscriptions (user_id, endpoint, keys, platform, created_at, updated_at)
             VALUES (?1, 'https://push.example.test/push/bob',
                 '{\"p256dh\":\"BCVxsr7N_eNgVRqvHtD0zTZsEc6-VV-JvLexhqUzORcxaOzi6-AYWXvTBHm4bjyPjs7Vd8pZGH6SRpkNtoIAiw4\",\"auth\":\"BTBZMqHH6r4Tts7J_aSIgg\"}',
                 'web', ?2, ?2)",
            twb_core::rusqlite::params![bob_id, tx.now()],
        )?;
        Ok(())
    })
    .await;

    // Mentioning Bob sends one push with the VAPID header and TTL.
    let comment = post_comment(
        &ann,
        json!({"project_id": seeded.project, "content": format!("Hi @{} please check", bob.username)}),
    )
    .await;
    assert!(comment > 0);
    {
        let guard = calls.lock().unwrap();
        assert_eq!(guard.len(), 1);
        let headers = &guard[0];
        assert!(
            headers["ttl"]
                .to_str()
                .unwrap()
                .bytes()
                .all(|b| b.is_ascii_digit())
        );
        assert_eq!(headers["content-encoding"], "aes128gcm");
        assert!(
            headers["authorization"]
                .to_str()
                .unwrap()
                .starts_with("vapid ")
        );
    }
    // A comment without a name, and one naming the author, send nothing.
    post_comment(
        &ann,
        json!({"project_id": seeded.project, "content": "No name here"}),
    )
    .await;
    post_comment(
        &ann,
        json!({"project_id": seeded.project, "content": format!("Note to @{} only", ann.username)}),
    )
    .await;
    assert_eq!(calls.lock().unwrap().len(), 1);
}
