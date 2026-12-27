//! Fix7 review rev3 proofs as normal tests: users, profile password, last administrator.

use serde_json::json;
use twb_core::testing::TestApp;

const USERS: &str = "/api/v1/users";

async fn test_app() -> TestApp {
    TestApp::new(vec![
        twb_users::area(),
        twb_apikeys::area(),
        twb_prices::area(),
    ])
    .await
}

async fn active_admins(app: &TestApp) -> i64 {
    app.read(|r| {
        Ok(r.query_row(
            "SELECT count(*) FROM users WHERE is_active = 1 AND (role = 'admin' OR EXISTS (
                SELECT 1 FROM user_roles ur JOIN roles ro ON ro.id = ur.role_id
                WHERE ur.user_id = users.id AND ro.name IN ('admin', 'super_admin')))",
            [],
            |x| x.get(0),
        )?)
    })
    .await
}

#[tokio::test]
async fn a_manager_cannot_change_archive_demote_delete_or_read_an_admin() {
    let app = test_app().await;
    let admin = app.admin().await;
    let _admin2 = app.admin().await; // so the last-admin guard does not apply
    let manager = app.manager().await;
    let admin_id = admin.user_id;

    let reply = manager
        .put(
            &format!("{USERS}/{admin_id}"),
            json!({"email": "changed-by-manager@example.test"}),
        )
        .await;
    assert_eq!(reply.status, 403, "manager edits admin: {}", reply.json);

    let reply = manager
        .put(&format!("{USERS}/{admin_id}"), json!({"is_active": false}))
        .await;
    assert_eq!(
        reply.status, 403,
        "manager archives admin through edit: {}",
        reply.json
    );

    let reply = manager
        .post(&format!("{USERS}/{admin_id}/archive"), json!({}))
        .await;
    assert_eq!(reply.status, 403, "manager archives admin: {}", reply.json);

    let reply = manager
        .put(
            &format!("{USERS}/{admin_id}"),
            json!({"roles": ["user"], "role": "user"}),
        )
        .await;
    assert_eq!(reply.status, 403, "manager demotes admin: {}", reply.json);

    let reply = manager
        .put(
            &format!("{USERS}/{admin_id}/roles"),
            json!({"roles": ["user"]}),
        )
        .await;
    assert_eq!(
        reply.status, 403,
        "manager demotes admin via roles: {}",
        reply.json
    );

    let reply = manager.delete(&format!("{USERS}/{admin_id}")).await;
    assert_eq!(reply.status, 403, "manager deletes admin: {}", reply.json);

    let reply = manager
        .post(&format!("{USERS}/{admin_id}/erase"), json!({"reason": "x"}))
        .await;
    assert_eq!(reply.status, 403, "manager erases admin: {}", reply.json);

    let reply = manager
        .post(&format!("{USERS}/{admin_id}/invite"), json!({}))
        .await;
    assert_eq!(
        reply.status, 403,
        "manager invites an admin: {}",
        reply.json
    );

    let reply = manager
        .get(&format!("{USERS}/{admin_id}/permissions"))
        .await;
    assert_eq!(
        reply.status, 403,
        "manager reads admin permissions: {}",
        reply.json
    );

    let reply = manager.get(&format!("{USERS}/{admin_id}/see-as")).await;
    assert_eq!(
        reply.status, 403,
        "manager reads admin see-as: {}",
        reply.json
    );

    let reply = manager.get(&format!("{USERS}/{admin_id}/roles")).await;
    assert_eq!(
        reply.status, 403,
        "manager reads admin roles: {}",
        reply.json
    );

    // The admin is still an active administrator and nothing changed.
    let row = admin.get(&format!("{USERS}/{admin_id}")).await;
    assert_eq!(row.json["user"]["is_admin"], true);
    assert_eq!(
        row.json["user"]["email"],
        admin.username.to_owned() + "@example.test"
    );
    assert!(active_admins(&app).await >= 2);
}

#[tokio::test]
async fn the_last_administrator_cannot_remove_the_admin_role_through_any_door() {
    let app = test_app().await;
    let admin = app.admin().await;
    let admin_id = admin.user_id;

    let reply = admin
        .put(
            &format!("{USERS}/{admin_id}"),
            json!({"roles": ["user"], "role": "user"}),
        )
        .await;
    assert_eq!(
        reply.status, 409,
        "last admin demotes self through edit: {}",
        reply.json
    );
    assert!(active_admins(&app).await >= 1);

    let reply = admin
        .put(
            &format!("{USERS}/{admin_id}/roles"),
            json!({"roles": ["user"]}),
        )
        .await;
    assert_eq!(
        reply.status, 409,
        "last admin demotes self through roles: {}",
        reply.json
    );
    assert!(active_admins(&app).await >= 1);

    let reply = admin
        .post(&format!("{USERS}/{admin_id}/archive"), json!({}))
        .await;
    assert_eq!(
        reply.status, 409,
        "last admin archives self: {}",
        reply.json
    );

    let reply = admin.delete(&format!("{USERS}/{admin_id}")).await;
    assert_eq!(reply.status, 409, "last admin deletes self: {}", reply.json);

    let reply = admin
        .post(&format!("{USERS}/{admin_id}/erase"), json!({}))
        .await;
    assert_eq!(reply.status, 409, "last admin erases self: {}", reply.json);
    assert!(active_admins(&app).await >= 1);

    // A super admin is no exception to the last-admin rule.
    let app = test_app().await;
    let boss = app.role("super_admin").await;
    let boss_id = boss.user_id;
    let reply = boss
        .put(
            &format!("{USERS}/{boss_id}"),
            json!({"roles": ["user"], "role": "user"}),
        )
        .await;
    assert_eq!(
        reply.status, 409,
        "last super admin demotes self: {}",
        reply.json
    );
    let reply = boss
        .put(
            &format!("{USERS}/{boss_id}/roles"),
            json!({"roles": ["user"]}),
        )
        .await;
    assert_eq!(
        reply.status, 409,
        "last super admin demotes self via roles: {}",
        reply.json
    );
    assert!(active_admins(&app).await >= 1);
}

#[tokio::test]
async fn an_outside_account_cannot_get_a_local_password() {
    let app = test_app().await;
    let admin = app.admin().await;
    let alice = app.with_permissions(&[]).await;
    let id = alice.user_id;
    for provider in ["ldap", "oidc", "saml"] {
        app.write(move |tx| {
            tx.execute(
                "UPDATE users SET auth_provider = ?1, password_hash = NULL WHERE id = ?2",
                (provider, id),
            )?;
            Ok(())
        })
        .await;
        let reply = alice
            .put(
                "/api/v1/profile",
                json!({"password": "new-local-password", "password_confirm": "new-local-password"}),
            )
            .await;
        assert_eq!(
            reply.status, 409,
            "profile password for {provider}: {}",
            reply.json
        );
        let reply = alice
            .post(
                "/api/v1/auth/change-password",
                json!({
                    "new_password": "new-local-password",
                    "confirm_password": "new-local-password"
                }),
            )
            .await;
        assert_eq!(
            reply.status, 409,
            "change-password for {provider}: {}",
            reply.json
        );
        let reply = admin
            .put(
                &format!("{USERS}/{id}"),
                json!({"new_password": "admin-set-password", "password_confirm": "admin-set-password"}),
            )
            .await;
        assert_eq!(
            reply.status, 409,
            "admin password for {provider}: {}",
            reply.json
        );
        let hash: Option<String> = app
            .read(move |r| {
                Ok(
                    r.query_row("SELECT password_hash FROM users WHERE id = ?1", [id], |x| {
                        x.get(0)
                    })?,
                )
            })
            .await;
        assert!(hash.is_none(), "no local hash on a {provider} account");
    }
}

#[tokio::test]
async fn profile_password_is_refused_when_the_office_turns_local_passwords_off() {
    use twb_core::{Area, Setting};
    let auth_method = Area::new("authmethod").settings(&[Setting::choice(
        "auth_method",
        &["none", "local", "oidc", "ldap", "saml", "both", "all"],
        "local",
        "Sign-in method",
    )]);
    let app = TestApp::new(vec![twb_users::area(), auth_method]).await;
    let alice = app.with_permissions(&[]).await;
    app.write(|tx| tx.set_setting("auth_method", "oidc")).await;
    let reply = alice
        .put(
            "/api/v1/profile",
            json!({"password": "new-local-password", "password_confirm": "new-local-password"}),
        )
        .await;
    assert_eq!(reply.status, 409, "{}", reply.json);
}
