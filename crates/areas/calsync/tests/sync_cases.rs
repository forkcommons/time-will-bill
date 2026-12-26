mod common;

use std::sync::{Arc, Mutex};

use common::*;
use twb_core::serde_json::{Value, json};

fn gevent(id: &str, summary: &str, start: &str, end: &str) -> Value {
    json!({
        "id": id,
        "summary": summary,
        "start": {"dateTime": start, "timeZone": "UTC"},
        "end": {"dateTime": end, "timeZone": "UTC"}
    })
}

fn oevent(id: &str, subject: &str, start: &str, end: &str, zone: &str) -> Value {
    json!({
        "id": id,
        "subject": subject,
        "start": {"dateTime": start, "timeZone": zone},
        "end": {"dateTime": end, "timeZone": zone},
        "isAllDay": false,
        "isCancelled": false
    })
}

async fn stored_tokens(
    app: &twb_core::testing::TestApp,
    id: i64,
) -> (String, String, Option<String>) {
    app.read(move |r| {
        Ok(r.query_row(
            "SELECT sync_token, access_token, refresh_token FROM calendar_integrations WHERE id = ?1",
            [id],
            |x| Ok((x.get::<_, Option<String>>(0)?.unwrap_or_default(), x.get(1)?, x.get(2)?)),
        )?)
    })
    .await
}

#[tokio::test]
async fn google_sync_token_reads_changes_pages_and_handles_expired_token() {
    let app = app().await;
    let ann = app.member().await;
    let mock = Arc::new(Mutex::new(Mock::default()));
    stand_in(&app, mock.clone()).await;
    let (id, _) = connect_google(&app, &ann, &mock).await;
    let changed = ann
        .put(
            &format!("{INTEGRATIONS}/{id}"),
            json!({"sync_direction": "calendar_to_time_tracker"}),
        )
        .await;
    assert_eq!(changed.status, 200, "{}", changed.json);

    // Two pages on the first full sync.
    mock.lock().unwrap().google_pages = vec![
        vec![gevent(
            "ga",
            "First",
            "2026-03-03T09:00:00Z",
            "2026-03-03T10:00:00Z",
        )],
        vec![gevent(
            "gb",
            "Second",
            "2026-03-04T09:00:00Z",
            "2026-03-04T10:00:00Z",
        )],
    ];
    mock.lock().unwrap().google_token = "gsync-1".to_owned();
    let first = ann
        .post(&format!("{INTEGRATIONS}/{id}/sync"), json!({}))
        .await;
    assert_eq!(first.status, 200, "{}", first.json);
    assert_eq!(first.json["proposed"], 2, "{}", first.json);
    {
        let m = mock.lock().unwrap();
        let gets = m.all("GET", "/calendar/v3/calendars/primary/events");
        assert_eq!(gets.len(), 2, "{gets:?}");
        assert!(gets[0].query.contains("singleEvents=true"));
        assert!(gets[0].query.contains("timeMin="));
        assert!(gets[0].query.contains("orderBy=startTime"));
        assert!(
            gets[1].query.contains("pageToken=gp-1"),
            "{}",
            gets[1].query
        );
        assert!(gets[1].query.contains("singleEvents=true"));
        assert!(gets[1].query.contains("timeMin="));
        assert!(!gets[1].query.contains("syncToken="));
    }
    assert_eq!(stored_tokens(&app, id).await.0, "gsync-1");

    // The next sync uses only the sync token and reads changed/cancelled items.
    {
        let mut m = mock.lock().unwrap();
        m.google_sync_pages = vec![vec![
            gevent(
                "ga",
                "Changed",
                "2026-03-03T11:00:00Z",
                "2026-03-03T12:00:00Z",
            ),
            json!({"id": "gb", "status": "cancelled"}),
        ]];
        m.google_token = "gsync-2".to_owned();
    }
    let second = ann
        .post(&format!("{INTEGRATIONS}/{id}/sync"), json!({}))
        .await;
    assert_eq!(second.status, 200, "{}", second.json);
    assert_eq!(second.json["proposed"], 0, "{}", second.json);
    {
        let m = mock.lock().unwrap();
        let gets = m.all("GET", "/calendar/v3/calendars/primary/events");
        let last = gets.last().unwrap();
        assert!(last.query.contains("syncToken=gsync-1"), "{}", last.query);
        assert!(!last.query.contains("timeMin="), "{}", last.query);
        assert!(!last.query.contains("timeMax="), "{}", last.query);
        assert!(!last.query.contains("orderBy="), "{}", last.query);
        assert!(last.query.contains("singleEvents=true"));
    }
    let list = ann.get(PROPOSALS).await;
    assert_eq!(list.json["total"], 1);
    let item = &list.json["items"][0];
    assert_eq!(item["external_id"], "ga");
    assert_eq!(item["title"], "Changed");
    assert_eq!(item["start_time"], "2026-03-03T11:00:00Z");
    assert_eq!(stored_tokens(&app, id).await.0, "gsync-2");

    // An expired token gets 410; the client reads the whole window again.
    {
        let mut m = mock.lock().unwrap();
        m.google_gone = true;
        m.google_sync_pages = vec![vec![]];
        m.google_pages = vec![];
        m.google_events = vec![gevent(
            "ga",
            "Changed",
            "2026-03-03T11:00:00Z",
            "2026-03-03T12:00:00Z",
        )];
        m.google_token = "gsync-3".to_owned();
    }
    let third = ann
        .post(&format!("{INTEGRATIONS}/{id}/sync"), json!({}))
        .await;
    assert_eq!(third.json["success"], true, "{}", third.json);
    assert_eq!(third.json["proposed"], 0, "{}", third.json);
    assert_eq!(ann.get(PROPOSALS).await.json["total"], 1);
    {
        let m = mock.lock().unwrap();
        let gets = m.all("GET", "/calendar/v3/calendars/primary/events");
        assert_eq!(gets.len(), 5, "{gets:?}");
        assert!(
            gets[3].query.contains("syncToken=gsync-2"),
            "{}",
            gets[3].query
        );
        assert!(!gets[3].query.contains("timeMin="));
        assert!(gets[4].query.contains("timeMin="), "{}", gets[4].query);
        assert!(!gets[4].query.contains("syncToken="), "{}", gets[4].query);
    }
    assert_eq!(stored_tokens(&app, id).await.0, "gsync-3");
    assert_clean(&mock);
}

#[tokio::test]
async fn google_two_calendars_all_day_cancelled_declined_and_own_events() {
    let app = app().await;
    let ann = app.member().await;
    let mock = Arc::new(Mutex::new(Mock::default()));
    stand_in(&app, mock.clone()).await;
    mock.lock().unwrap().google_calendars_pages = vec![
        vec![json!({"id": "primary", "summary": "Primary", "primary": true})],
        vec![json!({"id": "cal2", "summary": "Team", "primary": false})],
    ];
    let (id, _) = connect_google(&app, &ann, &mock).await;

    // The calendar list is paged and shows both calendars.
    let test = ann
        .post(&format!("{INTEGRATIONS}/{id}/test"), json!({}))
        .await;
    assert_eq!(test.json["success"], true, "{}", test.json);
    assert_eq!(test.json["message"], "Connected (2 calendars)");
    assert_eq!(
        mock.lock()
            .unwrap()
            .count("GET", "/calendar/v3/users/me/calendarList"),
        2
    );

    // Pick the second calendar.
    let changed = ann
        .put(
            &format!("{INTEGRATIONS}/{id}"),
            json!({"calendar_id": "cal2", "calendar_name": "Team"}),
        )
        .await;
    assert_eq!(changed.status, 200, "{}", changed.json);
    let (project_id, task_id) = seed_project(&app, &ann).await;
    seed_entry(
        &app,
        ann.user_id,
        Some(project_id),
        Some(task_id),
        "2026-03-03T08:00:00Z",
        "2026-03-03T09:00:00Z",
        3600,
        "Own entry",
    )
    .await;

    {
        let mut m = mock.lock().unwrap();
        m.google_pages = vec![vec![
            gevent(
                "m1",
                "Meeting",
                "2026-03-03T10:00:00Z",
                "2026-03-03T11:00:00Z",
            ),
            json!({"id": "ad", "summary": "All day", "start": {"date": "2026-03-05"}, "end": {"date": "2026-03-06"}}),
            json!({"id": "cx", "status": "cancelled"}),
            json!({
                "id": "dc",
                "summary": "Declined",
                "start": {"dateTime": "2026-03-03T12:00:00Z"},
                "end": {"dateTime": "2026-03-03T13:00:00Z"},
                "attendees": [
                    {"email": "other@example.test", "responseStatus": "accepted"},
                    {"email": "me@example.test", "self": true, "responseStatus": "declined"}
                ]
            }),
        ]];
        m.google_token = "gsync-10".to_owned();
    }
    let first = ann
        .post(&format!("{INTEGRATIONS}/{id}/sync"), json!({}))
        .await;
    assert_eq!(first.status, 200, "{}", first.json);
    assert_eq!(first.json["proposed"], 1, "{}", first.json);
    assert_eq!(first.json["exported"], 1, "{}", first.json);
    let created = {
        let m = mock.lock().unwrap();
        assert!(
            m.calls
                .iter()
                .any(|c| c.path == "/calendar/v3/calendars/cal2/events")
        );
        assert_eq!(m.count("POST", "/calendar/v3/calendars/cal2/events"), 1);
        m.google_created_events[0].clone()
    };
    let list = ann.get(PROPOSALS).await;
    assert_eq!(list.json["total"], 1);
    assert_eq!(list.json["items"][0]["external_id"], "m1");

    // The event we made ourselves comes back in the list and is not proposed.
    {
        let mut m = mock.lock().unwrap();
        m.google_sync_pages = vec![vec![
            created,
            gevent(
                "m1",
                "Meeting",
                "2026-03-03T10:00:00Z",
                "2026-03-03T11:00:00Z",
            ),
        ]];
        m.google_token = "gsync-11".to_owned();
    }
    let second = ann
        .post(&format!("{INTEGRATIONS}/{id}/sync"), json!({}))
        .await;
    assert_eq!(second.json["proposed"], 0, "{}", second.json);
    assert_eq!(second.json["exported"], 1, "{}", second.json);
    assert_eq!(ann.get(PROPOSALS).await.json["total"], 1);
    {
        let m = mock.lock().unwrap();
        assert_eq!(m.count("PUT", "/v3/calendars/cal2/events/ge-1"), 1);
    }
    assert_clean(&mock);
}

#[tokio::test]
async fn google_repeating_instance_moved_and_one_deleted() {
    let app = app().await;
    let ann = app.member().await;
    let mock = Arc::new(Mutex::new(Mock::default()));
    stand_in(&app, mock.clone()).await;
    let (id, _) = connect_google(&app, &ann, &mock).await;
    ann.put(
        &format!("{INTEGRATIONS}/{id}"),
        json!({"sync_direction": "calendar_to_time_tracker"}),
    )
    .await;
    {
        let mut m = mock.lock().unwrap();
        m.google_pages = vec![vec![
            json!({
                "id": "s1_20260310T090000Z",
                "recurringEventId": "s1",
                "summary": "Stand-up",
                "start": {"dateTime": "2026-03-10T09:00:00Z"},
                "end": {"dateTime": "2026-03-10T09:30:00Z"}
            }),
            json!({
                "id": "s1_20260317T090000Z",
                "recurringEventId": "s1",
                "summary": "Stand-up",
                "start": {"dateTime": "2026-03-17T09:00:00Z"},
                "end": {"dateTime": "2026-03-17T09:30:00Z"}
            }),
        ]];
        m.google_token = "gsync-1".to_owned();
    }
    let first = ann
        .post(&format!("{INTEGRATIONS}/{id}/sync"), json!({}))
        .await;
    assert_eq!(first.json["proposed"], 2, "{}", first.json);
    {
        let mut m = mock.lock().unwrap();
        m.google_sync_pages = vec![vec![
            json!({
                "id": "s1_20260310T090000Z",
                "recurringEventId": "s1",
                "summary": "Stand-up moved",
                "start": {"dateTime": "2026-03-10T11:00:00Z"},
                "end": {"dateTime": "2026-03-10T11:30:00Z"}
            }),
            json!({
                "id": "s1_20260317T090000Z",
                "recurringEventId": "s1",
                "status": "cancelled"
            }),
        ]];
        m.google_token = "gsync-2".to_owned();
    }
    let second = ann
        .post(&format!("{INTEGRATIONS}/{id}/sync"), json!({}))
        .await;
    assert_eq!(second.json["proposed"], 0, "{}", second.json);
    let list = ann.get(PROPOSALS).await;
    assert_eq!(list.json["total"], 1);
    let item = &list.json["items"][0];
    assert_eq!(item["external_id"], "s1_20260310T090000Z");
    assert_eq!(item["title"], "Stand-up moved");
    assert_eq!(item["start_time"], "2026-03-10T11:00:00Z");
    assert_clean(&mock);
}

#[tokio::test]
async fn microsoft_delta_link_pages_tracks_changes_and_recovers_from_410() {
    let app = app().await;
    let ann = app.member().await;
    let mock = Arc::new(Mutex::new(Mock::default()));
    stand_in(&app, mock.clone()).await;
    let (id, _) = connect_outlook(&app, &ann, "mytenant").await;
    ann.put(
        &format!("{INTEGRATIONS}/{id}"),
        json!({"sync_direction": "calendar_to_time_tracker"}),
    )
    .await;

    {
        let mut m = mock.lock().unwrap();
        m.outlook_pages = vec![
            vec![oevent(
                "o1",
                "One",
                "2026-03-03T09:00:00",
                "2026-03-03T10:00:00",
                "UTC",
            )],
            vec![oevent(
                "o2",
                "Two",
                "2026-03-04T09:00:00",
                "2026-03-04T10:00:00",
                "UTC",
            )],
        ];
        m.outlook_delta_link = "delta-1".to_owned();
    }
    let first = ann
        .post(&format!("{INTEGRATIONS}/{id}/sync"), json!({}))
        .await;
    assert_eq!(first.json["proposed"], 2, "{}", first.json);
    {
        let m = mock.lock().unwrap();
        let gets = m.all("GET", "/v1.0/me/calendar/calendarView/delta");
        assert_eq!(gets.len(), 2, "{gets:?}");
        assert!(
            gets[0].query.contains("startDateTime="),
            "{}",
            gets[0].query
        );
        assert!(gets[0].query.contains("endDateTime="), "{}", gets[0].query);
        assert!(
            gets[1].query.contains("$skiptoken=dp-1"),
            "{}",
            gets[1].query
        );
        assert!(
            !gets[1].query.contains("startDateTime="),
            "{}",
            gets[1].query
        );
    }
    assert!(
        stored_tokens(&app, id)
            .await
            .0
            .ends_with("$deltatoken=delta-1")
    );

    {
        let mut m = mock.lock().unwrap();
        m.outlook_delta_pages = vec![vec![
            oevent(
                "o1",
                "One changed",
                "2026-03-03T11:00:00",
                "2026-03-03T12:00:00",
                "UTC",
            ),
            json!({"id": "o2", "@removed": {"reason": "deleted"}}),
        ]];
        m.outlook_delta_link = "delta-2".to_owned();
    }
    let second = ann
        .post(&format!("{INTEGRATIONS}/{id}/sync"), json!({}))
        .await;
    assert_eq!(second.json["proposed"], 0, "{}", second.json);
    let list = ann.get(PROPOSALS).await;
    assert_eq!(list.json["total"], 1);
    let item = &list.json["items"][0];
    assert_eq!(item["external_id"], "o1");
    assert_eq!(item["title"], "One changed");
    assert_eq!(item["start_time"], "2026-03-03T11:00:00Z");
    assert!(
        stored_tokens(&app, id)
            .await
            .0
            .ends_with("$deltatoken=delta-2")
    );
    {
        let m = mock.lock().unwrap();
        let gets = m.all("GET", "/v1.0/me/calendar/calendarView/delta");
        let last = gets.last().unwrap();
        assert!(last.query.contains("$deltatoken=delta-1"), "{}", last.query);
        assert!(!last.query.contains("startDateTime="), "{}", last.query);
    }

    // Expired delta link: 410, then a full round with start/end again.
    {
        let mut m = mock.lock().unwrap();
        m.outlook_gone = true;
        m.outlook_delta_pages = vec![vec![]];
        m.outlook_pages = vec![vec![oevent(
            "o1",
            "One changed",
            "2026-03-03T11:00:00",
            "2026-03-03T12:00:00",
            "UTC",
        )]];
        m.outlook_delta_link = "delta-3".to_owned();
    }
    let third = ann
        .post(&format!("{INTEGRATIONS}/{id}/sync"), json!({}))
        .await;
    assert_eq!(third.json["success"], true, "{}", third.json);
    assert_eq!(third.json["proposed"], 0, "{}", third.json);
    assert_eq!(ann.get(PROPOSALS).await.json["total"], 1);
    assert!(
        stored_tokens(&app, id)
            .await
            .0
            .ends_with("$deltatoken=delta-3")
    );
    {
        let m = mock.lock().unwrap();
        let gets = m.all("GET", "/v1.0/me/calendar/calendarView/delta");
        assert_eq!(gets.len(), 5, "{gets:?}");
        assert!(
            gets[3].query.contains("$deltatoken=delta-2"),
            "{}",
            gets[3].query
        );
        assert!(
            gets[4].query.contains("startDateTime="),
            "{}",
            gets[4].query
        );
        assert!(!gets[4].query.contains("$deltatoken"), "{}", gets[4].query);
    }
    assert_clean(&mock);
}

#[tokio::test]
async fn microsoft_windows_time_zones_two_calendars_and_special_meetings() {
    let app = app().await;
    let ann = app.member().await;
    let mock = Arc::new(Mutex::new(Mock::default()));
    stand_in(&app, mock.clone()).await;
    mock.lock().unwrap().outlook_calendars_pages = vec![
        vec![json!({"id": "cal1", "name": "Primary", "isDefaultCalendar": true})],
        vec![json!({"id": "cal2", "name": "Team", "isDefaultCalendar": false})],
    ];
    let (id, _) = connect_outlook(&app, &ann, "mytenant").await;
    let test = ann
        .post(&format!("{INTEGRATIONS}/{id}/test"), json!({}))
        .await;
    assert_eq!(test.json["success"], true, "{}", test.json);
    assert_eq!(
        test.json["message"],
        "Connected to Outlook Calendar. Found 2 calendars."
    );
    assert_eq!(mock.lock().unwrap().count("GET", "/v1.0/me/calendars"), 2);
    let changed = ann
        .put(
            &format!("{INTEGRATIONS}/{id}"),
            json!({"calendar_id": "cal2", "calendar_name": "Team"}),
        )
        .await;
    assert_eq!(changed.status, 200, "{}", changed.json);
    let (project_id, task_id) = seed_project(&app, &ann).await;
    seed_entry(
        &app,
        ann.user_id,
        Some(project_id),
        Some(task_id),
        "2026-03-03T07:00:00Z",
        "2026-03-03T08:00:00Z",
        3600,
        "Outlook export",
    )
    .await;

    mock.lock().unwrap().outlook_pages = vec![vec![
        oevent(
            "eu",
            "Berlin call",
            "2026-03-03T09:00:00.0000000",
            "2026-03-03T10:00:00.0000000",
            "W. Europe Standard Time",
        ),
        oevent(
            "us",
            "Pacific call",
            "2026-03-03T09:00:00.0000000",
            "2026-03-03T10:00:00.0000000",
            "Pacific Standard Time",
        ),
        json!({
            "id": "ad",
            "subject": "All day",
            "start": {"dateTime": "2026-03-05T00:00:00.0000000", "timeZone": "UTC"},
            "end": {"dateTime": "2026-03-06T00:00:00.0000000", "timeZone": "UTC"},
            "isAllDay": true,
            "isCancelled": false
        }),
        json!({
            "id": "cx",
            "subject": "Cancelled",
            "isCancelled": true,
            "start": {"dateTime": "2026-03-03T12:00:00", "timeZone": "UTC"},
            "end": {"dateTime": "2026-03-03T13:00:00", "timeZone": "UTC"}
        }),
        json!({
            "id": "dc",
            "subject": "Declined",
            "responseStatus": {"response": "declined", "time": "2026-03-02T09:00:00Z"},
            "start": {"dateTime": "2026-03-03T13:00:00", "timeZone": "UTC"},
            "end": {"dateTime": "2026-03-03T14:00:00", "timeZone": "UTC"},
            "isAllDay": false,
            "isCancelled": false
        }),
    ]];
    mock.lock().unwrap().outlook_delta_link = "delta-1".to_owned();
    let first = ann
        .post(&format!("{INTEGRATIONS}/{id}/sync"), json!({}))
        .await;
    assert_eq!(first.status, 200, "{}", first.json);
    assert_eq!(first.json["proposed"], 2, "{}", first.json);
    assert_eq!(first.json["exported"], 1, "{}", first.json);
    {
        let m = mock.lock().unwrap();
        let gets = m.all("GET", "/v1.0/me/calendars/cal2/calendarView/delta");
        assert_eq!(
            gets.len(),
            1,
            "{:?}",
            m.calls.iter().map(|c| &c.path).collect::<Vec<_>>()
        );
        assert_eq!(m.count("POST", "/v1.0/me/calendars/cal2/events"), 1);
    }
    let list = ann.get(PROPOSALS).await;
    assert_eq!(list.json["total"], 2);
    let items = list.json["items"].as_array().unwrap();
    let eu = items.iter().find(|p| p["external_id"] == "eu").expect("eu");
    assert_eq!(eu["start_time"], "2026-03-03T08:00:00Z");
    assert_eq!(eu["end_time"], "2026-03-03T09:00:00Z");
    let us = items.iter().find(|p| p["external_id"] == "us").expect("us");
    assert_eq!(us["start_time"], "2026-03-03T17:00:00Z");
    assert_eq!(us["end_time"], "2026-03-03T18:00:00Z");
    assert!(!items.iter().any(|p| p["external_id"] == "ad"));
    assert!(!items.iter().any(|p| p["external_id"] == "cx"));
    assert!(!items.iter().any(|p| p["external_id"] == "dc"));

    // Second sync uses the delta link and PATCHes the exported event in the chosen calendar.
    let second = ann
        .post(&format!("{INTEGRATIONS}/{id}/sync"), json!({}))
        .await;
    assert_eq!(second.json["proposed"], 0, "{}", second.json);
    assert_eq!(second.json["exported"], 1, "{}", second.json);
    {
        let m = mock.lock().unwrap();
        assert_eq!(m.count("PATCH", "/v1.0/me/calendars/cal2/events/oe-1"), 1);
    }
    assert_clean(&mock);
}

#[tokio::test]
async fn microsoft_repeating_instance_moved_and_one_deleted() {
    let app = app().await;
    let ann = app.member().await;
    let mock = Arc::new(Mutex::new(Mock::default()));
    stand_in(&app, mock.clone()).await;
    let (id, _) = connect_outlook(&app, &ann, "mytenant").await;
    ann.put(
        &format!("{INTEGRATIONS}/{id}"),
        json!({"sync_direction": "calendar_to_time_tracker"}),
    )
    .await;
    mock.lock().unwrap().outlook_pages = vec![vec![
        oevent(
            "s1_20260310",
            "Stand-up",
            "2026-03-10T09:00:00",
            "2026-03-10T09:30:00",
            "UTC",
        ),
        oevent(
            "s1_20260317",
            "Stand-up",
            "2026-03-17T09:00:00",
            "2026-03-17T09:30:00",
            "UTC",
        ),
    ]];
    mock.lock().unwrap().outlook_delta_link = "delta-1".to_owned();
    let first = ann
        .post(&format!("{INTEGRATIONS}/{id}/sync"), json!({}))
        .await;
    assert_eq!(first.json["proposed"], 2, "{}", first.json);
    {
        let mut m = mock.lock().unwrap();
        m.outlook_delta_pages = vec![vec![
            oevent(
                "s1_20260310",
                "Stand-up moved",
                "2026-03-10T11:00:00",
                "2026-03-10T11:30:00",
                "UTC",
            ),
            json!({"id": "s1_20260317", "@removed": {"reason": "deleted"}}),
        ]];
        m.outlook_delta_link = "delta-2".to_owned();
    }
    let second = ann
        .post(&format!("{INTEGRATIONS}/{id}/sync"), json!({}))
        .await;
    assert_eq!(second.json["proposed"], 0, "{}", second.json);
    let list = ann.get(PROPOSALS).await;
    assert_eq!(list.json["total"], 1);
    let item = &list.json["items"][0];
    assert_eq!(item["external_id"], "s1_20260310");
    assert_eq!(item["title"], "Stand-up moved");
    assert_eq!(item["start_time"], "2026-03-10T11:00:00Z");
    assert_clean(&mock);
}

fn expanded_ics(instances: &[(&str, &str, &str, &str, &str)], extra: &str) -> String {
    let mut text = String::from("BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//Test//EN\r\n");
    for (uid, rid, summary, start, end) in instances {
        text.push_str("BEGIN:VEVENT\r\n");
        text.push_str(&format!("UID:{uid}\r\n"));
        text.push_str(&format!("RECURRENCE-ID:{rid}\r\n"));
        text.push_str(&format!("SUMMARY:{summary}\r\n"));
        text.push_str(&format!("DTSTART:{start}\r\n"));
        text.push_str(&format!("DTEND:{end}\r\n"));
        text.push_str("END:VEVENT\r\n");
    }
    text.push_str(extra);
    text.push_str("END:VCALENDAR\r\n");
    text
}

#[tokio::test]
async fn caldav_expanded_repeating_events_moved_deleted_cancelled_and_declined() {
    let app = app().await;
    let ann = app.member().await;
    let extra = "BEGIN:VEVENT\r\nUID:cx@example.test\r\nSTATUS:CANCELLED\r\nSUMMARY:Cancelled\r\nDTSTART:20260303T120000Z\r\nDTEND:20260303T130000Z\r\nEND:VEVENT\r\nBEGIN:VEVENT\r\nUID:dc@example.test\r\nSUMMARY:Declined\r\nATTENDEE;PARTSTAT=DECLINED:mailto:ann@example.test\r\nDTSTART:20260303T130000Z\r\nDTEND:20260303T140000Z\r\nEND:VEVENT\r\n";
    let mock = Arc::new(Mutex::new(Mock {
        ics: expanded_ics(
            &[
                (
                    "series1@example.test",
                    "20260310T090000Z",
                    "Stand-up",
                    "20260310T090000Z",
                    "20260310T093000Z",
                ),
                (
                    "series1@example.test",
                    "20260317T090000Z",
                    "Stand-up",
                    "20260317T090000Z",
                    "20260317T093000Z",
                ),
            ],
            extra,
        ),
        ..Default::default()
    }));
    stand_in(&app, mock.clone()).await;
    let id = setup_caldav(
        &ann,
        json!({
            "sync_direction": "calendar_to_time_tracker",
            "email": "ann@example.test",
            "lookahead_days": 30
        }),
    )
    .await;
    let first = ann
        .post(&format!("{INTEGRATIONS}/{id}/sync"), json!({}))
        .await;
    assert_eq!(first.json["proposed"], 2, "{}", first.json);
    let list = ann.get(PROPOSALS).await;
    assert_eq!(list.json["total"], 2);

    // The moved instance keeps its RECURRENCE-ID; the deleted one is not in the expanded answer.
    mock.lock().unwrap().ics = expanded_ics(
        &[(
            "series1@example.test",
            "20260310T090000Z",
            "Stand-up moved",
            "20260310T110000Z",
            "20260310T113000Z",
        )],
        extra,
    );
    let second = ann
        .post(&format!("{INTEGRATIONS}/{id}/sync"), json!({}))
        .await;
    assert_eq!(second.json["proposed"], 0, "{}", second.json);
    let list = ann.get(PROPOSALS).await;
    assert_eq!(list.json["total"], 1);
    let item = &list.json["items"][0];
    assert_eq!(item["external_id"], "series1@example.test#20260310T090000Z");
    assert_eq!(item["title"], "Stand-up moved");
    assert_eq!(item["start_time"], "2026-03-10T11:00:00Z");
    {
        let m = mock.lock().unwrap();
        let reports = m.all("REPORT", "/dav/calendars/ann/work");
        assert_eq!(reports.len(), 2);
        assert!(reports.iter().all(|r| r.body.contains("expand")));
    }
    assert_clean(&mock);
}

#[tokio::test]
async fn a_person_who_takes_back_the_permission_is_disconnected() {
    let app = app().await;
    let ann = app.member().await;
    let mock = Arc::new(Mutex::new(Mock::default()));
    stand_in(&app, mock.clone()).await;

    // Google: the refresh token is rejected with invalid_grant.
    let (google_id, _) = connect_google(&app, &ann, &mock).await;
    app.write(move |tx| {
        tx.execute(
            "UPDATE calendar_integrations SET token_expires_at = '2026-03-01T00:00:00Z' WHERE id = ?1",
            [google_id],
        )?;
        Ok(())
    })
    .await;
    mock.lock().unwrap().google_refresh_revoked = true;
    mock.lock().unwrap().google_events = vec![];
    let failed = ann
        .post(&format!("{INTEGRATIONS}/{google_id}/sync"), json!({}))
        .await;
    assert_eq!(failed.status, 200, "{}", failed.json);
    assert_eq!(failed.json["success"], false, "{}", failed.json);
    assert!(
        failed.json["message"]
            .as_str()
            .unwrap()
            .contains("Connect Google Calendar again"),
        "{}",
        failed.json["message"]
    );
    let detail = ann.get(&format!("{INTEGRATIONS}/{google_id}")).await;
    assert_eq!(detail.json["integration"]["is_active"], false);
    assert_eq!(detail.json["integration"]["has_credentials"], false);
    assert_eq!(detail.json["integration"]["last_sync_status"], "error");
    let (sync_token, access, refresh) = stored_tokens(&app, google_id).await;
    assert!(sync_token.is_empty());
    assert!(access.is_empty());
    assert_eq!(refresh.as_deref(), Some(""));

    // Microsoft Graph: invalid_grant on refresh.
    let bob = app.manager().await;
    mock.lock().unwrap().google_refresh_revoked = false;
    let (outlook_id, _) = connect_outlook(&app, &bob, "common").await;
    app.write(move |tx| {
        tx.execute(
            "UPDATE calendar_integrations SET token_expires_at = '2026-03-01T00:00:00Z' WHERE id = ?1",
            [outlook_id],
        )?;
        Ok(())
    })
    .await;
    mock.lock().unwrap().outlook_refresh_revoked = true;
    let failed = bob
        .post(&format!("{INTEGRATIONS}/{outlook_id}/sync"), json!({}))
        .await;
    assert_eq!(failed.json["success"], false, "{}", failed.json);
    assert!(
        failed.json["message"]
            .as_str()
            .unwrap()
            .contains("Connect Outlook Calendar again"),
        "{}",
        failed.json["message"]
    );
    let detail = bob.get(&format!("{INTEGRATIONS}/{outlook_id}")).await;
    assert_eq!(detail.json["integration"]["is_active"], false);
    assert_eq!(detail.json["integration"]["has_credentials"], false);
    assert_eq!(detail.json["integration"]["last_sync_status"], "error");
    assert_clean(&mock);
}

#[tokio::test]
async fn a_replaced_refresh_token_is_stored_and_used() {
    let app = app().await;
    let ann = app.member().await;
    let mock = Arc::new(Mutex::new(Mock::default()));
    stand_in(&app, mock.clone()).await;
    let (id, _) = connect_google(&app, &ann, &mock).await;
    mock.lock().unwrap().google_refresh_rotates = true;
    mock.lock().unwrap().google_events = vec![];
    for expected_before in ["gr1", "gr-rotated-1"] {
        app.write(move |tx| {
            tx.execute(
                "UPDATE calendar_integrations SET token_expires_at = '2026-03-01T00:00:00Z' WHERE id = ?1",
                [id],
            )?;
            Ok(())
        })
        .await;
        let reply = ann
            .post(&format!("{INTEGRATIONS}/{id}/sync"), json!({}))
            .await;
        assert_eq!(reply.json["success"], true, "{}", reply.json);
        {
            let m = mock.lock().unwrap();
            let last = m
                .all("POST", "/token")
                .into_iter()
                .rfind(|c| c.body.contains("grant_type=refresh_token"))
                .expect("refresh call");
            assert!(
                last.body
                    .contains(&format!("refresh_token={expected_before}")),
                "{}",
                last.body
            );
        }
    }
    let (_, _, refresh) = stored_tokens(&app, id).await;
    let sealed = refresh.unwrap();
    let opened: String = app
        .read(move |r| twb_calsync::store::open_secret(r, &sealed))
        .await;
    assert_eq!(opened, "gr-rotated-2");
    assert_eq!(mock.lock().unwrap().google_refreshes, 2);
    assert_clean(&mock);
}

#[tokio::test]
async fn server_errors_are_reported_and_retried() {
    let app = app().await;
    let ann = app.member().await;
    let mock = Arc::new(Mutex::new(Mock::default()));
    stand_in(&app, mock.clone()).await;
    let (id, _) = connect_google(&app, &ann, &mock).await;
    mock.lock().unwrap().slow_ms = 10;
    mock.lock().unwrap().google_events = vec![gevent(
        "e1",
        "Meeting",
        "2026-03-03T09:00:00Z",
        "2026-03-03T10:00:00Z",
    )];
    // 429 with Retry-After is retried.
    mock.lock().unwrap().google_rate_once = true;
    let first = ann
        .post(&format!("{INTEGRATIONS}/{id}/sync"), json!({}))
        .await;
    assert_eq!(first.json["success"], true, "{}", first.json);
    assert_eq!(first.json["proposed"], 1, "{}", first.json);
    assert_eq!(
        mock.lock()
            .unwrap()
            .count("GET", "/calendar/v3/calendars/primary/events"),
        2
    );
    // 500 is retried.
    mock.lock().unwrap().google_500_once = true;
    let second = ann
        .post(&format!("{INTEGRATIONS}/{id}/sync"), json!({}))
        .await;
    assert_eq!(second.json["success"], true, "{}", second.json);
    assert_eq!(
        mock.lock()
            .unwrap()
            .count("GET", "/calendar/v3/calendars/primary/events"),
        4
    );
    // A reply cut off in the middle is reported, not taken as an answer.
    mock.lock().unwrap().google_cut_off_once = true;
    let third = ann
        .post(&format!("{INTEGRATIONS}/{id}/sync"), json!({}))
        .await;
    assert_eq!(third.json["success"], false, "{}", third.json);
    assert!(
        third.json["message"]
            .as_str()
            .unwrap()
            .contains("cannot be read"),
        "{}",
        third.json["message"]
    );
    // 404 and 403 are clear errors.
    mock.lock().unwrap().google_404_events = true;
    let missing = ann
        .post(&format!("{INTEGRATIONS}/{id}/sync"), json!({}))
        .await;
    assert_eq!(missing.json["success"], false, "{}", missing.json);
    assert!(
        missing.json["message"]
            .as_str()
            .unwrap()
            .contains("HTTP 404"),
        "{}",
        missing.json["message"]
    );
    mock.lock().unwrap().google_404_events = false;
    mock.lock().unwrap().google_forbidden = true;
    let refused = ann
        .post(&format!("{INTEGRATIONS}/{id}/sync"), json!({}))
        .await;
    assert_eq!(refused.json["success"], false, "{}", refused.json);
    assert!(
        refused.json["message"]
            .as_str()
            .unwrap()
            .contains("refused the permission"),
        "{}",
        refused.json["message"]
    );
    mock.lock().unwrap().google_forbidden = false;

    // 409 on create is reported on that entry, the rest of the sync still runs.
    let (project_id, task_id) = seed_project(&app, &ann).await;
    seed_entry(
        &app,
        ann.user_id,
        Some(project_id),
        Some(task_id),
        "2026-03-03T07:00:00Z",
        "2026-03-03T08:00:00Z",
        3600,
        "Export me",
    )
    .await;
    mock.lock().unwrap().google_events = vec![];
    mock.lock().unwrap().google_sync_pages = vec![vec![]];
    mock.lock().unwrap().google_409_create = true;
    let conflict = ann
        .post(&format!("{INTEGRATIONS}/{id}/sync"), json!({}))
        .await;
    assert_eq!(conflict.json["success"], true, "{}", conflict.json);
    assert!(
        conflict.json["errors"][0]
            .as_str()
            .unwrap()
            .contains("HTTP 409"),
        "{}",
        conflict.json["errors"]
    );
    mock.lock().unwrap().google_409_create = false;

    // Graph 429 with Retry-After is retried too.
    let bob = app.manager().await;
    let (outlook_id, _) = connect_outlook(&app, &bob, "common").await;
    mock.lock().unwrap().outlook_rate_once = true;
    mock.lock().unwrap().outlook_events = vec![oevent(
        "o1",
        "Graph meeting",
        "2026-03-03T09:00:00",
        "2026-03-03T10:00:00",
        "UTC",
    )];
    let ok = bob
        .post(&format!("{INTEGRATIONS}/{outlook_id}/sync"), json!({}))
        .await;
    assert_eq!(ok.json["success"], true, "{}", ok.json);
    assert_eq!(ok.json["proposed"], 1, "{}", ok.json);
    assert_eq!(
        mock.lock()
            .unwrap()
            .count("GET", "/v1.0/me/calendar/calendarView/delta"),
        2
    );
    mock.lock().unwrap().outlook_forbidden = true;
    let denied = bob
        .post(&format!("{INTEGRATIONS}/{outlook_id}/sync"), json!({}))
        .await;
    assert_eq!(denied.json["success"], false, "{}", denied.json);
    assert!(
        denied.json["message"]
            .as_str()
            .unwrap()
            .contains("refused the permission"),
        "{}",
        denied.json["message"]
    );
    assert_clean(&mock);
}

#[tokio::test]
async fn accepting_a_meeting_uses_the_time_area_rules() {
    let app = app().await;
    let ann = app.member().await;
    let (project_id, _) = seed_project(&app, &ann).await;
    let mock = Arc::new(Mutex::new(Mock {
        ics: caldav_ics(&[("m20", "Short call", "20260303T090000Z", "20260303T092000Z")]),
        ..Default::default()
    }));
    stand_in(&app, mock.clone()).await;
    let id = setup_caldav(
        &ann,
        json!({
            "sync_direction": "calendar_to_time_tracker",
            "default_project_id": project_id
        }),
    )
    .await;
    // Round quarter hours up, as the time area's office policy.
    set_setting(&app, "rounding_enforce_global", "true").await;
    set_setting(&app, "rounding_minutes", "15").await;
    set_setting(&app, "rounding_method", "up").await;
    let synced = ann
        .post(&format!("{INTEGRATIONS}/{id}/sync"), json!({}))
        .await;
    assert_eq!(synced.json["proposed"], 1, "{}", synced.json);
    let list = ann.get(PROPOSALS).await;
    let pid = list.json["items"][0]["id"].as_i64().unwrap();
    assert_eq!(list.json["items"][0]["duration_seconds"], 1200);
    let accepted = ann
        .post(&format!("{PROPOSALS}/{pid}/accept"), json!({}))
        .await;
    assert_eq!(accepted.status, 200, "{}", accepted.json);
    let entry_id = accepted.json["time_entry_id"].as_i64().unwrap();
    let (duration, start, end, work_date, project): (i64, String, String, String, Option<i64>) =
        app.read(move |r| {
            Ok(r.query_row(
                "SELECT duration_seconds, start_time, end_time, work_date, project_id
                 FROM time_entries WHERE id = ?1",
                [entry_id],
                |x| Ok((x.get(0)?, x.get(1)?, x.get(2)?, x.get(3)?, x.get(4)?)),
            )?)
        })
        .await;
    assert_eq!(duration, 1800);
    assert_eq!(start, "2026-03-03T09:00:00Z");
    assert_eq!(end, "2026-03-03T09:20:00Z");
    assert_eq!(work_date, "2026-03-03");
    assert_eq!(project, Some(project_id));
    assert_clean(&mock);
}
