use twb_core::rusqlite::params;
use twb_core::serde_json::{Value, json};
use twb_core::testing::{Client, TestApp};

async fn app() -> TestApp {
    TestApp::new(vec![
        twb_clients::area(),
        twb_calendar::area(),
        twb_crm::area(),
    ])
    .await
}

const LEADS: &str = "/api/v1/leads";
const DEALS: &str = "/api/v1/deals";

async fn new_lead(who: &Client, body: Value) -> i64 {
    let reply = who.post(LEADS, body).await;
    assert_eq!(reply.status, 201, "{}", reply.json);
    reply.json["lead"]["id"].as_i64().unwrap()
}

async fn new_deal(who: &Client, body: Value) -> i64 {
    let reply = who.post(DEALS, body).await;
    assert_eq!(reply.status, 201, "{}", reply.json);
    reply.json["deal"]["id"].as_i64().unwrap()
}

async fn new_client(who: &Client, name: &str) -> i64 {
    let reply = who.post("/api/v1/clients", json!({"name": name})).await;
    assert_eq!(reply.status, 201, "{}", reply.json);
    reply.json["client"]["id"].as_i64().unwrap()
}

async fn set_disabled_modules(app: &TestApp, ids: &[&str]) {
    let text = serde_json::to_string(ids).unwrap();
    app.write(move |tx| tx.set_setting("disabled_module_ids", &text))
        .await;
}

#[tokio::test]
async fn leads_are_created_listed_read_changed_and_deleted() {
    let app = app().await;
    let (ann, bob, admin) = (app.member().await, app.member().await, app.admin().await);
    let reply = ann
        .post(
            LEADS,
            json!({
                "first_name": " Ada ",
                "last_name": "Lovelace",
                "company_name": "Analytical",
                "email": "ada@example.test",
                "phone": "+1 555 0100",
                "title": "Manager",
                "source": "website",
                "estimated_value": "1250.50",
                "notes": "  warm lead  ",
                "tags": "vip, warm",
            }),
        )
        .await;
    assert_eq!(reply.status, 201, "{}", reply.json);
    assert_eq!(reply.json["message"], "Lead created successfully");
    let lead = &reply.json["lead"];
    let id = lead["id"].as_i64().unwrap();
    assert_eq!(lead["full_name"], "Ada Lovelace");
    assert_eq!(lead["display_name"], "Ada Lovelace (Analytical)");
    assert_eq!(lead["status"], "new");
    assert_eq!(lead["score"], 0);
    assert_eq!(lead["estimated_value"], 1250.5);
    assert_eq!(lead["currency_code"], "EUR");
    assert_eq!(lead["tags"], json!(["vip", "warm"]));
    assert_eq!(lead["notes"], "warm lead");
    assert_eq!(lead["owner_id"], ann.user_id);
    assert_eq!(lead["is_converted"], false);
    assert_eq!(lead["is_lost"], false);

    // The list shows the active leads; another person sees none.
    let list = ann.get(LEADS).await;
    assert_eq!(list.status, 200, "{}", list.json);
    assert_eq!(list.json["total"], 1);
    assert_eq!(list.json["leads"], list.json["items"]);
    assert_eq!(list.json["pagination"]["total"], 1);
    assert_eq!(list.json["pagination"]["has_next"], false);
    assert_eq!(list.json["pagination"]["next_page"], Value::Null);
    assert_eq!(bob.get(LEADS).await.json["total"], 0);
    assert_eq!(admin.get(LEADS).await.json["total"], 1);
    assert_eq!(
        ann.get(&format!("{LEADS}?q=analytical")).await.json["total"],
        1
    );
    assert_eq!(ann.get(&format!("{LEADS}?q=nobody")).await.json["total"], 0);
    assert_eq!(
        ann.get(&format!("{LEADS}?source=website")).await.json["total"],
        1
    );
    assert_eq!(
        ann.get(&format!("{LEADS}?source=ad")).await.json["total"],
        0
    );

    // Another person's lead is not there.
    assert_eq!(bob.get(&format!("{LEADS}/{id}")).await.status, 404);
    assert_eq!(
        bob.put(&format!("{LEADS}/{id}"), json!({"status": "qualified"}))
            .await
            .status,
        404
    );
    assert_eq!(bob.delete(&format!("{LEADS}/{id}")).await.status, 404);
    assert_eq!(admin.get(&format!("{LEADS}/{id}")).await.status, 200);

    // A change of the score writes the score_change activity once.
    let changed = ann
        .put(
            &format!("{LEADS}/{id}"),
            json!({"score": 70, "status": "qualified", "estimated_value": null}),
        )
        .await;
    assert_eq!(changed.status, 200, "{}", changed.json);
    assert_eq!(changed.json["message"], "Lead updated successfully");
    assert_eq!(changed.json["lead"]["score"], 70);
    assert_eq!(changed.json["lead"]["status"], "qualified");
    assert_eq!(changed.json["lead"]["estimated_value"], Value::Null);
    assert_eq!(changed.json["lead"]["tags"], json!(["vip", "warm"]));
    ann.patch(&format!("{LEADS}/{id}"), json!({"score": 70}))
        .await;
    let activities = ann.get(&format!("{LEADS}/{id}/activities")).await;
    assert_eq!(activities.status, 200, "{}", activities.json);
    let list = activities.json["activities"].as_array().unwrap();
    assert_eq!(list.len(), 1);
    assert_eq!(list[0]["type"], "score_change");
    assert_eq!(list[0]["subject"], "Score changed from 0 to 70");
    assert_eq!(list[0]["description"], "0 → 70");
    assert_eq!(list[0]["status"], "completed");

    // Mark lost hides it from the active list; "all" shows it again.
    let lost = ann
        .post(&format!("{LEADS}/{id}/mark-lost"), json!({}))
        .await;
    assert_eq!(lost.status, 200, "{}", lost.json);
    assert_eq!(lost.json["message"], "Lead marked as lost");
    assert_eq!(lost.json["lead"]["status"], "lost");
    assert_eq!(lost.json["lead"]["is_lost"], true);
    assert_eq!(ann.get(LEADS).await.json["total"], 0);
    assert_eq!(
        ann.get(&format!("{LEADS}?status=all")).await.json["total"],
        1
    );
    assert_eq!(
        ann.get(&format!("{LEADS}?status=lost")).await.json["total"],
        1
    );

    // Deleting removes the lead and its activities.
    let deleted = ann.delete(&format!("{LEADS}/{id}")).await;
    assert_eq!(deleted.status, 200, "{}", deleted.json);
    assert_eq!(deleted.json["message"], "Lead deleted successfully");
    assert_eq!(ann.get(&format!("{LEADS}/{id}")).await.status, 404);
    let left: i64 = app
        .read(move |r| {
            Ok(r.query_row(
                "SELECT count(*) FROM lead_activities WHERE lead_id = ?1",
                [id],
                |x| x.get(0),
            )?)
        })
        .await;
    assert_eq!(left, 0);

    // The audit log and the events name the lead, and only the owner hears.
    let user = ann.user_id;
    let actions: Vec<String> = app
        .read(move |r| {
            let mut q = r.prepare(
                "SELECT action FROM audit_logs WHERE entity_type = 'lead' AND entity_id = ?1 AND user_id = ?2 ORDER BY id",
            )?;
            Ok(q.query_map(params![id, user], |x| x.get(0))?
                .collect::<twb_core::rusqlite::Result<_>>()?)
        })
        .await;
    assert_eq!(
        actions,
        ["created", "updated", "updated", "updated", "deleted"]
    );
    let events = app.events().await;
    let names: Vec<&str> = events
        .iter()
        .map(|(name, _)| name.as_str())
        .filter(|n| n.starts_with("lead"))
        .collect();
    assert_eq!(
        names,
        [
            "lead.created",
            "lead_activity.created",
            "lead.updated",
            "lead.updated",
            "lead.updated",
            "lead.deleted"
        ]
    );
    let rows: Vec<String> = app
        .read(|r| {
            let mut q =
                r.prepare("SELECT audience FROM core_events WHERE name LIKE 'lead%' ORDER BY id")?;
            Ok(q.query_map([], |x| x.get(0))?
                .collect::<twb_core::rusqlite::Result<_>>()?)
        })
        .await;
    for text in rows {
        let audience: Value = serde_json::from_str(&text).expect("an audience");
        assert_eq!(audience["user_id"], json!(ann.user_id), "{audience}");
    }
}

#[tokio::test]
async fn a_lead_without_names_or_wrong_values_is_refused() {
    let app = app().await;
    let (ann, admin) = (app.member().await, app.admin().await);
    for (body, field) in [
        (json!({}), "first_name"),
        (json!({"first_name": "Ada"}), "last_name"),
        (
            json!({"first_name": "  ", "last_name": "Lovelace"}),
            "first_name",
        ),
    ] {
        let reply = ann.post(LEADS, body).await;
        assert_eq!(reply.status, 400, "{}", reply.json);
        assert_eq!(reply.json["code"], "validation_error");
        assert!(reply.json["fields"][field].is_string(), "{}", reply.json);
    }
    for (body, field) in [
        (
            json!({"first_name": "A", "last_name": "B", "status": "weird"}),
            Some("status"),
        ),
        (
            json!({"first_name": "A", "last_name": "B", "estimated_value": "lots"}),
            None,
        ),
        (
            json!({"first_name": "A", "last_name": "B", "currency_code": "EURO"}),
            Some("currency_code"),
        ),
        (
            json!({"first_name": "A", "last_name": "B", "owner_id": 9999}),
            Some("owner_id"),
        ),
        (
            json!({"first_name": "A", "last_name": "B", "score": "high"}),
            None,
        ),
    ] {
        let reply = admin.post(LEADS, body).await;
        assert_eq!(reply.status, 400, "{}", reply.json);
        assert_eq!(reply.json["code"], "validation_error");
        if let Some(field) = field {
            assert!(reply.json["fields"][field].is_string(), "{}", reply.json);
        }
    }
    let id = new_lead(&ann, json!({"first_name": "Ada", "last_name": "Lovelace"})).await;
    assert_eq!(
        ann.put(&format!("{LEADS}/{id}"), json!({"first_name": " "}))
            .await
            .status,
        400
    );
    assert_eq!(
        ann.put(&format!("{LEADS}/{id}"), json!({"status": "done"}))
            .await
            .status,
        400
    );
    assert_eq!(ann.get(&format!("{LEADS}?status=done")).await.status, 400);
    assert_eq!(ann.get(&format!("{LEADS}?sort=nope")).await.status, 400);
    assert_eq!(ann.get(&format!("{LEADS}/9999")).await.status, 404);
    assert_eq!(ann.get(&format!("{LEADS}/x")).await.status, 404);
}

#[tokio::test]
async fn a_non_admin_cannot_assign_a_lead_or_deal_to_another_person() {
    let app = app().await;
    let (ann, bob, admin) = (app.member().await, app.member().await, app.admin().await);
    let own = new_lead(
        &ann,
        json!({"first_name": "A", "last_name": "B", "owner_id": bob.user_id}),
    )
    .await;
    let lead = ann.get(&format!("{LEADS}/{own}")).await.json["lead"].clone();
    assert_eq!(lead["owner_id"], ann.user_id);
    assert_eq!(bob.get(&format!("{LEADS}/{own}")).await.status, 404);

    let bobs = new_lead(
        &admin,
        json!({"first_name": "C", "last_name": "D", "owner_id": bob.user_id}),
    )
    .await;
    assert_eq!(bob.get(&format!("{LEADS}/{bobs}")).await.status, 200);
    assert_eq!(ann.get(&format!("{LEADS}/{bobs}")).await.status, 404);
    // A normal update cannot move the lead to another person either.
    let moved = ann
        .put(&format!("{LEADS}/{own}"), json!({"owner_id": bob.user_id}))
        .await;
    assert_eq!(moved.json["lead"]["owner_id"], ann.user_id);
    // An admin may move it.
    let moved = admin
        .put(&format!("{LEADS}/{own}"), json!({"owner_id": bob.user_id}))
        .await;
    assert_eq!(moved.json["lead"]["owner_id"], bob.user_id);
    assert_eq!(bob.get(&format!("{LEADS}/{own}")).await.status, 200);

    let deal = new_deal(&ann, json!({"name": "Own deal", "owner_id": bob.user_id})).await;
    let deal_json = ann.get(&format!("{DEALS}/{deal}")).await.json["deal"].clone();
    assert_eq!(deal_json["owner_id"], ann.user_id);
    assert_eq!(bob.get(&format!("{DEALS}/{deal}")).await.status, 404);
}

#[tokio::test]
async fn lead_activities_sync_to_the_calendar_when_they_have_a_due_date() {
    let app = app().await;
    let (ann, bob) = (app.member().await, app.member().await);
    let id = new_lead(
        &ann,
        json!({"first_name": "Grace", "last_name": "Hopper", "company_name": "Navy"}),
    )
    .await;
    let reply = ann
        .post(
            &format!("{LEADS}/{id}/activities"),
            json!({
                "type": "call",
                "subject": "Follow up about the quote",
                "description": "Call back in the morning",
                "activity_date": "2026-03-04T09:00:00Z",
                "due_date": "2026-03-05T10:30:00Z",
                "status": "scheduled",
            }),
        )
        .await;
    assert_eq!(reply.status, 201, "{}", reply.json);
    assert_eq!(reply.json["message"], "Activity created");
    let activity = &reply.json["activity"];
    assert_eq!(activity["lead_id"], id);
    assert_eq!(activity["type"], "call");
    assert_eq!(activity["subject"], "Follow up about the quote");
    assert_eq!(activity["activity_date"], "2026-03-04T09:00:00Z");
    assert_eq!(activity["due_date"], "2026-03-05T10:30:00Z");
    assert_eq!(activity["status"], "scheduled");
    assert_eq!(activity["created_by"], ann.user_id);
    assert_eq!(activity["created_by_name"], ann.username);

    let user = ann.user_id;
    let (title, start, end, kind, color, client_id): (String, String, String, String, String, Option<i64>) = app
        .read(move |r| {
            Ok(r.query_row(
                "SELECT title, start_time, end_time, event_type, color, client_id FROM calendar_events
                 WHERE user_id = ?1 ORDER BY id DESC LIMIT 1",
                [user],
                |x| Ok((x.get(0)?, x.get(1)?, x.get(2)?, x.get(3)?, x.get(4)?, x.get(5)?)),
            )?)
        })
        .await;
    assert_eq!(title, "Follow up about the quote");
    assert_eq!(start, "2026-03-05T10:30:00Z");
    assert_eq!(end, "2026-03-05T11:00:00Z");
    assert_eq!(kind, "reminder");
    assert_eq!(color, "#2563EB");
    assert_eq!(client_id, None);

    // An activity without a due date makes no calendar event; a local time is read in the person's zone.
    let plain = ann
        .post(
            &format!("{LEADS}/{id}/activities"),
            json!({"subject": "  A note  ", "activity_date": "2026-03-04T11:00"}),
        )
        .await;
    assert_eq!(plain.status, 201, "{}", plain.json);
    assert_eq!(plain.json["activity"]["type"], "note");
    assert_eq!(plain.json["activity"]["status"], "completed");
    assert_eq!(plain.json["activity"]["subject"], "A note");
    assert_eq!(
        plain.json["activity"]["activity_date"],
        "2026-03-04T11:00:00Z"
    );
    assert_eq!(plain.json["activity"]["due_date"], Value::Null);
    let count: i64 = app
        .read(|r| Ok(r.query_row("SELECT count(*) FROM calendar_events", [], |x| x.get(0))?))
        .await;
    assert_eq!(count, 1);

    // The list is newest first and only the owner may read or add.
    let list = ann.get(&format!("{LEADS}/{id}/activities")).await;
    assert_eq!(list.status, 200, "{}", list.json);
    assert_eq!(list.json["activities"].as_array().unwrap().len(), 2);
    assert_eq!(list.json["activities"][0]["subject"], "A note");
    assert_eq!(
        bob.get(&format!("{LEADS}/{id}/activities")).await.status,
        404
    );
    assert_eq!(
        bob.post(&format!("{LEADS}/{id}/activities"), json!({"subject": "x"}))
            .await
            .status,
        404
    );

    for (body, field) in [
        (json!({"type": "fax"}), "type"),
        (json!({"status": "done"}), "status"),
        (json!({"due_date": "tomorrow"}), "due_date"),
        (json!({"activity_date": "later"}), "activity_date"),
    ] {
        let reply = ann.post(&format!("{LEADS}/{id}/activities"), body).await;
        assert_eq!(reply.status, 400, "{}", reply.json);
        assert!(reply.json["fields"][field].is_string(), "{}", reply.json);
    }
}

#[tokio::test]
async fn converting_a_lead_to_a_client_makes_the_client_the_contact_and_marks_it_converted() {
    let app = app().await;
    let (manager, ann) = (app.manager().await, app.member().await);
    let id = new_lead(
        &manager,
        json!({
            "first_name": "Katherine",
            "last_name": "Johnson",
            "company_name": "Orbital",
            "email": "kj@example.test",
            "phone": "+1 555 0101",
            "title": "Lead",
            "notes": "Important",
        }),
    )
    .await;
    // A member without create_clients may not convert.
    let own = new_lead(
        &ann,
        json!({"first_name": "Mary", "last_name": "Jackson", "company_name": "West"}),
    )
    .await;
    let denied = ann
        .post(&format!("{LEADS}/{own}/convert-to-client"), json!({}))
        .await;
    assert_eq!(denied.status, 403, "{}", denied.json);
    assert!(denied.json["error"].is_string());

    let reply = manager
        .post(
            &format!("{LEADS}/{id}/convert-to-client"),
            json!({"name": "Orbital Ltd"}),
        )
        .await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    assert_eq!(reply.json["message"], "Lead converted to client");
    let lead = &reply.json["lead"];
    assert_eq!(lead["status"], "converted");
    assert_eq!(lead["is_converted"], true);
    assert_eq!(lead["converted_by"], manager.user_id);
    assert_eq!(lead["converted_at"], "2026-03-04T10:00:00Z");
    let client = &reply.json["client"];
    assert_eq!(client["name"], "Orbital Ltd");
    assert_eq!(client["email"], "kj@example.test");
    assert_eq!(client["status"], "active");
    let contact = &reply.json["contact"];
    assert_eq!(contact["first_name"], "Katherine");
    assert_eq!(contact["last_name"], "Johnson");
    assert_eq!(contact["is_primary"], true);
    assert_eq!(contact["email"], "kj@example.test");
    assert_eq!(contact["title"], "Lead");

    let client_id = client["id"].as_i64().unwrap();
    let (description, contact_person, contact_count): (String, String, i64) = app
        .read(move |r| {
            let description: String = r.query_row(
                "SELECT description FROM clients WHERE id = ?1",
                [client_id],
                |x| x.get(0),
            )?;
            let contact_person: String = r.query_row(
                "SELECT contact_person FROM clients WHERE id = ?1",
                [client_id],
                |x| x.get(0),
            )?;
            let contact_count: i64 = r.query_row(
                "SELECT count(*) FROM contacts WHERE client_id = ?1 AND is_primary = 1",
                [client_id],
                |x| x.get(0),
            )?;
            Ok((description, contact_person, contact_count))
        })
        .await;
    assert_eq!(
        description,
        "Converted from lead: Katherine Johnson (Orbital)"
    );
    assert_eq!(contact_person, "Katherine Johnson");
    assert_eq!(contact_count, 1);

    // A second conversion is refused.
    let again = manager
        .post(&format!("{LEADS}/{id}/convert-to-client"), json!({}))
        .await;
    assert_eq!(again.status, 400, "{}", again.json);
    assert_eq!(again.json["error"], "Lead has already been converted");

    // Without a name the full name is used.
    let other = new_lead(
        &manager,
        json!({"first_name": "Dorothy", "last_name": "Vaughan"}),
    )
    .await;
    let reply = manager
        .post(&format!("{LEADS}/{other}/convert-to-client"), json!({}))
        .await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    assert_eq!(reply.json["client"]["name"], "Dorothy Vaughan");
    assert_eq!(
        reply.json["lead"]["converted_to_client_id"],
        reply.json["client"]["id"]
    );
}

#[tokio::test]
async fn converting_a_lead_to_a_deal_carries_its_value_currency_notes_and_link() {
    let app = app().await;
    let (ann, admin) = (app.member().await, app.admin().await);
    let client_id = new_client(&admin, "Client One").await;
    let id = new_lead(
        &ann,
        json!({
            "first_name": "Alan",
            "last_name": "Turing",
            "company_name": "Bletchley",
            "estimated_value": "5000",
            "currency_code": "USD",
            "notes": "Big opportunity",
        }),
    )
    .await;
    let reply = ann
        .post(
            &format!("{LEADS}/{id}/convert-to-deal"),
            json!({
                "name": "Machine deal",
                "client_id": client_id,
                "probability": 75,
                "expected_close_date": "2026-04-01",
                "stage": "proposal",
                "description": "First description",
            }),
        )
        .await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    assert_eq!(reply.json["message"], "Lead converted to deal");
    let lead = &reply.json["lead"];
    assert_eq!(lead["status"], "converted");
    assert_eq!(lead["is_converted"], true);
    let deal = &reply.json["deal"];
    assert_eq!(deal["name"], "Machine deal");
    assert_eq!(deal["lead_id"], id);
    assert_eq!(lead["converted_to_deal_id"], deal["id"]);
    assert_eq!(deal["client_id"], client_id);
    assert_eq!(deal["client_name"], "Client One");
    assert_eq!(deal["owner_id"], ann.user_id);
    assert_eq!(deal["value"], 5000);
    assert_eq!(deal["currency_code"], "USD");
    assert_eq!(deal["probability"], 75);
    assert_eq!(deal["weighted_value"], 3750);
    assert_eq!(deal["expected_close_date"], "2026-04-01");
    assert_eq!(deal["stage"], "proposal");
    assert_eq!(deal["status"], "open");
    assert_eq!(deal["description"], "First description");
    assert_eq!(deal["notes"], "Big opportunity");
    assert!(deal["id"].is_i64());

    let second = new_lead(
        &ann,
        json!({"first_name": "Joan", "last_name": "Clarke", "company_name": "Secret"}),
    )
    .await;
    let reply = ann
        .post(&format!("{LEADS}/{second}/convert-to-deal"), json!({}))
        .await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    assert_eq!(reply.json["deal"]["name"], "Deal: Joan Clarke (Secret)");
    assert_eq!(reply.json["deal"]["value"], Value::Null);
    assert_eq!(reply.json["deal"]["weighted_value"], 0);
    assert_eq!(reply.json["deal"]["probability"], 50);
    assert_eq!(reply.json["deal"]["stage"], "prospecting");
    assert_eq!(reply.json["deal"]["lead_id"], second);

    let again = ann
        .post(&format!("{LEADS}/{second}/convert-to-deal"), json!({}))
        .await;
    assert_eq!(again.status, 400, "{}", again.json);
    assert_eq!(again.json["error"], "Lead has already been converted");

    for (body, field) in [
        (json!({"stage": "nowhere"}), Some("stage")),
        (json!({"probability": 150}), Some("probability")),
        (json!({"client_id": 9999}), Some("client_id")),
        (json!({"expected_close_date": "soon"}), None),
    ] {
        let fresh = new_lead(&ann, json!({"first_name": "X", "last_name": "Y"})).await;
        let reply = ann
            .post(&format!("{LEADS}/{fresh}/convert-to-deal"), body)
            .await;
        assert_eq!(reply.status, 400, "{}", reply.json);
        assert_eq!(reply.json["code"], "validation_error");
        if let Some(field) = field {
            assert!(reply.json["fields"][field].is_string(), "{}", reply.json);
        }
    }
}

#[tokio::test]
async fn deals_are_created_listed_read_changed_moved_and_deleted() {
    let app = app().await;
    let (ann, bob, admin) = (app.member().await, app.member().await, app.admin().await);
    let client_id = new_client(&admin, "Client One").await;
    let reply = ann
        .post(
            DEALS,
            json!({
                "name": "  First deal  ",
                "client_id": client_id,
                "description": "  A description  ",
                "stage": "prospecting",
                "value": 1000,
                "probability": 50,
                "expected_close_date": "2026-04-15",
                "notes": " Some notes ",
            }),
        )
        .await;
    assert_eq!(reply.status, 201, "{}", reply.json);
    assert_eq!(reply.json["message"], "Deal created successfully");
    let deal = &reply.json["deal"];
    let id = deal["id"].as_i64().unwrap();
    assert_eq!(deal["name"], "First deal");
    assert_eq!(deal["status"], "open");
    assert_eq!(deal["is_open"], true);
    assert_eq!(deal["weighted_value"], 500);
    assert_eq!(deal["currency_code"], "EUR");
    assert_eq!(deal["client_name"], "Client One");
    assert_eq!(deal["owner_id"], ann.user_id);
    assert_eq!(deal["closed_at"], Value::Null);
    assert_eq!(deal["description"], "A description");
    assert_eq!(deal["notes"], "Some notes");

    // Another person does not see it; an admin does.
    assert_eq!(bob.get(&format!("{DEALS}/{id}")).await.status, 404);
    assert_eq!(
        bob.put(&format!("{DEALS}/{id}"), json!({"name": "No"}))
            .await
            .status,
        404
    );
    assert_eq!(bob.delete(&format!("{DEALS}/{id}")).await.status, 404);
    assert_eq!(bob.get(DEALS).await.json["total"], 0);
    assert_eq!(admin.get(&format!("{DEALS}/{id}")).await.status, 200);

    // Update: value, probability, clearing the dates and the client.
    let changed = ann
        .put(
            &format!("{DEALS}/{id}"),
            json!({"value": "2000.00", "probability": 40, "expected_close_date": null, "client_id": null, "notes": null}),
        )
        .await;
    assert_eq!(changed.status, 200, "{}", changed.json);
    assert_eq!(changed.json["message"], "Deal updated successfully");
    let deal = &changed.json["deal"];
    assert_eq!(deal["value"], 2000);
    assert_eq!(deal["weighted_value"], 800);
    assert_eq!(deal["expected_close_date"], Value::Null);
    assert_eq!(deal["client_id"], Value::Null);
    assert_eq!(deal["client_name"], Value::Null);
    assert_eq!(deal["notes"], Value::Null);

    // Moving the stage writes the stage_change activity.
    let moved = ann
        .put(&format!("{DEALS}/{id}/stage"), json!({"stage": "proposal"}))
        .await;
    assert_eq!(moved.status, 200, "{}", moved.json);
    assert_eq!(moved.json["message"], "Deal stage updated");
    assert_eq!(moved.json["deal"]["stage"], "proposal");
    let same = ann
        .patch(&format!("{DEALS}/{id}/stage"), json!({"stage": "proposal"}))
        .await;
    assert_eq!(same.status, 200);
    let activities = ann.get(&format!("{DEALS}/{id}/activities")).await;
    let list = activities.json["activities"].as_array().unwrap();
    assert_eq!(list.len(), 1);
    assert_eq!(list[0]["type"], "stage_change");
    assert_eq!(
        list[0]["subject"],
        "Stage changed from prospecting to proposal"
    );
    assert_eq!(list[0]["description"], "prospecting → proposal");
    assert_eq!(list[0]["status"], "completed");

    // Closing won sets the status and dates; reopening clears the close.
    let won = ann
        .put(
            &format!("{DEALS}/{id}/stage"),
            json!({"stage": "closed_won"}),
        )
        .await;
    assert_eq!(won.status, 200, "{}", won.json);
    assert_eq!(won.json["deal"]["status"], "won");
    assert_eq!(won.json["deal"]["is_won"], true);
    assert_eq!(won.json["deal"]["closed_at"], "2026-03-04T10:00:00Z");
    assert_eq!(won.json["deal"]["actual_close_date"], "2026-03-04");
    let closed = ann.get(&format!("{DEALS}?status=won")).await;
    assert_eq!(closed.json["total"], 1);
    assert_eq!(ann.get(DEALS).await.json["total"], 0);
    let reopened = ann
        .put(
            &format!("{DEALS}/{id}/stage"),
            json!({"stage": "negotiation"}),
        )
        .await;
    assert_eq!(reopened.json["deal"]["status"], "open");
    assert_eq!(reopened.json["deal"]["closed_at"], Value::Null);
    assert_eq!(reopened.json["deal"]["actual_close_date"], Value::Null);

    // Closed lost with a reason; the update door takes the stage the same way.
    let lost = ann
        .put(
            &format!("{DEALS}/{id}/stage"),
            json!({"stage": "closed_lost", "loss_reason": "  price too high  "}),
        )
        .await;
    assert_eq!(lost.json["deal"]["status"], "lost");
    assert_eq!(lost.json["deal"]["is_lost"], true);
    assert_eq!(lost.json["deal"]["loss_reason"], "price too high");
    let via_update = ann
        .patch(
            &format!("{DEALS}/{id}"),
            json!({"stage": "negotiation", "status": "won"}),
        )
        .await;
    assert_eq!(via_update.json["deal"]["stage"], "negotiation");
    assert_eq!(via_update.json["deal"]["status"], "open");

    // The close doors.
    let won = ann
        .post(
            &format!("{DEALS}/{id}/close-won"),
            json!({"close_date": "2026-03-01"}),
        )
        .await;
    assert_eq!(won.status, 200, "{}", won.json);
    assert_eq!(won.json["message"], "Deal closed as won");
    assert_eq!(won.json["deal"]["status"], "won");
    assert_eq!(won.json["deal"]["stage"], "closed_won");
    assert_eq!(won.json["deal"]["actual_close_date"], "2026-03-01");
    let lost = ann
        .post(
            &format!("{DEALS}/{id}/close-lost"),
            json!({"loss_reason": "budget", "close_date": "2026-03-02"}),
        )
        .await;
    assert_eq!(lost.status, 200, "{}", lost.json);
    assert_eq!(lost.json["message"], "Deal closed as lost");
    assert_eq!(lost.json["deal"]["status"], "lost");
    assert_eq!(lost.json["deal"]["loss_reason"], "budget");
    assert_eq!(lost.json["deal"]["actual_close_date"], "2026-03-02");

    // Contacts of the deal's client.
    let deal2 = new_deal(&ann, json!({"name": "With client", "client_id": client_id})).await;
    let contact = admin
        .post(
            &format!("/api/v1/clients/{client_id}/contacts"),
            json!({"first_name": "Ada", "last_name": "Lovelace", "is_primary": true, "email": "ada@example.test"}),
        )
        .await;
    assert_eq!(contact.status, 201, "{}", contact.json);
    let contacts = ann.get(&format!("/api/deals/{deal2}/contacts")).await;
    assert_eq!(contacts.status, 200, "{}", contacts.json);
    assert_eq!(contacts.json["contacts"].as_array().unwrap().len(), 1);
    assert_eq!(contacts.json["contacts"][0]["first_name"], "Ada");
    assert_eq!(
        bob.get(&format!("/api/deals/{deal2}/contacts"))
            .await
            .status,
        404
    );
    let bare = new_deal(&ann, json!({"name": "No client"})).await;
    assert_eq!(
        ann.get(&format!("/api/deals/{bare}/contacts")).await.json,
        json!({"contacts": []})
    );

    // A lead converted to this deal loses the link when the deal goes.
    let lead_id = new_lead(&ann, json!({"first_name": "L", "last_name": "D"})).await;
    let converted = ann
        .post(&format!("{LEADS}/{lead_id}/convert-to-deal"), json!({}))
        .await;
    let linked_deal = converted.json["deal"]["id"].as_i64().unwrap();
    let deleted = ann.delete(&format!("{DEALS}/{linked_deal}")).await;
    assert_eq!(deleted.status, 200, "{}", deleted.json);
    assert_eq!(deleted.json["message"], "Deal deleted successfully");
    assert_eq!(ann.get(&format!("{DEALS}/{linked_deal}")).await.status, 404);
    let lead = ann.get(&format!("{LEADS}/{lead_id}")).await;
    assert_eq!(lead.json["lead"]["converted_to_deal_id"], Value::Null);
    let left: i64 = app
        .read(move |r| {
            Ok(r.query_row(
                "SELECT count(*) FROM deal_activities WHERE deal_id = ?1",
                [linked_deal],
                |x| x.get(0),
            )?)
        })
        .await;
    assert_eq!(left, 0);
}

#[tokio::test]
async fn a_deal_without_a_name_or_wrong_values_is_refused() {
    let app = app().await;
    let (ann, admin) = (app.member().await, app.admin().await);
    let reply = ann.post(DEALS, json!({})).await;
    assert_eq!(reply.status, 400, "{}", reply.json);
    assert!(reply.json["fields"]["name"].is_string(), "{}", reply.json);
    for (body, field) in [
        (json!({"name": "D", "value": "lots"}), None),
        (
            json!({"name": "D", "probability": 150}),
            Some("probability"),
        ),
        (json!({"name": "D", "probability": -1}), Some("probability")),
        (json!({"name": "D", "stage": "nowhere"}), Some("stage")),
        (json!({"name": "D", "status": "maybe"}), Some("status")),
        (
            json!({"name": "D", "currency_code": "EURO"}),
            Some("currency_code"),
        ),
        (json!({"name": "D", "client_id": 999}), Some("client_id")),
        (
            json!({"name": "D", "related_quote_id": 999}),
            Some("related_quote_id"),
        ),
        (
            json!({"name": "D", "related_project_id": 999}),
            Some("related_project_id"),
        ),
        (
            json!({"name": "D", "expected_close_date": "tomorrow"}),
            None,
        ),
        (json!({"name": "D", "owner_id": 999}), Some("owner_id")),
    ] {
        let reply = admin.post(DEALS, body).await;
        assert_eq!(reply.status, 400, "{}", reply.json);
        assert_eq!(reply.json["code"], "validation_error");
        if let Some(field) = field {
            assert!(reply.json["fields"][field].is_string(), "{}", reply.json);
        }
    }
    let id = new_deal(&ann, json!({"name": "Fine deal"})).await;
    assert_eq!(
        ann.put(&format!("{DEALS}/{id}"), json!({"name": ""}))
            .await
            .status,
        400
    );
    assert_eq!(
        ann.put(&format!("{DEALS}/{id}/stage"), json!({}))
            .await
            .status,
        400
    );
    assert_eq!(
        ann.put(&format!("{DEALS}/{id}/stage"), json!({"stage": "nowhere"}))
            .await
            .status,
        400
    );
    assert_eq!(ann.get(&format!("{DEALS}?status=maybe")).await.status, 400);
    assert_eq!(ann.get(&format!("{DEALS}?stage=nowhere")).await.status, 400);
    assert_eq!(ann.get(&format!("{DEALS}/9999")).await.status, 404);
}

#[tokio::test]
async fn the_forecast_totals_the_open_deals_of_each_stage() {
    let app = app().await;
    let (ann, bob, admin) = (app.member().await, app.member().await, app.admin().await);
    new_deal(
        &ann,
        json!({"name": "A", "stage": "prospecting", "value": 1000, "probability": 50}),
    )
    .await;
    new_deal(
        &ann,
        json!({"name": "B", "stage": "prospecting", "value": 500, "probability": 20}),
    )
    .await;
    new_deal(
        &ann,
        json!({"name": "C", "stage": "negotiation", "value": 2000, "probability": 30}),
    )
    .await;
    let won = new_deal(
        &ann,
        json!({"name": "Won", "stage": "prospecting", "value": 9000, "probability": 100}),
    )
    .await;
    ann.put(
        &format!("{DEALS}/{won}/stage"),
        json!({"stage": "closed_won"}),
    )
    .await;
    new_deal(
        &bob,
        json!({"name": "Bobs", "stage": "proposal", "value": 100, "probability": 10}),
    )
    .await;

    let reply = ann.get(&format!("{DEALS}/forecast")).await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    let forecast = &reply.json["forecast"];
    assert_eq!(forecast["open_deal_count"], 3);
    assert_eq!(forecast["total_open_value"], 3500);
    assert_eq!(forecast["total_weighted_value"], 1200);
    assert_eq!(
        forecast["by_stage"]["prospecting"],
        json!({"count": 2, "value": 1500, "weighted_value": 600})
    );
    assert_eq!(
        forecast["by_stage"]["negotiation"],
        json!({"count": 1, "value": 2000, "weighted_value": 600})
    );
    assert_eq!(
        forecast["by_stage"]["proposal"],
        json!({"count": 0, "value": 0, "weighted_value": 0})
    );
    assert!(forecast["by_stage"].get("closed_won").is_none());

    let all = admin.get(&format!("{DEALS}/forecast")).await;
    assert_eq!(all.json["forecast"]["open_deal_count"], 4);
    assert_eq!(all.json["forecast"]["total_open_value"], 3600);
    assert_eq!(all.json["forecast"]["by_stage"]["proposal"]["count"], 1);
    let bobs = bob.get(&format!("{DEALS}/forecast")).await;
    assert_eq!(bobs.json["forecast"]["open_deal_count"], 1);
    assert_eq!(bobs.json["forecast"]["total_weighted_value"], 10);
}

#[tokio::test]
async fn the_pipeline_shows_open_and_recently_closed_deals() {
    let app = app().await;
    let (ann, bob, admin) = (app.member().await, app.member().await, app.admin().await);
    let open = new_deal(&ann, json!({"name": "Open", "stage": "qualification"})).await;
    let recent = new_deal(&ann, json!({"name": "Recent won"})).await;
    ann.put(
        &format!("{DEALS}/{recent}/stage"),
        json!({"stage": "closed_won"}),
    )
    .await;
    let old = new_deal(&ann, json!({"name": "Old lost"})).await;
    ann.put(
        &format!("{DEALS}/{old}/stage"),
        json!({"stage": "closed_lost"}),
    )
    .await;
    app.write(move |tx| {
        tx.execute(
            "UPDATE deals SET closed_at = '2026-01-01T10:00:00Z' WHERE id = ?1",
            [old],
        )?;
        Ok(())
    })
    .await;
    new_deal(&bob, json!({"name": "Bobs"})).await;

    let reply = ann.get(&format!("{DEALS}/pipeline")).await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    let names: Vec<&str> = reply.json["deals"]
        .as_array()
        .unwrap()
        .iter()
        .map(|d| d["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, ["Open", "Recent won"]);
    assert_eq!(reply.json["deals"][0]["id"], open);
    assert_eq!(
        ann.get(&format!("{DEALS}/pipeline?owner={}", ann.user_id))
            .await
            .json["deals"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    assert_eq!(
        bob.get(&format!("{DEALS}/pipeline")).await.json["deals"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    let all = admin
        .get(&format!("{DEALS}/pipeline?owner={}", ann.user_id))
        .await;
    assert_eq!(all.json["deals"].as_array().unwrap().len(), 2);
}

#[tokio::test]
async fn the_lead_sources_are_counted_and_averaged() {
    let app = app().await;
    let (ann, bob, admin) = (app.member().await, app.member().await, app.admin().await);
    new_lead(
        &ann,
        json!({"first_name": "A", "last_name": "B", "source": "website", "estimated_value": 100, "score": 10}),
    )
    .await;
    new_lead(
        &ann,
        json!({"first_name": "C", "last_name": "D", "source": "website", "estimated_value": 200, "score": 30}),
    )
    .await;
    new_lead(
        &ann,
        json!({"first_name": "E", "last_name": "F", "source": "referral", "score": 15}),
    )
    .await;
    new_lead(&ann, json!({"first_name": "G", "last_name": "H"})).await;
    new_lead(
        &bob,
        json!({"first_name": "I", "last_name": "J", "source": "website", "estimated_value": 999}),
    )
    .await;

    let reply = ann.get(&format!("{LEADS}/analytics/sources")).await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    assert_eq!(reply.json["total_leads"], 4);
    let sources = reply.json["sources"].as_array().unwrap();
    assert_eq!(sources[0]["source"], "website");
    assert_eq!(sources[0]["count"], 2);
    assert_eq!(sources[0]["estimated_value_total"], 300);
    assert_eq!(sources[0]["average_score"], 20);
    let referral = sources.iter().find(|s| s["source"] == "referral").unwrap();
    assert_eq!(referral["count"], 1);
    assert_eq!(referral["estimated_value_total"], 0);
    assert_eq!(referral["average_score"], 15);
    let unknown = sources.iter().find(|s| s["source"] == "unknown").unwrap();
    assert_eq!(unknown["count"], 1);
    assert_eq!(unknown["estimated_value_total"], 0);

    let all = admin.get(&format!("{LEADS}/analytics/sources")).await;
    assert_eq!(all.json["total_leads"], 5);
    let website = all.json["sources"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["source"] == "website")
        .unwrap();
    assert_eq!(website["count"], 3);
    assert_eq!(website["estimated_value_total"], 1299);
    assert_eq!(website["average_score"], 13.33);
    let bobs = bob.get(&format!("{LEADS}/analytics/sources")).await;
    assert_eq!(bobs.json["total_leads"], 1);
}

#[tokio::test]
async fn email_threads_of_a_lead_and_a_deal_are_listed() {
    let app = app().await;
    let (ann, bob) = (app.member().await, app.member().await);
    let lead = new_lead(&ann, json!({"first_name": "L", "last_name": "One"})).await;
    let deal = new_deal(&ann, json!({"name": "D One"})).await;
    let now = "2026-03-01T09:00:00Z".to_owned();
    app.write(move |tx| {
        tx.execute(
            "INSERT INTO email_threads (provider, external_thread_id, subject, snippet, participants, lead_id, last_message_at, created_at, updated_at)
             VALUES ('gmail', 't1', 'First', 'Hello there', '[\"a@example.test\"]', ?1, '2026-03-02T09:00:00Z', ?2, ?2)",
            params![lead, now],
        )?;
        let thread_one = tx.last_insert_rowid();
        tx.execute(
            "INSERT INTO email_messages (thread_id, external_message_id, from_address, subject, body_text, sent_at, created_at)
             VALUES (?1, 'm1', 'a@example.test', 'First', 'Hello', '2026-03-02T09:00:00Z', ?2)",
            params![thread_one, now],
        )?;
        tx.execute(
            "INSERT INTO email_threads (provider, external_thread_id, subject, snippet, participants, lead_id, last_message_at, created_at, updated_at)
             VALUES ('outlook', 't2', 'Second', 'Later', '[\"b@example.test\"]', ?1, '2026-03-03T09:00:00Z', ?2, ?2)",
            params![lead, now],
        )?;
        tx.execute(
            "INSERT INTO email_threads (provider, external_thread_id, subject, snippet, participants, deal_id, last_message_at, created_at, updated_at)
             VALUES ('gmail', 't3', 'Deal thread', 'Deal', '[]', ?1, '2026-03-02T10:00:00Z', ?2, ?2)",
            params![deal, now],
        )?;
        Ok(())
    })
    .await;

    let reply = ann.get(&format!("{LEADS}/{lead}/email-threads")).await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    let threads = reply.json["email_threads"].as_array().unwrap();
    assert_eq!(threads.len(), 2);
    assert_eq!(threads[0]["external_thread_id"], "t2");
    assert_eq!(threads[0]["provider"], "outlook");
    assert_eq!(threads[0]["participants"], json!(["b@example.test"]));
    assert_eq!(threads[0]["lead_id"], lead);
    assert_eq!(threads[1]["external_thread_id"], "t1");
    assert_eq!(threads[1]["message_count"], 1);
    assert_eq!(threads[1]["snippet"], "Hello there");
    assert_eq!(
        bob.get(&format!("{LEADS}/{lead}/email-threads"))
            .await
            .status,
        404
    );

    let reply = ann.get(&format!("{DEALS}/{deal}/email-threads")).await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    let threads = reply.json["email_threads"].as_array().unwrap();
    assert_eq!(threads.len(), 1);
    assert_eq!(threads[0]["subject"], "Deal thread");
    assert_eq!(threads[0]["deal_id"], deal);
    assert_eq!(
        bob.get(&format!("{DEALS}/{deal}/email-threads"))
            .await
            .status,
        404
    );
}

#[tokio::test]
async fn the_crm_doors_are_closed_without_sign_in_key_scope_or_module() {
    let app = app().await;
    let ann = app.member().await;
    assert_eq!(app.anonymous().get(LEADS).await.status, 401);
    assert_eq!(app.anonymous().get(DEALS).await.status, 401);
    let reader = app.api_key(&ann, &["read:leads"]).await;
    assert_eq!(reader.get(LEADS).await.status, 200);
    assert_eq!(
        reader
            .post(LEADS, json!({"first_name": "A", "last_name": "B"}))
            .await
            .status,
        403
    );
    let deals = app.api_key(&ann, &["read:deals"]).await;
    assert_eq!(deals.get(DEALS).await.status, 200);
    assert_eq!(deals.post(DEALS, json!({"name": "D"})).await.status, 403);
    assert_eq!(deals.get(LEADS).await.status, 403);
    let users = app.api_key(&ann, &["read:users"]).await;
    assert_eq!(
        users.get("/api/v1/gamification/leaderboard").await.status,
        200
    );
    let projects = app.api_key(&ann, &["read:projects"]).await;
    assert_eq!(projects.get(LEADS).await.status, 403);
    assert_eq!(
        ann.clone()
            .without_header("x-twb")
            .post(LEADS, json!({"first_name": "A", "last_name": "B"}))
            .await
            .status,
        403
    );

    set_disabled_modules(&app, &["leads"]).await;
    let off = ann.get(LEADS).await;
    assert_eq!(
        (off.status, off.json["code"].as_str()),
        (403, Some("module_disabled"))
    );
    assert_eq!(ann.get(DEALS).await.status, 200);
    set_disabled_modules(&app, &["deals"]).await;
    let off = ann.get(DEALS).await;
    assert_eq!(
        (off.status, off.json["code"].as_str()),
        (403, Some("module_disabled"))
    );
    set_disabled_modules(&app, &["gamification"]).await;
    let off = ann.get("/api/v1/gamification/leaderboard").await;
    assert_eq!(
        (off.status, off.json["code"].as_str()),
        (403, Some("module_disabled"))
    );
}

#[tokio::test]
async fn the_leaderboard_ranks_time_tracked_work_and_the_job_recalculates_it() {
    let app = app().await;
    let (ann, bob, admin) = (app.member().await, app.member().await, app.admin().await);
    let (ann_id, bob_id, admin_id) = (ann.user_id, bob.user_id, admin.user_id);
    app.write(move |tx| {
        let now = tx.now();
        let insert = |user: i64, start: &str, end: Option<&str>, seconds: i64| -> twb_core::Result<()> {
            tx.execute(
                "INSERT INTO time_entries (user_id, work_date, start_time, end_time, duration_seconds, billable, created_at, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, 1, ?6, ?6)",
                params![user, &start[..10], start, end, seconds, now],
            )?;
            Ok(())
        };
        insert(ann_id, "2026-03-03T09:00:00Z", Some("2026-03-03T11:00:00Z"), 7200)?;
        insert(ann_id, "2026-03-04T09:00:00Z", Some("2026-03-04T10:30:00Z"), 5400)?;
        insert(bob_id, "2026-03-03T09:00:00Z", Some("2026-03-03T10:00:00Z"), 3600)?;
        // Last week and a running timer do not count for the tracked hours.
        insert(bob_id, "2026-02-25T09:00:00Z", Some("2026-02-25T14:00:00Z"), 18000)?;
        insert(bob_id, "2026-03-04T09:00:00Z", None, 14400)?;
        Ok(())
    })
    .await;

    let reply = ann.get("/api/v1/gamification/leaderboard").await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    let board = &reply.json["leaderboard"];
    assert_eq!(board["name"], "Weekly Hours");
    assert_eq!(board["leaderboard_type"], "time_tracked");
    assert_eq!(board["period"], "weekly");
    assert_eq!(board["scope"], "global");
    assert_eq!(board["is_active"], true);
    let entries = reply.json["entries"].as_array().unwrap();
    assert_eq!(entries.len(), 2);
    assert_eq!(entries[0]["rank"], 1);
    assert_eq!(entries[0]["user_id"], ann.user_id);
    assert_eq!(entries[0]["score"], 3.5);
    assert_eq!(entries[0]["period_start"], "2026-03-02T00:00:00Z");
    assert_eq!(entries[0]["period_end"], "2026-03-08T23:59:59Z");
    assert_eq!(entries[0]["user"]["id"], ann.user_id);
    assert_eq!(entries[0]["user"]["username"], ann.username);
    assert_eq!(entries[0]["user"]["display_name"], ann.username);
    assert_eq!(entries[0]["user"]["avatar_url"], Value::Null);
    assert_eq!(entries[1]["rank"], 2);
    assert_eq!(entries[1]["user_id"], bob.user_id);
    assert_eq!(entries[1]["score"], 1);

    let one = ann.get("/api/v1/gamification/leaderboard?limit=1").await;
    assert_eq!(one.json["entries"].as_array().unwrap().len(), 1);
    let none = ann
        .get("/api/v1/gamification/leaderboard?board_id=999")
        .await;
    assert_eq!(none.json, json!({"leaderboard": null, "entries": []}));

    // The other kinds of boards count their own score; the default board is the only seed.
    let boards: Vec<(i64, String)> = app
        .read(|r| {
            let mut q = r.prepare("SELECT id, name FROM leaderboards ORDER BY id")?;
            Ok(q.query_map([], |x| Ok((x.get(0)?, x.get(1)?)))?
                .collect::<twb_core::rusqlite::Result<_>>()?)
        })
        .await;
    assert_eq!(boards.len(), 1);
    app.write(move |tx| {
        let now = tx.now();
        tx.execute(
            "INSERT INTO leaderboards (name, leaderboard_type, period, scope, is_active, created_at, updated_at)
             VALUES ('Tasks', 'tasks_completed', 'weekly', 'global', 1, ?1, ?1),
                    ('Points', 'points', 'weekly', 'global', 1, ?1, ?1),
                    ('Streak', 'streak', 'weekly', 'global', 1, ?1, ?1),
                    ('Projects', 'projects_completed', 'weekly', 'global', 1, ?1, ?1),
                    ('Daily hours', 'time_tracked', 'daily', 'global', 1, ?1, ?1),
                    ('Off', 'time_tracked', 'weekly', 'global', 0, ?1, ?1)",
            [now],
        )?;
        tx.execute(
            "INSERT INTO clients (name, created_at, updated_at) VALUES ('Board client', ?1, ?1)",
            [now],
        )?;
        let client = tx.last_insert_rowid();
        tx.execute(
            "INSERT INTO projects (name, client_id, status, created_at, updated_at)
             VALUES ('Archived', ?1, 'archived', ?2, '2026-03-02T09:00:00Z')",
            params![client, now],
        )?;
        let project = tx.last_insert_rowid();
        tx.execute(
            "INSERT INTO tasks (project_id, name, status, created_by, created_at, updated_at)
             VALUES (?1, 'Done task', 'done', ?2, ?3, '2026-03-03T09:00:00Z')",
            params![project, admin_id, now],
        )?;
        let task = tx.last_insert_rowid();
        tx.execute(
            "INSERT INTO task_assignees (task_id, user_id, created_at) VALUES (?1, ?2, ?3)",
            params![task, ann_id, now],
        )?;
        tx.execute(
            "UPDATE time_entries SET project_id = ?1 WHERE user_id = ?2 AND duration_seconds = 5400",
            params![project, ann_id],
        )?;
        tx.execute(
            "INSERT INTO badges (name, badge_type, criteria, points, created_at, updated_at)
             VALUES ('Starter', 'achievement', '{}', 50, ?1, ?1)",
            [now],
        )?;
        let badge_id: i64 = tx.query_row("SELECT id FROM badges WHERE name = 'Starter'", [], |x| x.get(0))?;
        tx.execute(
            "INSERT INTO user_badges (user_id, badge_id, earned_at, progress) VALUES (?1, ?2, '2026-03-03T10:00:00Z', 100)",
            params![ann_id, badge_id],
        )?;
        Ok(())
    })
    .await;
    let boards: Vec<(i64, String)> = app
        .read(|r| {
            let mut q = r.prepare("SELECT id, name FROM leaderboards ORDER BY id")?;
            Ok(q.query_map([], |x| Ok((x.get(0)?, x.get(1)?)))?
                .collect::<twb_core::rusqlite::Result<_>>()?)
        })
        .await;
    let id_of = |name: &str| boards.iter().find(|(_, n)| n == name).unwrap().0;

    let tasks = ann
        .get(&format!(
            "/api/v1/gamification/leaderboard?board_id={}",
            id_of("Tasks")
        ))
        .await;
    assert_eq!(
        tasks.json["entries"][0]["user_id"], ann.user_id,
        "{}",
        tasks.json
    );
    assert_eq!(tasks.json["entries"][0]["score"], 1);
    let points = ann
        .get(&format!(
            "/api/v1/gamification/leaderboard?board_id={}",
            id_of("Points")
        ))
        .await;
    assert_eq!(
        points.json["entries"][0]["user_id"], ann.user_id,
        "{}",
        points.json
    );
    assert_eq!(points.json["entries"][0]["score"], 50);
    let streak = ann
        .get(&format!(
            "/api/v1/gamification/leaderboard?board_id={}",
            id_of("Streak")
        ))
        .await;
    let entries = streak.json["entries"].as_array().unwrap();
    assert_eq!(entries.len(), 3);
    let score_of =
        |user: i64| entries.iter().find(|e| e["user_id"] == user).unwrap()["score"].clone();
    assert_eq!(score_of(ann.user_id), 2);
    assert_eq!(score_of(bob.user_id), 2);
    assert_eq!(score_of(admin.user_id), 0);
    let projects_board = ann
        .get(&format!(
            "/api/v1/gamification/leaderboard?board_id={}",
            id_of("Projects")
        ))
        .await;
    assert_eq!(
        projects_board.json["entries"][0]["user_id"], ann.user_id,
        "{}",
        projects_board.json
    );
    assert_eq!(projects_board.json["entries"][0]["score"], 1);
    let daily = ann
        .get(&format!(
            "/api/v1/gamification/leaderboard?board_id={}",
            id_of("Daily hours")
        ))
        .await;
    assert_eq!(daily.json["entries"][0]["user_id"], ann.user_id);
    assert_eq!(daily.json["entries"][0]["score"], 1.5);
    assert_eq!(
        daily.json["entries"][0]["period_start"],
        "2026-03-04T00:00:00Z"
    );

    // The job recalculates the active boards; running it twice gives the same entries and the
    // inactive board stays empty.
    let off_id = id_of("Off");
    let weekly_id = id_of("Weekly Hours");
    app.write(move |tx| {
        tx.execute("DELETE FROM leaderboard_entries", [])?;
        Ok(())
    })
    .await;
    app.run_job("recalculate_gamification_leaderboards").await;
    app.run_job("recalculate_gamification_leaderboards").await;
    let (weekly_rows, off_rows): (i64, i64) = app
        .read(move |r| {
            let weekly: i64 = r.query_row(
                "SELECT count(*) FROM leaderboard_entries WHERE leaderboard_id = ?1 AND rank IN (1, 2)",
                [weekly_id],
                |x| x.get(0),
            )?;
            let off: i64 = r.query_row(
                "SELECT count(*) FROM leaderboard_entries WHERE leaderboard_id = ?1",
                [off_id],
                |x| x.get(0),
            )?;
            Ok((weekly, off))
        })
        .await;
    assert_eq!(weekly_rows, 2);
    assert_eq!(off_rows, 0);
    let again = ann.get("/api/v1/gamification/leaderboard").await;
    assert_eq!(again.json["entries"].as_array().unwrap().len(), 2);
    assert_eq!(again.json["entries"][0]["score"], 3.5);
}

#[tokio::test]
async fn each_person_sets_the_own_crm_menu_entries() {
    let app = app().await;
    let (ann, bob) = (app.member().await, app.manager().await);
    let page = "/api/v1/settings/crm";
    assert_eq!(
        ann.get(page).await.json,
        json!({"ui_show_deals": true, "ui_show_leads": true})
    );
    assert_eq!(
        ann.put(
            page,
            json!({"ui_show_deals": false, "ui_show_leads": false})
        )
        .await
        .json,
        json!({"ui_show_deals": false, "ui_show_leads": false})
    );
    assert_eq!(
        bob.get(page).await.json,
        json!({"ui_show_deals": true, "ui_show_leads": true})
    );
}

#[tokio::test]
async fn crm_options_lists_the_sent_quotes_through_the_quotes_area() {
    let app = app().await;
    let admin = app.admin().await;
    let uid = admin.user_id;
    app.write(move |tx| {
        let now = tx.now();
        tx.execute(
            "INSERT INTO clients (id, name, status, created_at, updated_at) VALUES (1, 'Acme', 'active', ?1, ?1)",
            [now],
        )?;
        tx.execute(
            "INSERT INTO quotes (id, quote_number, client_id, title, status, created_by, created_at, updated_at)
             VALUES (1, 'Q-1', 1, 'Old sent', 'sent', ?1, '2026-03-01T08:00:00Z', '2026-03-01T08:00:00Z'),
                    (2, 'Q-2', 1, 'New sent', 'sent', ?1, '2026-03-03T08:00:00Z', '2026-03-03T08:00:00Z'),
                    (3, 'Q-3', 1, 'Draft', 'draft', ?1, '2026-03-04T08:00:00Z', '2026-03-04T08:00:00Z')",
            [uid],
        )?;
        Ok(())
    })
    .await;
    let reply = admin.get("/api/v1/crm/options").await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    assert_eq!(
        reply.json["quotes"],
        json!([
            {"id": 2, "quote_number": "Q-2", "title": "New sent"},
            {"id": 1, "quote_number": "Q-1", "title": "Old sent"},
        ]),
        "{}",
        reply.json
    );
    // The quotes area's own query gives the same rows.
    let direct = app.read(twb_quotes::store::sent_choices).await;
    let direct: Vec<(i64, String)> = direct.into_iter().map(|q| (q.id, q.quote_number)).collect();
    assert_eq!(direct, vec![(2, "Q-2".to_owned()), (1, "Q-1".to_owned())]);
}
