//! fix20: the private bill link needs see_prices, the client gets it in the mail, and a person
//! without see_prices sends only to the client's saved addresses.

use twb_core::rusqlite::params;
use twb_core::serde_json::{Value, json};
use twb_core::testing::{Client, TestApp};

const BASE: &str = "/api/v1/invoices";

async fn app() -> TestApp {
    let app = TestApp::new(vec![
        twb_settings::area(),
        twb_users::area(),
        twb_taxes::area(),
        twb_entities::area(),
        twb_approvals::area(),
        twb_clients::area(),
        twb_prices::area(),
        twb_expenses::area(),
        twb_stock::area(),
        twb_bills::area(),
    ])
    .await;
    app.write(|tx| {
        tx.execute(
            "INSERT INTO clients (id, name, email, created_at, updated_at, custom_fields)
             VALUES (1, 'Acme', 'pay@acme.test', '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z', NULL)",
            [],
        )?;
        Ok(())
    })
    .await;
    app
}

async fn make_bill(who: &Client) -> i64 {
    let reply = who
        .post(
            BASE,
            json!({
                "client_id": 1,
                "tax_rate": "0",
                "lines": [{"description": "Work", "quantity": "1", "unit_price": "100"}]
            }),
        )
        .await;
    assert_eq!(reply.status, 201, "{}", reply.json);
    let id = reply.json["invoice"]["id"].as_i64().expect("id");
    let sent = who
        .post(
            &format!("{BASE}/{id}/status"),
            json!({"new_status": "sent"}),
        )
        .await;
    assert_eq!(sent.status, 200, "{}", sent.json);
    id
}

async fn send_as_member(
    app: &TestApp,
    member: &Client,
    bill: i64,
    body: Value,
) -> twb_core::testing::Reply {
    let uid = member.user_id;
    app.write(move |tx| {
        tx.execute(
            "UPDATE invoices SET created_by = ?1 WHERE id = ?2",
            params![uid, bill],
        )?;
        Ok(())
    })
    .await;
    member
        .post(&format!("{BASE}/{bill}/send-email"), body)
        .await
}

#[tokio::test]
async fn the_private_link_doors_need_see_prices_and_the_sender_never_sees_the_link() {
    let app = app().await;
    let admin = app.admin().await;
    let member = app.member().await;
    let bill = make_bill(&admin).await;
    let link_path = format!("{BASE}/{bill}/link");
    let made = admin.post(&link_path, json!({})).await;
    assert_eq!(made.status, 200, "{}", made.json);
    let token = made.json["link"]["token"].as_str().unwrap().to_owned();

    app.write(move |tx| {
        tx.execute(
            "UPDATE invoices SET created_by = ?1 WHERE id = ?2",
            params![member.user_id, bill],
        )?;
        Ok(())
    })
    .await;
    assert_eq!(member.get(&link_path).await.status, 403);
    assert_eq!(member.post(&link_path, json!({})).await.status, 403);
    let detail = member.get(&format!("{BASE}/{bill}")).await;
    assert_eq!(detail.status, 200, "{}", detail.json);
    assert!(detail.json["invoice"]["link"].is_null(), "{}", detail.json);
    assert!(!detail.json.to_string().contains(&token));

    // The client's saved address works and gets the link.
    let sent = member
        .post(&format!("{BASE}/{bill}/send-email"), json!({}))
        .await;
    assert_eq!(sent.status, 200, "{}", sent.json);
    assert!(!sent.json.to_string().contains(&token));
    let mails = app.mails().await;
    let mail = mails.last().expect("mail");
    assert_eq!(mail.to, vec!["pay@acme.test".to_owned()]);
    assert!(mail.text.contains(&token), "{}", mail.text);
    assert!(mail.html.as_deref().unwrap_or("").contains(&token));

    // A saved contact address works too.
    let member_id = member.user_id;
    app.write(move |tx| {
        tx.execute(
            "INSERT INTO contacts (client_id, first_name, last_name, email, created_by, created_at, updated_at)
             VALUES (1, 'Sam', 'Contact', 'contact@acme.test', ?1, ?2, ?2)",
            params![member_id, tx.now()],
        )?;
        Ok(())
    })
    .await;
    let contact = member
        .post(
            &format!("{BASE}/{bill}/send-email"),
            json!({"recipient_email": "contact@acme.test"}),
        )
        .await;
    assert_eq!(contact.status, 200, "{}", contact.json);

    // Any other address is refused.
    let arbitrary = member
        .post(
            &format!("{BASE}/{bill}/send-email"),
            json!({"recipient_email": "elsewhere@example.test"}),
        )
        .await;
    assert_eq!(arbitrary.status, 403, "{}", arbitrary.json);

    // A resend cannot go round the rule to an old arbitrary address.
    let admin_other = admin
        .post(
            &format!("{BASE}/{bill}/send-email"),
            json!({"recipient_email": "elsewhere@example.test"}),
        )
        .await;
    assert_eq!(admin_other.status, 200, "{}", admin_other.json);
    let history = member.get(&format!("{BASE}/{bill}/email-history")).await;
    let history_text = history.json.to_string();
    assert!(!history_text.contains(&token), "{history_text}");
    let mail_id = history.json["emails"]
        .as_array()
        .unwrap()
        .iter()
        .find(|m| m["recipient_email"] == "elsewhere@example.test")
        .unwrap()["id"]
        .as_i64()
        .unwrap();
    let resent = member
        .post(&format!("{BASE}/{bill}/resend-email/{mail_id}"), json!({}))
        .await;
    assert_eq!(resent.status, 403, "{}", resent.json);
}

#[tokio::test]
async fn a_bill_mail_makes_the_private_link_for_the_client_when_there_is_none() {
    let app = app().await;
    let admin = app.admin().await;
    let member = app.member().await;
    let bill = make_bill(&admin).await;
    let sent = send_as_member(&app, &member, bill, json!({})).await;
    assert_eq!(sent.status, 200, "{}", sent.json);
    let mails = app.mails().await;
    let mail = mails.last().expect("mail");
    assert!(mail.text.contains("/public/bills/"), "{}", mail.text);
    let path = mail
        .text
        .split("/public/bills/")
        .nth(1)
        .and_then(|s| s.split_whitespace().next())
        .expect("token in the mail")
        .trim_end_matches(|c: char| !c.is_ascii_alphanumeric() && c != '-' && c != '_')
        .to_owned();
    let public = app
        .anonymous()
        .get(&format!("/api/v1/public/bills/{path}"))
        .await;
    assert_eq!(public.status, 200, "{}", public.json);
    // The sender still does not see the link.
    let link = member.get(&format!("{BASE}/{bill}/link")).await;
    assert_eq!(link.status, 403);
    let detail = member.get(&format!("{BASE}/{bill}")).await;
    assert!(!detail.json.to_string().contains(&path), "{}", detail.json);
}

#[tokio::test]
async fn a_grouped_bill_line_rounds_once_like_the_old_program() {
    // Old: InvoiceItem.line_net = quantity * unit_price (app/models/invoice.py:756) and
    // app/utils/invoice_time_entry_items.py:34 round_quantity per entry; a grouped line has the
    // summed hours as quantity and rounds its amount once. billable_money rounds each hour.
    let app = app().await;
    let admin = app.admin().await;
    let uid = admin.user_id;
    let (pid, cid) = app
        .write(move |tx| {
            let now = tx.now();
            tx.execute(
                "UPDATE clients SET default_hourly_rate = NULL WHERE id = 1",
                [],
            )?;
            tx.execute(
                "INSERT INTO projects (name, client_id, status, billable, hourly_rate, created_at, updated_at)
                 VALUES ('Web', 1, 'active', 1, 333350, ?1, ?1)",
                params![now],
            )?;
            let pid = tx.last_insert_rowid();
            for start in ["08", "09"] {
                let day = "2026-02-10";
                tx.execute(
                    "INSERT INTO time_entries (user_id, project_id, client_id, work_date, start_time, end_time,
                       duration_seconds, billable, notes, created_at, updated_at)
                     VALUES (?1, ?2, 1, ?3, ?4, ?5, 3600, 1, 'work', ?6, ?6)",
                    params![
                        uid,
                        pid,
                        day,
                        format!("{day}T{start}:00:00Z"),
                        format!("{day}T{start}:59:00Z"),
                        now
                    ],
                )?;
            }
            Ok((pid, 1_i64))
        })
        .await;
    let _ = cid;
    let reply = admin
        .post(
            "/api/v1/invoices/from-work",
            json!({"client_id": 1, "project_ids": [pid], "hours_layout": "project", "tax_rate": "0"}),
        )
        .await;
    assert_eq!(reply.status, 201, "{}", reply.json);
    assert_eq!(
        reply.json["invoice"]["subtotal"].as_f64(),
        Some(66.67),
        "{}",
        reply.json
    );
    let billable = app
        .read(move |r| twb_prices::money::project_billable_money(r, pid, false))
        .await;
    assert_eq!(billable, twb_core::Dec4::parse("66.68").unwrap());
}
