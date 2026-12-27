use twb_core::Date;
use twb_core::serde_json::{Value, json};
use twb_core::testing::{Client, TestApp};

const BASE: &str = "/api/v1/time-off";

async fn fresh() -> TestApp {
    // The attendance listener of workday runs after an approval or cancellation.
    TestApp::new(vec![twb_timeoff::area(), twb_workday::area()]).await
}

async fn leave_type(admin: &Client, body: Value) -> i64 {
    let reply = admin.post(&format!("{BASE}/leave-types"), body).await;
    assert_eq!(reply.status, 201, "{}", reply.json);
    reply.json["leave_type"]["id"].as_i64().unwrap()
}

async fn request(who: &Client, body: Value) -> i64 {
    let reply = who.post(&format!("{BASE}/requests"), body).await;
    assert_eq!(reply.status, 201, "{}", reply.json);
    reply.json["time_off_request"]["id"].as_i64().unwrap()
}

async fn make_approver(app: &TestApp, person: &Client) {
    let id = person.user_id.to_string();
    app.write(move |tx| {
        tx.execute(
            "INSERT INTO timesheet_policies (approver_user_ids, created_at, updated_at) VALUES (?1, ?2, ?2)",
            twb_core::rusqlite::params![id, tx.now()],
        )?;
        Ok(())
    })
    .await;
}

#[tokio::test]
async fn leave_types_are_made_listed_edited_and_deleted_only_when_free() {
    let app = fresh().await;
    let admin = app.admin().await;
    let ann = app.member().await;

    let vacation = leave_type(
        &admin,
        json!({"name": "Vacation", "code": "Vacation", "annual_allowance_hours": "160", "is_paid": true}),
    )
    .await;
    let sick = leave_type(
        &admin,
        json!({"name": "Sick leave", "code": "sick", "enabled": false}),
    )
    .await;

    let list = ann.get(&format!("{BASE}/leave-types")).await;
    assert_eq!(list.status, 200, "{}", list.json);
    let items = list.json["leave_types"].as_array().unwrap();
    assert_eq!(items.len(), 1);
    assert_eq!(items[0]["code"], "vacation");
    assert_eq!(items[0]["annual_allowance_hours"], json!(160));
    let all = ann
        .get(&format!("{BASE}/leave-types?enabled_only=false"))
        .await;
    assert_eq!(all.json["leave_types"].as_array().unwrap().len(), 2);

    // Change the rules of a leave type: accrual and carry-over.
    let reply = admin
        .put(
            &format!("{BASE}/leave-types/{vacation}"),
            json!({
                "name": "Vacation",
                "code": "vacation",
                "is_paid": true,
                "enabled": true,
                "annual_allowance_hours": null,
                "accrual_hours_per_month": "10",
                "carryover_max_hours": "40",
                "carryover_expiry": "03-31"
            }),
        )
        .await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    assert_eq!(reply.json["leave_type"]["carryover_max_hours"], json!(40));
    assert_eq!(reply.json["leave_type"]["carryover_expiry"], "03-31");
    assert_eq!(
        reply.json["leave_type"]["annual_allowance_hours"],
        Value::Null
    );

    // Wrong input and no permission.
    assert_eq!(
        admin
            .post(
                &format!("{BASE}/leave-types"),
                json!({"name": "", "code": ""})
            )
            .await
            .status,
        400
    );
    assert_eq!(
        admin
            .post(
                &format!("{BASE}/leave-types"),
                json!({"name": "Again", "code": "vacation"})
            )
            .await
            .status,
        400
    );
    assert_eq!(
        admin
            .put(
                &format!("{BASE}/leave-types/{vacation}"),
                json!({"name": "Vacation", "code": "vacation", "carryover_expiry": "31-03"})
            )
            .await
            .status,
        400
    );
    assert_eq!(
        ann.post(
            &format!("{BASE}/leave-types"),
            json!({"name": "Mine", "code": "mine"})
        )
        .await
        .status,
        403
    );
    assert_eq!(
        ann.delete(&format!("{BASE}/leave-types/{sick}"))
            .await
            .status,
        403
    );

    // A used type cannot be deleted; an unused one can.
    request(
        &ann,
        json!({"leave_type_id": vacation, "start_date": "2026-03-09", "end_date": "2026-03-09"}),
    )
    .await;
    let refused = admin
        .delete(&format!("{BASE}/leave-types/{vacation}"))
        .await;
    assert_eq!(refused.status, 400);
    assert!(
        refused.json["error"]
            .as_str()
            .unwrap()
            .contains("time-off requests")
    );
    assert_eq!(
        admin
            .delete(&format!("{BASE}/leave-types/{sick}"))
            .await
            .status,
        200
    );
    let missing = admin.delete(&format!("{BASE}/leave-types/{sick}")).await;
    assert_eq!(missing.status, 400);
    assert_eq!(missing.json["error"], "Leave type not found");

    // API keys need the right scope, and an admin for the write doors.
    let reader = app.api_key(&admin, &["read:reports"]).await;
    assert_eq!(reader.get(&format!("{BASE}/leave-types")).await.status, 200);
    assert_eq!(
        reader
            .post(
                &format!("{BASE}/leave-types"),
                json!({"name": "X", "code": "x"})
            )
            .await
            .status,
        403
    );
    let writer = app.api_key(&admin, &["write:reports"]).await;
    assert_eq!(
        writer
            .post(
                &format!("{BASE}/leave-types"),
                json!({"name": "Bank", "code": "bank"})
            )
            .await
            .status,
        201
    );
    assert_eq!(
        app.anonymous()
            .get(&format!("{BASE}/leave-types"))
            .await
            .status,
        401
    );
}

#[tokio::test]
async fn a_request_needs_right_dates_and_a_leave_type_and_submits_or_stays_draft() {
    let app = fresh().await;
    let admin = app.admin().await;
    let ann = app.member().await;
    let vacation = leave_type(&admin, json!({"name": "Vacation", "code": "vacation"})).await;
    let disabled = leave_type(
        &admin,
        json!({"name": "Old", "code": "old", "enabled": false}),
    )
    .await;

    let reply = ann
        .post(
            &format!("{BASE}/requests"),
            json!({
                "leave_type_id": vacation,
                "start_date": "2026-03-09",
                "end_date": "2026-03-11",
                "comment": "  family trip  "
            }),
        )
        .await;
    assert_eq!(reply.status, 201, "{}", reply.json);
    let req = &reply.json["time_off_request"];
    assert_eq!(reply.json["message"], "Time-off request created");
    assert_eq!(req["status"], "submitted");
    assert!(req["submitted_at"].is_string());
    assert_eq!(req["requested_hours"], json!(24));
    assert_eq!(req["requested_comment"], "family trip");
    assert_eq!(req["leave_type"], "Vacation");
    assert_eq!(req["user_id"], ann.user_id);

    let draft = ann
        .post(
            &format!("{BASE}/requests"),
            json!({
                "leave_type_id": vacation,
                "start_date": "2026-03-16",
                "end_date": "2026-03-16",
                "requested_hours": "4.5",
                "submit": false
            }),
        )
        .await;
    assert_eq!(draft.status, 201, "{}", draft.json);
    assert_eq!(draft.json["time_off_request"]["status"], "draft");
    assert_eq!(
        draft.json["time_off_request"]["requested_hours"],
        json!(4.5)
    );
    assert!(draft.json["time_off_request"]["submitted_at"].is_null());

    let missing = ann
        .post(
            &format!("{BASE}/requests"),
            json!({"start_date": "2026-03-09"}),
        )
        .await;
    assert_eq!(missing.status, 400);
    assert_eq!(
        missing.json["error"],
        "leave_type_id, start_date and end_date are required"
    );
    let backwards = ann
        .post(
            &format!("{BASE}/requests"),
            json!({"leave_type_id": vacation, "start_date": "2026-03-11", "end_date": "2026-03-09"}),
        )
        .await;
    assert_eq!(backwards.status, 400);
    assert_eq!(backwards.json["error"], "end_date must be after start_date");
    let bad_hours = ann
        .post(
            &format!("{BASE}/requests"),
            json!({"leave_type_id": vacation, "start_date": "2026-03-09", "end_date": "2026-03-09", "requested_hours": "many"}),
        )
        .await;
    assert_eq!(bad_hours.status, 400);
    assert_eq!(bad_hours.json["error"], "requested_hours must be numeric");
    for bad_type in [9999, disabled] {
        let reply = ann
            .post(
                &format!("{BASE}/requests"),
                json!({"leave_type_id": bad_type, "start_date": "2026-03-09", "end_date": "2026-03-09"}),
            )
            .await;
        assert_eq!(reply.status, 400);
        assert_eq!(reply.json["error"], "Invalid leave type");
    }
}

#[tokio::test]
async fn half_days_and_company_holidays_make_the_hours() {
    let app = fresh().await;
    let admin = app.admin().await;
    let ann = app.member().await;
    let vacation = leave_type(&admin, json!({"name": "Vacation", "code": "vacation"})).await;

    let reply = ann
        .post(
            &format!("{BASE}/requests"),
            json!({
                "leave_type_id": vacation,
                "start_date": "2026-03-02",
                "end_date": "2026-03-06",
                "start_half_day": true
            }),
        )
        .await;
    assert_eq!(reply.status, 201, "{}", reply.json);
    assert_eq!(reply.json["time_off_request"]["requested_hours"], json!(36));
    assert_eq!(reply.json["time_off_request"]["start_half_day"], true);
    assert_eq!(reply.json["time_off_request"]["end_half_day"], false);

    let one_day = ann
        .post(
            &format!("{BASE}/requests"),
            json!({
                "leave_type_id": vacation,
                "start_date": "2026-03-04",
                "end_date": "2026-03-04",
                "start_half_day": true,
                "end_half_day": true
            }),
        )
        .await;
    assert_eq!(
        one_day.json["time_off_request"]["requested_hours"],
        json!(4)
    );

    // A company holiday is not a work day.
    let holiday = admin
        .post(
            &format!("{BASE}/holidays"),
            json!({"name": "Office day out", "start_date": "2026-03-04", "end_date": "2026-03-04"}),
        )
        .await;
    assert_eq!(holiday.status, 201, "{}", holiday.json);
    let week = ann
        .post(
            &format!("{BASE}/requests"),
            json!({"leave_type_id": vacation, "start_date": "2026-03-02", "end_date": "2026-03-06"}),
        )
        .await;
    assert_eq!(week.json["time_off_request"]["requested_hours"], json!(32));
}

#[tokio::test]
async fn an_approver_approves_and_rejects_and_other_people_do_not_see_the_request() {
    let app = fresh().await;
    let admin = app.admin().await;
    let ann = app.member().await;
    let bob = app.member().await;
    let mgr = app.manager().await;
    let vacation = leave_type(&admin, json!({"name": "Vacation", "code": "vacation"})).await;
    let id = request(
        &ann,
        json!({"leave_type_id": vacation, "start_date": "2026-03-09", "end_date": "2026-03-10"}),
    )
    .await;

    // Another person does not see the row.
    assert_eq!(bob.get(&format!("{BASE}/requests/{id}")).await.status, 404);
    assert_eq!(
        bob.delete(&format!("{BASE}/requests/{id}")).await.status,
        404
    );
    assert_eq!(mgr.get(&format!("{BASE}/requests/{id}")).await.status, 404);
    assert_eq!(bob.get(&format!("{BASE}/requests")).await.json["total"], 0);
    assert_eq!(ann.get(&format!("{BASE}/requests")).await.json["total"], 1);

    // Not an approver yet.
    assert_eq!(
        mgr.post(&format!("{BASE}/requests/{id}/approve"), json!({}))
            .await
            .status,
        403
    );
    assert_eq!(
        mgr.post(&format!("{BASE}/requests/{id}/reject"), json!({}))
            .await
            .status,
        403
    );

    make_approver(&app, &mgr).await;
    let list = mgr.get(&format!("{BASE}/requests")).await;
    assert_eq!(list.status, 200, "{}", list.json);
    assert_eq!(list.json["total"], 1);
    assert_eq!(list.json["can_approve"], true);
    assert_eq!(list.json["time_off_requests"], list.json["items"]);
    assert_eq!(list.json["items"][0]["user_name"], ann.username);
    let detail = mgr.get(&format!("{BASE}/requests/{id}")).await;
    assert_eq!(detail.status, 200, "{}", detail.json);
    assert_eq!(detail.json["can_approve"], true);

    let approved = mgr
        .post(
            &format!("{BASE}/requests/{id}/approve"),
            json!({"comment": " Enjoy "}),
        )
        .await;
    assert_eq!(approved.status, 200, "{}", approved.json);
    assert_eq!(approved.json["message"], "Time-off request approved");
    let req = &approved.json["time_off_request"];
    assert_eq!(req["status"], "approved");
    assert_eq!(req["review_comment"], "Enjoy");
    assert_eq!(req["reviewed_by"], mgr.user_id);
    assert!(req["reviewed_at"].is_string());

    // Approved leave marks the attendance days absent.
    let user = ann.user_id;
    let days: Vec<(String, String, Option<i64>, Option<i64>)> = app
        .read(move |r| {
            let mut q = r.prepare(
                "SELECT work_date, status, time_off_request_id, leave_type_id FROM daily_attendance_records
                 WHERE user_id = ?1 ORDER BY work_date",
            )?;
            let rows = q.query_map([user], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)))?;
            Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
        })
        .await;
    assert_eq!(days.len(), 2);
    assert_eq!(days[0].0, "2026-03-09");
    assert_eq!(days[0].1, "absent");
    assert_eq!(days[0].2, Some(id));
    assert_eq!(days[0].3, Some(vacation));

    // Already processed.
    let again = mgr
        .post(
            &format!("{BASE}/requests/{id}/reject"),
            json!({"comment": "no"}),
        )
        .await;
    assert_eq!(again.status, 400);
    assert_eq!(again.json["error"], "Request has already been processed");

    // Reject a draft request.
    let draft = request(
        &ann,
        json!({"leave_type_id": vacation, "start_date": "2026-03-16", "end_date": "2026-03-16", "submit": false}),
    )
    .await;
    let rejected = admin
        .post(
            &format!("{BASE}/requests/{draft}/reject"),
            json!({"comment": "Busy week"}),
        )
        .await;
    assert_eq!(rejected.status, 200, "{}", rejected.json);
    assert_eq!(rejected.json["time_off_request"]["status"], "rejected");
    assert_eq!(
        rejected.json["time_off_request"]["review_comment"],
        "Busy week"
    );

    let missing = admin
        .post(&format!("{BASE}/requests/9999/approve"), json!({}))
        .await;
    assert_eq!(missing.status, 400);
    assert_eq!(missing.json["error"], "Request not found");
}

#[tokio::test]
async fn delete_rules_follow_the_old_program() {
    let app = fresh().await;
    let admin = app.admin().await;
    let ann = app.member().await;
    let bob = app.member().await;
    let vacation = leave_type(&admin, json!({"name": "Vacation", "code": "vacation"})).await;

    let id = request(
        &ann,
        json!({"leave_type_id": vacation, "start_date": "2026-03-09", "end_date": "2026-03-09"}),
    )
    .await;
    assert_eq!(
        bob.delete(&format!("{BASE}/requests/{id}")).await.status,
        404
    );
    assert_eq!(
        ann.delete(&format!("{BASE}/requests/{id}")).await.status,
        200
    );

    let second = request(
        &ann,
        json!({"leave_type_id": vacation, "start_date": "2026-03-10", "end_date": "2026-03-10"}),
    )
    .await;
    assert_eq!(
        admin
            .post(&format!("{BASE}/requests/{second}/approve"), json!({}))
            .await
            .status,
        200
    );
    let refused = ann.delete(&format!("{BASE}/requests/{second}")).await;
    assert_eq!(refused.status, 400);
    assert_eq!(
        refused.json["error"],
        "Only draft, submitted, or cancelled requests can be deleted"
    );

    let third = request(
        &ann,
        json!({"leave_type_id": vacation, "start_date": "2026-03-11", "end_date": "2026-03-11", "submit": false}),
    )
    .await;
    assert_eq!(
        admin
            .delete(&format!("{BASE}/requests/{third}"))
            .await
            .status,
        200
    );
    assert_eq!(
        admin
            .delete(&format!("{BASE}/requests/{third}"))
            .await
            .status,
        404
    );
}

#[tokio::test]
async fn balances_use_accrual_carryover_and_the_year_of_the_date() {
    let app = fresh().await;
    // The leave types are made in 2025 so that their 2025 hours can carry over into 2026.
    app.set_now("2025-01-01T10:00:00Z");
    let founder = app.admin().await;
    leave_type(
        &founder,
        json!({"name": "Accrual", "code": "accrual", "accrual_hours_per_month": "10"}),
    )
    .await;
    let annual = leave_type(
        &founder,
        json!({"name": "Annual", "code": "annual", "annual_allowance_hours": "20", "carryover_max_hours": "5", "carryover_expiry": "03-31"}),
    )
    .await;
    let overtime = leave_type(&founder, json!({"name": "Overtime", "code": "overtime"})).await;
    app.set_now("2026-03-04T10:00:00Z");
    let admin = app.admin().await;
    let ann = app.member().await;

    // 12 hours used in 2025 of the annual type: 8 unused carry over, capped at 5, until 31 March.
    let used = request(
        &ann,
        json!({
            "leave_type_id": annual,
            "start_date": "2025-07-01",
            "end_date": "2025-07-01",
            "requested_hours": "12"
        }),
    )
    .await;
    assert_eq!(
        admin
            .post(&format!("{BASE}/requests/{used}/approve"), json!({}))
            .await
            .status,
        200
    );

    // March of 2026: three months of accrual, carry-over still valid.
    let reply = ann.get(&format!("{BASE}/balances?as_of=2026-03-15")).await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    assert_eq!(reply.json["as_of"], "2026-03-15");
    assert_eq!(reply.json["can_approve"], false);
    assert_eq!(reply.json["overtime_leave_type_id"], overtime);
    assert_eq!(reply.json["overtime_ytd_hours"], json!(0));
    let list = reply.json["balances"].as_array().unwrap();
    let a = list
        .iter()
        .find(|b| b["leave_type_code"] == "accrual")
        .unwrap();
    assert_eq!(a["allowance_hours"], json!(120));
    assert_eq!(a["accrued_hours"], json!(30));
    assert_eq!(a["used_hours"], json!(0));
    assert_eq!(a["remaining_hours"], json!(30));
    let b = list
        .iter()
        .find(|b| b["leave_type_code"] == "annual")
        .unwrap();
    assert_eq!(b["allowance_hours"], json!(20));
    assert_eq!(b["used_hours"], json!(0));
    assert_eq!(b["carried_over_hours"], json!(5));
    assert_eq!(b["remaining_hours"], json!(25));

    // After 31 March the carried-over hours are gone.
    let expired = ann.get(&format!("{BASE}/balances?as_of=2026-04-01")).await;
    let b = expired.json["balances"]
        .as_array()
        .unwrap()
        .iter()
        .find(|b| b["leave_type_code"] == "annual")
        .unwrap();
    assert_eq!(b["carried_over_hours"], json!(0));
    assert_eq!(b["remaining_hours"], json!(20));

    // The next year starts the accrual again.
    let next = ann.get(&format!("{BASE}/balances?as_of=2027-01-02")).await;
    let a = next.json["balances"]
        .as_array()
        .unwrap()
        .iter()
        .find(|b| b["leave_type_code"] == "accrual")
        .unwrap();
    assert_eq!(a["accrued_hours"], json!(10));

    // A leave type made this year has nothing to carry over yet.
    leave_type(
        &admin,
        json!({"name": "New", "code": "new", "annual_allowance_hours": "20", "carryover_max_hours": "5"}),
    )
    .await;
    let fresh = ann.get(&format!("{BASE}/balances?as_of=2026-04-01")).await;
    let n = fresh.json["balances"]
        .as_array()
        .unwrap()
        .iter()
        .find(|b| b["leave_type_code"] == "new")
        .unwrap();
    assert_eq!(n["carried_over_hours"], json!(0));
    assert_eq!(n["remaining_hours"], json!(20));

    // The admin may ask for another person; a member only gets their own.
    let for_ann = admin
        .get(&format!(
            "{BASE}/balances?user_id={}&as_of=2026-04-01",
            ann.user_id
        ))
        .await;
    assert_eq!(for_ann.json["can_approve"], true);
    let b = for_ann.json["balances"]
        .as_array()
        .unwrap()
        .iter()
        .find(|b| b["leave_type_code"] == "annual")
        .unwrap();
    assert_eq!(b["remaining_hours"], json!(20));
    let own = ann
        .get(&format!(
            "{BASE}/balances?user_id={}&as_of=2026-04-01",
            admin.user_id
        ))
        .await;
    assert_eq!(own.status, 200);
    assert_eq!(
        ann.get(&format!("{BASE}/balances?as_of=not-a-day"))
            .await
            .status,
        400
    );
}

#[tokio::test]
async fn overtime_leave_type_caps_a_request_at_the_years_overtime() {
    let app = fresh().await;
    let admin = app.admin().await;
    let ann = app.member().await;
    let overtime = leave_type(&admin, json!({"name": "Overtime", "code": "overtime"})).await;
    let user = ann.user_id;
    app.write(move |tx| {
        // 11 hours on one day: 3 hours over the 8 hour standard.
        tx.execute(
            "INSERT INTO time_entries (user_id, work_date, start_time, end_time, duration_seconds, created_at, updated_at)
             VALUES (?1, '2026-02-10', '2026-02-10T08:00:00Z', '2026-02-10T19:00:00Z', 39600, ?2, ?2)",
            twb_core::rusqlite::params![user, tx.now()],
        )?;
        Ok(())
    })
    .await;

    let too_much = ann
        .post(
            &format!("{BASE}/requests"),
            json!({"leave_type_id": overtime, "start_date": "2026-03-09", "end_date": "2026-03-09", "requested_hours": "4"}),
        )
        .await;
    assert_eq!(too_much.status, 400);
    let message = too_much.json["error"].as_str().unwrap();
    assert!(
        message.contains("exceed") && message.contains("3.00"),
        "{message}"
    );

    let ok = ann
        .post(
            &format!("{BASE}/requests"),
            json!({"leave_type_id": overtime, "start_date": "2026-03-09", "end_date": "2026-03-09", "requested_hours": "2.5"}),
        )
        .await;
    assert_eq!(ok.status, 201, "{}", ok.json);

    let balances = ann.get(&format!("{BASE}/balances?as_of=2026-03-04")).await;
    assert_eq!(balances.json["overtime_ytd_hours"], json!(3));
    assert_eq!(balances.json["overtime_leave_type_id"], overtime);
}

#[tokio::test]
async fn holiday_calendars_by_country_and_region_are_imported_and_shown() {
    let app = fresh().await;
    let admin = app.admin().await;
    let ann = app.member().await;

    let countries = ann.get(&format!("{BASE}/holidays/countries")).await;
    assert_eq!(countries.status, 200, "{}", countries.json);
    let list = countries.json["countries"].as_array().unwrap();
    let germany = list.iter().find(|c| c["code"] == "DE").unwrap();
    assert!(
        germany["regions"]
            .as_array()
            .unwrap()
            .iter()
            .any(|r| r["code"] == "BY")
    );
    assert!(list.iter().any(|c| c["code"] == "BE"));
    assert!(list.iter().any(|c| c["code"] == "US"));

    let calendar = ann
        .get(&format!(
            "{BASE}/holidays/calendar?country=DE&region=BY&start_date=2026-01-01&end_date=2026-12-31"
        ))
        .await;
    assert_eq!(calendar.status, 200, "{}", calendar.json);
    let items = calendar.json["holidays"].as_array().unwrap();
    assert!(
        items
            .iter()
            .any(|h| h["date"] == "2026-01-06" && h["name"] == "Epiphany" && h["region"] == "BY")
    );
    assert!(
        items
            .iter()
            .any(|h| h["date"] == "2026-06-04" && h["name"] == "Corpus Christi")
    );
    assert!(
        items
            .iter()
            .any(|h| h["date"] == "2026-10-03" && h["region"].is_null())
    );
    assert_eq!(
        ann.get(&format!(
            "{BASE}/holidays/calendar?country=XX&start_date=2026-01-01&end_date=2026-12-31"
        ))
        .await
        .status,
        400
    );
    assert_eq!(
        ann.get(&format!(
            "{BASE}/holidays/calendar?country=BE&start_date=2026-12-31&end_date=2026-01-01"
        ))
        .await
        .status,
        400
    );

    // Only an admin imports.
    let denied = ann
        .post(
            &format!("{BASE}/holidays/import"),
            json!({"country": "DE", "region": "BY", "start_date": "2026-01-01", "end_date": "2026-12-31"}),
        )
        .await;
    assert_eq!(denied.status, 403);

    let first = admin
        .post(
            &format!("{BASE}/holidays/import"),
            json!({"country": "DE", "region": "BY", "start_date": "2026-01-01", "end_date": "2026-12-31"}),
        )
        .await;
    assert_eq!(first.status, 200, "{}", first.json);
    let created = first.json["created"].as_u64().unwrap();
    assert_eq!(created, 12);
    assert_eq!(first.json["skipped"], 0);
    let second = admin
        .post(
            &format!("{BASE}/holidays/import"),
            json!({"country": "DE", "region": "BY", "start_date": "2026-01-01", "end_date": "2026-12-31"}),
        )
        .await;
    assert_eq!(second.json["created"], 0);
    assert_eq!(second.json["skipped"], 12);

    let holidays = ann.get(&format!("{BASE}/holidays?per_page=100")).await;
    assert_eq!(holidays.status, 200, "{}", holidays.json);
    assert_eq!(holidays.json["total"], 12);
    assert_eq!(holidays.json["holidays"], holidays.json["items"]);
    let epiphany = holidays.json["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|h| h["name"] == "Epiphany")
        .unwrap();
    assert_eq!(epiphany["region"], "DE-BY");
    assert_eq!(epiphany["start_date"], "2026-01-06");
    let filtered = ann
        .get(&format!(
            "{BASE}/holidays?start_date=2026-06-01&end_date=2026-06-30"
        ))
        .await;
    assert_eq!(filtered.json["total"], 1);
    assert_eq!(filtered.json["items"][0]["name"], "Corpus Christi");

    // Manual holiday: make, refuse bad input, delete.
    let manual = admin
        .post(
            &format!("{BASE}/holidays"),
            json!({"name": "Office day", "start_date": "2026-05-01", "end_date": "2026-05-01", "region": "HQ"}),
        )
        .await;
    assert_eq!(manual.status, 201, "{}", manual.json);
    let manual_id = manual.json["holiday"]["id"].as_i64().unwrap();
    assert_eq!(
        admin
            .post(&format!("{BASE}/holidays"), json!({"name": "No date"}))
            .await
            .status,
        400
    );
    assert_eq!(
        admin
            .post(
                &format!("{BASE}/holidays"),
                json!({"name": "Backwards", "start_date": "2026-05-02", "end_date": "2026-05-01"})
            )
            .await
            .status,
        400
    );
    assert_eq!(
        ann.post(&format!("{BASE}/holidays"), json!({"name": "Mine"}))
            .await
            .status,
        403
    );
    assert_eq!(
        admin
            .delete(&format!("{BASE}/holidays/{manual_id}"))
            .await
            .status,
        200
    );
    assert_eq!(
        admin
            .delete(&format!("{BASE}/holidays/{manual_id}"))
            .await
            .status,
        400
    );

    let names: Vec<String> = app.events().await.into_iter().map(|(n, _)| n).collect();
    assert!(names.contains(&"time_off.holidays.imported".to_owned()));
    assert!(names.contains(&"time_off.holiday.created".to_owned()));
    assert!(names.contains(&"time_off.holiday.deleted".to_owned()));
}

#[tokio::test]
async fn calendar_overlays_and_work_day_checks_use_approved_time_off_and_holidays() {
    let app = fresh().await;
    let admin = app.admin().await;
    let ann = app.member().await;
    let vacation = leave_type(&admin, json!({"name": "Vacation", "code": "vacation"})).await;
    let holiday = admin
        .post(
            &format!("{BASE}/holidays"),
            json!({"name": "Office day", "start_date": "2026-03-02", "end_date": "2026-03-03", "region": "HQ"}),
        )
        .await;
    let holiday_id = holiday.json["holiday"]["id"].as_i64().unwrap();

    let approved = request(
        &ann,
        json!({"leave_type_id": vacation, "start_date": "2026-03-09", "end_date": "2026-03-10"}),
    )
    .await;
    assert_eq!(
        admin
            .post(&format!("{BASE}/requests/{approved}/approve"), json!({}))
            .await
            .status,
        200
    );
    let submitted = request(
        &ann,
        json!({"leave_type_id": vacation, "start_date": "2026-03-12", "end_date": "2026-03-12"}),
    )
    .await;
    let rejected = request(
        &ann,
        json!({"leave_type_id": vacation, "start_date": "2026-03-13", "end_date": "2026-03-13"}),
    )
    .await;
    assert_eq!(
        admin
            .post(&format!("{BASE}/requests/{rejected}/reject"), json!({}))
            .await
            .status,
        200
    );

    let start = Date::parse("2026-03-01").unwrap();
    let end = Date::parse("2026-03-15").unwrap();
    let user = ann.user_id;
    let (
        holidays,
        time_off,
        is_holiday,
        expected_weekend,
        expected_holiday,
        expected_off,
        expected_free,
    ) = app
        .read(move |r| {
            let holidays = twb_timeoff::store::get_holidays_for_calendar(r, start, end)?;
            let time_off = twb_timeoff::store::get_time_off_for_calendar(r, user, start, end)?;
            let holiday_day = Date::parse("2026-03-02").unwrap();
            let weekend = Date::parse("2026-03-07").unwrap();
            let off_day = Date::parse("2026-03-09").unwrap();
            let free_day = Date::parse("2026-03-11").unwrap();
            Ok((
                holidays,
                time_off,
                twb_timeoff::store::is_holiday(r, holiday_day)?,
                twb_timeoff::store::is_expected_work_day(r, user, weekend)?,
                twb_timeoff::store::is_expected_work_day(r, user, holiday_day)?,
                twb_timeoff::store::is_expected_work_day(r, user, off_day)?,
                twb_timeoff::store::is_expected_work_day(r, user, free_day)?,
            ))
        })
        .await;
    assert!(is_holiday);
    assert!(!expected_weekend);
    assert!(!expected_holiday);
    assert!(!expected_off);
    assert!(expected_free);

    let hjson: Value = serde_json::to_value(&holidays).unwrap();
    assert_eq!(holidays.len(), 2);
    assert_eq!(hjson[0]["id"], format!("holiday_{holiday_id}_2026-03-02"));
    assert_eq!(hjson[0]["allDay"], true);
    assert_eq!(hjson[0]["type"], "holiday");
    assert_eq!(hjson[0]["item_type"], "holiday");
    assert_eq!(hjson[0]["color"], "#9333ea");
    assert_eq!(hjson[0]["holiday_id"], holiday_id);
    assert_eq!(hjson[0]["region"], "HQ");
    assert_eq!(hjson[0]["start"], "2026-03-02T00:00:00Z");
    assert_eq!(hjson[0]["end"], "2026-03-03T00:00:00Z");

    let tjson: Value = serde_json::to_value(&time_off).unwrap();
    assert_eq!(time_off.len(), 3); // two approved days and one submitted day; rejected is left out
    assert_eq!(tjson[0]["id"], format!("time_off_{approved}_2026-03-09"));
    assert_eq!(tjson[0]["title"], "Vacation");
    assert_eq!(tjson[0]["color"], "#ec4899");
    assert_eq!(tjson[0]["request_id"], approved);
    assert_eq!(tjson[0]["status"], "approved");
    assert_eq!(tjson[0]["leave_type"], "Vacation");
    let pending = tjson
        .as_array()
        .unwrap()
        .iter()
        .find(|i| i["request_id"] == submitted)
        .unwrap();
    assert_eq!(pending["title"], "Vacation (submitted)");
    assert_eq!(pending["color"], "#f472b6");
    assert_eq!(pending["status"], "submitted");
    assert!(
        !tjson
            .as_array()
            .unwrap()
            .iter()
            .any(|i| i["request_id"] == rejected)
    );

    // Clip to a smaller range and skip a disabled holiday.
    let app2 = fresh().await;
    let admin2 = app2.admin().await;
    let h = admin2
        .post(
            &format!("{BASE}/holidays"),
            json!({"name": "Off", "start_date": "2026-03-02", "end_date": "2026-03-04", "enabled": false}),
        )
        .await;
    assert_eq!(h.status, 201);
    let (clipped, disabled) = app2
        .read(|r| {
            let clipped = twb_timeoff::store::get_holidays_for_calendar(
                r,
                Date::parse("2026-03-03").unwrap(),
                Date::parse("2026-03-03").unwrap(),
            )?;
            let disabled = twb_timeoff::store::get_holidays_for_calendar(
                r,
                Date::parse("2026-03-01").unwrap(),
                Date::parse("2026-03-05").unwrap(),
            )?;
            Ok((clipped.len(), disabled.len()))
        })
        .await;
    assert_eq!(clipped, 0);
    assert_eq!(disabled, 0);

    // Clipping an enabled multi-day holiday to the asked range.
    let app3 = fresh().await;
    let admin3 = app3.admin().await;
    admin3
        .post(
            &format!("{BASE}/holidays"),
            json!({"name": "Long", "start_date": "2026-03-02", "end_date": "2026-03-04"}),
        )
        .await;
    let (clipped, all) = app3
        .read(|r| {
            let clipped = twb_timeoff::store::get_holidays_for_calendar(
                r,
                Date::parse("2026-03-03").unwrap(),
                Date::parse("2026-03-03").unwrap(),
            )?;
            let all = twb_timeoff::store::get_holidays_for_calendar(
                r,
                Date::parse("2026-03-01").unwrap(),
                Date::parse("2026-03-05").unwrap(),
            )?;
            Ok((clipped.len(), all.len()))
        })
        .await;
    assert_eq!(clipped, 1);
    assert_eq!(all, 3);
}

#[tokio::test]
async fn the_pdf_form_is_a_pdf_for_the_owner_and_the_approver_only() {
    let app = fresh().await;
    let admin = app.admin().await;
    let ann = app.member().await;
    let bob = app.member().await;
    let vacation = leave_type(&admin, json!({"name": "Vacation", "code": "vacation"})).await;
    let id = request(
        &ann,
        json!({"leave_type_id": vacation, "start_date": "2026-03-09", "end_date": "2026-03-10", "comment": "Trip"}),
    )
    .await;

    let reply = ann.get(&format!("{BASE}/requests/{id}/pdf")).await;
    assert_eq!(reply.status, 200);
    assert!(reply.body.starts_with(b"%PDF"), "not a PDF");
    assert!(reply.body.len() > 1000);
    let content_type = reply.headers.get("content-type").unwrap().to_str().unwrap();
    assert!(content_type.contains("application/pdf"), "{content_type}");
    let disposition = reply
        .headers
        .get("content-disposition")
        .unwrap()
        .to_str()
        .unwrap();
    assert!(
        disposition.contains(&format!("time_off_request_{id}.pdf")),
        "{disposition}"
    );

    assert_eq!(
        admin.get(&format!("{BASE}/requests/{id}/pdf")).await.status,
        200
    );
    assert_eq!(
        bob.get(&format!("{BASE}/requests/{id}/pdf")).await.status,
        404
    );
    assert_eq!(
        ann.get(&format!("{BASE}/requests/9999/pdf")).await.status,
        404
    );
    assert_eq!(
        admin
            .post(
                &format!("{BASE}/requests/{id}/approve"),
                json!({"comment": "ok"})
            )
            .await
            .status,
        200
    );
    let after = admin.get(&format!("{BASE}/requests/{id}/pdf")).await;
    assert_eq!(after.status, 200);
    assert!(after.body.starts_with(b"%PDF"));
}

#[tokio::test]
async fn attendance_sync_helpers_and_the_suggested_leave_time() {
    let app = fresh().await;
    let admin = app.admin().await;
    let ann = app.member().await;
    let bob = app.member().await;
    let vacation = leave_type(&admin, json!({"name": "Vacation", "code": "vacation"})).await;
    let id = request(
        &ann,
        json!({"leave_type_id": vacation, "start_date": "2026-03-09", "end_date": "2026-03-10"}),
    )
    .await;
    assert_eq!(
        admin
            .post(&format!("{BASE}/requests/{id}/approve"), json!({}))
            .await
            .status,
        200
    );
    admin
        .post(
            &format!("{BASE}/holidays"),
            json!({"name": "Office day", "start_date": "2026-03-04", "end_date": "2026-03-04"}),
        )
        .await;

    // Delete the records first, then let the helpers make them again.
    app.write(|tx| {
        tx.execute("DELETE FROM daily_attendance_records", [])?;
        Ok(())
    })
    .await;
    let user = ann.user_id;
    let one = app
        .write(move |tx| {
            twb_workday::store::apply_time_off_attendance(
                tx,
                twb_workday::store::TimeOffAttendance::AllApproved(Some(user)),
            )
        })
        .await;
    assert_eq!(one, 2);
    let (count, status, notes) = app
        .read(move |r| {
            let row = r.query_row(
                "SELECT count(*), max(status), max(compliance_notes) FROM daily_attendance_records WHERE user_id = ?1",
                [user],
                |x| Ok((x.get::<_, i64>(0)?, x.get::<_, String>(1)?, x.get::<_, Option<String>>(2)?)),
            )?;
            Ok(row)
        })
        .await;
    assert_eq!(count, 2);
    assert_eq!(status, "absent");
    assert_eq!(notes, None);

    // Holidays go to every active non-portal person, but not on an absent day.
    let start = Date::parse("2026-03-01").unwrap();
    let end = Date::parse("2026-03-31").unwrap();
    app.write(move |tx| {
        twb_workday::store::apply_time_off_attendance(
            tx,
            twb_workday::store::TimeOffAttendance::Holidays { start, end },
        )
    })
    .await;
    let ann_user = ann.user_id;
    let bob_user = bob.user_id;
    let (ann_status, bob_status, holiday_notes) = app
        .read(move |r| {
            let a: (String, Option<String>) = r.query_row(
                "SELECT status, compliance_notes FROM daily_attendance_records WHERE user_id = ?1 AND work_date = '2026-03-04'",
                [ann_user],
                |x| Ok((x.get(0)?, x.get(1)?)),
            )?;
            let b: String = r.query_row(
                "SELECT status FROM daily_attendance_records WHERE user_id = ?1 AND work_date = '2026-03-04'",
                [bob_user],
                |x| x.get(0),
            )?;
            Ok((a.0, b, a.1))
        })
        .await;
    assert_eq!(ann_status, "holiday");
    assert_eq!(holiday_notes.as_deref(), Some("Office day"));
    assert_eq!(bob_status, "holiday");
    // An absent day stays absent even when it is also a company holiday.
    app.write(move |tx| {
        tx.execute(
            "INSERT INTO company_holidays (name, start_date, end_date, enabled, created_at, updated_at)
             VALUES ('During leave', '2026-03-09', '2026-03-09', 1, ?1, ?1)",
            [tx.now()],
        )?;
        Ok(())
    })
    .await;
    let changed = app
        .write(move |tx| {
            twb_workday::store::apply_time_off_attendance(
                tx,
                twb_workday::store::TimeOffAttendance::Holidays { start, end },
            )
        })
        .await;
    assert!(changed >= 1);
    let still_absent: String = app
        .read(move |r| {
            Ok(r.query_row(
                "SELECT status FROM daily_attendance_records WHERE user_id = ?1 AND work_date = '2026-03-09'",
                [user],
                |x| x.get(0),
            )?)
        })
        .await;
    assert_eq!(still_absent, "absent");

    // Suggested leave time: end of day, one hour after the start, never in the future.
    let before_end: String = app
        .read(move |r| {
            twb_timeoff::store::suggested_leave_datetime_local(
                r,
                user,
                twb_core::Instant::parse("2026-03-04T08:00:00Z").unwrap(),
            )
        })
        .await;
    assert_eq!(before_end, "2026-03-04T10:00"); // now is 10:00
    app.set_now("2026-03-04T18:00:00Z");
    let after_end: String = app
        .read(move |r| {
            twb_timeoff::store::suggested_leave_datetime_local(
                r,
                user,
                twb_core::Instant::parse("2026-03-04T08:00:00Z").unwrap(),
            )
        })
        .await;
    assert_eq!(after_end, "2026-03-04T17:00");
    app.set_now("2026-03-04T20:00:00Z");
    let late_start: String = app
        .read(move |r| {
            twb_timeoff::store::suggested_leave_datetime_local(
                r,
                user,
                twb_core::Instant::parse("2026-03-04T18:00:00Z").unwrap(),
            )
        })
        .await;
    assert_eq!(late_start, "2026-03-04T19:00");
}

#[tokio::test]
async fn every_change_is_logged_and_announced() {
    let app = fresh().await;
    let admin = app.admin().await;
    let ann = app.member().await;
    let type_id = leave_type(&admin, json!({"name": "Vacation", "code": "vacation"})).await;
    admin
        .put(
            &format!("{BASE}/leave-types/{type_id}"),
            json!({"name": "Vacation", "code": "vacation", "annual_allowance_hours": "100"}),
        )
        .await;
    let id = request(
        &ann,
        json!({"leave_type_id": type_id, "start_date": "2026-03-09", "end_date": "2026-03-09"}),
    )
    .await;
    assert_eq!(
        admin
            .post(
                &format!("{BASE}/requests/{id}/approve"),
                json!({"comment": "ok"})
            )
            .await
            .status,
        200
    );
    assert_eq!(
        ann.delete(&format!("{BASE}/requests/{id}")).await.status,
        400
    );
    let draft = request(
        &ann,
        json!({"leave_type_id": type_id, "start_date": "2026-03-10", "end_date": "2026-03-10", "submit": false}),
    )
    .await;
    assert_eq!(
        ann.delete(&format!("{BASE}/requests/{draft}")).await.status,
        200
    );

    let names: Vec<String> = app.events().await.into_iter().map(|(n, _)| n).collect();
    assert!(names.contains(&"time_off.leave_type.created".to_owned()));
    assert!(names.contains(&"time_off.leave_type.updated".to_owned()));
    assert!(names.contains(&"time_off.request.created".to_owned()));
    assert!(names.contains(&"time_off.request.approved".to_owned()));
    assert!(names.contains(&"time_off.request.deleted".to_owned()));

    let actions: Vec<(String, String)> = app
        .read(|r| {
            let mut q = r.prepare(
                "SELECT entity_type, action FROM audit_logs
                 WHERE entity_type IN ('leave_type', 'time_off_request') ORDER BY id",
            )?;
            let rows = q.query_map([], |x| Ok((x.get(0)?, x.get(1)?)))?;
            Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
        })
        .await;
    assert_eq!(
        actions,
        vec![
            ("leave_type".to_owned(), "created".to_owned()),
            ("leave_type".to_owned(), "updated".to_owned()),
            ("time_off_request".to_owned(), "created".to_owned()),
            ("time_off_request".to_owned(), "updated".to_owned()),
            ("time_off_request".to_owned(), "created".to_owned()),
            ("time_off_request".to_owned(), "deleted".to_owned()),
        ]
    );
}

#[tokio::test]
async fn a_person_cancels_a_waiting_request_and_an_approver_a_waited_one() {
    let app = fresh().await;
    let admin = app.admin().await;
    let ann = app.member().await;
    let bob = app.member().await;
    let mgr = app.manager().await;
    make_approver(&app, &mgr).await;
    let vacation = leave_type(
        &admin,
        json!({"name": "Vacation", "code": "vacation", "annual_allowance_hours": "16"}),
    )
    .await;

    // The owner cancels a waiting request; another person cannot, and it cannot be approved after.
    let waiting = request(
        &ann,
        json!({"leave_type_id": vacation, "start_date": "2026-03-09", "end_date": "2026-03-10"}),
    )
    .await;
    assert_eq!(
        bob.post(&format!("{BASE}/requests/{waiting}/cancel"), json!({}))
            .await
            .status,
        404
    );
    let cancelled = ann
        .post(&format!("{BASE}/requests/{waiting}/cancel"), json!({}))
        .await;
    assert_eq!(cancelled.status, 200, "{}", cancelled.json);
    assert_eq!(cancelled.json["time_off_request"]["status"], "cancelled");
    assert_eq!(
        mgr.post(&format!("{BASE}/requests/{waiting}/approve"), json!({}))
            .await
            .status,
        400
    );

    // An approved request holds its days and marks them absent; the owner cannot cancel it.
    let approved = request(
        &ann,
        json!({"leave_type_id": vacation, "start_date": "2026-03-16", "end_date": "2026-03-17"}),
    )
    .await;
    assert_eq!(
        mgr.post(&format!("{BASE}/requests/{approved}/approve"), json!({}))
            .await
            .status,
        200
    );
    let balances = ann.get(&format!("{BASE}/balances?as_of=2026-03-31")).await;
    let used = &balances.json["balances"]
        .as_array()
        .unwrap()
        .iter()
        .find(|b| b["leave_type_id"] == json!(vacation))
        .unwrap()["used_hours"];
    assert_eq!(*used, json!(16));
    let user = ann.user_id;
    let absent: i64 = app.read(move |r| Ok(r.query_row("SELECT count(*) FROM daily_attendance_records WHERE user_id = ?1 AND status = 'absent'", [user], |x| x.get(0))?)).await;
    assert_eq!(absent, 2);
    assert_eq!(
        ann.post(&format!("{BASE}/requests/{approved}/cancel"), json!({}))
            .await
            .status,
        403
    );
    // An approver cancels it: the days go back and the absent days are removed.
    let cancelled = mgr
        .post(&format!("{BASE}/requests/{approved}/cancel"), json!({}))
        .await;
    assert_eq!(cancelled.status, 200, "{}", cancelled.json);
    assert_eq!(cancelled.json["time_off_request"]["status"], "cancelled");
    let balances = ann.get(&format!("{BASE}/balances?as_of=2026-03-31")).await;
    let used = &balances.json["balances"]
        .as_array()
        .unwrap()
        .iter()
        .find(|b| b["leave_type_id"] == json!(vacation))
        .unwrap()["used_hours"];
    assert_eq!(*used, json!(0));
    let user = ann.user_id;
    let absent: i64 = app.read(move |r| Ok(r.query_row("SELECT count(*) FROM daily_attendance_records WHERE user_id = ?1 AND status = 'absent'", [user], |x| x.get(0))?)).await;
    assert_eq!(absent, 0);

    // A rejected request cannot be cancelled.
    let rejected = request(
        &ann,
        json!({"leave_type_id": vacation, "start_date": "2026-03-23", "end_date": "2026-03-23"}),
    )
    .await;
    mgr.post(
        &format!("{BASE}/requests/{rejected}/reject"),
        json!({"comment": "no"}),
    )
    .await;
    let refused = ann
        .post(&format!("{BASE}/requests/{rejected}/cancel"), json!({}))
        .await;
    assert_eq!(refused.status, 400, "{}", refused.json);
}
