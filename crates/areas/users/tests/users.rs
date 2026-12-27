use serde_json::{Value, json};
use twb_core::axum::http::Method;
use twb_core::testing::{Client, Reply, TestApp};
use twb_core::{Instant, auth};

const USERS: &str = "/api/v1/users";

async fn app() -> TestApp {
    TestApp::new(vec![
        twb_users::area(),
        twb_apikeys::area(),
        twb_prices::area(),
    ])
    .await
}

fn cookie_of(reply: &Reply) -> String {
    reply.headers["set-cookie"]
        .to_str()
        .unwrap()
        .split(';')
        .next()
        .unwrap()
        .to_owned()
}

async fn create_user(admin: &Client, body: Value) -> i64 {
    let reply = admin.post(USERS, body).await;
    assert_eq!(reply.status, 201, "{}", reply.json);
    reply.json["user"]["id"].as_i64().unwrap()
}

async fn sign_in(app: &TestApp, username: &str, password: &str) -> Client {
    let reply = app
        .anonymous()
        .post(
            "/api/v1/auth/login",
            json!({"username": username, "password": password}),
        )
        .await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    let mut client = app.anonymous().with_header("cookie", cookie_of(&reply));
    client.user_id = reply.json["user"]["id"].as_i64().unwrap();
    client.username = username.to_owned();
    client
}

async fn set_password(app: &TestApp, user_id: i64, password: &str) {
    let hash = auth::hash_password(password).unwrap();
    app.write(move |tx| {
        tx.execute(
            "UPDATE users SET password_hash = ?1 WHERE id = ?2",
            twb_core::rusqlite::params![hash, user_id],
        )?;
        Ok(())
    })
    .await;
}

async fn set_cost_rate(app: &TestApp, user_id: i64, raw: i64) {
    app.write(move |tx| {
        tx.execute(
            "INSERT INTO user_cost_rates (user_id, cost_rate, start_date, created_at, updated_at) VALUES (?1, ?2, NULL, ?3, ?3)",
            twb_core::rusqlite::params![user_id, raw, tx.now()],
        )?;
        Ok(())
    })
    .await;
}

fn code_at(secret: &str, unix: i64) -> String {
    let bytes = twb_users::totp::base32_decode(secret).unwrap();
    twb_users::totp::code_at(&bytes, (unix / 30) as u64).unwrap()
}

fn now_unix() -> i64 {
    Instant::parse("2026-03-04T10:00:00Z").unwrap().unix()
}

// ---------------------------------------------------------------- line 92: prices and costs

#[tokio::test]
async fn the_role_seed_gives_admin_and_manager_both_money_permissions_but_not_a_member() {
    let app = app().await;
    let admin = app.admin().await;
    let manager = app.manager().await;
    let member = app.member().await;
    let names = |value: &Value| -> Vec<String> {
        value["permissions"]
            .as_array()
            .unwrap()
            .iter()
            .map(|p| p["name"].as_str().unwrap().to_owned())
            .collect()
    };
    for (client, both) in [(&admin, true), (&manager, true), (&member, false)] {
        let reply = client
            .get(&format!("{USERS}/{}/permissions", client.user_id))
            .await;
        assert_eq!(reply.status, 200, "{}", reply.json);
        let list = names(&reply.json);
        assert_eq!(list.contains(&"see_prices".to_owned()), both);
        assert_eq!(list.contains(&"see_costs".to_owned()), both);
    }
    let custom = app.with_permissions(&["see_prices"]).await;
    let reply = custom
        .get(&format!("{USERS}/{}/permissions", custom.user_id))
        .await;
    let list = names(&reply.json);
    assert!(list.contains(&"see_prices".to_owned()) && !list.contains(&"see_costs".to_owned()));
}

#[tokio::test]
async fn hidden_costs_stay_hidden_in_list_row_sort_search_and_files() {
    let app = app().await;
    let admin = app.admin().await;
    let id = create_user(
        &admin,
        json!({"username": "coster", "password": "a-test-password", "role": "user", "full_name": "Cost Person"}),
    )
    .await;
    set_cost_rate(&app, id, 1_234_500).await; // 123.45
    let viewer = app.with_permissions(&["view_users"]).await;
    let with_cost = app.with_permissions(&["view_users", "see_costs"]).await;

    // one row
    let row = viewer.get(&format!("{USERS}/{id}")).await;
    assert_eq!(row.status, 200, "{}", row.json);
    assert!(row.json["user"]["cost_rate"].is_null(), "{}", row.json);
    assert!(
        row.json["cost_rates"][0]["cost_rate"].is_null(),
        "{}",
        row.json
    );
    let row = with_cost.get(&format!("{USERS}/{id}")).await;
    assert_eq!(row.json["user"]["cost_rate"], json!(123.45));
    assert_eq!(row.json["cost_rates"][0]["cost_rate"], json!(123.45));

    // list
    let list = viewer.get(USERS).await;
    assert_eq!(list.status, 200, "{}", list.json);
    for item in list.json["items"].as_array().unwrap() {
        assert!(item["cost_rate"].is_null(), "{}", item);
    }
    let list = with_cost.get(USERS).await;
    let coster = list.json["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|u| u["id"] == json!(id))
        .unwrap();
    assert_eq!(coster["cost_rate"], json!(123.45));

    // sorting
    let refused = viewer.get(&format!("{USERS}?sort=cost_rate")).await;
    assert_eq!(refused.status, 400);
    assert!(refused.json["fields"]["sort"].is_string());
    let sorted = with_cost.get(&format!("{USERS}?sort=-cost_rate")).await;
    assert_eq!(sorted.status, 200, "{}", sorted.json);
    assert_eq!(sorted.json["items"][0]["id"], json!(id));

    // search never looks at the cost
    for who in [&viewer, &with_cost] {
        let found = who.get(&format!("{USERS}?q=123.45")).await;
        assert_eq!(found.status, 200);
        assert_eq!(found.json["total"], 0);
    }
    let found = viewer.get(&format!("{USERS}?q=cost")).await;
    assert_eq!(found.json["total"], 1);

    // CSV
    let csv = viewer.get(&format!("{USERS}/export?format=csv")).await;
    assert_eq!(csv.status, 200);
    let text = csv.text();
    assert!(
        text.contains("Username") && text.contains("coster"),
        "{text}"
    );
    assert!(
        !text.contains("123.45") && !text.contains("Cost per hour"),
        "{text}"
    );
    let csv = with_cost.get(&format!("{USERS}/export?format=csv")).await;
    let text = csv.text();
    assert!(
        text.contains("Cost per hour") && text.contains("123.45"),
        "{text}"
    );

    // JSON export
    let json_out = viewer.get(&format!("{USERS}/export?format=json")).await;
    assert!(!json_out.text().contains("123.45") && !json_out.text().contains("cost_rate"));
    let json_out = with_cost.get(&format!("{USERS}/export?format=json")).await;
    assert!(json_out.text().contains("123.45"));

    // Excel: the two workbooks differ, and the hidden one has no cost.
    let hidden_xlsx = viewer.get(&format!("{USERS}/export?format=xlsx")).await;
    let shown_xlsx = with_cost.get(&format!("{USERS}/export?format=xlsx")).await;
    assert_eq!(hidden_xlsx.status, 200);
    assert!(hidden_xlsx.body.starts_with(b"PK"), "not an xlsx file");
    assert_eq!(shown_xlsx.status, 200);
    assert!(shown_xlsx.body.starts_with(b"PK"));
    assert_ne!(hidden_xlsx.body, shown_xlsx.body);
}

// ---------------------------------------------------------------- people

#[tokio::test]
async fn a_person_is_made_edited_archived_and_restored() {
    let app = app().await;
    let admin = app.admin().await;
    let id = create_user(
        &admin,
        json!({"username": "Newbie", "password": "a-test-password", "role": "user", "full_name": "New Person", "email": "new@example.test"}),
    )
    .await;
    let row = admin.get(&format!("{USERS}/{id}")).await;
    assert_eq!(row.status, 200, "{}", row.json);
    assert_eq!(row.json["user"]["username"], "newbie");
    assert_eq!(row.json["user"]["roles"][0]["name"], "user");
    assert_eq!(row.json["has_password"], true);

    // the new person signs in
    let newbie = sign_in(&app, "newbie", "a-test-password").await;

    // edit
    let edited = admin
        .put(
            &format!("{USERS}/{id}"),
            json!({"full_name": "Changed Name", "email": "changed@example.test"}),
        )
        .await;
    assert_eq!(edited.status, 200, "{}", edited.json);
    assert_eq!(edited.json["user"]["full_name"], "Changed Name");

    // hours of the person before archiving
    app.write(move |tx| {
        tx.execute(
            "INSERT INTO time_entries (user_id, work_date, start_time, end_time, duration_seconds, created_at, updated_at)
             VALUES (?1, '2026-03-02', '2026-03-02T08:00:00Z', '2026-03-02T10:00:00Z', 7200, ?2, ?2)",
            twb_core::rusqlite::params![id, tx.now()],
        )?;
        Ok(())
    })
    .await;
    let before = admin.get(&format!("{USERS}/stats")).await.json["total_hours"].clone();

    // archive
    let archived = admin
        .post(&format!("{USERS}/{id}/archive"), json!({}))
        .await;
    assert_eq!(archived.status, 200, "{}", archived.json);
    assert_eq!(archived.json["user"]["is_active"], false);
    // no sign-in
    assert_eq!(newbie.get("/api/v1/profile").await.status, 401);
    let reply = app
        .anonymous()
        .post(
            "/api/v1/auth/login",
            json!({"username": "newbie", "password": "a-test-password"}),
        )
        .await;
    assert_eq!(reply.status, 401);
    // not in choice lists
    let choices = admin.get(&format!("{USERS}/choices")).await;
    assert!(
        !choices.json["items"]
            .as_array()
            .unwrap()
            .iter()
            .any(|u| u["id"] == json!(id)),
        "{}",
        choices.json
    );
    // hours stay
    let after = admin.get(&format!("{USERS}/stats")).await.json["total_hours"].clone();
    assert_eq!(before, after);
    let entry: i64 = app
        .read(move |r| {
            Ok(r.query_row(
                "SELECT count(*) FROM time_entries WHERE user_id = ?1",
                [id],
                |x| x.get(0),
            )?)
        })
        .await;
    assert_eq!(entry, 1);
    // inactive filter finds the person
    let inactive = admin.get(&format!("{USERS}?active=false")).await;
    assert_eq!(inactive.json["total"], 1);

    // restore
    let restored = admin
        .post(&format!("{USERS}/{id}/restore"), json!({}))
        .await;
    assert_eq!(restored.status, 200, "{}", restored.json);
    assert_eq!(restored.json["user"]["is_active"], true);
    let choices = admin.get(&format!("{USERS}/choices")).await;
    assert!(
        choices.json["items"]
            .as_array()
            .unwrap()
            .iter()
            .any(|u| u["id"] == json!(id))
    );
    let _ = sign_in(&app, "newbie", "a-test-password").await;

    let events: Vec<String> = app.events().await.into_iter().map(|(n, _)| n).collect();
    assert!(events.contains(&"user.created".to_owned()));
    assert!(events.contains(&"user.updated".to_owned()));
}

#[tokio::test]
async fn a_person_without_permission_cannot_list_or_change_people() {
    let app = app().await;
    let admin = app.admin().await;
    let id = create_user(
        &admin,
        json!({"username": "other", "password": "a-test-password", "role": "user"}),
    )
    .await;
    let member = app.member().await;
    assert_eq!(member.get(USERS).await.status, 403);
    assert_eq!(
        member
            .post(
                USERS,
                json!({"username": "x", "password": "a-test-password"})
            )
            .await
            .status,
        403
    );
    assert_eq!(member.get(&format!("{USERS}/{id}")).await.status, 403);
    assert_eq!(
        member
            .put(&format!("{USERS}/{id}"), json!({"full_name": "x"}))
            .await
            .status,
        403
    );
    assert_eq!(member.delete(&format!("{USERS}/{id}")).await.status, 403);
    assert_eq!(member.get("/api/v1/roles").await.status, 403);
    assert_eq!(
        member
            .post("/api/v1/roles", json!({"name": "x"}))
            .await
            .status,
        403
    );
    assert_eq!(
        member
            .get(&format!("{USERS}/{}/see-as", admin.user_id))
            .await
            .status,
        403
    );
    // a wrong input
    let wrong = admin
        .post(
            USERS,
            json!({"username": "bad name!", "password": "a-test-password"}),
        )
        .await;
    assert_eq!(wrong.status, 400);
    assert!(wrong.json["fields"]["username"].is_string());
    let duplicate = admin
        .post(
            USERS,
            json!({"username": "other", "password": "a-test-password"}),
        )
        .await;
    assert_eq!(duplicate.status, 400);
    assert!(duplicate.json["fields"]["username"].is_string());
    let short = admin
        .post(USERS, json!({"username": "shorty", "password": "short"}))
        .await;
    assert_eq!(short.status, 400);
    assert!(short.json["fields"]["password"].is_string());
}

#[tokio::test]
async fn the_last_administrator_cannot_be_deleted_or_archived_and_hours_block_a_delete() {
    let app = app().await;
    let admin = app.admin().await;
    let reply = admin.delete(&format!("{USERS}/{}", admin.user_id)).await;
    assert_eq!(reply.status, 409);
    let reply = admin
        .post(&format!("{USERS}/{}/archive", admin.user_id), json!({}))
        .await;
    assert_eq!(reply.status, 409);

    let id = create_user(
        &admin,
        json!({"username": "worker", "password": "a-test-password", "role": "user"}),
    )
    .await;
    app.write(move |tx| {
        tx.execute(
            "INSERT INTO time_entries (user_id, work_date, start_time, end_time, duration_seconds, created_at, updated_at)
             VALUES (?1, '2026-03-02', '2026-03-02T08:00:00Z', '2026-03-02T09:00:00Z', 3600, ?2, ?2)",
            twb_core::rusqlite::params![id, tx.now()],
        )?;
        Ok(())
    })
    .await;
    let refused = admin.delete(&format!("{USERS}/{id}")).await;
    assert_eq!(refused.status, 409, "{}", refused.json);
    // erase keeps the time entries
    let erased = admin
        .post(&format!("{USERS}/{id}/erase"), json!({"reason": "asked"}))
        .await;
    assert_eq!(erased.status, 200, "{}", erased.json);
    assert_eq!(erased.json["success"], true);
    let row = admin.get(&format!("{USERS}/{id}")).await;
    assert_eq!(row.json["user"]["username"], format!("deleted_user_{id}"));
    assert!(row.json["user"]["email"].is_null());
    assert_eq!(row.json["user"]["is_active"], false);
    assert!(row.json["user"]["anonymized_at"].is_string());
    assert!(
        row.json["user"]["anonymized_at"]
            .as_str()
            .is_some_and(|s| !s.is_empty())
    );
    let reserved: bool = app
        .read(move |r| {
            Ok(r.query_row(
                "SELECT EXISTS (SELECT 1 FROM deleted_usernames WHERE username = 'worker')",
                [],
                |x| x.get(0),
            )?)
        })
        .await;
    assert!(reserved);
    let entry: i64 = app
        .read(move |r| {
            Ok(r.query_row(
                "SELECT count(*) FROM time_entries WHERE user_id = ?1",
                [id],
                |x| x.get(0),
            )?)
        })
        .await;
    assert_eq!(entry, 1);
    // erasing twice
    let again = admin.post(&format!("{USERS}/{id}/erase"), json!({})).await;
    assert_eq!(again.status, 409);

    // a person without hours can be deleted; the name is reserved
    let gone = create_user(
        &admin,
        json!({"username": "leaver", "password": "a-test-password", "role": "user"}),
    )
    .await;
    let deleted = admin.delete(&format!("{USERS}/{gone}")).await;
    assert_eq!(deleted.status, 204);
    assert_eq!(admin.get(&format!("{USERS}/{gone}")).await.status, 404);
    let events: Vec<String> = app.events().await.into_iter().map(|(n, _)| n).collect();
    assert!(events.contains(&"user.deleted".to_owned()));

    // self erase needs confirm
    let member = app.member().await;
    let refused = member.post("/api/v1/users/me/erase", json!({})).await;
    assert_eq!(refused.status, 400);
    let erased = member
        .post("/api/v1/users/me/erase", json!({"confirm": true}))
        .await;
    assert_eq!(erased.status, 200, "{}", erased.json);
    assert_eq!(member.get("/api/v1/profile").await.status, 401);
}

// ---------------------------------------------------------------- roles and permissions

#[tokio::test]
async fn roles_are_made_edited_and_deleted_only_when_free() {
    let app = app().await;
    let admin = app.admin().await;
    let all = admin.get("/api/v1/roles").await;
    assert_eq!(all.status, 200, "{}", all.json);
    let roles = all.json["items"].as_array().unwrap();
    for name in [
        "super_admin",
        "admin",
        "manager",
        "user",
        "viewer",
        "subcontractor",
    ] {
        assert!(
            roles.iter().any(|r| r["name"] == json!(name)),
            "missing {name}"
        );
    }
    assert_eq!(all.json["stats"]["system_roles"], 6);
    let perms = admin.get("/api/v1/permissions").await;
    let names: Vec<String> = perms.json["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["name"].as_str().unwrap().to_owned())
        .collect();
    assert!(names.contains(&"see_prices".to_owned()) && names.contains(&"see_costs".to_owned()));

    // create
    let made = admin
        .post(
            "/api/v1/roles",
            json!({
                "name": "auditor",
                "description": "Looks at people",
                "permissions": ["view_users", "see_prices"],
                "hidden_modules": ["weekly_goals", "projects", "no_such_module"]
            }),
        )
        .await;
    assert_eq!(made.status, 201, "{}", made.json);
    let role = &made.json["role"];
    let role_id = role["id"].as_i64().unwrap();
    assert_eq!(role["is_system_role"], false);
    assert_eq!(role["hidden_module_ids"], json!(["weekly_goals"]));
    assert_eq!(role["permission_count"], 2);
    // duplicate name
    let again = admin
        .post("/api/v1/roles", json!({"name": "auditor"}))
        .await;
    assert_eq!(again.status, 400);
    assert!(again.json["fields"]["name"].is_string());
    // unknown permission
    let bad = admin
        .post(
            "/api/v1/roles",
            json!({"name": "broken", "permissions": ["no_such_perm"]}),
        )
        .await;
    assert_eq!(bad.status, 400);
    assert!(bad.json["fields"]["permissions"].is_string());

    let one = admin
        .get(&format!("/api/v1/roles/{role_id}/permissions"))
        .await;
    assert_eq!(one.status, 200);
    assert_eq!(one.json["name"], "auditor");
    assert_eq!(one.json["permissions"].as_array().unwrap().len(), 2);

    // edit
    let edited = admin
        .put(
            &format!("/api/v1/roles/{role_id}"),
            json!({"name": "auditor2", "permissions": ["view_users"], "hidden_modules": []}),
        )
        .await;
    assert_eq!(edited.status, 200, "{}", edited.json);
    assert_eq!(edited.json["role"]["name"], "auditor2");
    assert_eq!(edited.json["role"]["permission_count"], 1);
    let system = all.json["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["name"] == "admin")
        .unwrap()["id"]
        .as_i64()
        .unwrap();
    let refused = admin
        .put(
            &format!("/api/v1/roles/{system}"),
            json!({"name": "renamed", "permissions": []}),
        )
        .await;
    assert_eq!(refused.status, 400);
    assert!(refused.json["fields"]["name"].is_string());

    // assign to a person, then the role is in use
    let id = create_user(
        &admin,
        json!({"username": "audited", "password": "a-test-password", "role": "user"}),
    )
    .await;
    let view = admin.get(&format!("{USERS}/{id}/roles")).await;
    assert_eq!(view.status, 200, "{}", view.json);
    assert!(
        view.json["roles"]
            .as_array()
            .unwrap()
            .iter()
            .all(|r| r["name"] != "admin")
    );
    assert_eq!(
        view.json["assigned"],
        json!([roles.iter().find(|r| r["name"] == "user").unwrap()["id"]])
    );

    let assigned = admin
        .put(&format!("{USERS}/{id}/roles"), json!({"roles": [role_id]}))
        .await;
    assert_eq!(assigned.status, 200, "{}", assigned.json);
    assert_eq!(assigned.json["user"]["roles"][0]["name"], "auditor2");
    let perms = admin.get(&format!("{USERS}/{id}/permissions")).await;
    let names: Vec<String> = perms.json["permissions"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["name"].as_str().unwrap().to_owned())
        .collect();
    assert_eq!(names, vec!["view_users"]);
    let refused = admin.delete(&format!("/api/v1/roles/{role_id}")).await;
    assert_eq!(refused.status, 409);
    admin
        .put(&format!("{USERS}/{id}/roles"), json!({"roles": ["user"]}))
        .await;
    let deleted = admin.delete(&format!("/api/v1/roles/{role_id}")).await;
    assert_eq!(deleted.status, 204);
    let refused = admin.delete(&format!("/api/v1/roles/{system}")).await;
    assert_eq!(refused.status, 409);

    // only a super admin grants admin roles, and removes the admin role
    let refused = admin
        .post(
            USERS,
            json!({"username": "boss", "password": "a-test-password", "role": "admin"}),
        )
        .await;
    assert_eq!(refused.status, 409);
    let refused = admin
        .put(&format!("{USERS}/{id}/roles"), json!({"roles": ["admin"]}))
        .await;
    assert_eq!(refused.status, 409);
    let admin_name = admin.username.clone();
    let own = admin
        .put(
            &format!("{USERS}/{}", admin.user_id),
            json!({"new_password": "a-test-password", "password_confirm": "a-test-password"}),
        )
        .await;
    assert_eq!(own.status, 200, "an admin may change their own password");
    let admin = sign_in(&app, &admin_name, "a-test-password").await;

    let super_admin = app.role("super_admin").await;
    let promoted = super_admin
        .put(&format!("{USERS}/{id}/roles"), json!({"roles": ["admin"]}))
        .await;
    assert_eq!(promoted.status, 200, "{}", promoted.json);
    assert_eq!(promoted.json["user"]["is_admin"], true);
    // the admin may not remove the admin role from a person who has it
    let refused = admin
        .put(&format!("{USERS}/{id}/roles"), json!({"roles": ["user"]}))
        .await;
    assert_eq!(refused.status, 409);
    let back = super_admin
        .put(&format!("{USERS}/{id}/roles"), json!({"roles": ["user"]}))
        .await;
    assert_eq!(back.status, 200, "{}", back.json);

    // a manager may not reset an admin password
    let manager = app.manager().await;
    let refused = manager
        .put(
            &format!("{USERS}/{}", admin.user_id),
            json!({"new_password": "another-password", "password_confirm": "another-password"}),
        )
        .await;
    assert_eq!(refused.status, 409);
    let refused = admin
        .put(
            &format!("{USERS}/{}", super_admin.user_id),
            json!({"new_password": "another-password", "password_confirm": "another-password"}),
        )
        .await;
    assert_eq!(refused.status, 409);
}

#[tokio::test]
async fn see_as_shows_what_a_person_sees() {
    let app = app().await;
    let admin = app.admin().await;
    let member = app.member().await;
    let mine = member
        .get(&format!("{USERS}/{}/see-as", member.user_id))
        .await;
    assert_eq!(mine.status, 200, "{}", mine.json);
    assert_eq!(mine.json["see_prices"], false);
    assert_eq!(mine.json["see_costs"], false);
    let perms: Vec<&str> = mine.json["permissions"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p.as_str().unwrap())
        .collect();
    assert!(perms.contains(&"view_own_time_entries") && !perms.contains(&"see_prices"));
    assert!(
        mine.json["modules"]
            .as_array()
            .unwrap()
            .contains(&json!("projects"))
    );
    let other = app.member().await;
    assert_eq!(
        other
            .get(&format!("{USERS}/{}/see-as", member.user_id))
            .await
            .status,
        403
    );
    let as_admin = admin
        .get(&format!("{USERS}/{}/see-as", admin.user_id))
        .await;
    assert_eq!(as_admin.json["see_prices"], true);
    assert_eq!(as_admin.json["is_admin"], true);
}

// ---------------------------------------------------------------- sign-in: forgot, reset, change

#[tokio::test]
async fn the_forgot_door_mails_a_link_and_the_reset_sets_the_password() {
    let app = app().await;
    let admin = app.admin().await;
    app.write(|tx| tx.set_setting("app_base_url", "http://office.test"))
        .await;
    let id = create_user(
        &admin,
        json!({"username": "newbie", "password": "a-test-password", "role": "user", "email": "new@example.test"}),
    )
    .await;
    let nobody = app.anonymous();
    let asked = nobody
        .post("/api/v1/auth/forgot", json!({"identifier": "newbie"}))
        .await;
    assert_eq!(asked.status, 200, "{}", asked.json);
    assert!(asked.json["message"].is_string());
    // the same reply for an unknown name, and no mail
    let unknown = nobody
        .post("/api/v1/auth/forgot", json!({"identifier": "nobody-here"}))
        .await;
    assert_eq!(unknown.status, 200);
    let mails = app.mails().await;
    assert_eq!(mails.len(), 1);
    assert_eq!(mails[0].to, vec!["new@example.test".to_owned()]);
    let start = mails[0].text.find("/reset-password/").unwrap() + "/reset-password/".len();
    let token: String = mails[0].text[start..]
        .chars()
        .take_while(|c| c.is_ascii_hexdigit())
        .collect();
    assert!(!token.is_empty());

    let checked = nobody.get(&format!("/api/v1/auth/reset/{token}")).await;
    assert_eq!(checked.status, 200, "{}", checked.json);
    assert_eq!(checked.json["username"], "newbie");
    assert_eq!(
        nobody.get("/api/v1/auth/reset/not-a-token").await.status,
        400
    );

    // wrong inputs
    let wrong = nobody
        .post(
            &format!("/api/v1/auth/reset/{token}"),
            json!({"new_password": "new-password-1", "confirm_password": "other"}),
        )
        .await;
    assert_eq!(wrong.status, 400);
    assert!(wrong.json["fields"]["confirm_password"].is_string());
    let short = nobody
        .post(
            &format!("/api/v1/auth/reset/{token}"),
            json!({"new_password": "short", "confirm_password": "short"}),
        )
        .await;
    assert_eq!(short.status, 400);
    assert!(short.json["fields"]["new_password"].is_string());

    let done = nobody
        .post(
            &format!("/api/v1/auth/reset/{token}"),
            json!({"new_password": "new-password-1", "confirm_password": "new-password-1"}),
        )
        .await;
    assert_eq!(done.status, 200, "{}", done.json);
    // the token is no longer good
    assert_eq!(
        nobody
            .post(
                &format!("/api/v1/auth/reset/{token}"),
                json!({"new_password": "new-password-2", "confirm_password": "new-password-2"}),
            )
            .await
            .status,
        400
    );
    // old password no longer works, new one does
    let old = nobody
        .post(
            "/api/v1/auth/login",
            json!({"username": "newbie", "password": "a-test-password"}),
        )
        .await;
    assert_eq!(old.status, 401);
    let _ = sign_in(&app, "newbie", "new-password-1").await;
    let row = admin.get(&format!("{USERS}/{id}")).await;
    assert_eq!(row.json["user"]["password_change_required"], false);

    // an archived person gets no mail
    admin
        .post(&format!("{USERS}/{id}/archive"), json!({}))
        .await;
    let before = app.mails().await.len();
    nobody
        .post("/api/v1/auth/forgot", json!({"identifier": "newbie"}))
        .await;
    assert_eq!(app.mails().await.len(), before);
}

#[tokio::test]
async fn a_person_changes_own_password_and_stays_signed_in() {
    let app = app().await;
    let admin = app.admin().await;
    let id = create_user(
        &admin,
        json!({"username": "newbie", "password": "a-test-password", "role": "user"}),
    )
    .await;
    let person = sign_in(&app, "newbie", "a-test-password").await;

    let wrong = person
        .post(
            "/api/v1/auth/change-password",
            json!({"current_password": "not-it", "new_password": "new-password-1", "confirm_password": "new-password-1"}),
        )
        .await;
    assert_eq!(wrong.status, 400);
    assert!(wrong.json["fields"]["current_password"].is_string());
    let mismatch = person
        .post(
            "/api/v1/auth/change-password",
            json!({"current_password": "a-test-password", "new_password": "new-password-1", "confirm_password": "other"}),
        )
        .await;
    assert_eq!(mismatch.status, 400);
    assert!(mismatch.json["fields"]["confirm_password"].is_string());

    let done = person
        .post(
            "/api/v1/auth/change-password",
            json!({"current_password": "a-test-password", "new_password": "new-password-1", "confirm_password": "new-password-1"}),
        )
        .await;
    assert_eq!(done.status, 200, "{}", done.json);
    let cookie = cookie_of(&done);
    // the old cookie is not valid any more, the new one is
    assert_eq!(person.get("/api/v1/profile").await.status, 401);
    let fresh = app.anonymous().with_header("cookie", cookie);
    let profile = fresh.get("/api/v1/profile").await;
    assert_eq!(profile.status, 200, "{}", profile.json);
    assert_eq!(profile.json["id"], json!(id));
    let _ = sign_in(&app, "newbie", "new-password-1").await;
}

#[tokio::test]
async fn self_registration_follows_the_office_switch_and_a_deleted_name_stays_reserved() {
    let app = app().await;
    let admin = app.admin().await;
    let nobody = app.anonymous();
    let refused = nobody
        .post(
            "/api/v1/auth/login",
            json!({"username": "newbie", "password": "a-test-password"}),
        )
        .await;
    assert_eq!(refused.status, 401);

    let saved = admin
        .put(
            "/api/v1/settings/users",
            json!({"allow_self_register": true}),
        )
        .await;
    assert_eq!(saved.status, 200, "{}", saved.json);
    assert_eq!(saved.json["allow_self_register"], true);

    let made = nobody
        .post(
            "/api/v1/auth/login",
            json!({"username": "Newbie", "password": "a-test-password"}),
        )
        .await;
    assert_eq!(made.status, 200, "{}", made.json);
    assert!(made.headers.contains_key("set-cookie"));
    assert_eq!(made.json["user"]["username"], "newbie");
    assert_eq!(made.json["user"]["role"], "user");
    let events: Vec<String> = app.events().await.into_iter().map(|(n, _)| n).collect();
    assert!(events.contains(&"user.created".to_owned()));
    let _ = sign_in(&app, "newbie", "a-test-password").await;

    // too short a password for a new name
    let short = nobody
        .post(
            "/api/v1/auth/login",
            json!({"username": "other", "password": "short"}),
        )
        .await;
    assert_eq!(short.status, 400);
    assert!(short.json["fields"]["password"].is_string());

    // a name reserved by a delete cannot sign up again
    let leaver = create_user(
        &admin,
        json!({"username": "oldname", "password": "a-test-password", "role": "user"}),
    )
    .await;
    assert_eq!(admin.delete(&format!("{USERS}/{leaver}")).await.status, 204);
    let refused = nobody
        .post(
            "/api/v1/auth/login",
            json!({"username": "oldname", "password": "a-test-password"}),
        )
        .await;
    assert_eq!(refused.status, 401);
}

// ---------------------------------------------------------------- second step and app sign-in

#[tokio::test]
async fn two_step_sign_in_uses_totp_and_recovery_codes() {
    let app = app().await;
    let admin = app.admin().await;
    let id = create_user(
        &admin,
        json!({"username": "two", "password": "a-test-password", "role": "user"}),
    )
    .await;
    let person = sign_in(&app, "two", "a-test-password").await;

    let status = person.get("/api/v1/profile/2fa").await;
    assert_eq!(status.status, 200, "{}", status.json);
    assert_eq!(status.json["enabled"], false);
    let secret = status.json["secret"].as_str().unwrap().to_owned();
    assert_eq!(secret.len(), 32);
    assert!(
        status.json["provisioning_uri"]
            .as_str()
            .unwrap()
            .starts_with("otpauth://totp/")
    );
    let now = now_unix();
    let code = code_at(&secret, now);

    let wrong = person
        .post(
            "/api/v1/profile/2fa",
            json!({"action": "enable", "code": "000000"}),
        )
        .await;
    assert_eq!(wrong.status, 401);
    assert_eq!(wrong.json["code"], "wrong_code");

    let enabled = person
        .post(
            "/api/v1/profile/2fa",
            json!({"action": "enable", "code": code}),
        )
        .await;
    assert_eq!(enabled.status, 200, "{}", enabled.json);
    let recovery: Vec<String> = enabled.json["recovery_codes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c.as_str().unwrap().to_owned())
        .collect();
    assert_eq!(recovery.len(), 10);
    let status = person.get("/api/v1/profile/2fa").await;
    assert_eq!(status.json["enabled"], true);
    assert!(status.json["secret"].is_null());
    assert_eq!(status.json["recovery_codes_remaining"], 10);

    let nobody = app.anonymous();
    let login =
        |code: &str| json!({"username": "two", "password": "a-test-password", "code": code});
    // password alone is never a session
    let asked = nobody.post("/api/v1/auth/login", login("")).await;
    assert_eq!(asked.status, 200);
    assert_eq!(asked.json, json!({"second_step": true}));
    assert!(!asked.headers.contains_key("set-cookie"));
    let bad = nobody.post("/api/v1/auth/login", login("000000")).await;
    assert_eq!(bad.status, 401);
    assert_eq!(bad.json["code"], "wrong_code");
    let good = nobody.post("/api/v1/auth/login", login(&code)).await;
    assert_eq!(good.status, 200, "{}", good.json);
    assert!(good.headers.contains_key("set-cookie"));

    // a recovery code works once
    let with_recovery = nobody.post("/api/v1/auth/login", login(&recovery[0])).await;
    assert_eq!(with_recovery.status, 200, "{}", with_recovery.json);
    let again = nobody.post("/api/v1/auth/login", login(&recovery[0])).await;
    assert_eq!(again.status, 401);
    let fresh = app
        .anonymous()
        .with_header("cookie", cookie_of(&with_recovery));
    let status = fresh.get("/api/v1/profile/2fa").await;
    assert_eq!(status.json["recovery_codes_remaining"], 9);

    // disable with a current code
    let disabled = fresh
        .post(
            "/api/v1/profile/2fa",
            json!({"action": "disable", "code": code}),
        )
        .await;
    assert_eq!(disabled.status, 200, "{}", disabled.json);
    let plain = nobody.post("/api/v1/auth/login", login("")).await;
    assert_eq!(plain.status, 200, "{}", plain.json);
    assert!(plain.headers.contains_key("set-cookie"));
    assert_eq!(plain.json["user"]["id"], json!(id));
}

#[tokio::test]
async fn the_app_sign_in_returns_a_token_and_asks_for_the_second_step() {
    let app = app().await;
    let admin = app.admin().await;
    let admin_id = admin.user_id;
    let admin_name = admin.username.clone();
    set_password(&app, admin_id, "a-test-password").await;
    let admin = sign_in(&app, &admin_name, "a-test-password").await;
    let nobody = app.anonymous();

    // no second step: token at once
    let reply = nobody
        .post(
            "/api/v1/auth/login",
            json!({"username": admin.username, "password": "a-test-password", "token": true}),
        )
        .await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    let token = reply.json["token"].as_str().unwrap().to_owned();
    assert!(token.starts_with("tt_"));
    let key = nobody
        .clone()
        .with_header("authorization", format!("Bearer {token}"))
        .without_header("x-twb");
    let me = key.get("/api/v1/users/me").await;
    assert_eq!(me.status, 200, "{}", me.json);
    assert_eq!(me.json["user"]["id"], json!(admin_id));
    // wrong password
    let wrong = nobody
        .post(
            "/api/v1/auth/login",
            json!({"username": admin.username, "password": "not-it", "token": true}),
        )
        .await;
    assert_eq!(wrong.status, 401);

    // second step: 403 with a temp token, then the verify door gives the token
    let status = admin.get("/api/v1/profile/2fa").await;
    assert_eq!(status.status, 200, "{}", status.json);
    let secret = status.json["secret"].as_str().unwrap().to_owned();
    let code = code_at(&secret, now_unix());
    let enabled = admin
        .post(
            "/api/v1/profile/2fa",
            json!({"action": "enable", "code": code}),
        )
        .await;
    assert_eq!(enabled.status, 200, "{}", enabled.json);
    let challenge = nobody
        .post(
            "/api/v1/auth/login",
            json!({"username": admin.username, "password": "a-test-password", "token": true}),
        )
        .await;
    assert_eq!(challenge.status, 403, "{}", challenge.json);
    assert_eq!(challenge.json["requires_2fa"], true);
    let temp = challenge.json["temp_token"].as_str().unwrap().to_owned();
    let bad = nobody
        .post(
            "/api/v1/auth/2fa/verify",
            json!({"temp_token": temp, "code": "000000"}),
        )
        .await;
    assert_eq!(bad.status, 401);
    let verified = nobody
        .post(
            "/api/v1/auth/2fa/verify",
            json!({"temp_token": temp, "code": code}),
        )
        .await;
    assert_eq!(verified.status, 200, "{}", verified.json);
    let token = verified.json["token"].as_str().unwrap().to_owned();
    assert!(token.starts_with("tt_"));
    let key = nobody
        .clone()
        .with_header("authorization", format!("Bearer {token}"))
        .without_header("x-twb");
    assert_eq!(key.get("/api/v1/users/me").await.status, 200);
    let bad_temp = nobody
        .post(
            "/api/v1/auth/2fa/verify",
            json!({"temp_token": "nope", "code": code}),
        )
        .await;
    assert_eq!(bad_temp.status, 401);
}

// ---------------------------------------------------------------- own profile and settings

#[tokio::test]
async fn own_profile_settings_are_read_and_saved() {
    let app = app().await;
    let member = app.member().await;
    let initial = member.get("/api/v1/settings/profile").await;
    assert_eq!(initial.status, 200, "{}", initial.json);
    assert_eq!(initial.json["timezone_source"], "auto");
    assert_eq!(initial.json["week_start_day"], 1);

    let saved = member
        .put(
            "/api/v1/settings/profile",
            json!({
                "full_name": "Ann Example",
                "email": "ann@example.test",
                "theme_preference": "dark",
                "timezone": "Europe/Paris",
                "date_format": "DD/MM/YYYY",
                "time_format": "12h",
                "week_start_day": 0,
                "calendar_default_view": "week",
                "standard_hours_per_day": "7.5",
                "standard_hours_per_week": "37.5",
                "overtime_calculation_mode": "weekly",
                "overtime_include_weekends": false,
                "daily_hour_limit_override": "9",
                "weekly_hour_limit_override": "45",
                "pomodoro_length": 30,
                "pomodoro_short_break": 7,
                "time_rounding_enabled": true,
                "time_rounding_minutes": 15,
                "time_rounding_method": "up",
                "time_rounding_minimum_minutes": 5,
                "notification_weekly_summary": true,
                "reminder_to_log_time": "17:30",
                "smart_notifications_enabled": true,
                "smart_notify_break_interval_minutes": 999,
                "has_other_employers": true,
                "other_employers_note": " part-time elsewhere ",
                "preferred_language": "de"
            }),
        )
        .await;
    assert_eq!(saved.status, 200, "{}", saved.json);
    assert_eq!(saved.json["full_name"], "Ann Example");
    assert_eq!(saved.json["email"], "ann@example.test");
    assert_eq!(saved.json["timezone"], "Europe/Paris");
    assert_eq!(saved.json["timezone_source"], "manual");
    assert_eq!(saved.json["week_start_day"], 0);
    assert_eq!(saved.json["standard_hours_per_day"], json!(7.5));
    assert_eq!(saved.json["standard_hours_per_week"], json!(37.5));
    assert_eq!(saved.json["daily_hour_limit_override"], json!(9));
    assert_eq!(saved.json["pomodoro_length"], 30);
    assert_eq!(saved.json["time_rounding_minutes"], 15);
    assert_eq!(saved.json["time_rounding_method"], "up");
    assert_eq!(saved.json["reminder_to_log_time"], "17:30");
    assert_eq!(saved.json["smart_notify_break_interval_minutes"], 240);
    assert_eq!(saved.json["other_employers_note"], "part-time elsewhere");
    assert!(saved.json["other_employers_declared_at"].is_string());
    assert_eq!(saved.json["preferred_language"], "de");

    // wrong inputs
    let bad_day = member
        .put(
            "/api/v1/settings/profile",
            json!({"standard_hours_per_day": 30}),
        )
        .await;
    assert_eq!(bad_day.status, 400);
    assert!(bad_day.json["fields"]["standard_hours_per_day"].is_string());
    let bad_tz = member
        .put("/api/v1/settings/profile", json!({"timezone": "Mars/Base"}))
        .await;
    assert_eq!(bad_tz.status, 400);
    assert!(bad_tz.json["fields"]["timezone"].is_string());
    let bad_mail = member
        .put(
            "/api/v1/settings/profile",
            json!({"email": "not-an-address"}),
        )
        .await;
    assert_eq!(bad_mail.status, 400);
    assert!(bad_mail.json["fields"]["email"].is_string());

    // the profile view follows
    let profile = member.get("/api/v1/profile").await;
    assert_eq!(profile.status, 200, "{}", profile.json);
    assert_eq!(profile.json["full_name"], "Ann Example");
    assert_eq!(profile.json["timezone"], "Europe/Paris");
    assert_eq!(profile.json["preferred_language"], "de");
    assert_eq!(profile.json["theme_preference"], "dark");

    // preferences
    let changed = member
        .patch(
            "/api/v1/preferences",
            json!({"theme_preference": "light", "email_notifications": false, "calendar_color_events": "#AABBCC", "calendar_default_view": "day", "timezone_source": "auto"}),
        )
        .await;
    assert_eq!(changed.status, 200, "{}", changed.json);
    assert_eq!(changed.json["success"], true);
    let bad_color = member
        .patch(
            "/api/v1/preferences",
            json!({"calendar_color_events": "red"}),
        )
        .await;
    assert_eq!(bad_color.status, 400);
    assert!(bad_color.json["fields"]["calendar_color_events"].is_string());
    let bad_view = member
        .patch(
            "/api/v1/preferences",
            json!({"calendar_default_view": "year"}),
        )
        .await;
    assert_eq!(bad_view.status, 400);

    // theme choice and the theme picker
    let theme = member
        .post("/api/v1/profile/theme", json!({"theme": "dark"}))
        .await;
    assert_eq!(theme.status, 200, "{}", theme.json);
    assert_eq!(theme.json["theme"], "dark");
    assert_eq!(
        member.get("/api/v1/profile").await.json["theme_preference"],
        "dark"
    );
    assert_eq!(
        member
            .post("/api/v1/profile/theme", json!({"theme": "pink"}))
            .await
            .status,
        400
    );
    let picker = member.get("/api/v1/theme").await;
    assert_eq!(picker.status, 200, "{}", picker.json);
    assert_eq!(picker.json["ok"], true);
    assert!(
        picker.json["themes"]
            .as_array()
            .unwrap()
            .iter()
            .any(|t| t["name"] == "ocean")
    );
    assert!(
        picker.json["css"]
            .as_str()
            .unwrap()
            .contains("--color-accent")
    );
    let saved_theme = member
        .post(
            "/api/v1/theme",
            json!({"theme_name": "ocean", "accent_color": "#3b82f6", "font_size": "lg"}),
        )
        .await;
    assert_eq!(saved_theme.status, 200, "{}", saved_theme.json);
    assert_eq!(saved_theme.json["current"]["theme_name"], "ocean");
    assert_eq!(
        member
            .post("/api/v1/theme", json!({"theme_name": "nope"}))
            .await
            .status,
        400
    );

    // the browser reports its time zone only when the person follows the device
    member
        .put(
            "/api/v1/settings/profile",
            json!({"timezone": "Europe/Rome"}),
        )
        .await;
    let manual = member
        .post("/api/v1/timezone", json!({"timezone": "America/New_York"}))
        .await;
    assert_eq!(manual.status, 200, "{}", manual.json);
    assert_eq!(manual.json["ignored"], "manual");
    // back to automatic, then the reported zone is applied
    member
        .patch("/api/v1/preferences", json!({"timezone_source": "auto"}))
        .await;
    let auto = member
        .post("/api/v1/timezone", json!({"timezone": "America/New_York"}))
        .await;
    assert_eq!(auto.status, 200, "{}", auto.json);
    assert_eq!(auto.json["changed"], true);
    assert_eq!(
        member.get("/api/v1/profile").await.json["timezone"],
        "America/New_York"
    );
    assert_eq!(
        member
            .post("/api/v1/timezone", json!({"timezone": "No/Where"}))
            .await
            .status,
        400
    );

    // edit profile with a new password keeps the person signed in
    let edited = member
        .put(
            "/api/v1/profile",
            json!({"full_name": "Ann B", "preferred_language": "fr", "password": "new-password-1", "password_confirm": "new-password-1"}),
        )
        .await;
    assert_eq!(edited.status, 200, "{}", edited.json);
    assert!(edited.headers.contains_key("set-cookie"));
    assert_eq!(edited.json["profile"]["full_name"], "Ann B");
    assert_eq!(edited.json["profile"]["preferred_language"], "fr");
    assert_eq!(member.get("/api/v1/profile").await.status, 401);
    let fresh = app.anonymous().with_header("cookie", cookie_of(&edited));
    assert_eq!(fresh.get("/api/v1/profile").await.status, 200);
    let _ = sign_in(&app, &member.username, "new-password-1").await;
    let bad = fresh
        .put(
            "/api/v1/profile",
            json!({"password": "new-password-2", "password_confirm": "different"}),
        )
        .await;
    assert_eq!(bad.status, 400);
    assert!(bad.json["fields"]["confirm_password"].is_string());
}

#[tokio::test]
async fn an_avatar_is_uploaded_served_and_removed() {
    let app = app().await;
    let member = app.member().await;
    let png = b"\x89PNG\r\n\x1a\nrest-of-a-png";
    let boundary = "----twbtest";
    let mut body = Vec::new();
    body.extend_from_slice(
        format!(
            "--{boundary}\r\nContent-Disposition: form-data; name=\"avatar\"; filename=\"me.png\"\r\nContent-Type: image/png\r\n\r\n"
        )
        .as_bytes(),
    );
    body.extend_from_slice(png);
    body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
    let reply = member
        .send(
            Method::POST,
            "/api/v1/profile/avatar",
            &format!("multipart/form-data; boundary={boundary}"),
            body,
        )
        .await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    let url = reply.json["avatar_url"].as_str().unwrap().to_owned();
    assert!(url.starts_with("/api/v1/avatars/"), "{url}");
    let image = member.get(&url).await;
    assert_eq!(image.status, 200);
    assert_eq!(image.body, png);
    assert_eq!(
        member.get("/api/v1/profile").await.json["avatar_url"],
        json!(url)
    );
    // a bad file is refused
    let mut bad_body = Vec::new();
    bad_body.extend_from_slice(
        format!(
            "--{boundary}\r\nContent-Disposition: form-data; name=\"avatar\"; filename=\"bad.exe\"\r\nContent-Type: application/octet-stream\r\n\r\n"
        )
        .as_bytes(),
    );
    bad_body.extend_from_slice(b"hello");
    bad_body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
    let bad = member
        .send(
            Method::POST,
            "/api/v1/profile/avatar",
            &format!("multipart/form-data; boundary={boundary}"),
            bad_body,
        )
        .await;
    assert_eq!(bad.status, 400);

    let removed = member.delete("/api/v1/profile/avatar").await;
    assert_eq!(removed.status, 200, "{}", removed.json);
    assert!(member.get(&url).await.status == 404);
    assert!(member.get("/api/v1/profile").await.json["avatar_url"].is_null());
}

#[tokio::test]
async fn an_invitation_mails_a_link_to_set_the_password() {
    let app = app().await;
    let admin = app.admin().await;
    app.write(|tx| tx.set_setting("app_base_url", "http://office.test"))
        .await;
    let made = admin
        .post(
            USERS,
            json!({"username": "invited", "email": "inv@example.test", "role": "user", "invite": true}),
        )
        .await;
    assert_eq!(made.status, 201, "{}", made.json);
    let id = made.json["user"]["id"].as_i64().unwrap();
    assert_eq!(made.json["user"]["username"], "invited");
    let detail = admin.get(&format!("{USERS}/{id}")).await;
    assert_eq!(detail.json["has_password"], false);
    let mails = app.mails().await;
    assert_eq!(mails.len(), 1);
    assert_eq!(mails[0].to, vec!["inv@example.test".to_owned()]);
    let start = mails[0].text.find("/reset-password/").unwrap() + "/reset-password/".len();
    let token: String = mails[0].text[start..]
        .chars()
        .take_while(|c| c.is_ascii_hexdigit())
        .collect();
    let done = app
        .anonymous()
        .post(
            &format!("/api/v1/auth/reset/{token}"),
            json!({"new_password": "invited-password", "confirm_password": "invited-password"}),
        )
        .await;
    assert_eq!(done.status, 200, "{}", done.json);
    let _ = sign_in(&app, "invited", "invited-password").await;
    // an invitation without an e-mail address is refused
    let no_mail = admin
        .post(
            USERS,
            json!({"username": "nomail", "role": "user", "invite": true}),
        )
        .await;
    assert_eq!(no_mail.status, 400);
    assert!(no_mail.json["fields"]["email"].is_string());
    // sending it again to a person with an address works
    let again = admin.post(&format!("{USERS}/{id}/invite"), json!({})).await;
    assert_eq!(again.status, 200, "{}", again.json);
    assert_eq!(app.mails().await.len(), 2);
}

#[tokio::test]
async fn user_events_go_only_to_people_who_may_see_users_and_to_the_person() {
    let app = app().await;
    let admin = app.admin().await;
    let id = create_user(
        &admin,
        json!({"username": "scoped", "password": "a-test-password", "role": "user"}),
    )
    .await;
    let update = admin
        .put(
            &format!("{USERS}/{id}"),
            json!({"full_name": "Scoped Person"}),
        )
        .await;
    assert_eq!(update.status, 200, "{}", update.json);
    let rows: Vec<String> = app
        .read(move |r| {
            let mut q = r.prepare(
                "SELECT audience FROM core_events WHERE name LIKE 'user.%' AND json_extract(payload, '$.id') = ?1 ORDER BY id",
            )?;
            Ok(q.query_map([id], |x| x.get(0))?.collect::<twb_core::rusqlite::Result<_>>()?)
        })
        .await;
    assert_eq!(rows.len(), 2);
    for text in rows {
        let audience: Value = serde_json::from_str(&text).expect("an audience");
        assert_eq!(audience["user_id"], json!(id), "{audience}");
        assert_eq!(audience["or_permission"], "view_users");
    }
}

#[tokio::test]
async fn require_2fa_for_admins_lets_an_admin_only_set_it_up() {
    let app = app().await;
    let admin = app.admin().await;
    let member = app.member().await;
    assert_eq!(
        admin.get("/api/v1/me").await.json["user"]["two_factor_setup_required"],
        false
    );
    app.write(|tx| tx.set_setting("require_2fa_for_admins", "true"))
        .await;
    let me = admin.get("/api/v1/me").await;
    assert_eq!(me.status, 200);
    assert_eq!(me.json["user"]["two_factor_setup_required"], true);
    let blocked = admin.get(USERS).await;
    assert_eq!(blocked.status, 403, "{}", blocked.json);
    assert_eq!(blocked.json["code"], "two_factor_setup_required");
    let status = admin.get("/api/v1/profile/2fa").await;
    assert_eq!(status.status, 200, "{}", status.json);
    let secret = status.json["secret"].as_str().unwrap().to_owned();
    // A person who is not an admin is not held up by the admin rule.
    let member_me = member.get("/api/v1/me").await;
    assert_eq!(member_me.status, 200);
    assert_eq!(member_me.json["user"]["two_factor_setup_required"], false);
    // After the second step is set up, the admin can work again.
    let code = code_at(&secret, now_unix());
    let enabled = admin
        .post(
            "/api/v1/profile/2fa",
            json!({"action": "enable", "code": code}),
        )
        .await;
    assert_eq!(enabled.status, 200, "{}", enabled.json);
    assert_eq!(
        admin.get("/api/v1/me").await.json["user"]["two_factor_setup_required"],
        false
    );
    assert_eq!(admin.get(USERS).await.status, 200);
}

#[tokio::test]
async fn forgot_password_has_its_own_limit_and_always_the_same_answer() {
    let app = app().await;
    let admin = app.admin().await;
    app.write(|tx| tx.set_setting("app_base_url", "http://office.test"))
        .await;
    create_user(
        &admin,
        json!({"username": "known", "password": "a-test-password", "role": "user", "email": "known@example.test"}),
    )
    .await;
    let nobody = app.anonymous();
    let known = nobody
        .post(
            "/api/v1/auth/forgot",
            json!({"identifier": "known@example.test"}),
        )
        .await;
    assert_eq!(known.status, 200, "{}", known.json);
    let message = known.json["message"].clone();
    // The known account got a mail; the unknown one did not get another.
    assert_eq!(app.mails().await.len(), 1);
    let unknown = nobody
        .post(
            "/api/v1/auth/forgot",
            json!({"identifier": "no-such-person"}),
        )
        .await;
    assert_eq!(unknown.status, 200);
    assert_eq!(unknown.json["message"], message);
    assert_eq!(unknown.json["ok"], true);
    assert_eq!(app.mails().await.len(), 1);
    for _ in 0..3 {
        assert_eq!(
            nobody
                .post("/api/v1/auth/forgot", json!({"identifier": "x"}))
                .await
                .status,
            200
        );
    }
    let over = nobody
        .post("/api/v1/auth/forgot", json!({"identifier": "x"}))
        .await;
    assert_eq!(over.status, 429, "{}", over.json);
    assert!(over.headers.contains_key("retry-after"));
    app.set_now("2026-03-04T10:01:01Z");
    assert_eq!(
        nobody
            .post("/api/v1/auth/forgot", json!({"identifier": "x"}))
            .await
            .status,
        200
    );
}

#[tokio::test]
async fn the_person_page_has_the_reminder_time() {
    let app = app().await;
    let admin = app.admin().await;
    let id = create_user(
        &admin,
        json!({"username": "remind", "password": "a-test-password", "role": "user"}),
    )
    .await;
    let detail = admin.get(&format!("{USERS}/{id}")).await;
    assert_eq!(detail.status, 200, "{}", detail.json);
    assert_eq!(detail.json["notification_remind_to_log"], false);
    assert!(detail.json["reminder_to_log_time"].is_null());
    let saved = admin
        .put(
            &format!("{USERS}/{id}"),
            json!({"notification_remind_to_log": true, "reminder_to_log_time": "17:30"}),
        )
        .await;
    assert_eq!(saved.status, 200, "{}", saved.json);
    let detail = admin.get(&format!("{USERS}/{id}")).await;
    assert_eq!(detail.json["notification_remind_to_log"], true);
    assert_eq!(detail.json["reminder_to_log_time"], "17:30");
    let bad = admin
        .put(
            &format!("{USERS}/{id}"),
            json!({"reminder_to_log_time": "25:99"}),
        )
        .await;
    assert_eq!(bad.status, 400, "{}", bad.json);
    assert!(bad.json["fields"]["reminder_to_log_time"].is_string());
    let cleared = admin
        .put(
            &format!("{USERS}/{id}"),
            json!({"reminder_to_log_time": null}),
        )
        .await;
    assert_eq!(cleared.status, 200, "{}", cleared.json);
    assert!(admin.get(&format!("{USERS}/{id}")).await.json["reminder_to_log_time"].is_null());
}

#[tokio::test]
async fn an_admin_who_must_change_the_password_first_does_that_then_sets_up_the_second_step() {
    let app = app().await;
    let admin = app.admin().await;
    let id = admin.user_id;
    let name = admin.username.clone();
    set_password(&app, id, "a-test-password").await;
    app.write(move |tx| {
        tx.execute(
            "UPDATE users SET password_change_required = 1 WHERE id = ?1",
            [id],
        )?;
        tx.set_setting("require_2fa_for_admins", "true")
    })
    .await;
    let reply = app
        .anonymous()
        .post(
            "/api/v1/auth/login",
            json!({"username": name, "password": "a-test-password"}),
        )
        .await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    let mut client = app.anonymous().with_header("cookie", cookie_of(&reply));
    client.user_id = id;
    let me = client.get("/api/v1/me").await;
    assert_eq!(me.status, 200, "{}", me.json);
    assert_eq!(me.json["user"]["password_change_required"], true);
    assert_eq!(me.json["user"]["two_factor_setup_required"], true);

    // The 2FA gate does not block the password change: the new password comes first.
    let changed = client
        .post(
            "/api/v1/auth/change-password",
            json!({
                "current_password": "a-test-password",
                "new_password": "new-password-1",
                "confirm_password": "new-password-1"
            }),
        )
        .await;
    assert_eq!(changed.status, 200, "{}", changed.json);
    let fresh = app.anonymous().with_header("cookie", cookie_of(&changed));
    let me = fresh.get("/api/v1/me").await;
    assert_eq!(me.json["user"]["password_change_required"], false);
    assert_eq!(me.json["user"]["two_factor_setup_required"], true);

    // Other doors and the live stream wait for the second step.
    let blocked = fresh.get(USERS).await;
    assert_eq!(blocked.status, 403, "{}", blocked.json);
    assert_eq!(blocked.json["code"], "two_factor_setup_required");
    let live = twb_core::tokio::time::timeout(
        std::time::Duration::from_secs(2),
        fresh.get("/api/v1/live"),
    )
    .await
    .expect("the live door must not stay open");
    assert_eq!(live.status, 403, "{}", live.json);
    assert_eq!(live.json["code"], "two_factor_setup_required");

    // Then the second step is set up.
    let status = fresh.get("/api/v1/profile/2fa").await;
    assert_eq!(status.status, 200, "{}", status.json);
    let secret = status.json["secret"].as_str().unwrap().to_owned();
    let code = code_at(&secret, now_unix());
    let enabled = fresh
        .post(
            "/api/v1/profile/2fa",
            json!({"action": "enable", "code": code}),
        )
        .await;
    assert_eq!(enabled.status, 200, "{}", enabled.json);
    let me = fresh.get("/api/v1/me").await;
    assert_eq!(me.json["user"]["two_factor_setup_required"], false);
    assert_eq!(fresh.get(USERS).await.status, 200);
    // Signing in again asks for the code.
    let again = app
        .anonymous()
        .post(
            "/api/v1/auth/login",
            json!({"username": name, "password": "new-password-1"}),
        )
        .await;
    assert_eq!(again.status, 200);
    assert_eq!(again.json, json!({"second_step": true}));
}

#[tokio::test]
async fn an_unreadable_two_step_setting_stops_the_action() {
    let app = app().await;
    let admin = app.admin().await;
    app.write(|tx| {
        tx.execute(
            "INSERT INTO core_settings (key, value) VALUES ('require_2fa_for_admins', 'not-a-bool')
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            [],
        )?;
        Ok(())
    })
    .await;
    let me = admin.get("/api/v1/me").await;
    assert_eq!(me.status, 500, "{}", me.json);
    let list = admin.get(USERS).await;
    assert_eq!(list.status, 500, "{}", list.json);
}

#[tokio::test]
async fn the_person_page_keeps_the_three_attendance_compliance_fields() {
    let app = app().await;
    let member = app.member().await;
    let saved = member
        .put(
            "/api/v1/settings/profile",
            json!({
                "compliance_jurisdiction_preset": "belgium",
                "compliance_standard_daily_hours": 7.5,
                "compliance_standard_weekly_hours": 37.5
            }),
        )
        .await;
    assert_eq!(saved.status, 200, "{}", saved.json);
    let got = member.get("/api/v1/settings/profile").await;
    assert_eq!(got.json["compliance_jurisdiction_preset"], "belgium");
    assert_eq!(got.json["compliance_standard_daily_hours"], 7.5);
    assert_eq!(got.json["compliance_standard_weekly_hours"], 37.5);
    let bad = member
        .put(
            "/api/v1/settings/profile",
            json!({"compliance_standard_daily_hours": 20}),
        )
        .await;
    assert_eq!(bad.status, 400);
    let cleared = member
        .put(
            "/api/v1/settings/profile",
            json!({"compliance_standard_daily_hours": "", "compliance_jurisdiction_preset": ""}),
        )
        .await;
    assert_eq!(cleared.status, 200, "{}", cleared.json);
    assert!(cleared.json["compliance_standard_daily_hours"].is_null());
    assert!(cleared.json["compliance_jurisdiction_preset"].is_null());
}
