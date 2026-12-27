use twb_core::rusqlite::params;
use twb_core::serde_json::{Value, json};
use twb_core::testing::{Client, TestApp};

async fn app() -> TestApp {
    TestApp::new(vec![
        twb_settings::area(),
        twb_time::area(),
        twb_workday::area(),
        twb_stock::area(),
        twb_kiosk::area(),
    ])
    .await
}

struct Stock {
    item: i64,
    item_inactive: i64,
    main: i64,
    depot: i64,
    closed: i64,
}

async fn seed_stock(app: &TestApp, user_id: i64) -> Stock {
    app.write(move |tx| {
        let now = tx.now();
        tx.execute(
            "INSERT INTO stock_items (sku, name, description, category, unit, barcode, is_active, is_trackable,
                 created_at, updated_at, created_by)
             VALUES ('SKU-1', 'Network cable', 'Cat 6 cable', 'Cables', 'pcs', '4006381333931', 1, 1, ?1, ?1, ?2)",
            params![now, user_id],
        )?;
        let item = tx.last_insert_rowid();
        tx.execute(
            "INSERT INTO stock_items (sku, name, unit, barcode, is_active, is_trackable, created_at, updated_at, created_by)
             VALUES ('SKU-OLD', 'Old cable', 'pcs', '111', 0, 1, ?1, ?1, ?2)",
            params![now, user_id],
        )?;
        let item_inactive = tx.last_insert_rowid();
        for (name, code, active) in [
            ("Main store", "MAIN", 1),
            ("Depot", "DEPOT", 1),
            ("Closed store", "CLOSED", 0),
        ] {
            tx.execute(
                "INSERT INTO warehouses (name, code, is_active, created_at, updated_at, created_by)
                 VALUES (?1, ?2, ?3, ?4, ?4, ?5)",
                params![name, code, active, now, user_id],
            )?;
        }
        let main: i64 = tx.query_row(
            "SELECT id FROM warehouses WHERE code = 'MAIN'",
            [],
            |x| x.get(0),
        )?;
        let depot: i64 = tx.query_row(
            "SELECT id FROM warehouses WHERE code = 'DEPOT'",
            [],
            |x| x.get(0),
        )?;
        let closed: i64 = tx.query_row(
            "SELECT id FROM warehouses WHERE code = 'CLOSED'",
            [],
            |x| x.get(0),
        )?;
        tx.execute(
            "INSERT INTO warehouse_stock (warehouse_id, stock_item_id, quantity_on_hand, quantity_reserved,
                 location, created_at, updated_at)
             VALUES (?1, ?2, 100000, 20000, 'A-1', ?3, ?3)",
            params![main, item, now],
        )?;
        tx.execute(
            "INSERT INTO warehouse_stock (warehouse_id, stock_item_id, quantity_on_hand, quantity_reserved,
                 location, created_at, updated_at)
             VALUES (?1, ?2, 50000, 0, NULL, ?3, ?3)",
            params![depot, item, now],
        )?;
        tx.execute(
            "INSERT INTO warehouse_stock (warehouse_id, stock_item_id, quantity_on_hand, quantity_reserved,
                 location, created_at, updated_at)
             VALUES (?1, ?2, 999000, 0, NULL, ?3, ?3)",
            params![closed, item, now],
        )?;
        Ok(Stock {
            item,
            item_inactive,
            main,
            depot,
            closed,
        })
    })
    .await
}

struct Work {
    project: i64,
    task: i64,
    other_project: i64,
    other_task: i64,
}

async fn seed_work(app: &TestApp, user_id: i64) -> Work {
    app.write(move |tx| {
        let now = tx.now();
        tx.execute(
            "INSERT INTO clients (name, status, billable, created_at, updated_at)
             VALUES ('Example Client', 'active', 1, ?1, ?1)",
            [now],
        )?;
        let client = tx.last_insert_rowid();
        tx.execute(
            "INSERT INTO projects (name, client_id, status, billable, created_at, updated_at)
             VALUES ('Harbour lease', ?1, 'active', 1, ?2, ?2)",
            params![client, now],
        )?;
        let project = tx.last_insert_rowid();
        tx.execute(
            "INSERT INTO projects (name, client_id, status, billable, created_at, updated_at)
             VALUES ('Old job', ?1, 'archived', 1, ?2, ?2)",
            params![client, now],
        )?;
        let other_project = tx.last_insert_rowid();
        tx.execute(
            "INSERT INTO tasks (project_id, name, status, created_by, created_at, updated_at)
             VALUES (?1, 'Review annexes', 'todo', ?2, ?3, ?3)",
            params![project, user_id, now],
        )?;
        let task = tx.last_insert_rowid();
        tx.execute(
            "INSERT INTO tasks (project_id, name, status, created_by, created_at, updated_at)
             VALUES (?1, 'Other task', 'todo', ?2, ?3, ?3)",
            params![other_project, user_id, now],
        )?;
        let other_task = tx.last_insert_rowid();
        Ok(Work {
            project,
            task,
            other_project,
            other_task,
        })
    })
    .await
}

async fn new_item(who: &Client, body: Value) -> Value {
    let reply = who.post("/api/kiosk/barcode-lookup", body).await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    reply.json
}

#[tokio::test]
async fn a_barcode_finds_an_item_and_its_stock_levels() {
    let app = app().await;
    let ann = app.member().await;
    let stock = seed_stock(&app, ann.user_id).await;
    let reply = new_item(&ann, json!({"barcode": " 4006381333931 "})).await;
    let item = &reply["item"];
    assert_eq!(item["id"], stock.item);
    assert_eq!(item["sku"], "SKU-1");
    assert_eq!(item["name"], "Network cable");
    assert_eq!(item["barcode"], "4006381333931");
    assert_eq!(item["unit"], "pcs");
    assert_eq!(item["category"], "Cables");
    assert_eq!(item["description"], "Cat 6 cable");
    assert_eq!(item["is_trackable"], true);
    let levels = reply["stock_levels"].as_array().unwrap();
    // Only the active warehouses are shown.
    assert_eq!(levels.len(), 2);
    assert_eq!(levels[0]["warehouse_id"], stock.main);
    assert_eq!(levels[0]["warehouse_name"], "Main store");
    assert_eq!(levels[0]["warehouse_code"], "MAIN");
    assert_eq!(levels[0]["quantity_on_hand"], 10);
    assert_eq!(levels[0]["quantity_reserved"], 2);
    assert_eq!(levels[0]["quantity_available"], 8);
    assert_eq!(levels[0]["location"], "A-1");
    assert_eq!(levels[1]["warehouse_id"], stock.depot);
    assert_eq!(levels[1]["quantity_on_hand"], 5);
    assert_eq!(levels[1]["quantity_available"], 5);

    // SKU, in any letter case.
    let by_sku = new_item(&ann, json!({"barcode": "sku-1"})).await;
    assert_eq!(by_sku["item"]["id"], stock.item);

    let empty = ann
        .post("/api/kiosk/barcode-lookup", json!({"barcode": " "}))
        .await;
    assert_eq!(empty.status, 400, "{}", empty.json);
    assert_eq!(empty.json["error"], "Barcode required");
    let missing = ann
        .post("/api/kiosk/barcode-lookup", json!({"barcode": "nothing"}))
        .await;
    assert_eq!(missing.status, 404, "{}", missing.json);
    assert_eq!(missing.json["error"], "Item not found");
    // An inactive item is not found.
    let inactive = ann
        .post("/api/kiosk/barcode-lookup", json!({"barcode": "111"}))
        .await;
    assert_eq!(inactive.status, 404);
    let _ = stock.item_inactive;
}

#[tokio::test]
async fn a_stock_adjustment_records_a_movement_and_changes_the_level() {
    let app = app().await;
    let worker = app
        .with_permissions(&["manage_stock_movements", "transfer_stock"])
        .await;
    let plain = app.member().await;
    let stock = seed_stock(&app, worker.user_id).await;
    let body = json!({
        "stock_item_id": stock.item,
        "warehouse_id": stock.depot,
        "quantity": 2.5,
        "reason": "Physical count"
    });
    let reply = worker.post("/api/kiosk/adjust-stock", body.clone()).await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    assert_eq!(reply.json["success"], true);
    assert_eq!(reply.json["new_quantity"], 7.5);
    assert_eq!(
        reply.json["message"],
        "Stock adjustment recorded successfully"
    );
    let movement_id = reply.json["movement_id"].as_i64().unwrap();
    let row: (String, i64, i64, String, Option<String>) = app
        .read(move |r| {
            Ok(r.query_row(
                "SELECT movement_type, stock_item_id, quantity, reason, notes FROM stock_movements WHERE id = ?1",
                [movement_id],
                |x| Ok((x.get(0)?, x.get(1)?, x.get(2)?, x.get(3)?, x.get(4)?)),
            )?)
        })
        .await;
    assert_eq!(row.0, "adjustment");
    assert_eq!(row.1, stock.item);
    assert_eq!(row.2, 25_000);
    assert_eq!(row.3, "Physical count");
    assert_eq!(row.4, None);

    // The lookup shows the new level.
    let lookup = new_item(&worker, json!({"barcode": "4006381333931"})).await;
    assert_eq!(lookup["stock_levels"][1]["quantity_on_hand"], 7.5);

    // Without a reason the old default is used.
    let default_reason = worker
        .post(
            "/api/kiosk/adjust-stock",
            json!({"stock_item_id": stock.item, "warehouse_id": stock.depot, "quantity": -1}),
        )
        .await;
    assert_eq!(default_reason.status, 200, "{}", default_reason.json);
    assert_eq!(default_reason.json["new_quantity"], 6.5);

    // A new item in a warehouse without a stock row gets one.
    let created = worker
        .post(
            "/api/kiosk/adjust-stock",
            json!({"stock_item_id": stock.item_inactive, "warehouse_id": stock.main, "quantity": 3}),
        )
        .await;
    assert_eq!(created.status, 404);
    let fresh = app
        .write(move |tx| {
            let now = tx.now();
            tx.execute(
                "INSERT INTO stock_items (sku, name, unit, is_active, is_trackable, created_at, updated_at, created_by)
                 VALUES ('SKU-2', 'Router', 'pcs', 1, 1, ?1, ?1, ?2)",
                params![now, worker.user_id],
            )?;
            Ok(tx.last_insert_rowid())
        })
        .await;
    let added = worker
        .post(
            "/api/kiosk/adjust-stock",
            json!({"stock_item_id": fresh, "warehouse_id": stock.depot, "quantity": "4"}),
        )
        .await;
    assert_eq!(added.status, 200, "{}", added.json);
    assert_eq!(added.json["new_quantity"], 4);

    let zero = worker
        .post(
            "/api/kiosk/adjust-stock",
            json!({"stock_item_id": stock.item, "warehouse_id": stock.depot, "quantity": 0}),
        )
        .await;
    assert_eq!(zero.status, 400, "{}", zero.json);
    assert_eq!(zero.json["error"], "Quantity cannot be zero");
    let huge = worker
        .post(
            "/api/kiosk/adjust-stock",
            json!({"stock_item_id": stock.item, "warehouse_id": stock.depot, "quantity": 2000000}),
        )
        .await;
    assert_eq!(huge.status, 400);
    assert_eq!(
        huge.json["error"],
        "Quantity is too large. Please contact an administrator."
    );
    let no_warehouse = worker
        .post(
            "/api/kiosk/adjust-stock",
            json!({"stock_item_id": stock.item, "quantity": 1}),
        )
        .await;
    assert_eq!(no_warehouse.status, 400);
    assert_eq!(no_warehouse.json["error"], "Item and warehouse required");
    let bad_warehouse = worker
        .post(
            "/api/kiosk/adjust-stock",
            json!({"stock_item_id": stock.item, "warehouse_id": 999, "quantity": 1}),
        )
        .await;
    assert_eq!(bad_warehouse.status, 404);
    assert_eq!(
        bad_warehouse.json["error"],
        "Warehouse not found or inactive"
    );
    let closed_warehouse = worker
        .post(
            "/api/kiosk/adjust-stock",
            json!({"stock_item_id": stock.item, "warehouse_id": stock.closed, "quantity": 1}),
        )
        .await;
    assert_eq!(closed_warehouse.status, 404);

    // A person without the permission may not change stock.
    let refused = plain.post("/api/kiosk/adjust-stock", body).await;
    assert_eq!(refused.status, 403, "{}", refused.json);

    let events = app.events().await;
    assert!(
        events
            .iter()
            .any(|(name, data)| name == "stock_movement.kiosk_adjustment"
                && data["stock_item_id"] == stock.item
                && data["id"] == movement_id)
    );
}

#[tokio::test]
async fn a_stock_transfer_moves_quantity_between_warehouses() {
    let app = app().await;
    let worker = app
        .with_permissions(&["manage_stock_movements", "transfer_stock"])
        .await;
    let plain = app.member().await;
    let stock = seed_stock(&app, worker.user_id).await;
    // Main has 10 on hand with 2 reserved (8 available); Depot has 5.
    let body = json!({
        "stock_item_id": stock.item,
        "from_warehouse_id": stock.main,
        "to_warehouse_id": stock.depot,
        "quantity": 4
    });
    let reply = worker.post("/api/kiosk/transfer-stock", body.clone()).await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    assert_eq!(reply.json["success"], true);
    assert_eq!(reply.json["from_quantity"], 6);
    assert_eq!(reply.json["to_quantity"], 9);
    assert_eq!(
        reply.json["message"],
        "Stock transfer completed successfully"
    );

    let item_id = stock.item;
    let rows: Vec<(String, i64, i64, Option<String>, String)> = app
        .read(move |r| {
            let mut q = r.prepare(
                "SELECT movement_type, warehouse_id, quantity, reference_type, reason
                 FROM stock_movements WHERE stock_item_id = ?1 ORDER BY id",
            )?;
            let rows = q.query_map([item_id], |x| {
                Ok((x.get(0)?, x.get(1)?, x.get(2)?, x.get(3)?, x.get(4)?))
            })?;
            Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
        })
        .await;
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].0, "transfer");
    assert_eq!(rows[0].1, stock.main);
    assert_eq!(rows[0].2, -40_000);
    assert_eq!(rows[0].3.as_deref(), Some("transfer"));
    assert_eq!(rows[0].4, "Transfer from MAIN to DEPOT");
    assert_eq!(rows[1].0, "transfer");
    assert_eq!(rows[1].1, stock.depot);
    assert_eq!(rows[1].2, 40_000);
    assert_eq!(rows[1].3.as_deref(), Some("transfer"));
    assert_eq!(rows[1].4, "Transfer from MAIN to DEPOT");

    let same = worker
        .post(
            "/api/kiosk/transfer-stock",
            json!({"stock_item_id": stock.item, "from_warehouse_id": stock.main, "to_warehouse_id": stock.main, "quantity": 1}),
        )
        .await;
    assert_eq!(same.status, 400, "{}", same.json);
    assert_eq!(
        same.json["error"],
        "Source and destination warehouses must be different"
    );
    let zero = worker
        .post(
            "/api/kiosk/transfer-stock",
            json!({"stock_item_id": stock.item, "from_warehouse_id": stock.main, "to_warehouse_id": stock.depot, "quantity": 0}),
        )
        .await;
    assert_eq!(zero.status, 400);
    assert_eq!(zero.json["error"], "Quantity must be positive");
    // Main has 6 on hand and 2 reserved: 4 available, so 5 is too many.
    let too_many = worker
        .post(
            "/api/kiosk/transfer-stock",
            json!({"stock_item_id": stock.item, "from_warehouse_id": stock.main, "to_warehouse_id": stock.depot, "quantity": 5}),
        )
        .await;
    assert_eq!(too_many.status, 400, "{}", too_many.json);
    assert_eq!(too_many.json["error"], "Insufficient stock available");
    let missing = worker
        .post(
            "/api/kiosk/transfer-stock",
            json!({"stock_item_id": stock.item, "from_warehouse_id": stock.main, "quantity": 1}),
        )
        .await;
    assert_eq!(missing.status, 400);
    assert_eq!(
        missing.json["error"],
        "Item, source warehouse, and destination warehouse required"
    );
    let inactive = worker
        .post(
            "/api/kiosk/transfer-stock",
            json!({"stock_item_id": stock.item_inactive, "from_warehouse_id": stock.main, "to_warehouse_id": stock.depot, "quantity": 1}),
        )
        .await;
    assert_eq!(inactive.status, 404);
    assert_eq!(inactive.json["error"], "Item not found or inactive");
    let from_closed = worker
        .post(
            "/api/kiosk/transfer-stock",
            json!({"stock_item_id": stock.item, "from_warehouse_id": stock.closed, "to_warehouse_id": stock.depot, "quantity": 1}),
        )
        .await;
    assert_eq!(from_closed.status, 404);
    assert_eq!(
        from_closed.json["error"],
        "Source warehouse not found or inactive"
    );
    let to_closed = worker
        .post(
            "/api/kiosk/transfer-stock",
            json!({"stock_item_id": stock.item, "from_warehouse_id": stock.main, "to_warehouse_id": stock.closed, "quantity": 1}),
        )
        .await;
    assert_eq!(to_closed.status, 404);
    assert_eq!(
        to_closed.json["error"],
        "Destination warehouse not found or inactive"
    );

    let refused = plain.post("/api/kiosk/transfer-stock", body).await;
    assert_eq!(refused.status, 403, "{}", refused.json);
    let events = app.events().await;
    assert!(
        events
            .iter()
            .any(|(name, data)| name == "stock_movement.kiosk_transfer"
                && data["from_warehouse_id"] == stock.main
                && data["to_warehouse_id"] == stock.depot)
    );
}

#[tokio::test]
async fn a_timer_starts_and_stops_from_the_kiosk() {
    let app = app().await;
    let ann = app.member().await;
    let work = seed_work(&app, ann.user_id).await;
    let status = ann.get("/api/kiosk/timer-status").await;
    assert_eq!(status.status, 200, "{}", status.json);
    assert_eq!(status.json, json!({"active": false, "timer": null}));

    let started = ann
        .post(
            "/api/kiosk/start-timer",
            json!({"project_id": work.project, "task_id": work.task, "notes": "  Wiring  "}),
        )
        .await;
    assert_eq!(started.status, 200, "{}", started.json);
    assert_eq!(started.json["success"], true);
    assert_eq!(started.json["message"], "Timer started successfully");
    let timer_id = started.json["timer_id"].as_i64().unwrap();

    app.set_now("2026-03-04T11:00:00Z");
    let status = ann.get("/api/kiosk/timer-status").await;
    assert_eq!(status.json["active"], true);
    assert_eq!(status.json["timer"]["id"], timer_id);
    assert_eq!(status.json["timer"]["project_id"], work.project);
    assert_eq!(status.json["timer"]["project_name"], "Harbour lease");
    assert_eq!(status.json["timer"]["task_name"], "Review annexes");
    assert_eq!(status.json["timer"]["start_time"], "2026-03-04T10:00:00Z");
    assert_eq!(status.json["timer"]["duration_formatted"], "01:00:00");

    let again = ann
        .post(
            "/api/kiosk/start-timer",
            json!({"project_id": work.project}),
        )
        .await;
    assert_eq!(again.status, 400, "{}", again.json);
    assert_eq!(again.json["error"], "You already have an active timer");

    let stopped = ann.post("/api/kiosk/stop-timer", json!({})).await;
    assert_eq!(stopped.status, 200, "{}", stopped.json);
    assert_eq!(stopped.json["message"], "Timer stopped successfully");
    let status = ann.get("/api/kiosk/timer-status").await;
    assert_eq!(status.json["active"], false);
    let stop_again = ann.post("/api/kiosk/stop-timer", json!({})).await;
    assert_eq!(stop_again.status, 400);
    assert_eq!(stop_again.json["error"], "No active timer");

    let no_project = ann.post("/api/kiosk/start-timer", json!({})).await;
    assert_eq!(no_project.status, 400);
    assert_eq!(no_project.json["error"], "Project is required");
    let inactive = ann
        .post(
            "/api/kiosk/start-timer",
            json!({"project_id": work.other_project}),
        )
        .await;
    assert_eq!(inactive.status, 400);
    assert_eq!(inactive.json["error"], "Invalid or inactive project");
    let wrong_task = ann
        .post(
            "/api/kiosk/start-timer",
            json!({"project_id": work.project, "task_id": work.other_task}),
        )
        .await;
    assert_eq!(wrong_task.status, 400);
    assert_eq!(
        wrong_task.json["error"],
        "Invalid task for selected project"
    );

    // A person who is not a member of a project with members may not start its timer.
    let boss = app.admin().await;
    app.write(move |tx| {
        tx.execute(
            "INSERT INTO project_members (project_id, user_id) VALUES (?1, ?2)",
            params![work.project, boss.user_id],
        )?;
        Ok(())
    })
    .await;
    let denied = ann
        .post(
            "/api/kiosk/start-timer",
            json!({"project_id": work.project}),
        )
        .await;
    assert_eq!(denied.status, 403, "{}", denied.json);
    assert_eq!(
        denied.json["error"],
        "You do not have access to this project"
    );
}

#[tokio::test]
async fn the_kiosk_starts_and_ends_the_workday() {
    let app = app().await;
    let ann = app.member().await;
    let started = ann
        .post("/api/kiosk/start-workday", json!({"notes": "  Morning  "}))
        .await;
    assert_eq!(started.status, 200, "{}", started.json);
    assert_eq!(started.json["success"], true);
    assert_eq!(started.json["message"], "Workday started");
    let session_id = started.json["session_id"].as_i64().unwrap();
    let status = ann.get("/api/kiosk/workday-status").await;
    assert_eq!(status.status, 200, "{}", status.json);
    assert_eq!(status.json["active"], true);
    assert_eq!(status.json["session"]["id"], session_id);
    assert_eq!(status.json["session"]["source"], "kiosk");
    assert_eq!(status.json["session"]["notes"], "Morning");

    let twice = ann.post("/api/kiosk/start-workday", json!({})).await;
    assert_eq!(twice.status, 400, "{}", twice.json);
    assert_eq!(twice.json["code"], "workday_already_active");

    app.set_now("2026-03-04T11:30:00Z");
    let ended = ann
        .post("/api/kiosk/end-workday", json!({"notes": "Done"}))
        .await;
    assert_eq!(ended.status, 200, "{}", ended.json);
    assert_eq!(ended.json["message"], "Workday ended");
    let status = ann.get("/api/kiosk/workday-status").await;
    assert_eq!(status.json["active"], false);
    assert_eq!(status.json["session"], Value::Null);
    let ended_again = ann.post("/api/kiosk/end-workday", json!({})).await;
    assert_eq!(ended_again.status, 400);
    assert_eq!(ended_again.json["code"], "no_active_workday");

    let stored: (String, i64, Option<String>) = app
        .read(move |r| {
            Ok(r.query_row(
                "SELECT source, duration_seconds, notes FROM workday_sessions WHERE id = ?1",
                [session_id],
                |x| Ok((x.get(0)?, x.get(1)?, x.get(2)?)),
            )?)
        })
        .await;
    assert_eq!(stored.0, "kiosk");
    assert_eq!(stored.1, 5400);
    assert_eq!(stored.2.as_deref(), Some("Morning\nDone"));

    // With the workday module off, the kiosk workday doors are refused.
    app.write(|tx| tx.set_setting("disabled_module_ids", r#"["workday"]"#))
        .await;
    let refused = ann.get("/api/kiosk/workday-status").await;
    assert_eq!(refused.status, 403, "{}", refused.json);
    assert_eq!(refused.json["code"], "module_disabled");
}

#[tokio::test]
async fn the_kiosk_settings_and_lists_come_from_the_office() {
    let app = app().await;
    let ann = app.member().await;
    let boss = app.admin().await;
    let stock = seed_stock(&app, ann.user_id).await;
    let work = seed_work(&app, ann.user_id).await;
    let _ = stock.item_inactive;

    let settings = ann.get("/api/kiosk/settings").await;
    assert_eq!(settings.status, 200, "{}", settings.json);
    assert_eq!(
        settings.json,
        json!({"kiosk_allow_camera_scanning": true, "kiosk_auto_logout_minutes": 15})
    );
    let status = ann.get("/api/v1/kiosk/status").await;
    assert_eq!(
        status.json,
        json!({"enabled": false, "allow_camera_scanning": true, "auto_logout_minutes": 15})
    );

    app.write(|tx| {
        tx.set_setting("kiosk_mode_enabled", "true")?;
        tx.set_setting("kiosk_allow_camera_scanning", "false")?;
        tx.set_setting("kiosk_auto_logout_minutes", "20")
    })
    .await;
    let settings = ann.get("/api/kiosk/settings").await;
    assert_eq!(
        settings.json,
        json!({"kiosk_allow_camera_scanning": false, "kiosk_auto_logout_minutes": 20})
    );
    let status = ann.get("/api/v1/kiosk/status").await;
    assert_eq!(
        status.json,
        json!({"enabled": true, "allow_camera_scanning": false, "auto_logout_minutes": 20})
    );

    let warehouses = ann.get("/api/kiosk/warehouses").await;
    assert_eq!(
        warehouses.json["warehouses"],
        json!([
            {"id": stock.depot, "name": "Depot", "code": "DEPOT"},
            {"id": stock.main, "name": "Main store", "code": "MAIN"}
        ])
    );
    let projects = ann.get("/api/kiosk/projects").await;
    assert_eq!(
        projects.json["projects"],
        json!([{"id": work.project, "name": "Harbour lease", "client_name": "Example Client"}])
    );

    assert_eq!(app.anonymous().get("/api/kiosk/settings").await.status, 401);
    let _ = boss;

    // With the kiosk module off, every kiosk door is closed.
    app.write(|tx| tx.set_setting("disabled_module_ids", r#"["kiosk"]"#))
        .await;
    let refused = ann.get("/api/kiosk/settings").await;
    assert_eq!(refused.status, 403, "{}", refused.json);
    assert_eq!(refused.json["code"], "module_disabled");
}

#[tokio::test]
async fn a_person_can_hide_the_kiosk_menu_switch() {
    let app = app().await;
    let ann = app.member().await;
    let bob = app.member().await;
    let page = "/api/v1/settings/kiosk";
    assert_eq!(ann.get(page).await.json, json!({"ui_show_kiosk": true}));
    let saved = ann.put(page, json!({"ui_show_kiosk": false})).await;
    assert_eq!(saved.json, json!({"ui_show_kiosk": false}));
    assert_eq!(
        ann.get("/api/v1/me").await.json["settings"]["ui_show_kiosk"],
        false
    );
    assert_eq!(bob.get(page).await.json["ui_show_kiosk"], true);
}

#[tokio::test]
async fn kiosk_sign_in_lists_people_checks_the_password_and_refuses_sso_only() {
    let app = app().await;
    let admin = app.admin().await;
    let member = app.member().await;
    let hash = twb_core::auth::hash_password("kiosk-pass").expect("hash");
    for id in [admin.user_id, member.user_id] {
        let hash = hash.clone();
        app.write(move |tx| {
            tx.execute(
                "UPDATE users SET password_hash = ?1 WHERE id = ?2",
                params![hash, id],
            )?;
            Ok(())
        })
        .await;
    }
    let anonymous = app.anonymous();

    // Kiosk mode is off by default.
    let reply = anonymous
        .post(
            "/api/v1/kiosk/login",
            json!({"username": &member.username, "password": "kiosk-pass"}),
        )
        .await;
    assert_eq!(reply.status, 403);
    let people = anonymous.get("/api/v1/kiosk/login/people").await.json;
    assert_eq!(people["enabled"], false);
    assert_eq!(people["people"], json!([]));

    app.write(|tx| tx.set_setting("kiosk_mode_enabled", "true"))
        .await;
    let people = anonymous.get("/api/v1/kiosk/login/people").await.json;
    assert_eq!(people["enabled"], true);
    assert_eq!(people["sso_only"], false);
    assert_eq!(people["requires_password"], true);
    let names: Vec<String> = people["people"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["username"].as_str().unwrap().to_owned())
        .collect();
    assert!(names.contains(&admin.username));
    assert!(names.contains(&member.username));

    // A wrong password is refused; the right one starts a session (no "remember").
    let reply = anonymous
        .post(
            "/api/v1/kiosk/login",
            json!({"username": &member.username, "password": "wrong"}),
        )
        .await;
    assert_eq!(reply.status, 401);
    let reply = anonymous
        .post(
            "/api/v1/kiosk/login",
            json!({"username": &member.username, "password": "kiosk-pass"}),
        )
        .await;
    assert_eq!(reply.status, 200, "{}", reply.text());
    let cookie = reply
        .headers
        .get("set-cookie")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_owned();
    assert!(cookie.starts_with("twb_session="));
    assert!(!cookie.contains("Max-Age"), "{cookie}");
    let token = cookie
        .split(';')
        .next()
        .unwrap()
        .trim_start_matches("twb_session=")
        .to_owned();
    let signed_in = app
        .anonymous()
        .with_header("cookie", format!("twb_session={token}"));
    assert_eq!(signed_in.get("/api/v1/me").await.status, 200);

    // SSO-only sign-in has no kiosk path (the sso area declares auth_method).
    let sso_app = TestApp::new(vec![
        twb_settings::area(),
        twb_kiosk::area(),
        twb_sso::area(),
    ])
    .await;
    let sso_admin = sso_app.admin().await;
    let hash = twb_core::auth::hash_password("kiosk-pass").expect("hash");
    let sso_id = sso_admin.user_id;
    sso_app
        .write(move |tx| {
            tx.execute(
                "UPDATE users SET password_hash = ?1 WHERE id = ?2",
                params![hash, sso_id],
            )?;
            tx.set_setting("kiosk_mode_enabled", "true")?;
            tx.set_setting("auth_method", "oidc")
        })
        .await;
    let anonymous = sso_app.anonymous();
    let people = anonymous.get("/api/v1/kiosk/login/people").await.json;
    assert_eq!(people["sso_only"], true);
    assert_eq!(people["people"], json!([]));
    let reply = anonymous
        .post(
            "/api/v1/kiosk/login",
            json!({"username": &sso_admin.username, "password": "kiosk-pass"}),
        )
        .await;
    assert_eq!(reply.status, 403);
    assert_eq!(reply.json["code"], "sso_only");
}

#[tokio::test]
async fn kiosk_without_passwords_still_asks_an_admin_by_any_role() {
    let app = TestApp::new(vec![
        twb_settings::area(),
        twb_time::area(),
        twb_workday::area(),
        twb_stock::area(),
        twb_kiosk::area(),
        twb_sso::area(),
    ])
    .await;
    let admin = app.admin().await;
    let person = app.member().await;
    let plain = app.member().await;
    let admin_role = app
        .write(|tx| {
            tx.set_setting("kiosk_mode_enabled", "true")?;
            tx.set_setting("auth_method", "none")?;
            Ok(
                tx.query_row("SELECT id FROM roles WHERE name = 'admin'", [], |x| {
                    x.get::<_, i64>(0)
                })?,
            )
        })
        .await;
    // `person` has the old `role` column "user" but is an administrator through a role.
    let person_id = person.user_id;
    app.write(move |tx| {
        tx.execute(
            "INSERT INTO user_roles (user_id, role_id, assigned_at) VALUES (?1, ?2, ?3)",
            params![person_id, admin_role, tx.now()],
        )?;
        Ok(())
    })
    .await;
    let anonymous = app.anonymous();

    // A plain person still signs in without a password when the office signs in that way.
    let open = anonymous
        .post(
            "/api/v1/kiosk/login",
            json!({"username": &plain.username, "password": ""}),
        )
        .await;
    assert_eq!(open.status, 200, "{}", open.text());

    // An administrator by role with no password: refused with the administrator text.
    let refused = anonymous
        .post(
            "/api/v1/kiosk/login",
            json!({"username": &person.username, "password": ""}),
        )
        .await;
    assert_eq!(refused.status, 401, "{}", refused.text());
    assert_eq!(refused.json["code"], "wrong_login");
    assert_eq!(
        refused.json["error"],
        "Administrator accounts require a password before kiosk login."
    );

    // With a password set, the administrator must type it; the right one opens the kiosk.
    let hash = twb_core::auth::hash_password("admin-pass").expect("hash");
    let person_id = person.user_id;
    app.write(move |tx| {
        tx.execute(
            "UPDATE users SET password_hash = ?1 WHERE id = ?2",
            params![hash, person_id],
        )?;
        Ok(())
    })
    .await;
    let empty = anonymous
        .post(
            "/api/v1/kiosk/login",
            json!({"username": &person.username, "password": ""}),
        )
        .await;
    assert_eq!(empty.status, 401, "{}", empty.text());
    let right = anonymous
        .post(
            "/api/v1/kiosk/login",
            json!({"username": &person.username, "password": "admin-pass"}),
        )
        .await;
    assert_eq!(right.status, 200, "{}", right.text());
    // The old `role` column administrator is asked too.
    let admin_id = admin.user_id;
    app.write(move |tx| {
        tx.execute(
            "UPDATE users SET password_hash = NULL WHERE id = ?1",
            params![admin_id],
        )?;
        Ok(())
    })
    .await;
    let refused_old = anonymous
        .post(
            "/api/v1/kiosk/login",
            json!({"username": &admin.username, "password": ""}),
        )
        .await;
    assert_eq!(refused_old.status, 401, "{}", refused_old.text());
    assert_eq!(
        refused_old.json["error"],
        "Administrator accounts require a password before kiosk login."
    );
}
