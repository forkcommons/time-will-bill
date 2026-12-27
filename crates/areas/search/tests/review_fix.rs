use twb_core::rusqlite::params;
use twb_core::testing::TestApp;

#[tokio::test]
async fn chat_search_results_are_rendered_with_markdown_like_chat_messages() {
    let app = TestApp::new(vec![twb_search::area()]).await;
    let member = app.member().await;
    let uid = member.user_id;
    app.write(move |tx| {
        let now = tx.now();
        tx.execute(
            "INSERT INTO chat_channels (name, channel_type, created_by, created_at, updated_at)
             VALUES ('Room', 'public', ?1, ?2, ?2)",
            params![uid, now],
        )?;
        let channel = tx.last_insert_rowid();
        tx.execute(
            "INSERT INTO chat_channel_members (channel_id, user_id, joined_at) VALUES (?1, ?2, ?3)",
            params![channel, uid, now],
        )?;
        tx.execute(
            "INSERT INTO chat_messages (channel_id, user_id, message, created_at, updated_at)
             VALUES (?1, ?2, 'please **bold** this', ?3, ?3)",
            params![channel, uid, now],
        )?;
        Ok(())
    })
    .await;
    let reply = member.get("/api/chat/search?q=bold").await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    let html = reply.json["results"][0]["message_html"]
        .as_str()
        .unwrap_or("")
        .to_owned();
    assert!(html.contains("<strong>bold</strong>"), "{html}");
    assert!(!html.contains("**bold**"), "{html}");
}
