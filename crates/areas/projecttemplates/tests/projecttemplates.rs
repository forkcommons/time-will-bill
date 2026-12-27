//! Project templates, through the real doors.

use serde_json::{Value, json};
use twb_core::rusqlite::params;
use twb_core::testing::{Client, TestApp};

async fn add_client(app: &TestApp, name: &str) -> i64 {
    let name = name.to_owned();
    app.write(move |tx| {
        let now = tx.now();
        tx.execute(
            "INSERT INTO clients (name, billable, status, created_at, updated_at)
             VALUES (?1, 1, 'active', ?2, ?2)",
            params![name, now],
        )?;
        Ok(tx.last_insert_rowid())
    })
    .await
}

fn app_areas() -> Vec<twb_core::Area> {
    vec![
        twb_projects::area(),
        twb_projecttemplates::area(),
        twb_tasks::area(),
    ]
}

async fn new_template(client: &Client, body: Value) -> i64 {
    let reply = client.post("/api/v1/project-templates", body).await;
    assert_eq!(reply.status, 201, "{}", reply.json);
    reply.json["template"]["id"].as_i64().expect("template id")
}

#[tokio::test]
async fn a_template_is_made_changed_and_deleted_by_its_creator() {
    let app = TestApp::new(app_areas()).await;
    let manager = app.manager().await;
    let other = app.manager().await;
    let viewer = app.role("viewer").await;

    let denied = viewer
        .post("/api/v1/project-templates", json!({"name": "No"}))
        .await;
    assert_eq!(denied.status, 403);

    let made = manager
        .post(
            "/api/v1/project-templates",
            json!({
                "name": "Web build",
                "description": "A web project",
                "category": "Web",
                "tags": "html, css",
                "billable": true,
                "hourly_rate": "90",
                "estimated_hours": "40",
                "budget_amount": "5000",
                "budget_threshold_percent": 75,
                "billing_ref": "PO-9",
                "code": "web1",
                "is_public": false,
                "tasks": [
                    {"name": "Plan", "priority": "high", "estimated_hours": "4"},
                    {"name": "Build", "priority": "medium", "estimated_hours": "20"},
                    {"name": " ", "priority": "low"}
                ],
            }),
        )
        .await;
    assert_eq!(made.status, 201, "{}", made.json);
    let template = &made.json["template"];
    let id = template["id"].as_i64().unwrap();
    assert_eq!(template["name"], "Web build");
    assert_eq!(template["category"], "Web");
    assert_eq!(template["tags"], json!(["html", "css"]));
    assert_eq!(template["config"]["hourly_rate"], 90);
    assert_eq!(template["config"]["estimated_hours"], 40);
    assert_eq!(template["config"]["budget_amount"], 5000);
    assert_eq!(template["config"]["budget_threshold_percent"], 75);
    assert_eq!(template["config"]["code"], "WEB1");
    assert_eq!(template["config"]["billing_type"], "hourly");
    assert_eq!(template["tasks"].as_array().unwrap().len(), 2);
    assert_eq!(template["tasks"][0]["priority"], "high");
    assert_eq!(template["tasks"][1]["status"], "todo");
    assert_eq!(template["usage_count"], 0);
    assert_eq!(template["is_public"], false);

    let got = manager
        .get(&format!("/api/v1/project-templates/{id}"))
        .await;
    assert_eq!(got.status, 200);
    assert_eq!(got.json["project_template"]["name"], "Web build");

    let changed = manager
        .patch(
            &format!("/api/v1/project-templates/{id}"),
            json!({"name": "Web build 2", "tags": ["new"], "tasks": [{"name": "One"}], "is_public": true}),
        )
        .await;
    assert_eq!(changed.status, 200, "{}", changed.json);
    assert_eq!(changed.json["template"]["name"], "Web build 2");
    assert_eq!(changed.json["template"]["tags"], json!(["new"]));
    assert_eq!(
        changed.json["template"]["tasks"].as_array().unwrap().len(),
        1
    );
    assert_eq!(changed.json["template"]["is_public"], true);
    // Values not sent stay.
    assert_eq!(changed.json["template"]["config"]["hourly_rate"], 90);

    let wrong_type = manager
        .patch(
            &format!("/api/v1/project-templates/{id}"),
            json!({"billing_type": "weekly"}),
        )
        .await;
    assert_eq!(wrong_type.status, 400);
    let bad_name = manager
        .post("/api/v1/project-templates", json!({"name": " "}))
        .await;
    assert_eq!(bad_name.status, 400);

    let other_edit = other
        .patch(
            &format!("/api/v1/project-templates/{id}"),
            json!({"name": "Stolen"}),
        )
        .await;
    assert_eq!(other_edit.status, 403);
    let other_delete = other
        .delete(&format!("/api/v1/project-templates/{id}"))
        .await;
    assert_eq!(other_delete.status, 403);

    let removed = manager
        .delete(&format!("/api/v1/project-templates/{id}"))
        .await;
    assert_eq!(removed.status, 200);
    assert_eq!(
        manager
            .get(&format!("/api/v1/project-templates/{id}"))
            .await
            .status,
        404
    );
    let events = app.events().await;
    assert!(
        events
            .iter()
            .any(|(name, p)| name == "project_template.created" && p["id"] == id)
    );
    assert!(
        events
            .iter()
            .any(|(name, p)| name == "project_template.updated" && p["id"] == id)
    );
    assert!(
        events
            .iter()
            .any(|(name, p)| name == "project_template.deleted" && p["id"] == id)
    );
}

#[tokio::test]
async fn a_private_template_is_hidden_from_others_and_public_ones_are_shown() {
    let app = TestApp::new(app_areas()).await;
    let manager = app.manager().await;
    let other = app.manager().await;
    let member = app.member().await;

    let private = new_template(&manager, json!({"name": "Private", "category": "Web"})).await;
    let public = new_template(
        &manager,
        json!({"name": "Public", "category": "Web", "is_public": true}),
    )
    .await;
    let other_own = new_template(&other, json!({"name": "Other own", "category": "Mobile"})).await;

    let list = manager.get("/api/v1/project-templates").await;
    assert_eq!(list.status, 200);
    let names: Vec<String> = list.json["project_templates"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["name"].as_str().unwrap().to_owned())
        .collect();
    assert!(names.contains(&"Private".to_owned()));
    assert!(names.contains(&"Public".to_owned()));
    assert!(!names.contains(&"Other own".to_owned()));
    assert_eq!(list.json["categories"], json!(["Mobile", "Web"]));

    let other_view = other
        .get(&format!("/api/v1/project-templates/{private}"))
        .await;
    assert_eq!(other_view.status, 404);
    let other_view_public = other
        .get(&format!("/api/v1/project-templates/{public}"))
        .await;
    assert_eq!(other_view_public.status, 200);
    let member_view = member
        .get(&format!("/api/v1/project-templates/{private}"))
        .await;
    assert_eq!(member_view.status, 404);

    let filter_public = other.get("/api/v1/project-templates?public=true").await;
    let public_names: Vec<String> = filter_public.json["project_templates"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["name"].as_str().unwrap().to_owned())
        .collect();
    assert_eq!(public_names, ["Public"]);
    let filter_category = other.get("/api/v1/project-templates?category=Web").await;
    assert_eq!(filter_category.json["total"], 1);
    let search = other.get("/api/v1/project-templates?q=Other").await;
    assert_eq!(search.json["total"], 1);

    // A private template can be made public.
    manager
        .patch(
            &format!("/api/v1/project-templates/{private}"),
            json!({"is_public": true}),
        )
        .await;
    assert_eq!(
        member
            .get(&format!("/api/v1/project-templates/{private}"))
            .await
            .status,
        200
    );
    let _ = public;
    let _ = other_own;
}

#[tokio::test]
async fn a_project_is_made_from_a_template_with_its_tasks_and_settings() {
    let app = TestApp::new(app_areas()).await;
    let manager = app.manager().await;
    let other = app.manager().await;
    let member = app.member().await;
    let client_id = add_client(&app, "Harbour").await;

    let template = new_template(
        &manager,
        json!({
            "name": "Retainer",
            "description": "Monthly retainer",
            "billable": true,
            "hourly_rate": 90,
            "estimated_hours": 30,
            "budget_amount": 3000,
            "budget_threshold_percent": 85,
            "billing_ref": "REF-1",
            "code": "RET",
            "tasks": [
                {"name": "Kickoff", "priority": "high", "estimated_hours": 2},
                {"name": "Report", "priority": "low", "estimated_hours": "3"}
            ],
        }),
    )
    .await;

    let no_client = manager
        .post(
            &format!("/api/v1/project-templates/{template}/create-project"),
            json!({}),
        )
        .await;
    assert_eq!(no_client.status, 400);

    let denied = member
        .post(
            &format!("/api/v1/project-templates/{template}/create-project"),
            json!({"client_id": client_id}),
        )
        .await;
    assert_eq!(denied.status, 403);

    let reply = manager
        .post(
            &format!("/api/v1/project-templates/{template}/create-project"),
            json!({"client_id": client_id}),
        )
        .await;
    assert_eq!(reply.status, 201, "{}", reply.json);
    let project = &reply.json["project"];
    let project_id = project["id"].as_i64().unwrap();
    assert_eq!(project["name"], "Retainer");
    assert_eq!(project["description"], "Monthly retainer");
    assert_eq!(project["hourly_rate"], 90);
    assert_eq!(project["estimated_hours"], 30);
    assert_eq!(project["budget_amount"], 3000);
    assert_eq!(project["budget_threshold_percent"], 85);
    assert_eq!(project["billing_ref"], "REF-1");
    assert_eq!(project["code"], "RET");
    assert_eq!(project["billing_type"], "hourly");
    assert_eq!(reply.json["template"]["usage_count"], 1);
    assert!(reply.json["template"]["last_used_at"].as_str().is_some());

    let detail = manager.get(&format!("/api/v1/projects/{project_id}")).await;
    assert_eq!(detail.status, 200, "{}", detail.json);
    let tasks = detail.json["tasks"].as_array().unwrap();
    assert_eq!(tasks.len(), 2);
    assert_eq!(tasks[0]["name"], "Kickoff");
    assert_eq!(tasks[0]["priority"], "high");
    assert_eq!(tasks[0]["estimated_hours"], 2);
    assert_eq!(tasks[0]["status"], "todo");

    // Overrides win; a second use with the same code is refused.
    let second = manager
        .post(
            &format!("/api/v1/project-templates/{template}/create-project"),
            json!({"client_id": client_id, "name": "Second", "hourly_rate": 110, "code": "RET2", "billing_ref": "REF-2"}),
        )
        .await;
    assert_eq!(second.status, 201, "{}", second.json);
    assert_eq!(second.json["project"]["name"], "Second");
    assert_eq!(second.json["project"]["hourly_rate"], 110);
    assert_eq!(second.json["project"]["code"], "RET2");
    assert_eq!(second.json["project"]["billing_ref"], "REF-2");

    let duplicate_code = manager
        .post(
            &format!("/api/v1/project-templates/{template}/create-project"),
            json!({"client_id": client_id, "name": "Third", "code": "RET2"}),
        )
        .await;
    assert_eq!(duplicate_code.status, 400);

    // A private template of another person cannot be used.
    let private = new_template(&other, json!({"name": "Own only"})).await;
    assert_eq!(
        manager
            .post(
                &format!("/api/v1/project-templates/{private}/create-project"),
                json!({"client_id": client_id}),
            )
            .await
            .status,
        404
    );

    // A fixed fee template makes a fixed fee project.
    let fixed = new_template(
        &manager,
        json!({"name": "Fixed one", "billable": true, "billing_type": "fixed", "hourly_rate": 0}),
    )
    .await;
    let made = manager
        .post(
            &format!("/api/v1/project-templates/{fixed}/create-project"),
            json!({"client_id": client_id}),
        )
        .await;
    assert_eq!(made.status, 201, "{}", made.json);
    assert_eq!(made.json["project"]["billing_type"], "fixed");

    // A non-billable template makes a nonbillable project.
    let nonbillable = new_template(
        &manager,
        json!({"name": "Free", "billing_type": "nonbillable"}),
    )
    .await;
    let made = manager
        .post(
            &format!("/api/v1/project-templates/{nonbillable}/create-project"),
            json!({"client_id": client_id}),
        )
        .await;
    assert_eq!(made.status, 201, "{}", made.json);
    assert_eq!(made.json["project"]["billing_type"], "nonbillable");
}

#[tokio::test]
async fn the_person_setting_shows_and_saves() {
    let app = TestApp::new(app_areas()).await;
    let manager = app.manager().await;
    let page = "/api/v1/settings/projecttemplates";
    let got = manager.get(page).await;
    assert_eq!(got.status, 200, "{}", got.json);
    assert_eq!(got.json["ui_show_project_templates"], true);
    let saved = manager
        .put(page, json!({"ui_show_project_templates": false}))
        .await;
    assert_eq!(saved.status, 200, "{}", saved.json);
    let got = manager.get(page).await;
    assert_eq!(got.json["ui_show_project_templates"], false);
    let anon = app.anonymous().get("/api/v1/project-templates").await;
    assert_eq!(anon.status, 401);
}

#[tokio::test]
async fn a_project_from_a_template_needs_no_tasks_area_and_writes_no_task_log_or_event() {
    let app = TestApp::new(vec![twb_projects::area(), twb_projecttemplates::area()]).await;
    let manager = app.manager().await;
    let client_id = add_client(&app, "Harbour").await;
    let long_name = "K".repeat(250);
    let long_description = "D".repeat(5001);
    let template = new_template(
        &manager,
        json!({
            "name": "Plain",
            "tasks": [{
                "name": long_name,
                "description": long_description,
                "priority": "high",
                "estimated_hours": 2,
            }],
        }),
    )
    .await;
    let reply = manager
        .post(
            &format!("/api/v1/project-templates/{template}/create-project"),
            json!({"client_id": client_id}),
        )
        .await;
    assert_eq!(reply.status, 201, "{}", reply.json);
    let project_id = reply.json["project"]["id"].as_i64().unwrap();
    let (name, description, status, priority): (String, String, String, String) = app
        .read(move |r| {
            Ok(r.query_row(
                "SELECT name, description, status, priority FROM tasks WHERE project_id = ?1",
                [project_id],
                |x| Ok((x.get(0)?, x.get(1)?, x.get(2)?, x.get(3)?)),
            )?)
        })
        .await;
    assert_eq!(name.len(), 250, "the old insert has no length limit");
    assert_eq!(
        description.len(),
        5001,
        "the old insert keeps the description"
    );
    assert_eq!((status.as_str(), priority.as_str()), ("todo", "high"));
    let task_logs: i64 = app
        .read(|r| {
            Ok(r.query_row(
                "SELECT count(*) FROM audit_logs WHERE entity_type = 'task'",
                [],
                |x| x.get(0),
            )?)
        })
        .await;
    assert_eq!(task_logs, 0, "the old insert wrote no task log");
    let task_events = app
        .events()
        .await
        .into_iter()
        .filter(|(name, _)| name == "task.created")
        .count();
    assert_eq!(task_events, 0, "the old insert wrote no task event");
}
