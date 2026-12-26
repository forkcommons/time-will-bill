use twb_core::rusqlite::params;
use twb_core::serde_json::{Value, json};
use twb_core::testing::{Client, TestApp};
use twb_core::{Date, Dec4, User};

const PERIODS: &str = "/api/v1/timesheet-periods";
const POLICY: &str = "/api/v1/timesheet-policy";

async fn app() -> TestApp {
    TestApp::new(vec![twb_approvals::area()]).await
}

async fn new_period(who: &Client, date: &str) -> i64 {
    let reply = who.post(PERIODS, json!({"reference_date": date})).await;
    assert_eq!(reply.status, 201, "{}", reply.json);
    reply.json["timesheet_period"]["id"]
        .as_i64()
        .expect("period id")
}

async fn set_policy(admin: &Client, body: Value) -> Value {
    let reply = admin.put(POLICY, body).await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    reply.json["timesheet_policy"].clone()
}

async fn add_client_project(app: &TestApp) -> (i64, i64) {
    app.write(|tx| {
        let now = tx.now();
        tx.execute(
            "INSERT INTO clients (name, created_at, updated_at) VALUES ('Example Client', ?1, ?1)",
            [now],
        )?;
        let client = tx.last_insert_rowid();
        tx.execute(
            "INSERT INTO projects (name, client_id, created_at, updated_at) VALUES ('Harbour lease', ?1, ?2, ?2)",
            params![client, now],
        )?;
        Ok((client, tx.last_insert_rowid()))
    })
    .await
}

#[allow(clippy::too_many_arguments)]
async fn add_entry(
    app: &TestApp,
    user_id: i64,
    day: &str,
    seconds: Option<i64>,
    project_id: Option<i64>,
    client_id: Option<i64>,
    billable: bool,
    open: bool,
) -> i64 {
    let day = day.to_owned();
    app.write(move |tx| {
        let now = tx.now();
        let start = format!("{day}T09:00:00Z");
        let end = if open {
            None
        } else {
            Some(format!("{day}T10:00:00Z"))
        };
        tx.execute(
            "INSERT INTO time_entries (user_id, project_id, client_id, work_date, start_time, end_time,
                 duration_seconds, billable, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?9)",
            params![
                user_id,
                project_id,
                client_id,
                day,
                start,
                end,
                seconds,
                billable,
                now
            ],
        )?;
        Ok(tx.last_insert_rowid())
    })
    .await
}

async fn add_approval_policy(
    app: &TestApp,
    project_id: Option<i64>,
    user_id: Option<i64>,
    applies_to_all: bool,
    billable_only: bool,
    approvers: &[i64],
) -> i64 {
    let approvers = approvers
        .iter()
        .map(i64::to_string)
        .collect::<Vec<_>>()
        .join(",");
    app.write(move |tx| {
        let now = tx.now();
        tx.execute(
            "INSERT INTO approval_policies (project_id, user_id, applies_to_all, requires_approval,
                 approval_levels, approver_user_ids, min_hours, billable_only, auto_approve_for_admins,
                 enabled, created_at, updated_at)
             VALUES (?1, ?2, ?3, 1, 1, ?4, NULL, ?5, 0, 1, ?6, ?6)",
            params![
                project_id,
                user_id,
                applies_to_all,
                approvers,
                billable_only,
                now
            ],
        )?;
        Ok(tx.last_insert_rowid())
    })
    .await
}

async fn request_approval(
    app: &TestApp,
    viewer_id: i64,
    entry_id: i64,
    comment: Option<&str>,
    approvers: Option<Vec<i64>>,
) -> twb_core::Result<twb_approvals::store::ApprovalView> {
    let comment = comment.map(str::to_owned);
    app.app
        .write(move |tx| {
            let viewer = User::load(tx, viewer_id)?
                .ok_or_else(|| twb_core::Error::internal("no such test user"))?;
            twb_approvals::store::request_approval(tx, &viewer, entry_id, comment, approvers)
        })
        .await
}

async fn request(app: &TestApp, viewer_id: i64, entry_id: i64) -> i64 {
    request_approval(app, viewer_id, entry_id, Some("please"), None)
        .await
        .expect("approval requested")
        .id
}

async fn approvers_of(app: &TestApp, entry_id: i64) -> Vec<i64> {
    app.read(move |r| twb_approvals::store::approvers_for_time_entry(r, entry_id))
        .await
}

#[tokio::test]
async fn the_week_of_a_day_is_made_once_and_lists_under_the_old_key() {
    let app = app().await;
    let ann = app.member().await;
    let bob = app.member().await;
    let admin = app.admin().await;

    let reply = ann
        .post(PERIODS, json!({"reference_date": "2026-03-04"}))
        .await;
    assert_eq!(reply.status, 201, "{}", reply.json);
    let period = &reply.json["timesheet_period"];
    assert_eq!(period["period_start"], "2026-03-02");
    assert_eq!(period["period_end"], "2026-03-08");
    assert_eq!(period["period_type"], "weekly");
    assert_eq!(period["status"], "draft");
    assert_eq!(period["is_locked"], false);
    assert_eq!(period["user_id"], ann.user_id);
    assert_eq!(period["username"], ann.username);
    let id = period["id"].as_i64().unwrap();

    // The same week again gives the same period.
    let again = ann
        .post(PERIODS, json!({"reference_date": "2026-03-08"}))
        .await;
    assert_eq!(again.status, 201);
    assert_eq!(again.json["timesheet_period"]["id"], id);

    // Another person's period for the same week is their own.
    let bob_id = new_period(&bob, "2026-03-04").await;
    assert_ne!(bob_id, id);

    let own = ann.get(PERIODS).await;
    assert_eq!(own.status, 200, "{}", own.json);
    assert_eq!(own.json["total"], 1);
    assert_eq!(own.json["items"][0]["id"], id);
    assert_eq!(own.json["timesheet_periods"], own.json["items"]);

    let all = admin.get(PERIODS).await;
    assert_eq!(all.json["total"], 2);
    let filtered = admin
        .get(&format!("{PERIODS}?user_id={}", ann.user_id))
        .await;
    assert_eq!(filtered.json["total"], 1);
    let drafts = admin.get(&format!("{PERIODS}?status=draft")).await;
    assert_eq!(drafts.json["total"], 2);
    let closed = admin.get(&format!("{PERIODS}?status=closed")).await;
    assert_eq!(closed.json["total"], 0);
    let by_date = admin
        .get(&format!(
            "{PERIODS}?start_date=2026-03-09&end_date=2026-03-15"
        ))
        .await;
    assert_eq!(by_date.json["total"], 0);

    // An admin may make a period for another person; others always get their own.
    let for_ann = admin
        .post(
            PERIODS,
            json!({"reference_date": "2026-03-11", "user_id": ann.user_id}),
        )
        .await;
    assert_eq!(for_ann.status, 201);
    assert_eq!(for_ann.json["timesheet_period"]["user_id"], ann.user_id);
    assert_eq!(
        for_ann.json["timesheet_period"]["period_start"],
        "2026-03-09"
    );
    let self_only = bob
        .post(
            PERIODS,
            json!({"reference_date": "2026-03-18", "user_id": ann.user_id}),
        )
        .await;
    assert_eq!(self_only.json["timesheet_period"]["user_id"], bob.user_id);
}

#[tokio::test]
async fn wrong_inputs_are_refused_with_a_field() {
    let app = app().await;
    let ann = app.member().await;
    let admin = app.admin().await;

    let bad_date = ann
        .post(PERIODS, json!({"reference_date": "2026-3-4"}))
        .await;
    assert_eq!(bad_date.status, 400, "{}", bad_date.json);
    assert!(bad_date.json["fields"]["reference_date"].is_string());
    assert_eq!(bad_date.json["code"], "validation_error");

    let bad_type = ann.post(PERIODS, json!({"period_type": 5})).await;
    assert_eq!(bad_type.status, 400);
    assert!(bad_type.json["fields"]["period_type"].is_string());

    let admin_missing = admin
        .post(
            PERIODS,
            json!({"reference_date": "2026-03-04", "user_id": 9999}),
        )
        .await;
    assert_eq!(admin_missing.status, 400);
    assert!(admin_missing.json["fields"]["user_id"].is_string());

    let bad_status = ann.get(&format!("{PERIODS}?status=open")).await;
    assert_eq!(bad_status.status, 400);
    assert!(bad_status.json["fields"]["status"].is_string());

    let bad_range = admin.get(&format!("{PERIODS}?start_date=soon")).await;
    assert_eq!(bad_range.status, 400);
    assert!(bad_range.json["fields"]["start_date"].is_string());

    let bad_days = admin.put(POLICY, json!({"auto_lock_days": "soon"})).await;
    assert_eq!(bad_days.status, 400);
    assert!(bad_days.json["fields"]["auto_lock_days"].is_string());

    let bad_approvers = admin.put(POLICY, json!({"approver_user_ids": "ann"})).await;
    assert_eq!(bad_approvers.status, 400);
    assert!(bad_approvers.json["fields"]["approver_user_ids"].is_string());

    let bad_flag = admin
        .put(POLICY, json!({"enable_multi_level_approval": "perhaps"}))
        .await;
    assert_eq!(bad_flag.status, 400);
    assert!(bad_flag.json["fields"]["enable_multi_level_approval"].is_string());
}

#[tokio::test]
async fn a_person_submits_only_their_week_and_an_open_timer_stops_it() {
    let app = app().await;
    let ann = app.member().await;
    let bob = app.member().await;
    let id = new_period(&ann, "2026-03-04").await;

    let not_owner = bob.post(&format!("{PERIODS}/{id}/submit"), json!({})).await;
    assert_eq!(not_owner.status, 400, "{}", not_owner.json);
    assert_eq!(
        not_owner.json["error"],
        "You can only submit your own period"
    );

    let timer = add_entry(
        &app,
        ann.user_id,
        "2026-03-03",
        None,
        None,
        None,
        true,
        true,
    )
    .await;
    let with_timer = ann.post(&format!("{PERIODS}/{id}/submit"), json!({})).await;
    assert_eq!(with_timer.status, 400);
    assert_eq!(
        with_timer.json["error"],
        "Stop active timers in this period before submitting"
    );
    app.write(move |tx| {
        tx.execute("DELETE FROM time_entries WHERE id = ?1", [timer])?;
        Ok(())
    })
    .await;

    let submitted = ann.post(&format!("{PERIODS}/{id}/submit"), json!({})).await;
    assert_eq!(submitted.status, 200, "{}", submitted.json);
    assert_eq!(submitted.json["message"], "Timesheet period submitted");
    assert_eq!(submitted.json["timesheet_period"]["status"], "submitted");
    assert_eq!(
        submitted.json["timesheet_period"]["submitted_by"],
        ann.user_id
    );
    assert_eq!(
        submitted.json["timesheet_period"]["submitted_at"],
        "2026-03-04T10:00:00Z"
    );

    let events = app.events().await;
    assert!(
        events
            .iter()
            .any(|(name, payload)| name == "timesheet_period.submitted"
                && payload["id"] == id
                && payload["user_id"] == ann.user_id)
    );
}

#[tokio::test]
async fn an_approver_approves_and_rejects_a_submitted_week() {
    let app = app().await;
    let ann = app.member().await;
    let bob = app.member().await;
    let manager = app.manager().await;
    let admin = app.admin().await;
    set_policy(&admin, json!({"approver_user_ids": [manager.user_id]})).await;

    let first = new_period(&ann, "2026-03-04").await;
    ann.post(&format!("{PERIODS}/{first}/submit"), json!({}))
        .await;

    let denied = bob
        .post(&format!("{PERIODS}/{first}/approve"), json!({}))
        .await;
    assert_eq!(denied.status, 403, "{}", denied.json);
    assert_eq!(denied.json["error"], "Access denied");

    let approved = manager
        .post(
            &format!("{PERIODS}/{first}/approve"),
            json!({"comment": "Looks right"}),
        )
        .await;
    assert_eq!(approved.status, 200, "{}", approved.json);
    assert_eq!(approved.json["message"], "Timesheet period approved");
    assert_eq!(approved.json["timesheet_period"]["status"], "approved");
    assert_eq!(
        approved.json["timesheet_period"]["approved_by"],
        manager.user_id
    );
    assert_eq!(
        approved.json["timesheet_period"]["close_reason"],
        "Looks right"
    );

    let second = new_period(&ann, "2026-03-11").await;
    ann.post(&format!("{PERIODS}/{second}/submit"), json!({}))
        .await;
    let no_reason = manager
        .post(
            &format!("{PERIODS}/{second}/reject"),
            json!({"reason": "  "}),
        )
        .await;
    assert_eq!(no_reason.status, 400, "{}", no_reason.json);
    assert_eq!(no_reason.json["error"], "reason is required");

    let rejected = manager
        .post(
            &format!("{PERIODS}/{second}/reject"),
            json!({"reason": "Fix the hours"}),
        )
        .await;
    assert_eq!(rejected.status, 200, "{}", rejected.json);
    assert_eq!(rejected.json["message"], "Timesheet period rejected");
    assert_eq!(rejected.json["timesheet_period"]["status"], "rejected");
    assert_eq!(
        rejected.json["timesheet_period"]["rejected_by"],
        manager.user_id
    );
    assert_eq!(
        rejected.json["timesheet_period"]["rejection_reason"],
        "Fix the hours"
    );
    assert_eq!(
        rejected.json["timesheet_period"]["approved_by"],
        Value::Null
    );

    // A rejected period can be approved again, as the old program.
    let again = manager
        .post(&format!("{PERIODS}/{second}/approve"), json!({}))
        .await;
    assert_eq!(again.status, 200);
    assert_eq!(again.json["timesheet_period"]["status"], "approved");

    let not_admin = manager
        .post(&format!("{PERIODS}/{second}/close"), json!({}))
        .await;
    assert_eq!(not_admin.status, 403);
    assert_eq!(not_admin.json["error"], "Only admins can close periods");

    // Approving an approved period does nothing new.
    let twice = manager
        .post(&format!("{PERIODS}/{second}/approve"), json!({}))
        .await;
    assert_eq!(twice.status, 400);
    assert_eq!(
        twice.json["error"],
        "Only submitted/rejected periods can be approved"
    );
}

#[tokio::test]
async fn multi_level_approval_asks_the_primary_then_the_secondary_approver() {
    let app = app().await;
    let ann = app.member().await;
    let primary = app.manager().await;
    let secondary = app.manager().await;
    let admin = app.admin().await;
    set_policy(
        &admin,
        json!({
            "approver_user_ids": [primary.user_id, secondary.user_id],
            "enable_multi_level_approval": true,
        }),
    )
    .await;

    let id = new_period(&ann, "2026-03-04").await;
    ann.post(&format!("{PERIODS}/{id}/submit"), json!({})).await;

    let wrong_primary = secondary
        .post(&format!("{PERIODS}/{id}/approve"), json!({}))
        .await;
    assert_eq!(wrong_primary.status, 400, "{}", wrong_primary.json);
    assert_eq!(
        wrong_primary.json["error"],
        "This period is awaiting primary approver sign-off"
    );

    let first = primary
        .post(
            &format!("{PERIODS}/{id}/approve"),
            json!({"comment": "first"}),
        )
        .await;
    assert_eq!(first.status, 200, "{}", first.json);
    assert_eq!(first.json["timesheet_period"]["status"], "submitted");
    assert_eq!(
        first.json["timesheet_period"]["approved_by"],
        primary.user_id
    );
    assert_eq!(
        first.json["timesheet_period"]["secondary_approved_by"],
        Value::Null
    );
    assert_eq!(first.json["timesheet_period"]["close_reason"], "first");

    let wrong_secondary = primary
        .post(&format!("{PERIODS}/{id}/approve"), json!({}))
        .await;
    assert_eq!(wrong_secondary.status, 400);
    assert_eq!(
        wrong_secondary.json["error"],
        "Only the secondary approver may complete this approval"
    );

    let second = secondary
        .post(&format!("{PERIODS}/{id}/approve"), json!({}))
        .await;
    assert_eq!(second.status, 200, "{}", second.json);
    assert_eq!(second.json["timesheet_period"]["status"], "approved");
    assert_eq!(
        second.json["timesheet_period"]["secondary_approved_by"],
        secondary.user_id
    );
    assert_eq!(
        second.json["timesheet_period"]["approved_by"],
        primary.user_id
    );
}

#[tokio::test]
async fn closing_a_week_locks_its_days_and_announces_the_attendance_lock() {
    let app = app().await;
    let ann = app.member().await;
    let bob = app.member().await;
    let admin = app.admin().await;
    let manager = app.manager().await;
    let id = new_period(&ann, "2026-03-04").await;
    ann.post(&format!("{PERIODS}/{id}/submit"), json!({})).await;

    let closed = admin
        .post(
            &format!("{PERIODS}/{id}/close"),
            json!({"reason": "Month end"}),
        )
        .await;
    assert_eq!(closed.status, 200, "{}", closed.json);
    assert_eq!(closed.json["message"], "Timesheet period closed");
    let period = &closed.json["timesheet_period"];
    assert_eq!(period["status"], "closed");
    assert_eq!(period["is_locked"], true);
    assert_eq!(period["closed_by"], admin.user_id);
    assert_eq!(period["closed_at"], "2026-03-04T10:00:00Z");
    assert_eq!(period["close_reason"], "Month end");

    // Closing again keeps the same closed moment.
    app.set_now("2026-03-05T08:00:00Z");
    let again = admin
        .post(&format!("{PERIODS}/{id}/close"), json!({}))
        .await;
    assert_eq!(again.status, 200);
    assert_eq!(
        again.json["timesheet_period"]["closed_at"],
        "2026-03-04T10:00:00Z"
    );
    app.set_now("2026-03-04T10:00:00Z");

    // The public lock rule.
    let locked = app
        .read({
            let ann_id = ann.user_id;
            move |r| twb_approvals::is_locked(r, ann_id, Date::parse("2026-03-04").unwrap())
        })
        .await;
    let lock = locked.expect("the week is closed");
    assert_eq!(lock.period_id, Some(id));
    assert_eq!(
        lock.reason,
        "The timesheet period Mar 02 - Mar 08, 2026 is closed."
    );
    let monday = app
        .read({
            let ann_id = ann.user_id;
            move |r| twb_approvals::is_locked(r, ann_id, Date::parse("2026-03-02").unwrap())
        })
        .await;
    assert!(monday.is_some());
    let next_week = app
        .read({
            let ann_id = ann.user_id;
            move |r| twb_approvals::is_locked(r, ann_id, Date::parse("2026-03-09").unwrap())
        })
        .await;
    assert!(next_week.is_none());
    let other_person = app
        .read({
            let bob_id = bob.user_id;
            move |r| twb_approvals::is_locked(r, bob_id, Date::parse("2026-03-04").unwrap())
        })
        .await;
    assert!(other_person.is_none());
    let range = app
        .read({
            let ann_id = ann.user_id;
            move |r| {
                twb_approvals::is_locked_range(
                    r,
                    ann_id,
                    Date::parse("2026-03-01").unwrap(),
                    Date::parse("2026-03-02").unwrap(),
                )
            }
        })
        .await;
    assert_eq!(range.and_then(|l| l.period_id), Some(id));

    // The event carries the days, so that the attendance area can lock them (old lock_days_for_period).
    let events = app.events().await;
    let closed_event = events
        .iter()
        .find(|(name, payload)| name == "timesheet_period.closed" && payload["id"] == id)
        .expect("closed event");
    assert_eq!(closed_event.1["user_id"], ann.user_id);
    assert_eq!(closed_event.1["period_start"], "2026-03-02");
    assert_eq!(closed_event.1["period_end"], "2026-03-08");
    assert_eq!(closed_event.1["auto_locked"], false);

    // A closed period refuses changes.
    let submit = ann.post(&format!("{PERIODS}/{id}/submit"), json!({})).await;
    assert_eq!(submit.status, 400);
    assert_eq!(submit.json["error"], "Closed period cannot be submitted");
    let approve = admin
        .post(&format!("{PERIODS}/{id}/approve"), json!({}))
        .await;
    assert_eq!(approve.status, 400);
    assert_eq!(
        approve.json["error"],
        "Only submitted/rejected periods can be approved"
    );
    let delete = ann.delete(&format!("{PERIODS}/{id}")).await;
    assert_eq!(delete.status, 400);
    assert_eq!(
        delete.json["error"],
        "Only draft or rejected periods can be deleted"
    );

    // The locked periods CSV lists the closed week for an approver only.
    let csv = admin.get("/api/v1/reports/locked-periods.csv").await;
    assert_eq!(csv.status, 200, "{}", csv.text());
    assert!(
        csv.headers
            .get("content-type")
            .and_then(|v| v.to_str().ok())
            .is_some_and(|v| v.starts_with("text/csv"))
    );
    let text = csv.text();
    assert!(text.contains(
        "id,user_id,period_type,period_start,period_end,status,closed_at,closed_by,close_reason"
    ));
    assert!(text.contains("2026-03-02"));
    assert!(text.contains("Month end"));
    let empty = admin
        .get("/api/v1/reports/locked-periods.csv?start_date=2026-03-09&end_date=2026-03-15")
        .await;
    assert_eq!(empty.status, 200);
    assert!(!empty.text().contains("Month end"));
    let refused = manager.get("/api/v1/reports/locked-periods.csv").await;
    assert_eq!(refused.status, 403);
    assert_eq!(refused.json["error"], "Access denied");
    let member_refused = bob.get("/api/v1/reports/locked-periods.csv").await;
    assert_eq!(member_refused.status, 403);
}

#[tokio::test]
async fn a_period_is_deleted_only_as_a_draft_or_rejected_by_its_owner_or_an_admin() {
    let app = app().await;
    let ann = app.member().await;
    let bob = app.member().await;
    let admin = app.admin().await;

    let draft = new_period(&ann, "2026-03-04").await;
    let not_owner = bob.delete(&format!("{PERIODS}/{draft}")).await;
    assert_eq!(not_owner.status, 400, "{}", not_owner.json);
    assert_eq!(
        not_owner.json["error"],
        "Only the period owner or an admin can delete it"
    );
    let deleted = ann.delete(&format!("{PERIODS}/{draft}")).await;
    assert_eq!(deleted.status, 200, "{}", deleted.json);
    assert_eq!(deleted.json["message"], "Timesheet period deleted");

    let submitted = new_period(&ann, "2026-03-11").await;
    ann.post(&format!("{PERIODS}/{submitted}/submit"), json!({}))
        .await;
    let too_late = ann.delete(&format!("{PERIODS}/{submitted}")).await;
    assert_eq!(too_late.status, 400);
    assert_eq!(
        too_late.json["error"],
        "Only draft or rejected periods can be deleted"
    );
    admin
        .post(
            &format!("{PERIODS}/{submitted}/reject"),
            json!({"reason": "Please fix"}),
        )
        .await;
    let by_admin = admin.delete(&format!("{PERIODS}/{submitted}")).await;
    assert_eq!(by_admin.status, 200);

    let another = new_period(&ann, "2026-03-18").await;
    let admin_deletes_draft = admin.delete(&format!("{PERIODS}/{another}")).await;
    assert_eq!(admin_deletes_draft.status, 200);

    let missing = ann.delete(&format!("{PERIODS}/9999")).await;
    assert_eq!(missing.status, 400);
    assert_eq!(missing.json["error"], "Timesheet period not found");
}

#[tokio::test]
async fn the_auto_lock_job_closes_old_approved_or_submitted_weeks_once() {
    let app = app().await;
    let ann = app.member().await;
    let bob = app.member().await;
    let admin = app.admin().await;
    set_policy(&admin, json!({"auto_lock_days": 7})).await;

    // Week of 16 February ends 22 February: 10 days old, so it is due.
    let old = new_period(&ann, "2026-02-18").await;
    ann.post(&format!("{PERIODS}/{old}/submit"), json!({}))
        .await;
    admin
        .post(&format!("{PERIODS}/{old}/approve"), json!({}))
        .await;
    // Week of 23 February ends 1 March: 3 days old, stays.
    let recent = new_period(&ann, "2026-02-25").await;
    ann.post(&format!("{PERIODS}/{recent}/submit"), json!({}))
        .await;
    admin
        .post(&format!("{PERIODS}/{recent}/approve"), json!({}))
        .await;
    // A draft from the same old week stays a draft.
    let draft = new_period(&ann, "2026-02-09").await;
    // A submitted week of another person is due too.
    let submitted = new_period(&bob, "2026-02-18").await;
    bob.post(&format!("{PERIODS}/{submitted}/submit"), json!({}))
        .await;

    app.run_job("approvals.auto_lock").await;

    let old_after = ann.get(&format!("{PERIODS}?status=closed")).await;
    assert_eq!(old_after.json["total"], 1, "{}", old_after.json);
    let closed = &old_after.json["items"][0];
    assert_eq!(closed["id"], old);
    assert_eq!(closed["status"], "closed");
    assert_eq!(closed["closed_at"], "2026-03-04T10:00:00Z");
    assert_eq!(closed["closed_by"], Value::Null);

    let bob_after = bob.get(PERIODS).await;
    assert_eq!(bob_after.json["items"][0]["id"], submitted);
    assert_eq!(bob_after.json["items"][0]["status"], "closed");

    let ann_all = ann.get(PERIODS).await;
    let status_of = |id: i64| -> Value {
        ann_all.json["items"]
            .as_array()
            .unwrap()
            .iter()
            .find(|p| p["id"] == id)
            .map(|p| p["status"].clone())
            .unwrap_or(Value::Null)
    };
    assert_eq!(status_of(recent), "approved");
    assert_eq!(status_of(draft), "draft");

    let closed_events = |events: &[(String, Value)]| -> usize {
        events
            .iter()
            .filter(|(name, payload)| {
                name == "timesheet_period.closed" && payload["auto_locked"] == true
            })
            .count()
    };
    let events = app.events().await;
    assert_eq!(closed_events(&events), 2);

    // Running it again closes nothing new.
    app.run_job("approvals.auto_lock").await;
    let events = app.events().await;
    assert_eq!(closed_events(&events), 2);

    // Without auto_lock_days the job does nothing.
    set_policy(&admin, json!({"auto_lock_days": null})).await;
    let carol = app.member().await;
    let carol_old = new_period(&carol, "2026-02-18").await;
    carol
        .post(&format!("{PERIODS}/{carol_old}/submit"), json!({}))
        .await;
    app.run_job("approvals.auto_lock").await;
    let still = carol.get(PERIODS).await;
    assert_eq!(still.json["items"][0]["status"], "submitted");
}

#[tokio::test]
async fn the_policy_starts_with_defaults_and_only_an_admin_changes_it() {
    let app = app().await;
    let ann = app.member().await;
    let manager = app.manager().await;
    let admin = app.admin().await;

    let defaults = admin.get(POLICY).await;
    assert_eq!(defaults.status, 200, "{}", defaults.json);
    let policy = &defaults.json["timesheet_policy"];
    assert_eq!(policy["default_period_type"], "weekly");
    assert_eq!(policy["auto_lock_days"], Value::Null);
    assert_eq!(policy["approver_user_ids"], json!([]));
    assert_eq!(policy["enable_multi_level_approval"], false);
    assert_eq!(policy["require_rejection_comment"], true);
    assert_eq!(policy["enable_admin_override"], true);
    assert_eq!(policy["created_at"], "2026-03-04T10:00:00Z");

    let not_approver = ann.get(POLICY).await;
    assert_eq!(not_approver.status, 403);
    assert_eq!(not_approver.json["error"], "Access denied");
    let not_admin = ann.put(POLICY, json!({"auto_lock_days": 3})).await;
    assert_eq!(not_admin.status, 403);
    assert_eq!(not_admin.json["error"], "Access denied");

    let updated = set_policy(
        &admin,
        json!({
            "default_period_type": " Monthly ",
            "auto_lock_days": 14,
            "approver_user_ids": [manager.user_id],
            "enable_multi_level_approval": false,
            "require_rejection_comment": false,
            "enable_admin_override": false,
        }),
    )
    .await;
    assert_eq!(updated["default_period_type"], "monthly");
    assert_eq!(updated["auto_lock_days"], 14);
    assert_eq!(updated["approver_user_ids"], json!([manager.user_id]));
    assert_eq!(updated["require_rejection_comment"], false);
    assert_eq!(updated["enable_admin_override"], false);

    // An approver may read the policy now.
    let manager_read = manager.get(POLICY).await;
    assert_eq!(manager_read.status, 200);

    // PATCH changes only what it sends.
    let patched = admin
        .patch(POLICY, json!({"require_rejection_comment": true}))
        .await;
    assert_eq!(patched.status, 200, "{}", patched.json);
    assert_eq!(
        patched.json["timesheet_policy"]["require_rejection_comment"],
        true
    );
    assert_eq!(patched.json["timesheet_policy"]["auto_lock_days"], 14);

    let cleared = admin
        .patch(
            POLICY,
            json!({"auto_lock_days": null, "approver_user_ids": []}),
        )
        .await;
    assert_eq!(cleared.status, 200);
    assert_eq!(
        cleared.json["timesheet_policy"]["auto_lock_days"],
        Value::Null
    );
    assert_eq!(
        cleared.json["timesheet_policy"]["approver_user_ids"],
        json!([])
    );
    let manager_denied = manager.get(POLICY).await;
    assert_eq!(manager_denied.status, 403);
}

#[tokio::test]
async fn an_entry_approval_follows_the_policy_approver_and_hides_from_others() {
    let app = app().await;
    let ann = app.member().await;
    let other = app.member().await;
    let manager = app.manager().await;
    let admin = app.admin().await;
    let (_client, project) = add_client_project(&app).await;
    add_approval_policy(&app, Some(project), None, false, false, &[manager.user_id]).await;
    let entry = add_entry(
        &app,
        ann.user_id,
        "2026-03-03",
        Some(5400),
        Some(project),
        None,
        true,
        false,
    )
    .await;

    let view = request_approval(&app, ann.user_id, entry, Some("  for review "), None)
        .await
        .expect("approval requested");
    let id = view.id;
    assert_eq!(view.status, twb_approvals::rules::ApprovalStatus::Pending);
    assert_eq!(view.time_entry_id, entry);
    assert_eq!(view.request_comment.as_deref(), Some("for review"));
    assert_eq!(view.parent_approval_id, None);
    assert_eq!(view.approval_level, 1);
    assert_eq!(view.time_entry.duration_seconds, 5400);
    assert_eq!(
        view.time_entry.project_name.as_deref(),
        Some("Harbour lease")
    );
    assert_eq!(
        view.time_entry.client_name.as_deref(),
        Some("Example Client")
    );
    assert_eq!(
        view.requester_username.as_deref(),
        Some(ann.username.as_str())
    );
    assert!(!view.can_approve);

    let detail = manager
        .get(&format!("/api/v1/time-entry-approvals/{id}"))
        .await;
    assert_eq!(detail.status, 200, "{}", detail.json);
    assert_eq!(detail.json["approval"]["id"], id);
    assert_eq!(detail.json["approval"]["can_approve"], true);
    assert_eq!(detail.json["approval"]["time_entry"]["id"], entry);

    let by_requester = ann.get(&format!("/api/v1/time-entry-approvals/{id}")).await;
    assert_eq!(by_requester.status, 200);
    assert_eq!(by_requester.json["approval"]["can_approve"], false);

    let hidden = other
        .get(&format!("/api/v1/time-entry-approvals/{id}"))
        .await;
    assert_eq!(hidden.status, 404, "{}", hidden.json);

    let as_admin = admin
        .get(&format!("/api/v1/time-entry-approvals/{id}"))
        .await;
    assert_eq!(as_admin.status, 200);
    assert_eq!(as_admin.json["approval"]["can_approve"], true);

    let missing = admin.get("/api/v1/time-entry-approvals/9999").await;
    assert_eq!(missing.status, 404);

    let pending = manager.get("/api/v1/approvals/pending").await;
    assert_eq!(pending.status, 200, "{}", pending.json);
    assert_eq!(pending.json["approvals"][0]["id"], id);
    assert_eq!(
        other.get("/api/v1/approvals/pending").await.json["approvals"],
        json!([])
    );
    assert_eq!(
        ann.get("/api/v1/approvals/pending").await.json["approvals"],
        json!([])
    );
    let mine = ann.get("/api/v1/approvals/mine").await;
    assert_eq!(mine.json["approvals"][0]["id"], id);
    assert_eq!(
        manager.get("/api/v1/approvals/mine").await.json["approvals"],
        json!([])
    );

    let not_authorized = other
        .post(
            &format!("/api/v1/time-entry-approvals/{id}/approve"),
            json!({}),
        )
        .await;
    assert_eq!(not_authorized.status, 400, "{}", not_authorized.json);
    assert_eq!(not_authorized.json["error"], "Not authorized to approve");

    let approved = manager
        .post(
            &format!("/api/v1/time-entry-approvals/{id}/approve"),
            json!({"comment": "ok"}),
        )
        .await;
    assert_eq!(approved.status, 200, "{}", approved.json);
    assert_eq!(approved.json["success"], true);
    assert_eq!(approved.json["message"], "Time entry approved");
    assert_eq!(approved.json["approval"]["status"], "approved");
    assert_eq!(approved.json["approval"]["approved_by"], manager.user_id);
    assert_eq!(approved.json["approval"]["approval_comment"], "ok");
    assert_eq!(
        approved.json["approval"]["approved_at"],
        "2026-03-04T10:00:00Z"
    );
    assert_eq!(
        approved.json["approval"]["approver_username"],
        manager.username
    );

    let twice = manager
        .post(
            &format!("/api/v1/time-entry-approvals/{id}/approve"),
            json!({}),
        )
        .await;
    assert_eq!(twice.status, 400);
    assert_eq!(twice.json["error"], "Approval is not pending");
    assert_eq!(
        manager.get("/api/v1/approvals/pending").await.json["approvals"],
        json!([])
    );

    // A second request is allowed once the first is finished; while it is pending it is refused.
    let second = request(&app, ann.user_id, entry).await;
    assert_ne!(second, id);
    let double = request_approval(&app, ann.user_id, entry, None, None).await;
    assert!(double.is_err());
    assert_eq!(double.err().unwrap().message, "Approval already pending");
}

#[tokio::test]
async fn a_rejection_needs_a_reason_and_only_the_requester_cancels() {
    let app = app().await;
    let ann = app.member().await;
    let other = app.member().await;
    let manager = app.manager().await;
    let (_client, project) = add_client_project(&app).await;
    add_approval_policy(&app, Some(project), None, false, false, &[manager.user_id]).await;
    let entry = add_entry(
        &app,
        ann.user_id,
        "2026-03-03",
        Some(3600),
        Some(project),
        None,
        true,
        false,
    )
    .await;
    let id = request(&app, ann.user_id, entry).await;

    let no_reason = manager
        .post(
            &format!("/api/v1/time-entry-approvals/{id}/reject"),
            json!({}),
        )
        .await;
    assert_eq!(no_reason.status, 400, "{}", no_reason.json);
    assert_eq!(no_reason.json["error"], "Rejection reason required");

    let not_approver = other
        .post(
            &format!("/api/v1/time-entry-approvals/{id}/reject"),
            json!({"reason": "no"}),
        )
        .await;
    assert_eq!(not_approver.status, 400);
    assert_eq!(not_approver.json["error"], "Not authorized to reject");

    let rejected = manager
        .post(
            &format!("/api/v1/time-entry-approvals/{id}/reject"),
            json!({"rejection_reason": "Wrong project"}),
        )
        .await;
    assert_eq!(rejected.status, 200, "{}", rejected.json);
    assert_eq!(rejected.json["message"], "Time entry rejected");
    assert_eq!(rejected.json["approval"]["status"], "rejected");
    assert_eq!(rejected.json["approval"]["approved_by"], manager.user_id);
    assert_eq!(
        rejected.json["approval"]["rejection_reason"],
        "Wrong project"
    );
    assert_eq!(
        rejected.json["approval"]["rejected_at"],
        "2026-03-04T10:00:00Z"
    );

    let second_entry = add_entry(
        &app,
        ann.user_id,
        "2026-03-04",
        Some(3600),
        Some(project),
        None,
        true,
        false,
    )
    .await;
    let second = request(&app, ann.user_id, second_entry).await;
    let not_requester = manager
        .post(
            &format!("/api/v1/time-entry-approvals/{second}/cancel"),
            json!({}),
        )
        .await;
    assert_eq!(not_requester.status, 400);
    assert_eq!(not_requester.json["error"], "Not authorized to cancel");

    let cancelled = ann
        .post(
            &format!("/api/v1/time-entry-approvals/{second}/cancel"),
            json!({}),
        )
        .await;
    assert_eq!(cancelled.status, 200, "{}", cancelled.json);
    assert_eq!(cancelled.json["message"], "Approval cancelled");
    assert_eq!(cancelled.json["approval"]["status"], "cancelled");

    let again = ann
        .post(
            &format!("/api/v1/time-entry-approvals/{second}/cancel"),
            json!({}),
        )
        .await;
    assert_eq!(again.status, 400);
    assert_eq!(again.json["error"], "Cannot cancel non-pending approval");
}

#[tokio::test]
async fn multi_level_entry_approval_waits_for_each_level() {
    let app = app().await;
    let ann = app.member().await;
    let primary = app.manager().await;
    let secondary = app.manager().await;
    let (_client, project) = add_client_project(&app).await;
    add_approval_policy(
        &app,
        Some(project),
        None,
        false,
        false,
        &[primary.user_id, secondary.user_id],
    )
    .await;
    let entry = add_entry(
        &app,
        ann.user_id,
        "2026-03-03",
        Some(7200),
        Some(project),
        None,
        true,
        false,
    )
    .await;

    let view = request_approval(&app, ann.user_id, entry, None, None)
        .await
        .expect("approval requested");
    let first_id = view.id;

    let rows = app
        .read(move |r| {
            let mut q = r.prepare(
                "SELECT id, approval_level, parent_approval_id FROM time_entry_approvals
                 WHERE time_entry_id = ?1 ORDER BY approval_level",
            )?;
            let rows = q
                .query_map([entry], |row| {
                    Ok((
                        row.get::<_, i64>(0)?,
                        row.get::<_, i64>(1)?,
                        row.get::<_, Option<i64>>(2)?,
                    ))
                })?
                .collect::<twb_core::rusqlite::Result<Vec<_>>>()?;
            Ok(rows)
        })
        .await;
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].0, first_id);
    assert_eq!(rows[0].1, 1);
    assert_eq!(rows[0].2, None);
    assert_eq!(rows[1].1, 2);
    assert_eq!(rows[1].2, Some(first_id));
    let second_id = rows[1].0;

    let first = primary
        .post(
            &format!("/api/v1/time-entry-approvals/{first_id}/approve"),
            json!({}),
        )
        .await;
    assert_eq!(first.status, 200, "{}", first.json);
    assert_eq!(
        first.json["message"],
        "Approved, awaiting next level approval"
    );
    assert_eq!(first.json["approval"]["status"], "approved");

    let events = app.events().await;
    assert!(
        events
            .iter()
            .any(|(name, payload)| name == "time_entry_approval.approved"
                && payload["id"] == first_id
                && payload["pending_next"] == true
                && payload["next_id"] == second_id)
    );

    let second = secondary
        .post(
            &format!("/api/v1/time-entry-approvals/{second_id}/approve"),
            json!({}),
        )
        .await;
    assert_eq!(second.status, 200, "{}", second.json);
    assert_eq!(second.json["message"], "Time entry approved");
}

#[tokio::test]
async fn bulk_approve_reports_each_result_and_refuses_an_empty_list() {
    let app = app().await;
    let ann = app.member().await;
    let manager = app.manager().await;
    let (_client, project) = add_client_project(&app).await;
    add_approval_policy(&app, Some(project), None, false, false, &[manager.user_id]).await;
    let one = add_entry(
        &app,
        ann.user_id,
        "2026-03-02",
        Some(3600),
        Some(project),
        None,
        true,
        false,
    )
    .await;
    let two = add_entry(
        &app,
        ann.user_id,
        "2026-03-03",
        Some(3600),
        Some(project),
        None,
        true,
        false,
    )
    .await;
    let first = request(&app, ann.user_id, one).await;
    let second = request(&app, ann.user_id, two).await;

    let reply = manager
        .post(
            "/api/v1/time-entry-approvals/bulk-approve",
            json!({"approval_ids": [first, second, 9999], "comment": "ok"}),
        )
        .await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    assert_eq!(reply.json["success"], true);
    assert_eq!(reply.json["message"], "Approved 2 of 3 entries");
    let results = reply.json["results"].as_array().unwrap();
    assert_eq!(results.len(), 3);
    assert_eq!(results[0]["approval_id"], first);
    assert_eq!(results[0]["success"], true);
    assert_eq!(results[0]["approval"]["status"], "approved");
    assert_eq!(results[1]["success"], true);
    assert_eq!(results[2]["approval_id"], 9999);
    assert_eq!(results[2]["success"], false);
    assert_eq!(results[2]["error"], "not_found");
    assert_eq!(results[2]["message"], "Approval not found");

    let empty = manager
        .post(
            "/api/v1/approvals/bulk-approve",
            json!({"approval_ids": []}),
        )
        .await;
    assert_eq!(empty.status, 400, "{}", empty.json);
    assert_eq!(empty.json["error"], "No approval IDs provided");

    let missing = manager
        .post("/api/v1/time-entry-approvals/bulk-approve", json!({}))
        .await;
    assert_eq!(missing.status, 400);
    assert_eq!(missing.json["error"], "approval_ids required");

    let legacy = manager
        .post(
            "/api/v1/approvals/bulk-approve",
            json!({"approval_ids": [first]}),
        )
        .await;
    assert_eq!(legacy.status, 200);
    assert_eq!(legacy.json["message"], "Approved 0 of 1 entries");
    assert_eq!(legacy.json["results"][0]["error"], "invalid_status");
}

#[tokio::test]
async fn the_module_api_scopes_and_sign_in_are_enforced() {
    let app = app().await;
    let ann = app.member().await;
    let manager = app.manager().await;
    let admin = app.admin().await;

    let anonymous = app.anonymous();
    assert_eq!(anonymous.get("/api/v1/approvals/pending").await.status, 401);
    assert_eq!(anonymous.get(PERIODS).await.status, 401);

    // With the module off the approval doors close; the timesheet doors stay open.
    app.write(|tx| tx.set_setting("disabled_module_ids", "[\"time_approvals\"]"))
        .await;
    let closed = ann.get("/api/v1/approvals/pending").await;
    assert_eq!(closed.status, 403, "{}", closed.json);
    assert_eq!(closed.json["code"], "module_disabled");
    assert_eq!(admin.get("/api/v1/approvals/pending").await.status, 403);
    assert_eq!(ann.get(PERIODS).await.status, 200);
    app.write(|tx| tx.set_setting("disabled_module_ids", "[]"))
        .await;

    // API keys need the scope of each door.
    let read_key = app.api_key(&ann, &["read:time_approvals"]).await;
    let write_key = app.api_key(&manager, &["write:time_approvals"]).await;
    let entry = add_entry(
        &app,
        ann.user_id,
        "2026-03-03",
        Some(3600),
        None,
        None,
        true,
        false,
    )
    .await;
    add_approval_policy(
        &app,
        None,
        Some(ann.user_id),
        false,
        false,
        &[manager.user_id],
    )
    .await;
    let id = request(&app, ann.user_id, entry).await;
    assert_eq!(
        read_key
            .get(&format!("/api/v1/time-entry-approvals/{id}"))
            .await
            .status,
        200
    );
    let wrong_scope = read_key
        .post(
            &format!("/api/v1/time-entry-approvals/{id}/approve"),
            json!({}),
        )
        .await;
    assert_eq!(wrong_scope.status, 403, "{}", wrong_scope.json);
    let approved = write_key
        .post(
            &format!("/api/v1/time-entry-approvals/{id}/approve"),
            json!({}),
        )
        .await;
    assert_eq!(approved.status, 200, "{}", approved.json);

    // A door without a token scope refuses API keys.
    let key_pending = app.api_key(&manager, &["read:time_approvals"]).await;
    assert_eq!(
        key_pending.get("/api/v1/approvals/pending").await.status,
        403
    );

    let read_entries = app.api_key(&ann, &["read:time_entries"]).await;
    let write_entries = app.api_key(&ann, &["write:time_entries"]).await;
    let periods = read_entries.get(PERIODS).await;
    assert_eq!(periods.status, 200, "{}", periods.json);
    let refused = read_entries
        .post(PERIODS, json!({"reference_date": "2026-03-04"}))
        .await;
    assert_eq!(refused.status, 403);
    let made = write_entries
        .post(PERIODS, json!({"reference_date": "2026-03-04"}))
        .await;
    assert_eq!(made.status, 201, "{}", made.json);
    let wrong_read = read_entries
        .get(&format!("/api/v1/time-entry-approvals/{id}"))
        .await;
    assert_eq!(wrong_read.status, 403);
}

#[tokio::test]
async fn admins_see_every_request_and_override_approvers_and_inactive_admins_are_no_approver() {
    let app = app().await;
    let ann = app.member().await;
    let other = app.member().await;
    let manager = app.manager().await;
    let admin = app.admin().await;
    let (_client, project) = add_client_project(&app).await;
    add_approval_policy(&app, Some(project), None, false, false, &[manager.user_id]).await;
    let entry = add_entry(
        &app,
        ann.user_id,
        "2026-03-03",
        Some(3600),
        Some(project),
        None,
        true,
        false,
    )
    .await;

    // Only the owner or someone who may see all entries asks for approval.
    let refused = request_approval(&app, other.user_id, entry, None, None).await;
    assert_eq!(refused.err().unwrap().status, 404);

    let id = request(&app, ann.user_id, entry).await;

    // An admin sees every pending request and may approve or reject it, as the time area did.
    let pending = app
        .read(move |r| {
            let viewer = User::load(r, admin.user_id)?
                .ok_or_else(|| twb_core::Error::internal("no such test user"))?;
            twb_approvals::store::pending_for_approver(r, &viewer)
        })
        .await;
    assert_eq!(pending.len(), 1);
    assert_eq!(pending[0].id, id);
    assert!(pending[0].can_approve);
    let admin_approve = admin
        .post(
            &format!("/api/v1/time-entry-approvals/{id}/approve"),
            json!({}),
        )
        .await;
    assert_eq!(admin_approve.status, 200, "{}", admin_approve.json);
    assert_eq!(admin_approve.json["approval"]["status"], "approved");

    let second = add_entry(
        &app,
        ann.user_id,
        "2026-03-04",
        Some(3600),
        Some(project),
        None,
        true,
        false,
    )
    .await;
    let second_id = request(&app, ann.user_id, second).await;
    let admin_reject = admin
        .post(
            &format!("/api/v1/time-entry-approvals/{second_id}/reject"),
            json!({"reason": "  Not billable  "}),
        )
        .await;
    assert_eq!(admin_reject.status, 200, "{}", admin_reject.json);
    assert_eq!(admin_reject.json["approval"]["status"], "rejected");
    assert_eq!(
        admin_reject.json["approval"]["rejection_reason"],
        "Not billable"
    );

    // Inactive admins are not the fallback approvers.
    app.write(|tx| {
        let now = tx.now();
        tx.execute(
            "INSERT INTO users (username, role, is_active, created_at) VALUES ('oldadmin', 'admin', 0, ?1)",
            [now],
        )?;
        Ok(())
    })
    .await;
    let third = add_entry(
        &app,
        ann.user_id,
        "2026-03-05",
        Some(3600),
        None,
        None,
        true,
        false,
    )
    .await;
    let approvers = approvers_of(&app, third).await;
    assert_eq!(approvers, vec![admin.user_id]);
}

#[tokio::test]
async fn the_period_queries_and_approver_policies_follow_the_old_rules() {
    let app = app().await;
    let ann = app.member().await;
    let bob = app.member().await;
    let admin = app.admin().await;
    let (client, project) = add_client_project(&app).await;

    let one = add_entry(
        &app,
        ann.user_id,
        "2026-03-02",
        Some(7200),
        Some(project),
        Some(client),
        true,
        false,
    )
    .await;
    let two = add_entry(
        &app,
        ann.user_id,
        "2026-03-03",
        Some(3600),
        Some(project),
        Some(client),
        false,
        false,
    )
    .await;
    let open = add_entry(
        &app,
        ann.user_id,
        "2026-03-04",
        None,
        Some(project),
        Some(client),
        true,
        true,
    )
    .await;
    let other = add_entry(
        &app,
        bob.user_id,
        "2026-03-02",
        Some(4 * 3600),
        None,
        None,
        true,
        false,
    )
    .await;
    let _later = add_entry(
        &app,
        ann.user_id,
        "2026-03-10",
        Some(8 * 3600),
        Some(project),
        None,
        true,
        false,
    )
    .await;

    let filter = twb_approvals::store::EntryFilter {
        start_date: Some(Date::parse("2026-03-02").unwrap()),
        end_date: Some(Date::parse("2026-03-03").unwrap()),
        user_id: Some(ann.user_id),
        ..Default::default()
    };
    let entries = app
        .read(move |r| twb_approvals::store::entries_for_period(r, &filter))
        .await;
    let ids: Vec<i64> = entries.iter().map(|e| e.id).collect();
    assert_eq!(ids, vec![two, one], "newest start first, no open timer");
    assert_eq!(entries[0].duration_seconds, 3600);

    let all_filter = twb_approvals::store::EntryFilter {
        start_date: Some(Date::parse("2026-03-02").unwrap()),
        end_date: Some(Date::parse("2026-03-04").unwrap()),
        user_id: Some(ann.user_id),
        ..Default::default()
    };
    let total = app
        .read({
            let f = all_filter;
            move |r| twb_approvals::store::total_hours_for_period(r, &f)
        })
        .await;
    assert_eq!(total, Dec4::parse("3").unwrap());
    assert!(open > 0);

    let billable = twb_approvals::store::EntryFilter {
        billable_only: true,
        ..all_filter
    };
    let billable_hours = app
        .read(move |r| twb_approvals::store::total_hours_for_period(r, &billable))
        .await;
    assert_eq!(billable_hours, Dec4::parse("2").unwrap());

    let by_project = twb_approvals::store::EntryFilter {
        project_id: Some(project),
        ..all_filter
    };
    assert_eq!(
        app.read(move |r| twb_approvals::store::total_hours_for_period(r, &by_project))
            .await,
        Dec4::parse("3").unwrap()
    );
    let by_client = twb_approvals::store::EntryFilter {
        client_id: Some(client),
        ..all_filter
    };
    assert_eq!(
        app.read(move |r| twb_approvals::store::total_hours_for_period(r, &by_client))
            .await,
        Dec4::parse("3").unwrap()
    );
    let by_bob = twb_approvals::store::EntryFilter {
        start_date: Some(Date::parse("2026-03-02").unwrap()),
        end_date: Some(Date::parse("2026-03-02").unwrap()),
        user_id: Some(bob.user_id),
        ..Default::default()
    };
    assert_eq!(
        app.read(move |r| twb_approvals::store::total_hours_for_period(r, &by_bob))
            .await,
        Dec4::parse("4").unwrap()
    );
    assert!(other > 0);

    // The order of approval policies: project, then user, then global, then the admins.
    let project_policy = add_approval_policy(&app, Some(project), None, false, false, &[11]).await;
    let user_policy = add_approval_policy(&app, None, Some(ann.user_id), false, false, &[12]).await;
    let global_policy = add_approval_policy(&app, None, None, true, false, &[13]).await;
    assert_eq!(approvers_of(&app, one).await, vec![11]);
    app.write(move |tx| {
        tx.execute(
            "DELETE FROM approval_policies WHERE id = ?1",
            [project_policy],
        )?;
        Ok(())
    })
    .await;
    assert_eq!(approvers_of(&app, one).await, vec![12]);
    app.write(move |tx| {
        tx.execute("DELETE FROM approval_policies WHERE id = ?1", [user_policy])?;
        Ok(())
    })
    .await;
    assert_eq!(approvers_of(&app, one).await, vec![13]);
    app.write(move |tx| {
        tx.execute(
            "DELETE FROM approval_policies WHERE id = ?1",
            [global_policy],
        )?;
        Ok(())
    })
    .await;
    assert_eq!(approvers_of(&app, one).await, vec![admin.user_id]);

    // A policy with billable_only does not apply to a non-billable entry.
    add_approval_policy(&app, None, None, true, true, &[14]).await;
    assert_eq!(approvers_of(&app, two).await, vec![admin.user_id]);
    assert_eq!(approvers_of(&app, one).await, vec![14]);

    // The policy ids where a person is an approver.
    let p1 = add_approval_policy(&app, None, None, false, false, &[77, 78]).await;
    let p2 = add_approval_policy(&app, None, None, false, false, &[79]).await;
    let ids = app
        .read(move |r| twb_approvals::store::all_approver_policy_ids(r, 78))
        .await;
    assert!(ids.contains(&p1));
    assert!(!ids.contains(&p2));
}

#[tokio::test]
async fn choices_lists_users_for_admins_and_self_for_others() {
    let app = app().await;
    let ann = app.member().await;
    let admin = app.admin().await;
    let all = admin.get(&format!("{PERIODS}/choices")).await;
    assert_eq!(all.status, 200, "{}", all.json);
    let ids: Vec<i64> = all.json["users"]
        .as_array()
        .unwrap()
        .iter()
        .map(|u| u["id"].as_i64().unwrap())
        .collect();
    assert!(ids.contains(&admin.user_id));
    assert!(ids.contains(&ann.user_id));

    let own = ann.get(&format!("{PERIODS}/choices")).await;
    assert_eq!(own.status, 200);
    assert_eq!(own.json["users"].as_array().unwrap().len(), 1);
    assert_eq!(own.json["users"][0]["id"], ann.user_id);
}

#[tokio::test]
async fn every_change_is_logged_and_announced() {
    let app = app().await;
    let ann = app.member().await;
    let admin = app.admin().await;
    let id = new_period(&ann, "2026-03-04").await;
    ann.post(&format!("{PERIODS}/{id}/submit"), json!({})).await;
    admin
        .post(&format!("{PERIODS}/{id}/approve"), json!({}))
        .await;
    admin
        .post(&format!("{PERIODS}/{id}/close"), json!({}))
        .await;

    let rows = app
        .read(move |r| {
            let mut q = r.prepare(
                "SELECT action, entity_type, entity_id FROM audit_logs
                 WHERE entity_type = 'timesheet_period' AND entity_id = ?1 ORDER BY id",
            )?;
            let rows = q
                .query_map([id], |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, String>(1)?,
                        row.get::<_, i64>(2)?,
                    ))
                })?
                .collect::<twb_core::rusqlite::Result<Vec<_>>>()?;
            Ok(rows)
        })
        .await;
    let actions: Vec<String> = rows.into_iter().map(|(a, _, _)| a).collect();
    assert_eq!(actions, vec!["created", "updated", "updated", "updated"]);

    let events: Vec<String> = app.events().await.into_iter().map(|(n, _)| n).collect();
    for wanted in [
        "timesheet_period.created",
        "timesheet_period.submitted",
        "timesheet_period.approved",
        "timesheet_period.closed",
    ] {
        assert!(events.iter().any(|e| e == wanted), "missing event {wanted}");
    }
}
