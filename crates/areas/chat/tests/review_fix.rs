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
    ])
    .await
}

async fn make_channel(who: &Client, name: &str, private: bool) -> i64 {
    let reply = who
        .post(
            &format!("{CHAT}/channels"),
            json!({"name": name, "description": "room", "is_private": private}),
        )
        .await;
    assert_eq!(reply.status, 201, "{}", reply.json);
    reply.json["channel"]["id"].as_i64().unwrap()
}

#[tokio::test]
async fn a_message_cannot_point_at_a_message_in_another_channel() {
    let app = app().await;
    let ann = app.member().await;
    let bob = app.member().await;
    let a = make_channel(&ann, "A", false).await;
    let b = make_channel(&bob, "B", true).await;
    let hidden = ann.get(&format!("{CHAT}/channels/{b}/messages")).await;
    assert_eq!(hidden.status, 403, "{}", hidden.json);
    let secret = bob
        .post(
            &format!("{CHAT}/channels/{b}/messages"),
            json!({"message": "secret"}),
        )
        .await;
    assert_eq!(secret.status, 201, "{}", secret.json);
    let secret_id = secret.json["message"]["id"].as_i64().unwrap();
    for body in [
        json!({"message": "hi", "thread_root_id": secret_id, "reply_to_id": secret_id}),
        json!({"message": "hi", "thread_root_id": secret_id}),
        json!({"message": "hi", "reply_to_id": secret_id}),
    ] {
        let spoof = ann
            .post(&format!("{CHAT}/channels/{a}/messages"), body)
            .await;
        assert_eq!(spoof.status, 404, "{}", spoof.json);
    }
    let (reply_count, last_reply_at): (i64, Option<String>) = app
        .read(move |r| {
            Ok(r.query_row(
                "SELECT reply_count, last_reply_at FROM chat_messages WHERE id = ?1",
                [secret_id],
                |x| Ok((x.get(0)?, x.get(1)?)),
            )?)
        })
        .await;
    assert_eq!(reply_count, 0);
    assert_eq!(last_reply_at, None);

    // A reply in the same channel still works and counts on a main message only.
    let root = ann
        .post(
            &format!("{CHAT}/channels/{a}/messages"),
            json!({"message": "root"}),
        )
        .await;
    assert_eq!(root.status, 201, "{}", root.json);
    let root_id = root.json["message"]["id"].as_i64().unwrap();
    let reply = ann
        .post(
            &format!("{CHAT}/channels/{a}/messages"),
            json!({"message": "reply", "thread_root_id": root_id, "reply_to_id": root_id}),
        )
        .await;
    assert_eq!(reply.status, 201, "{}", reply.json);
    let (count, last): (i64, Option<String>) = app
        .read(move |r| {
            Ok(r.query_row(
                "SELECT reply_count, last_reply_at FROM chat_messages WHERE id = ?1",
                [root_id],
                |x| Ok((x.get(0)?, x.get(1)?)),
            )?)
        })
        .await;
    assert_eq!(count, 1);
    assert!(last.is_some());
    let reply_id = reply.json["message"]["id"].as_i64().unwrap();
    let nested = ann
        .post(
            &format!("{CHAT}/channels/{a}/messages"),
            json!({"message": "nested", "thread_root_id": reply_id}),
        )
        .await;
    assert_eq!(nested.status, 400, "{}", nested.json);
    assert!(nested.json["fields"]["thread_root_id"].is_string());
}
