use twb_core::axum::http::Method;
use twb_core::axum::routing::post;
use twb_core::serde_json::json;
use twb_core::testing::{Client, TestApp};

const CHAT: &str = "/api/chat";

async fn app() -> TestApp {
    TestApp::new(vec![
        twb_chat::area(),
        twb_settings::area(),
        twb_time::area(),
        twb_tasks::area(),
        twb_projects::area(),
        // The `ai` area brings the shared AI helper that chat calls through the registry.
        twb_ai::area(),
    ])
    .await
}

async fn make_channel(who: &Client, name: &str) -> i64 {
    let reply = who
        .post(
            &format!("{CHAT}/channels"),
            json!({"name": name, "description": "A room"}),
        )
        .await;
    assert_eq!(reply.status, 201, "{}", reply.json);
    reply.json["channel"]["id"].as_i64().unwrap()
}

async fn add_to_channel(app: &TestApp, channel_id: i64, user_id: i64) {
    app.write(move |tx| {
        tx.execute(
            "INSERT OR IGNORE INTO chat_channel_members (channel_id, user_id, is_admin, notifications_enabled, notification_level, is_starred, joined_at)
             VALUES (?1, ?2, 0, 1, 'all', 0, ?3)",
            twb_core::rusqlite::params![channel_id, user_id, tx.now()],
        )?;
        Ok(())
    })
    .await;
}

async fn project(app: &TestApp, owner: i64, name: &str) -> i64 {
    let name = name.to_owned();
    app.write(move |tx| {
        let now = tx.now();
        tx.execute(
            "INSERT INTO clients (name, created_at, updated_at) VALUES ('Example Client', ?1, ?1)",
            [now],
        )?;
        let client = tx.last_insert_rowid();
        tx.execute(
            "INSERT INTO projects (name, client_id, status, created_by, created_at, updated_at)
             VALUES (?1, ?2, 'active', ?3, ?4, ?4)",
            twb_core::rusqlite::params![name, client, owner, now],
        )?;
        Ok(tx.last_insert_rowid())
    })
    .await
}

fn multipart(field: &str, filename: &str, mime: &str, bytes: &[u8]) -> (String, Vec<u8>) {
    let boundary = "----twbchattest";
    let mut body = Vec::new();
    body.extend_from_slice(
        format!(
            "--{boundary}\r\nContent-Disposition: form-data; name=\"{field}\"; filename=\"{filename}\"\r\nContent-Type: {mime}\r\n\r\n"
        )
        .as_bytes(),
    );
    body.extend_from_slice(bytes);
    body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
    (format!("multipart/form-data; boundary={boundary}"), body)
}

const PNG: &[u8] = b"\x89PNG\r\n\x1a\nchat picture";

#[tokio::test]
async fn channels_messages_and_access_follow_the_old_rules() {
    let app = app().await;
    let ann = app.member().await;
    let bob = app.member().await;
    let admin = app.admin().await;

    let channel = make_channel(&ann, "General").await;
    // A public channel still needs membership (or an admin) to be seen.
    let hidden = bob.get(&format!("{CHAT}/channels/{channel}")).await;
    assert_eq!(hidden.status, 403, "{}", hidden.json);
    assert_eq!(hidden.json["code"], "forbidden");
    let admin_view = admin.get(&format!("{CHAT}/channels/{channel}")).await;
    assert_eq!(admin_view.status, 200, "{}", admin_view.json);

    let browse = bob.get(&format!("{CHAT}/channels/browse")).await;
    assert_eq!(browse.status, 200, "{}", browse.json);
    assert_eq!(browse.json["channels"][0]["is_member"], false);
    assert_eq!(browse.json["channels"][0]["is_member"], false);

    let joined = bob
        .post(&format!("{CHAT}/channels/{channel}/join"), json!({}))
        .await;
    assert_eq!(joined.status, 200, "{}", joined.json);
    let again = bob
        .post(&format!("{CHAT}/channels/{channel}/join"), json!({}))
        .await;
    assert_eq!(again.status, 200, "{}", again.json);

    let posted = ann
        .post(
            &format!("{CHAT}/channels/{channel}/messages"),
            json!({"message": "Hello team"}),
        )
        .await;
    assert_eq!(posted.status, 201, "{}", posted.json);
    assert_eq!(posted.json["success"], true);
    let message_id = posted.json["message"]["id"].as_i64().unwrap();
    assert_eq!(posted.json["message"]["display_name"], ann.username);
    assert!(
        posted.json["message"]["message_html"]
            .as_str()
            .unwrap()
            .contains("Hello team")
    );

    // Bob sees one unread and one mention-free row in his sidebar.
    let sidebar = bob.get(&format!("{CHAT}/channels")).await;
    assert_eq!(sidebar.status, 200, "{}", sidebar.json);
    let row = &sidebar.json["channels"][0];
    assert_eq!(row["unread_count"], 1);
    assert_eq!(row["mention_count"], 0);
    assert_eq!(row["last_message"]["message"], "Hello team");
    assert_eq!(row["is_starred"], false);

    // Opening the messages marks them read.
    let listed = bob
        .get(&format!("{CHAT}/channels/{channel}/messages"))
        .await;
    assert_eq!(listed.status, 200, "{}", listed.json);
    assert_eq!(listed.json["messages"].as_array().unwrap().len(), 1);
    let sidebar = bob.get(&format!("{CHAT}/channels")).await;
    assert_eq!(sidebar.json["channels"][0]["unread_count"], 0);
    let unread = bob.get(&format!("{CHAT}/unread")).await;
    assert_eq!(unread.json["total"], 0);

    // Star and notification level.
    let starred = bob
        .post(
            &format!("{CHAT}/channels/{channel}/star"),
            json!({"starred": true}),
        )
        .await;
    assert_eq!(starred.json["membership"]["is_starred"], true);
    let muted = bob
        .post(
            &format!("{CHAT}/channels/{channel}/notifications"),
            json!({"level": "mentions"}),
        )
        .await;
    assert_eq!(muted.json["membership"]["notification_level"], "mentions");
    let bad_level = bob
        .post(
            &format!("{CHAT}/channels/{channel}/notifications"),
            json!({"level": "loud"}),
        )
        .await;
    assert_eq!(bad_level.status, 400, "{}", bad_level.json);
    assert_eq!(bad_level.json["code"], "validation_error");

    // Edit, react, pin and delete.
    let edited = ann
        .patch(
            &format!("{CHAT}/messages/{message_id}"),
            json!({"message": "Hello edited"}),
        )
        .await;
    assert_eq!(edited.status, 200, "{}", edited.json);
    assert_eq!(edited.json["message"]["message"], "Hello edited");
    assert_eq!(edited.json["message"]["is_edited"], true);
    let by_other = bob
        .patch(
            &format!("{CHAT}/messages/{message_id}"),
            json!({"message": "not mine"}),
        )
        .await;
    assert_eq!(by_other.status, 403, "{}", by_other.json);

    let reacted = bob
        .post(
            &format!("{CHAT}/messages/{message_id}/react"),
            json!({"emoji": "👍"}),
        )
        .await;
    assert_eq!(reacted.status, 200, "{}", reacted.json);
    assert_eq!(reacted.json["reactions"]["👍"]["count"], 1);
    assert_eq!(reacted.json["reactions"]["👍"]["me"], true);

    // Pinning needs a channel admin.
    let pin_denied = bob
        .post(
            &format!("{CHAT}/messages/{message_id}/pin"),
            json!({"pinned": true}),
        )
        .await;
    assert_eq!(pin_denied.status, 403, "{}", pin_denied.json);
    let pinned = ann
        .post(
            &format!("{CHAT}/messages/{message_id}/pin"),
            json!({"pinned": true}),
        )
        .await;
    assert_eq!(pinned.status, 200, "{}", pinned.json);
    let detail = ann.get(&format!("{CHAT}/channels/{channel}")).await;
    assert_eq!(detail.json["pinned"].as_array().unwrap().len(), 1);
    assert_eq!(detail.json["members"].as_array().unwrap().len(), 2);

    // Only the only admin cannot leave.
    let only_admin = ann
        .post(&format!("{CHAT}/channels/{channel}/leave"), json!({}))
        .await;
    assert_eq!(only_admin.status, 409, "{}", only_admin.json);
    let updated = ann
        .patch(
            &format!("{CHAT}/channels/{channel}"),
            json!({"name": "General 2", "description": "New desc", "topic": "New topic"}),
        )
        .await;
    assert_eq!(updated.status, 200, "{}", updated.json);
    assert_eq!(updated.json["channel"]["name"], "General 2");
    assert_eq!(updated.json["channel"]["description"], "New desc");
    assert_eq!(updated.json["channel"]["topic"], "New topic");

    let left = bob
        .post(&format!("{CHAT}/channels/{channel}/leave"), json!({}))
        .await;
    assert_eq!(left.status, 200, "{}", left.json);
    let added = ann
        .post(
            &format!("{CHAT}/channels/{channel}/members"),
            json!({"user_ids": [bob.user_id]}),
        )
        .await;
    assert_eq!(added.status, 200, "{}", added.json);
    assert_eq!(added.json["members"].as_array().unwrap().len(), 2);
    let removed = ann
        .delete(&format!(
            "{CHAT}/channels/{channel}/members/{}",
            bob.user_id
        ))
        .await;
    assert_eq!(removed.status, 200, "{}", removed.json);

    let deleted = ann.delete(&format!("{CHAT}/messages/{message_id}")).await;
    assert_eq!(deleted.status, 200, "{}", deleted.json);
    let gone = ann
        .patch(
            &format!("{CHAT}/messages/{message_id}"),
            json!({"message": "too late"}),
        )
        .await;
    assert_eq!(gone.status, 410, "{}", gone.json);
    assert_eq!(gone.json["code"], "gone");

    // A member who left cannot post or view any more; an admin of a private channel can.
    let after_leave = bob
        .get(&format!("{CHAT}/channels/{channel}/messages"))
        .await;
    assert_eq!(after_leave.status, 403, "{}", after_leave.json);
    let private = ann
        .post(
            &format!("{CHAT}/channels"),
            json!({"name": "Secret", "is_private": true}),
        )
        .await;
    assert_eq!(private.status, 201, "{}", private.json);
    assert_eq!(private.json["channel"]["channel_type"], "private");
    let private_id = private.json["channel"]["id"].as_i64().unwrap();
    let bob_private = bob.get(&format!("{CHAT}/channels/{private_id}")).await;
    assert_eq!(bob_private.status, 403, "{}", bob_private.json);
    let admin_private = admin.get(&format!("{CHAT}/channels/{private_id}")).await;
    assert_eq!(admin_private.status, 200, "{}", admin_private.json);
}

#[tokio::test]
async fn direct_messages_are_found_once_and_hidden_from_admins() {
    let app = app().await;
    let ann = app.member().await;
    let bob = app.member().await;
    let admin = app.admin().await;

    let first = ann
        .post(&format!("{CHAT}/direct-message/{}", bob.user_id), json!({}))
        .await;
    assert_eq!(first.status, 200, "{}", first.json);
    let dm = first.json["channel_id"].as_i64().unwrap();
    let second = bob
        .post(&format!("{CHAT}/direct-message/{}", ann.user_id), json!({}))
        .await;
    assert_eq!(second.json["channel_id"], dm);
    assert_eq!(first.json["channel"]["channel_type"], "direct");
    let detail = ann.get(&format!("{CHAT}/channels/{dm}")).await;
    assert_eq!(detail.json["channel"]["peer"]["id"], bob.user_id);

    let admin_dm = admin.get(&format!("{CHAT}/channels/{dm}")).await;
    assert_eq!(admin_dm.status, 403, "{}", admin_dm.json);
    let self_dm = ann
        .post(&format!("{CHAT}/direct-message/{}", ann.user_id), json!({}))
        .await;
    assert_eq!(self_dm.status, 400, "{}", self_dm.json);
    let missing = ann
        .post(&format!("{CHAT}/direct-message/999999"), json!({}))
        .await;
    assert_eq!(missing.status, 404, "{}", missing.json);

    let group = ann
        .post(
            &format!("{CHAT}/group-dm"),
            json!({"user_ids": [bob.user_id, ann.user_id]}),
        )
        .await;
    assert_eq!(group.status, 400, "{}", group.json);
    let group = ann
        .post(
            &format!("{CHAT}/group-dm"),
            json!({"user_ids": [bob.user_id, admin.user_id], "name": "Launch"}),
        )
        .await;
    assert_eq!(group.status, 201, "{}", group.json);
    assert_eq!(group.json["channel"]["channel_type"], "group_dm");
    assert_eq!(group.json["channel"]["name"], "Launch");
    let group_id = group.json["channel_id"].as_i64().unwrap();
    let leave = bob
        .post(&format!("{CHAT}/channels/{group_id}/leave"), json!({}))
        .await;
    assert_eq!(leave.status, 403, "{}", leave.json);

    // The people list for a channel has the other members only, and can be searched.
    let users = ann
        .get(&format!("{CHAT}/users?channel_id={dm}&q={}", bob.username))
        .await;
    assert_eq!(users.status, 200, "{}", users.json);
    assert_eq!(users.json["users"].as_array().unwrap().len(), 1);
    assert_eq!(users.json["users"][0]["id"], bob.user_id);
    let all = ann.get(&format!("{CHAT}/users?q={}", bob.username)).await;
    assert_eq!(all.json["users"][0]["username"], bob.username);
}

#[tokio::test]
async fn messages_validate_input_and_show_deleted_text_hidden() {
    let app = app().await;
    let ann = app.member().await;
    let bob = app.member().await;
    let channel = make_channel(&ann, "Attach").await;
    add_to_channel(&app, channel, bob.user_id).await;

    let empty = ann
        .post(
            &format!("{CHAT}/channels/{channel}/messages"),
            json!({"message": "  "}),
        )
        .await;
    assert_eq!(empty.status, 400, "{}", empty.json);
    assert_eq!(empty.json["code"], "validation_error");

    let bad_size = ann
        .post(
            &format!("{CHAT}/channels/{channel}/messages"),
            json!({"message": "Hi", "attachment_size": "not_a_number"}),
        )
        .await;
    assert_eq!(bad_size.status, 400, "{}", bad_size.json);
    assert_eq!(bad_size.json["code"], "validation_error");
    assert!(bad_size.json["fields"]["attachment_size"].is_string());

    let bad_path = ann
        .post(
            &format!("{CHAT}/channels/{channel}/messages"),
            json!({"message": "file", "attachment_url": "../../../etc/passwd"}),
        )
        .await;
    assert_eq!(bad_path.status, 400, "{}", bad_path.json);
    assert_eq!(bad_path.json["code"], "validation_error");

    let with_file = ann
        .post(
            &format!("{CHAT}/channels/{channel}/messages"),
            json!({
                "message": "See file",
                "attachment_url": "uploads/chat_attachments/stored.pdf",
                "attachment_filename": "Report.pdf",
                "attachment_size": 42
            }),
        )
        .await;
    assert_eq!(with_file.status, 201, "{}", with_file.json);
    let message = &with_file.json["message"];
    assert_eq!(message["attachment_filename"], "Report.pdf");
    assert!(
        message["attachment_url"]
            .as_str()
            .unwrap()
            .contains("/chat/channels/")
    );
    assert_eq!(message["attachments"][0]["filename"], "Report.pdf");
    let id = message["id"].as_i64().unwrap();

    let deleted = ann.delete(&format!("{CHAT}/messages/{id}")).await;
    assert_eq!(deleted.status, 200, "{}", deleted.json);
    let listed = ann
        .get(&format!("{CHAT}/channels/{channel}/messages"))
        .await;
    assert_eq!(
        listed.json["messages"].as_array().unwrap().len(),
        0,
        "deleted messages leave the list"
    );

    // A non-member cannot see the channel at all.
    let outsider = app.member().await;
    let denied = outsider
        .get(&format!("{CHAT}/channels/{channel}/messages"))
        .await;
    assert_eq!(denied.status, 403, "{}", denied.json);
}

#[tokio::test]
async fn mentions_count_and_respect_notification_levels() {
    let app = app().await;
    let ann = app.member().await;
    let bob = app.member().await;
    let carol = app.member().await;
    let channel = make_channel(&ann, "Mentions").await;
    add_to_channel(&app, channel, bob.user_id).await;
    add_to_channel(&app, channel, carol.user_id).await;

    let reply = ann
        .post(
            &format!("{CHAT}/channels/{channel}/messages"),
            json!({"message": format!("Hi @{} and @channel", bob.username)}),
        )
        .await;
    assert_eq!(reply.status, 201, "{}", reply.json);
    let mut mentioned: Vec<i64> = reply.json["message"]["mentions"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_i64().unwrap())
        .collect();
    mentioned.sort_unstable();
    let mut want = vec![bob.user_id, carol.user_id];
    want.sort_unstable();
    assert_eq!(
        mentioned, want,
        "@channel includes every member but the sender"
    );

    let sidebar = bob.get(&format!("{CHAT}/channels")).await;
    assert_eq!(sidebar.json["channels"][0]["mention_count"], 1);

    let events = app.events().await;
    let mentions: Vec<_> = events
        .iter()
        .filter(|(name, _)| name == "chat.mention")
        .collect();
    assert_eq!(mentions.len(), 2);
    assert!(
        mentions
            .iter()
            .all(|(_, p)| p["title"] == "You were mentioned")
    );

    // Muted member gets no mention event.
    app.write(move |tx| {
        tx.execute(
            "UPDATE chat_channel_members SET muted_until = ?1 WHERE channel_id = ?2 AND user_id = ?3",
            twb_core::rusqlite::params![tx.now().add_seconds(3600), channel, carol.user_id],
        )?;
        Ok(())
    })
    .await;
    let before = app.events().await.len();
    let reply = ann
        .post(
            &format!("{CHAT}/channels/{channel}/messages"),
            json!({"message": format!("Only @{} now", carol.username)}),
        )
        .await;
    assert_eq!(reply.status, 201, "{}", reply.json);
    let events = app.events().await;
    let new_mentions: Vec<_> = events[before..]
        .iter()
        .filter(|(name, _)| name == "chat.mention")
        .collect();
    assert!(new_mentions.is_empty(), "a muted member is not told");
}

#[tokio::test]
async fn slash_commands_change_topic_mute_invite_and_timer() {
    let app = app().await;
    let admin = app.admin().await;
    let bob = app.member().await;
    let project = project(&app, admin.user_id, "Harbour Lease").await;
    let channel_reply = admin
        .post(
            &format!("{CHAT}/channels"),
            json!({"name": "Project", "project_id": project}),
        )
        .await;
    assert_eq!(channel_reply.status, 201, "{}", channel_reply.json);
    let channel = channel_reply.json["channel"]["id"].as_i64().unwrap();

    let topic = admin
        .post(
            &format!("{CHAT}/channels/{channel}/messages"),
            json!({"message": "/topic Ships and sails"}),
        )
        .await;
    assert_eq!(topic.status, 200, "{}", topic.json);
    assert_eq!(topic.json["ephemeral"], true);
    let detail = admin.get(&format!("{CHAT}/channels/{channel}")).await;
    assert_eq!(detail.json["channel"]["topic"], "Ships and sails");

    let invite = admin
        .post(
            &format!("{CHAT}/channels/{channel}/messages"),
            json!({"message": format!("/invite @{}", bob.username)}),
        )
        .await;
    assert_eq!(invite.status, 200, "{}", invite.json);
    let members = admin
        .get(&format!("{CHAT}/channels/{channel}/members"))
        .await;
    assert_eq!(members.json["members"].as_array().unwrap().len(), 2);

    let mute = bob
        .post(
            &format!("{CHAT}/channels/{channel}/messages"),
            json!({"message": "/mute 12"}),
        )
        .await;
    assert_eq!(mute.status, 200, "{}", mute.json);
    let muted: Option<String> = app
        .read(move |r| {
            Ok(r.query_row(
                "SELECT muted_until FROM chat_channel_members WHERE channel_id = ?1 AND user_id = ?2",
                twb_core::rusqlite::params![channel, bob.user_id],
                |x| x.get(0),
            )?)
        })
        .await;
    assert_eq!(muted.as_deref(), Some("2026-03-04T22:00:00Z"));

    let start = admin
        .post(
            &format!("{CHAT}/channels/{channel}/messages"),
            json!({"message": "/tt start Harbour"}),
        )
        .await;
    assert_eq!(start.status, 200, "{}", start.json);
    assert!(
        start.json["message"]["text"]
            .as_str()
            .unwrap()
            .contains("Timer started")
    );
    let status = admin
        .post(
            &format!("{CHAT}/channels/{channel}/messages"),
            json!({"message": "/tt status"}),
        )
        .await;
    assert!(
        status.json["message"]["text"]
            .as_str()
            .unwrap()
            .contains("Active timer on *Harbour Lease*")
    );
    let stop = admin
        .post(
            &format!("{CHAT}/channels/{channel}/messages"),
            json!({"message": "/tt stop"}),
        )
        .await;
    assert!(
        stop.json["message"]["text"]
            .as_str()
            .unwrap()
            .contains("Timer stopped")
    );

    let task = admin
        .post(
            &format!("{CHAT}/channels/{channel}/messages"),
            json!({"message": "/task new Prepare the survey"}),
        )
        .await;
    assert_eq!(task.status, 200, "{}", task.json);
    let created: Option<String> = app
        .read(move |r| {
            Ok(
                r.query_row("SELECT name FROM tasks ORDER BY id DESC LIMIT 1", [], |x| {
                    x.get(0)
                })?,
            )
        })
        .await;
    assert_eq!(created.as_deref(), Some("Prepare the survey"));

    // An unknown slash command stays a normal message.
    let plain = admin
        .post(
            &format!("{CHAT}/channels/{channel}/messages"),
            json!({"message": "/nope hello"}),
        )
        .await;
    assert_eq!(plain.status, 201, "{}", plain.json);
    assert_eq!(plain.json["message"]["message"], "/nope hello");
}

#[tokio::test]
async fn attachments_upload_download_and_legacy_route() {
    let app = app().await;
    let ann = app.member().await;
    let bob = app.member().await;
    let outsider = app.member().await;
    let channel = make_channel(&ann, "Files").await;
    add_to_channel(&app, channel, bob.user_id).await;

    let (kind, body) = multipart("files", "Photo.PNG", "image/png", PNG);
    let uploaded = ann
        .send(
            Method::POST,
            &format!("{CHAT}/channels/{channel}/attachments"),
            &kind,
            body.clone(),
        )
        .await;
    assert_eq!(uploaded.status, 200, "{}", uploaded.json);
    let att = &uploaded.json["attachments"][0];
    assert_eq!(att["filename"], "Photo.PNG");
    assert_eq!(att["size"], PNG.len() as i64);
    assert_eq!(att["mime_type"], "image/png");
    let stored = att["storage_path"].as_str().unwrap().to_owned();

    let legacy_upload = ann
        .send(
            Method::POST,
            &format!("/chat/channels/{channel}/upload-attachment"),
            &kind,
            body,
        )
        .await;
    assert_eq!(legacy_upload.status, 200, "{}", legacy_upload.json);
    assert_eq!(legacy_upload.json["attachment"]["filename"], "Photo.PNG");

    let (bad_kind, bad_body) = multipart("files", "run.exe", "application/octet-stream", b"MZ");
    let bad = ann
        .send(
            Method::POST,
            &format!("{CHAT}/channels/{channel}/attachments"),
            &bad_kind,
            bad_body,
        )
        .await;
    assert_eq!(bad.status, 400, "{}", bad.json);

    let posted = ann
        .post(
            &format!("{CHAT}/channels/{channel}/messages"),
            json!({
                "message": "Photo",
                "attachments": [{
                    "storage_path": stored,
                    "filename": "Photo.PNG",
                    "size": PNG.len() as i64,
                    "mime_type": "image/png"
                }]
            }),
        )
        .await;
    assert_eq!(posted.status, 201, "{}", posted.json);
    let message = &posted.json["message"];
    assert_eq!(message["message_type"], "file");
    let attachment = &message["attachments"][0];
    let id = attachment["id"].as_i64().unwrap();
    let url = attachment["url"].as_str().unwrap();
    assert!(url.ends_with(&format!("/attachments/{id}")));
    assert!(
        attachment["preview_url"]
            .as_str()
            .unwrap()
            .ends_with("/preview")
    );

    let got = bob.get(url).await;
    assert_eq!(got.status, 200);
    assert_eq!(got.body, PNG);
    assert!(
        got.headers
            .get("content-type")
            .unwrap()
            .to_str()
            .unwrap()
            .starts_with("image/png")
    );
    let preview = bob.get(&format!("{url}/preview")).await;
    assert_eq!(preview.status, 200);
    assert_eq!(preview.body, PNG);
    let denied = outsider.get(url).await;
    assert_eq!(denied.status, 403, "{}", denied.json);

    let message_id = message["id"].as_i64().unwrap();
    let legacy = bob
        .get(&format!(
            "/chat/channels/{channel}/messages/{message_id}/attachments/download"
        ))
        .await;
    assert_eq!(legacy.status, 200);
    assert_eq!(legacy.body, PNG);

    // A second member's upload needs posting membership; an outsider gets 403.
    let (kind, body) = multipart("files", "note.txt", "text/plain", b"hello");
    let denied_upload = outsider
        .send(
            Method::POST,
            &format!("{CHAT}/channels/{channel}/attachments"),
            &kind,
            body,
        )
        .await;
    assert_eq!(denied_upload.status, 403, "{}", denied_upload.json);
}

#[tokio::test]
async fn threads_reactions_and_message_pages() {
    let app = app().await;
    let ann = app.member().await;
    let bob = app.member().await;
    let channel = make_channel(&ann, "Threads").await;
    add_to_channel(&app, channel, bob.user_id).await;

    let root = ann
        .post(
            &format!("{CHAT}/channels/{channel}/messages"),
            json!({"message": "Root"}),
        )
        .await;
    let root_id = root.json["message"]["id"].as_i64().unwrap();
    let reply = bob
        .post(
            &format!("{CHAT}/channels/{channel}/messages"),
            json!({"message": "A reply", "thread_root_id": root_id}),
        )
        .await;
    assert_eq!(reply.status, 201, "{}", reply.json);
    let reply_id = reply.json["message"]["id"].as_i64().unwrap();
    assert_eq!(reply.json["message"]["thread_root_id"], root_id);

    let third = ann
        .post(
            &format!("{CHAT}/channels/{channel}/messages"),
            json!({"message": "Third"}),
        )
        .await;
    let third_id = third.json["message"]["id"].as_i64().unwrap();

    let thread = bob.get(&format!("{CHAT}/messages/{reply_id}/thread")).await;
    assert_eq!(thread.status, 200, "{}", thread.json);
    assert_eq!(thread.json["thread_root_id"], root_id);
    let messages = thread.json["messages"].as_array().unwrap();
    assert_eq!(messages.len(), 2);
    assert_eq!(messages[0]["reply_count"], 1);

    // The thread reply is not in the main channel list (it has a thread root).
    let main = bob
        .get(&format!("{CHAT}/channels/{channel}/messages"))
        .await;
    let ids: Vec<i64> = main.json["messages"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["id"].as_i64().unwrap())
        .collect();
    // The API lists the thread reply as the old one did; the screen hides replies with a root.
    assert_eq!(ids, vec![root_id, reply_id, third_id]);

    // after_id and around_id pages.
    let after = bob
        .get(&format!(
            "{CHAT}/channels/{channel}/messages?after_id={root_id}"
        ))
        .await;
    assert_eq!(after.json["messages"].as_array().unwrap().len(), 2);
    let around = bob
        .get(&format!(
            "{CHAT}/channels/{channel}/messages?around_id={root_id}&limit=4"
        ))
        .await;
    assert!(!around.json["messages"].as_array().unwrap().is_empty());
    let before = bob
        .get(&format!(
            "{CHAT}/channels/{channel}/messages?before_id={third_id}"
        ))
        .await;
    let before_ids: Vec<i64> = before.json["messages"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["id"].as_i64().unwrap())
        .collect();
    assert!(before_ids.contains(&root_id));
    assert!(!before_ids.contains(&third_id));

    // A reaction from the old JSON column still shows when there is no reaction row.
    let bob_id = bob.user_id;
    let legacy_id = app
        .write(move |tx| {
            tx.execute(
                "INSERT INTO chat_messages (channel_id, user_id, message, message_type, reactions, is_edited, is_deleted, is_pinned, reply_count, created_at, updated_at)
                 VALUES (?1, ?2, 'Legacy', 'text', ?3, 0, 0, 0, 0, ?4, ?4)",
                twb_core::rusqlite::params![channel, bob_id, format!("{{\"🔥\":[{bob_id}]}}"), tx.now()],
            )?;
            Ok(tx.last_insert_rowid())
        })
        .await;
    let listed = bob
        .get(&format!("{CHAT}/channels/{channel}/messages"))
        .await;
    let legacy = listed.json["messages"]
        .as_array()
        .unwrap()
        .iter()
        .find(|m| m["id"] == legacy_id)
        .unwrap();
    assert_eq!(legacy["reactions"]["🔥"]["count"], 1);

    // Toggle a reaction on and off.
    let on = ann
        .post(
            &format!("{CHAT}/messages/{root_id}/react"),
            json!({"emoji": "🔥"}),
        )
        .await;
    assert_eq!(on.json["reactions"]["🔥"]["count"], 1);
    let off = ann
        .post(
            &format!("{CHAT}/messages/{root_id}/react"),
            json!({"emoji": "🔥"}),
        )
        .await;
    assert!(off.json["reactions"].as_object().unwrap().is_empty());
    let no_emoji = ann
        .post(&format!("{CHAT}/messages/{root_id}/react"), json!({}))
        .await;
    assert_eq!(no_emoji.status, 400, "{}", no_emoji.json);

    // A member who is not a channel admin cannot remove the only admin.
    let remove = ann
        .delete(&format!(
            "{CHAT}/channels/{channel}/members/{}",
            ann.user_id
        ))
        .await;
    assert_eq!(remove.status, 409, "{}", remove.json);
    let removed = ann
        .delete(&format!(
            "{CHAT}/channels/{channel}/members/{}",
            bob.user_id
        ))
        .await;
    assert_eq!(removed.status, 200, "{}", removed.json);
    let after_remove = bob.get(&format!("{CHAT}/channels/{channel}")).await;
    assert_eq!(after_remove.status, 403, "{}", after_remove.json);
}

#[tokio::test]
async fn api_v1_uses_key_scopes_and_marks_read() {
    let app = app().await;
    let ann = app.member().await;
    let bob = app.member().await;
    let channel = make_channel(&ann, "V1").await;
    add_to_channel(&app, channel, bob.user_id).await;

    let read_key = app.api_key(&ann, &["read:projects"]).await;
    let write_key = app.api_key(&ann, &["write:projects"]).await;
    let channels = read_key.get("/api/v1/team-chat/channels").await;
    assert_eq!(channels.status, 200, "{}", channels.json);
    assert_eq!(channels.json["channels"].as_array().unwrap().len(), 1);

    let denied = read_key
        .post("/api/v1/team-chat/channels", json!({"name": "No scope"}))
        .await;
    assert_eq!(denied.status, 403, "{}", denied.json);
    let created = write_key
        .post("/api/v1/team-chat/channels", json!({"name": "Key room"}))
        .await;
    assert_eq!(created.status, 201, "{}", created.json);
    let created_id = created.json["channel"]["id"].as_i64().unwrap();

    let posted = write_key
        .post(
            &format!("/api/v1/team-chat/channels/{channel}/messages"),
            json!({"message": "From the key"}),
        )
        .await;
    assert_eq!(posted.status, 201, "{}", posted.json);
    let message_id = posted.json["message"]["id"].as_i64().unwrap();
    let empty = write_key
        .post(
            &format!("/api/v1/team-chat/channels/{channel}/messages"),
            json!({"message": ""}),
        )
        .await;
    assert_eq!(empty.status, 400, "{}", empty.json);
    assert!(empty.json["fields"]["message"].is_string());

    let listed = read_key
        .get(&format!("/api/v1/team-chat/channels/{channel}/messages"))
        .await;
    assert_eq!(listed.status, 200, "{}", listed.json);
    assert_eq!(listed.json["messages"].as_array().unwrap().len(), 1);

    // The v1 list marks the messages read and keeps the legacy receipts.
    let last_read: Option<i64> = app
        .read(move |r| {
            Ok(r.query_row(
                "SELECT last_read_message_id FROM chat_channel_members WHERE channel_id = ?1 AND user_id = ?2",
                twb_core::rusqlite::params![channel, ann.user_id],
                |x| x.get(0),
            )?)
        })
        .await;
    assert_eq!(last_read, Some(message_id));
    let receipts: i64 = app
        .read(move |r| {
            Ok(r.query_row(
                "SELECT count(*) FROM chat_read_receipts WHERE message_id = ?1 AND user_id = ?2",
                twb_core::rusqlite::params![message_id, ann.user_id],
                |x| x.get(0),
            )?)
        })
        .await;
    assert_eq!(receipts, 1);

    let edited = write_key
        .patch(
            &format!("/api/v1/team-chat/messages/{message_id}"),
            json!({"message": "Edited by key"}),
        )
        .await;
    assert_eq!(edited.status, 200, "{}", edited.json);
    assert_eq!(edited.json["message"]["message"], "Edited by key");
    let reacted = write_key
        .post(
            &format!("/api/v1/team-chat/messages/{message_id}/react"),
            json!({"emoji": "✅"}),
        )
        .await;
    assert_eq!(reacted.json["reactions"]["✅"]["count"], 1);
    let mark = write_key
        .post(
            &format!("/api/v1/team-chat/channels/{channel}/read"),
            json!({"message_id": message_id}),
        )
        .await;
    assert_eq!(mark.status, 200, "{}", mark.json);
    let members = read_key
        .get(&format!("/api/v1/team-chat/channels/{channel}/members"))
        .await;
    assert_eq!(members.json["members"].as_array().unwrap().len(), 2);
    let removed = write_key
        .delete(&format!("/api/v1/team-chat/messages/{message_id}"))
        .await;
    assert_eq!(removed.status, 200, "{}", removed.json);

    // The module switch closes the chat doors, also for keys.
    app.write(|tx| tx.set_setting("disabled_module_ids", r#"["team_chat"]"#))
        .await;
    let closed = read_key
        .get(&format!("/api/v1/team-chat/channels/{created_id}/messages"))
        .await;
    assert_eq!(closed.status, 403, "{}", closed.json);
    assert_eq!(closed.json["code"], "module_disabled");
}

#[tokio::test]
async fn typing_and_heartbeat_announce_to_channel_members() {
    let app = app().await;
    let ann = app.member().await;
    let bob = app.member().await;
    let channel = make_channel(&ann, "Typing").await;
    add_to_channel(&app, channel, bob.user_id).await;

    let typed = ann
        .post(
            &format!("{CHAT}/channels/{channel}/typing"),
            json!({"thread_root_id": 5}),
        )
        .await;
    assert_eq!(typed.status, 200, "{}", typed.json);
    // A second keystroke in the same second is not announced again.
    let typed_again = ann
        .post(&format!("{CHAT}/channels/{channel}/typing"), json!({}))
        .await;
    assert_eq!(typed_again.status, 200);
    let events = app.events().await;
    let typing: Vec<_> = events
        .iter()
        .filter(|(name, _)| name == "chat.typing")
        .collect();
    assert_eq!(typing.len(), 1, "one event in the same second");
    assert_eq!(typing[0].1["user_id"], ann.user_id);
    assert_eq!(typing[0].1["thread_root_id"], 5);

    let list = bob.get(&format!("{CHAT}/channels/{channel}/typing")).await;
    assert_eq!(list.status, 200, "{}", list.json);
    assert_eq!(list.json["typing"].as_array().unwrap().len(), 1);
    assert_eq!(list.json["typing"][0]["user_id"], ann.user_id);
    let own = ann.get(&format!("{CHAT}/channels/{channel}/typing")).await;
    assert!(own.json["typing"].as_array().unwrap().is_empty());

    // The heartbeat touches last_seen_at and tells the peer once.
    let beat = ann.post(&format!("{CHAT}/heartbeat"), json!({})).await;
    assert_eq!(beat.status, 200, "{}", beat.json);
    let seen: Option<String> = app
        .read(move |r| {
            Ok(r.query_row(
                "SELECT last_seen_at FROM users WHERE id = ?1",
                [ann.user_id],
                |x| x.get(0),
            )?)
        })
        .await;
    assert_eq!(seen.as_deref(), Some("2026-03-04T10:00:00Z"));
    let events = app.events().await;
    assert!(
        events
            .iter()
            .any(|(name, p)| name == "presence.update" && p["user_id"] == ann.user_id)
    );
}

#[tokio::test]
async fn project_and_task_events_make_the_channel_and_notices() {
    let app = app().await;
    let ann = app.member().await;
    let bob = app.member().await;
    let admin = app.admin().await;
    let project = project(&app, ann.user_id, "Harbour Lease").await;

    app.write(move |tx| {
        tx.event_for(
            "project.created",
            json!({"id": project, "project_id": project}),
            &twb_core::Audience::new().project(project),
        )
    })
    .await;
    // Any request lets the listeners run.
    let _ = admin.get(&format!("{CHAT}/channels")).await;

    let channel: Option<(i64, String, String)> = app
        .read(move |r| {
            Ok(r.query_row(
                "SELECT id, name, auto_created_for FROM chat_channels WHERE project_id = ?1",
                [project],
                |x| Ok((x.get(0)?, x.get(1)?, x.get(2)?)),
            )
            .ok())
        })
        .await;
    let (channel_id, name, auto) = channel.expect("the project channel is made");
    assert_eq!(name, "harbour-lease");
    assert_eq!(auto, "project");
    // The creator and the admin may see the project; Bob may not.
    let members: Vec<i64> = app
        .read(move |r| {
            let mut q = r.prepare(
                "SELECT user_id FROM chat_channel_members WHERE channel_id = ?1 ORDER BY user_id",
            )?;
            let rows = q.query_map([channel_id], |x| x.get(0))?;
            Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
        })
        .await;
    assert!(members.contains(&ann.user_id));
    assert!(members.contains(&admin.user_id));
    assert!(!members.contains(&bob.user_id));

    app.write(move |tx| {
        tx.event_for(
            "task.created",
            json!({
                "id": 9,
                "task_id": 9,
                "project_id": project,
                "task": {"id": 9, "name": "Write the report", "status": "todo"}
            }),
            &twb_core::Audience::new().project(project),
        )
    })
    .await;
    let _ = admin.get(&format!("{CHAT}/channels")).await;
    let messages = admin
        .get(&format!("{CHAT}/channels/{channel_id}/messages"))
        .await;
    assert_eq!(messages.status, 200, "{}", messages.json);
    let list = messages.json["messages"].as_array().unwrap();
    assert_eq!(list.len(), 1);
    assert_eq!(list[0]["message"], "Task created: Write the report");
    assert_eq!(list[0]["message_type"], "system");
    assert_eq!(list[0]["meta"]["kind"], "task");

    app.write(move |tx| {
        tx.event_for(
            "task.updated",
            json!({
                "id": 9,
                "task_id": 9,
                "project_id": project,
                "task": {"id": 9, "name": "Write the report", "status": "done"}
            }),
            &twb_core::Audience::new().project(project),
        )
    })
    .await;
    let _ = admin.get(&format!("{CHAT}/channels")).await;
    let messages = admin
        .get(&format!("{CHAT}/channels/{channel_id}/messages"))
        .await;
    let list = messages.json["messages"].as_array().unwrap();
    assert_eq!(list[1]["message"], "Task completed: #9");
}

#[tokio::test]
async fn ai_chat_uses_settings_and_the_provider_reply() {
    let app = app().await;
    let ann = app.member().await;
    let admin = app.admin().await;

    let off = ann
        .post("/api/ai/chat", json!({"prompt": "What did I do today?"}))
        .await;
    assert_eq!(off.status, 503, "{}", off.json);
    assert_eq!(off.json["code"], "ai_disabled");
    assert_eq!(off.json["error_code"], "ai_disabled");
    assert_eq!(off.json["success"], false);

    app.write(|tx| {
        tx.execute(
            "UPDATE settings SET ai_enabled = 1, ai_provider = 'openai_compatible',
                 ai_base_url = '', ai_model = '', ai_api_key = ''",
            [],
        )?;
        Ok(())
    })
    .await;
    let unconfigured = ann.post("/api/ai/chat", json!({"prompt": "Hello"})).await;
    assert_eq!(unconfigured.status, 400, "{}", unconfigured.json);
    assert_eq!(unconfigured.json["error_code"], "ai_not_configured");

    app.stand_in(
        twb_core::axum::Router::new().route(
            "/v1/chat/completions",
            post(|| async {
                json!({
                    "choices": [{
                        "message": {
                            "content": "Here you go\n```json\n{\"actions\":[{\"type\":\"summary\",\"label\":\"Summary\",\"payload\":{\"text\":\"done\"}}]}\n```"
                        }
                    }]
                })
                .to_string()
            }),
        ),
    )
    .await;
    app.write(|tx| {
        tx.execute(
            "UPDATE settings SET ai_enabled = 1, ai_provider = 'openai_compatible',
                 ai_base_url = 'https://ai.example.test', ai_model = 'test-model', ai_api_key = 'key'",
            [],
        )?;
        Ok(())
    })
    .await;

    let reply = ann
        .post(
            "/api/ai/chat",
            json!({"prompt": "What did I do today?", "history": [{"role": "user", "content": "Hi"}]}),
        )
        .await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    assert_eq!(reply.json["ok"], true);
    assert!(
        reply.json["reply"]
            .as_str()
            .unwrap()
            .starts_with("Here you go")
    );
    assert_eq!(reply.json["actions"][0]["type"], "summary");
    assert!(reply.json["context_preview"]["summary"]["recent_entry_count"].is_i64());
    assert_eq!(reply.json["provider"]["provider"], "openai_compatible");
    assert_eq!(reply.json["provider"]["api_key_set"], true);
    assert!(
        reply.json.get("api_key").is_none(),
        "the key never leaves the program"
    );

    let empty = ann.post("/api/ai/chat", json!({"prompt": "  "})).await;
    assert_eq!(empty.status, 400, "{}", empty.json);
    assert!(empty.json["fields"]["prompt"].is_string());

    let key = app.api_key(&ann, &["write:ai"]).await;
    let via_key = key
        .post("/api/v1/ai/chat", json!({"prompt": "Hello"}))
        .await;
    assert_eq!(via_key.status, 200, "{}", via_key.json);
    assert_eq!(via_key.json["success"], true);
    let wrong_scope = app.api_key(&ann, &["read:projects"]).await;
    let denied = wrong_scope
        .post("/api/v1/ai/chat", json!({"prompt": "Hello"}))
        .await;
    assert_eq!(denied.status, 403, "{}", denied.json);

    // A provider error keeps the old code and status.
    app.stand_in(twb_core::axum::Router::new().route(
        "/v1/chat/completions",
        post(|| async { (twb_core::axum::http::StatusCode::UNAUTHORIZED, "no") }),
    ))
    .await;
    let rejected = admin.post("/api/ai/chat", json!({"prompt": "Hello"})).await;
    assert_eq!(rejected.status, 401, "{}", rejected.json);
    assert_eq!(rejected.json["error_code"], "ai_provider_error");
}

#[tokio::test]
async fn admin_can_change_member_admin_and_archived_channel_refuses_posts() {
    let app = app().await;
    let ann = app.member().await;
    let bob = app.member().await;
    let channel = make_channel(&ann, "Archive").await;
    add_to_channel(&app, channel, bob.user_id).await;

    app.write(move |tx| {
        let user = twb_core::User::load(tx, ann.user_id)?.unwrap();
        twb_chat::store::set_member_admin(tx, &user, channel, bob.user_id, true)?;
        Ok(())
    })
    .await;
    let is_admin: bool = app
        .read(move |r| {
            Ok(r.query_row(
                "SELECT is_admin FROM chat_channel_members WHERE channel_id = ?1 AND user_id = ?2",
                twb_core::rusqlite::params![channel, bob.user_id],
                |x| x.get(0),
            )?)
        })
        .await;
    assert!(is_admin);

    let archived = ann
        .post(&format!("{CHAT}/channels/{channel}/archive"), json!({}))
        .await;
    assert_eq!(archived.status, 200, "{}", archived.json);
    assert_eq!(archived.json["channel"]["is_archived"], true);
    let post = ann
        .post(
            &format!("{CHAT}/channels/{channel}/messages"),
            json!({"message": "Closed"}),
        )
        .await;
    assert_eq!(post.status, 403, "{}", post.json);
    assert_eq!(post.json["error"], "Cannot post in this channel");
}

#[tokio::test]
async fn a_named_member_in_a_chat_message_gets_a_browser_push_message() {
    use std::sync::{Arc, Mutex};
    use twb_core::axum::Router;
    use twb_core::axum::body::Bytes;
    use twb_core::axum::extract::State;
    use twb_core::axum::http::{HeaderMap, StatusCode};
    use twb_core::axum::response::{IntoResponse, Response};
    use twb_core::axum::routing::post;

    async fn push(
        State(calls): State<Arc<Mutex<usize>>>,
        _headers: HeaderMap,
        _body: Bytes,
    ) -> Response {
        *calls.lock().unwrap() += 1;
        StatusCode::CREATED.into_response()
    }

    let app = app().await;
    let ann = app.member().await;
    let bob = app.member().await;
    let channel = make_channel(&ann, "harbour").await;
    add_to_channel(&app, channel, bob.user_id).await;
    let calls = Arc::new(Mutex::new(0usize));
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
    let sent = ann
        .post(
            &format!("{CHAT}/channels/{channel}/messages"),
            json!({"message": format!("Hello @{} look here", bob.username)}),
        )
        .await;
    assert_eq!(sent.status, 201, "{}", sent.json);
    assert_eq!(*calls.lock().unwrap(), 1);
    // A message that names nobody sends no push.
    ann.post(
        &format!("{CHAT}/channels/{channel}/messages"),
        json!({"message": "No names in this one"}),
    )
    .await;
    assert_eq!(*calls.lock().unwrap(), 1);
}
