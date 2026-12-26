//! The numbering engine: entity formats, series, drafts, printed numbers and issue errors.

use twb_core::Date;
use twb_core::rusqlite::{OptionalExtension, params};
use twb_core::serde_json::Value;
use twb_core::testing::TestApp;

use twb_entities::numbering::{
    self, IssueNumberError, LeavingKind, NewDraftNumber, NumberingResult, WillBeCache,
};
use twb_entities::store::{self, EntityRawInput};
use twb_entities::{forms, rules};

async fn app() -> TestApp {
    TestApp::new(vec![twb_entities::area()]).await
}

async fn add_entity(app: &TestApp, short: &str, number_format: Option<&str>) -> i64 {
    let short = short.to_owned();
    let format = number_format.map(str::to_owned);
    app.write(move |tx| {
        let raw = EntityRawInput {
            short_name: Some(short.clone()),
            legal_name: Some(format!("{short} LTD")),
            ..EntityRawInput::default()
        };
        let entity = store::create_entity(tx, &raw, format.as_deref(), None)?;
        Ok(entity.id)
    })
    .await
}

async fn add_client(app: &TestApp, name: &str, created_by: Option<i64>) -> i64 {
    let name = name.to_owned();
    app.write(move |tx| {
        let now = tx.now();
        tx.execute(
            "INSERT INTO clients (name, created_by, created_at, updated_at) VALUES (?1, ?2, ?3, ?3)",
            params![name, created_by, now],
        )?;
        Ok(tx.last_insert_rowid())
    })
    .await
}

async fn add_bill_to(app: &TestApp, client_id: i64, legal_name: &str) -> i64 {
    let legal_name = legal_name.to_owned();
    app.write(move |tx| {
        let now = tx.now();
        tx.execute(
            "INSERT INTO client_entities (client_id, legal_name, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?3)",
            params![client_id, legal_name, now],
        )?;
        Ok(tx.last_insert_rowid())
    })
    .await
}

#[allow(clippy::too_many_arguments)]
async fn add_series(
    app: &TestApp,
    entity_id: i64,
    client_id: Option<i64>,
    client_entity_id: Option<i64>,
    number_format: &str,
    printed_format: &str,
    reset_yearly: bool,
    next_seq: i64,
    status: &str,
) -> i64 {
    let (format, printed) = (number_format.to_owned(), printed_format.to_owned());
    let status = status.to_owned();
    app.write(move |tx| {
        let now = tx.now();
        tx.execute(
            "INSERT INTO billing_entity_number_series (billing_entity_id, client_id, client_entity_id,
                 number_format, printed_format, reset_yearly, status, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?8)",
            params![
                entity_id,
                client_id,
                client_entity_id,
                format,
                printed,
                reset_yearly,
                status,
                now
            ],
        )?;
        let id = tx.last_insert_rowid();
        if next_seq > 1 {
            let year = if reset_yearly { tx.today()?.year() } else { 0 };
            store::set_last_seq(tx, id, year, next_seq - 1)?;
        }
        Ok(id)
    })
    .await
}

#[allow(clippy::too_many_arguments)]
async fn add_invoice(
    app: &TestApp,
    number: &str,
    status: &str,
    entity_id: Option<i64>,
    client_id: i64,
    client_entity_id: Option<i64>,
    printed: Option<&str>,
    issue_date: &str,
) -> i64 {
    let (number, status) = (number.to_owned(), status.to_owned());
    let printed = printed.map(str::to_owned);
    let issue_date = issue_date.to_owned();
    app.write(move |tx| {
        let now = tx.now();
        let existing: Option<i64> = tx
            .query_row("SELECT id FROM users ORDER BY id LIMIT 1", [], |r| r.get(0))
            .optional()?;
        let created_by = match existing {
            Some(id) => id,
            None => {
                tx.execute(
                    "INSERT INTO users (username, email, role, created_at) VALUES ('seed', 'seed@example.test', 'user', ?1)",
                    [now],
                )?;
                tx.last_insert_rowid()
            }
        };
        tx.execute(
            "INSERT INTO invoices (invoice_number, client_name, client_id, client_entity_id,
                 billing_entity_id, printed_number, issue_date, due_date, status, created_by,
                 created_at, updated_at)
             VALUES (?1, 'Test Client', ?2, ?3, ?4, ?5, ?6, ?6, ?7, ?8, ?9, ?9)",
            params![
                number,
                client_id,
                client_entity_id,
                entity_id,
                printed,
                issue_date,
                status,
                created_by,
                now
            ],
        )?;
        Ok(tx.last_insert_rowid())
    })
    .await
}

fn draft(
    entity_id: i64,
    client_id: i64,
    client_entity_id: Option<i64>,
) -> numbering::InvoiceNumber {
    numbering::InvoiceNumber {
        id: Some(500),
        invoice_number: "DRAFT-500".to_owned(),
        billing_entity_id: Some(entity_id),
        client_id: Some(client_id),
        client_entity_id,
        issue_date: Some(Date::parse("2026-11-30").unwrap()),
        period_end: Some(Date::parse("2026-11-30").unwrap()),
        status: "draft".to_owned(),
        ..numbering::InvoiceNumber::default()
    }
}

type Outcome = std::result::Result<Option<NumberingResult>, IssueNumberError>;

async fn allocate(
    app: &TestApp,
    mut inv: numbering::InvoiceNumber,
    kind: LeavingKind,
) -> (Outcome, numbering::InvoiceNumber) {
    app.write(move |tx| {
        let outcome = numbering::allocate_for_invoice(tx, &mut inv, kind)?;
        Ok((outcome, inv))
    })
    .await
}

#[tokio::test]
async fn an_entity_number_is_allocated_claimed_and_previewed() {
    let app = app().await;
    let entity = add_entity(&app, "Example Consulting", None).await;
    // The legacy format column of the entity (old fixtures set it directly; the Add page now makes a series).
    app.write(move |tx| {
        tx.execute(
            "UPDATE billing_entities SET number_format = 'EC-{YYYY}-{MM}' WHERE id = ?1",
            [entity],
        )?;
        Ok(())
    })
    .await;
    let client = add_client(&app, "Acme", None).await;
    let issue = Date::parse("2026-11-11").unwrap();

    // EC-{YYYY}-{MM}: the month the invoice bills (October for a November issue).
    let taken = add_invoice(
        &app,
        "EC-2026-10",
        "issued",
        Some(entity),
        client,
        None,
        None,
        "2026-11-01",
    )
    .await;
    assert!(taken > 0);
    let result = app
        .write(move |tx| numbering::allocate_invoice_number(tx, entity, Some(issue), None))
        .await;
    let err = result.expect_err("EC-2026-10 is taken");
    assert_eq!(err.number, "EC-2026-10");
    assert_eq!(err.next_free, "EC-2026-10-2");
    assert_eq!(err.owner.number, "EC-2026-10");
    assert_eq!(
        err.into_error().status,
        twb_core::axum::http::StatusCode::CONFLICT
    );

    // {SEQ} goes on from the counter; a taken number offers the next one and leaves the counter.
    app.write(move |tx| {
        tx.execute(
            "UPDATE billing_entities SET number_format = 'INV-{YYYY}-{SEQ}', number_counter = 4 WHERE id = ?1",
            [entity],
        )?;
        Ok(())
    })
    .await;
    let client2 = add_client(&app, "Beta", None).await;
    add_invoice(
        &app,
        "INV-2026-5",
        "issued",
        Some(entity),
        client2,
        None,
        None,
        "2026-12-01",
    )
    .await;
    let result = app
        .write(move |tx| {
            numbering::allocate_invoice_number(
                tx,
                entity,
                Some(Date::parse("2026-12-01").unwrap()),
                None,
            )
        })
        .await;
    let err = result.expect_err("INV-2026-5 is taken");
    assert_eq!(err.next_free, "INV-2026-6");
    let counter: i64 = app
        .read(move |r| {
            Ok(r.query_row(
                "SELECT number_counter FROM billing_entities WHERE id = ?1",
                [entity],
                |x| x.get(0),
            )?)
        })
        .await;
    assert_eq!(counter, 4, "not moved");

    // claim_number moves the counter forward only.
    let moved = app
        .write(move |tx| numbering::claim_number(tx, entity, "INV-2026-7", None, None))
        .await;
    assert_eq!(moved, 7);
    let unmoved = app
        .write(move |tx| numbering::claim_number(tx, entity, "INV-2026-3", None, None))
        .await;
    assert_eq!(unmoved, 7);
    let manual = app
        .write(move |tx| numbering::claim_number(tx, entity, "MANUAL-99", None, None))
        .await;
    assert_eq!(manual, 7);

    // number_preview shows the next number, the invoice holding it and the next free.
    let preview = app
        .read(move |r| {
            let entity = store::get_entity(r, entity)?;
            numbering::number_preview(r, &entity, Some(Date::parse("2026-12-01").unwrap()), None)
        })
        .await;
    assert_eq!(preview.number, "INV-2026-8");
    assert!(preview.taken.is_none());
    assert_eq!(preview.next_free, "");

    // unique_number appends -2, -3…
    let client3 = add_client(&app, "Gamma", None).await;
    add_invoice(
        &app,
        "X-1",
        "issued",
        None,
        client3,
        None,
        None,
        "2026-12-01",
    )
    .await;
    add_invoice(
        &app,
        "X-1-2",
        "issued",
        None,
        client3,
        None,
        None,
        "2026-12-01",
    )
    .await;
    let unique = app.read(|r| numbering::unique_number(r, "X-1", None)).await;
    assert_eq!(unique, "X-1-3");

    // set_now_number and check_set_number.
    assert_eq!(numbering::set_now_number(true, "  INV-9 "), "INV-9");
    assert_eq!(numbering::set_now_number(false, "INV-9"), "");
    let taken = app
        .read(|r| numbering::check_set_number(r, "INV-2026-5", None))
        .await;
    let taken = taken.expect_err("taken");
    assert_eq!(taken.next_free, "");
}

#[tokio::test]
async fn a_draft_is_placeholder_and_issue_takes_next_number() {
    let app = app().await;
    let entity = add_entity(&app, "Acme Ltd", None).await;
    let client = add_client(&app, "Client A", None).await;
    let series = add_series(
        &app,
        entity,
        Some(client),
        None,
        "CLIENTA-{SEQ}",
        "{SEQ}",
        false,
        20,
        "active",
    )
    .await;
    let inv = draft(entity, client, None);

    let (outcome, inv) = allocate(&app, inv, LeavingKind::Placeholder).await;
    let result = outcome.expect("allocated").expect("numbered");
    assert_eq!(inv.invoice_number, "CLIENTA-20");
    assert_eq!(inv.printed_number.as_deref(), Some("20"));
    assert_eq!(inv.number_series_id, Some(series));
    assert_eq!(store_last_seq(&app, series, 0).await, 20);
    assert_eq!(result.number, "CLIENTA-20");
    assert_eq!(result.printed, "20");
    assert_eq!(result.old_number, "DRAFT-500");

    // A placeholder is not issued with the module off.
    disable(&app, &["billing_entities"]).await;
    let inv2 = draft(entity, client, None);
    let (outcome, _inv2) = allocate(&app, inv2, LeavingKind::Placeholder).await;
    assert!(matches!(outcome, Err(IssueNumberError::NumberNotAssigned)));
    enable_all(&app).await;
}

async fn store_last_seq(app: &TestApp, series_id: i64, year: i32) -> i64 {
    app.read(move |r| store::last_seq(r, series_id, year)).await
}

async fn disable(app: &TestApp, ids: &[&str]) {
    let text =
        serde_json::to_string(&ids.iter().map(|s| s.to_string()).collect::<Vec<_>>()).unwrap();
    app.write(move |tx| tx.set_setting("disabled_module_ids", &text))
        .await;
}

async fn enable_all(app: &TestApp) {
    disable(app, &[]).await;
}

#[tokio::test]
async fn two_drafts_issued_in_turn_have_no_gap() {
    let app = app().await;
    let entity = add_entity(&app, "Acme Ltd", None).await;
    let client = add_client(&app, "Client A", None).await;
    add_series(
        &app,
        entity,
        Some(client),
        None,
        "CLIENTA-{SEQ}",
        "{NUMBER}",
        false,
        20,
        "active",
    )
    .await;

    let (first, first_inv) =
        allocate(&app, draft(entity, client, None), LeavingKind::Placeholder).await;
    let (second, second_inv) =
        allocate(&app, draft(entity, client, None), LeavingKind::Placeholder).await;
    assert_eq!(first.unwrap().unwrap().number, "CLIENTA-20");
    assert_eq!(second.unwrap().unwrap().number, "CLIENTA-21");
    assert_eq!(first_inv.invoice_number, "CLIENTA-20");
    assert_eq!(second_inv.invoice_number, "CLIENTA-21");
}

#[tokio::test]
async fn series_by_bill_to_then_client_then_default() {
    let app = app().await;
    let entity = add_entity(&app, "Acme Ltd", None).await;
    let client = add_client(&app, "Client A", None).await;
    let bill_to = add_bill_to(&app, client, "Client A Holding Ltd").await;
    let bill_to_b = add_bill_to(&app, client, "Client A Trading Ltd").await;
    add_series(
        &app,
        entity,
        None,
        None,
        "ACME-{YYYY}-{SEQ}",
        "{NUMBER}",
        false,
        1,
        "active",
    )
    .await;
    add_series(
        &app,
        entity,
        Some(client),
        None,
        "CLIENT-{SEQ}",
        "{NUMBER}",
        false,
        1,
        "active",
    )
    .await;
    add_series(
        &app,
        entity,
        Some(client),
        Some(bill_to),
        "CLIENTA-{SEQ}",
        "{SEQ}",
        false,
        20,
        "active",
    )
    .await;

    let (a, inv_a) = allocate(
        &app,
        draft(entity, client, Some(bill_to)),
        LeavingKind::Placeholder,
    )
    .await;
    let (b, inv_b) = allocate(
        &app,
        draft(entity, client, Some(bill_to_b)),
        LeavingKind::Placeholder,
    )
    .await;
    assert_eq!(a.unwrap().unwrap().number, "CLIENTA-20");
    assert_eq!(b.unwrap().unwrap().number, "CLIENT-1");
    assert_eq!(inv_a.printed_number.as_deref(), Some("20"));
    assert_eq!(inv_b.printed_number.as_deref(), Some("CLIENT-1"));
}

#[tokio::test]
async fn client_entities_off_takes_any_legal_entity_series() {
    let app = app().await;
    let entity = add_entity(&app, "Acme Ltd", None).await;
    let client = add_client(&app, "Client A", None).await;
    let bill_to = add_bill_to(&app, client, "Client A Holding Ltd").await;
    add_series(
        &app,
        entity,
        Some(client),
        None,
        "CLIENT-{SEQ}",
        "{NUMBER}",
        false,
        1,
        "active",
    )
    .await;
    add_series(
        &app,
        entity,
        Some(client),
        Some(bill_to),
        "CLIENTA-{SEQ}",
        "{NUMBER}",
        false,
        1,
        "active",
    )
    .await;
    disable(&app, &["client_entities"]).await;
    let (outcome, inv) = allocate(
        &app,
        draft(entity, client, Some(bill_to)),
        LeavingKind::Placeholder,
    )
    .await;
    assert_eq!(outcome.unwrap().unwrap().number, "CLIENT-1");
    assert_eq!(inv.invoice_number, "CLIENT-1");
}

#[tokio::test]
async fn archived_series_is_not_picked() {
    let app = app().await;
    let entity = add_entity(&app, "Acme Ltd", None).await;
    let client = add_client(&app, "Client A", None).await;
    add_series(
        &app,
        entity,
        None,
        None,
        "ACME-{SEQ}",
        "{NUMBER}",
        false,
        1,
        "active",
    )
    .await;
    add_series(
        &app,
        entity,
        Some(client),
        None,
        "OLD-{SEQ}",
        "{NUMBER}",
        false,
        1,
        "archived",
    )
    .await;
    let (outcome, _inv) =
        allocate(&app, draft(entity, client, None), LeavingKind::Placeholder).await;
    assert_eq!(outcome.unwrap().unwrap().number, "ACME-1");
}

#[tokio::test]
async fn number_held_by_draft_set_by_hand_is_skipped() {
    let app = app().await;
    let entity = add_entity(&app, "Acme Ltd", None).await;
    let client = add_client(&app, "Client A", None).await;
    add_series(
        &app,
        entity,
        Some(client),
        None,
        "CLIENTA-{SEQ}",
        "{NUMBER}",
        false,
        25,
        "active",
    )
    .await;
    let held = add_invoice(
        &app,
        "CLIENTA-25",
        "draft",
        Some(entity),
        client,
        None,
        None,
        "2026-11-30",
    )
    .await;
    let (outcome, inv) =
        allocate(&app, draft(entity, client, None), LeavingKind::Placeholder).await;
    let result = outcome.unwrap().unwrap();
    assert_eq!(result.number, "CLIENTA-26");
    let held_by = result.held_by.as_ref().expect("held by the draft");
    assert_eq!(held_by.id, Some(held));
    assert_eq!(held_by.number, "CLIENTA-25");
    assert_eq!(held_by.status.as_deref(), Some("draft"));
    assert!(
        numbering::numbering_message(&result)
            .contains(&format!("CLIENTA-25 is held by draft {held}"))
    );

    // The held number is issued by its own draft; the counter only moves forward.
    let mut held_inv = numbering::InvoiceNumber {
        id: Some(held),
        invoice_number: "CLIENTA-25".to_owned(),
        billing_entity_id: Some(entity),
        client_id: Some(client),
        issue_date: Some(Date::parse("2026-11-30").unwrap()),
        status: "draft".to_owned(),
        ..numbering::InvoiceNumber::default()
    };
    let (outcome, _) = allocate(&app, held_inv.clone(), LeavingKind::Given).await;
    assert_eq!(outcome.unwrap().unwrap().number, "CLIENTA-25");
    held_inv.invoice_number = "CLIENTA-25".to_owned();
    let series_id = app
        .read(move |r| {
            Ok(r.query_row(
                "SELECT id FROM billing_entity_number_series WHERE number_format = 'CLIENTA-{SEQ}'",
                [],
                |x| x.get::<_, i64>(0),
            )?)
        })
        .await;
    assert_eq!(store_last_seq(&app, series_id, 0).await, 26);
    let _ = inv;
}

#[tokio::test]
async fn set_number_now_claims_its_seq_when_issued() {
    let app = app().await;
    let entity = add_entity(&app, "Acme Ltd", None).await;
    let client = add_client(&app, "Client A", None).await;
    let series = add_series(
        &app,
        entity,
        Some(client),
        None,
        "CLIENTA-{SEQ}",
        "{SEQ}",
        false,
        20,
        "active",
    )
    .await;
    let mut inv = draft(entity, client, None);
    inv.invoice_number = "CLIENTA-24".to_owned();
    let (outcome, inv) = allocate(&app, inv, LeavingKind::Given).await;
    let result = outcome.unwrap().unwrap();
    assert_eq!(result.number, "CLIENTA-24");
    assert_eq!(inv.printed_number.as_deref(), Some("24"));
    assert_eq!(inv.number_series_id, Some(series));
    assert_eq!(store_last_seq(&app, series, 0).await, 24);
}

#[tokio::test]
async fn number_outside_format_is_kept_and_printed_as_is() {
    let app = app().await;
    let entity = add_entity(&app, "Acme Ltd", None).await;
    let client = add_client(&app, "Client A", None).await;
    let series = add_series(
        &app,
        entity,
        Some(client),
        None,
        "CLIENTA-{SEQ}",
        "{SEQ}",
        false,
        20,
        "active",
    )
    .await;
    let mut inv = draft(entity, client, None);
    inv.invoice_number = "INV-OLD-7".to_owned();
    let (outcome, inv) = allocate(&app, inv, LeavingKind::Given).await;
    let result = outcome.unwrap().unwrap();
    assert_eq!(result.number, "INV-OLD-7");
    assert_eq!(result.printed, "INV-OLD-7");
    assert_eq!(inv.printed_number.as_deref(), Some("INV-OLD-7"));
    assert_eq!(inv.number_series_id, Some(series));
    assert_eq!(
        store_last_seq(&app, series, 0).await,
        19,
        "the series does not move"
    );
}

#[tokio::test]
async fn edited_printed_number_is_kept() {
    let app = app().await;
    let entity = add_entity(&app, "Acme Ltd", None).await;
    let client = add_client(&app, "Client A", None).await;
    add_series(
        &app,
        entity,
        Some(client),
        None,
        "CLIENTA-{SEQ}",
        "{SEQ}",
        false,
        20,
        "active",
    )
    .await;
    let mut inv = draft(entity, client, None);
    inv.printed_number = Some("20/A".to_owned());
    inv.printed_number_edited = true;
    let (outcome, inv) = allocate(&app, inv, LeavingKind::Placeholder).await;
    let result = outcome.unwrap().unwrap();
    assert_eq!(result.number, "CLIENTA-20");
    assert_eq!(result.printed, "20/A");
    assert_eq!(inv.printed_number.as_deref(), Some("20/A"));
}

#[tokio::test]
async fn cancelling_a_draft_gives_no_number() {
    let app = app().await;
    let entity = add_entity(&app, "Acme Ltd", None).await;
    let client = add_client(&app, "Client A", None).await;
    add_series(
        &app,
        entity,
        Some(client),
        None,
        "CLIENTA-{SEQ}",
        "{SEQ}",
        false,
        20,
        "active",
    )
    .await;
    let mut inv = draft(entity, client, None);
    inv.status = "cancelled".to_owned();
    assert_eq!(
        numbering::leaving_draft("cancelled", "DRAFT-500", false, true),
        None
    );
    let _ = inv;
    assert_eq!(
        numbering::leaving_draft("issued", "DRAFT-500", false, true),
        Some(LeavingKind::Placeholder)
    );
    assert_eq!(
        numbering::leaving_draft("issued", "ACME-1", false, true),
        Some(LeavingKind::Given)
    );
    assert_eq!(
        numbering::leaving_draft("issued", "ACME-1", false, false),
        None
    );
    assert_eq!(
        numbering::leaving_draft("issued", "ACME-1", true, false),
        Some(LeavingKind::Given)
    );
}

#[tokio::test]
async fn entity_without_series_numbers_at_creation_as_before() {
    let app = app().await;
    let entity = add_entity(&app, "Acme Ltd", None).await;
    let client = add_client(&app, "Client A", None).await;
    let mut inv = draft(entity, client, None);
    inv.invoice_number.clear();
    let (kind, inv) = app
        .read(move |r| {
            let mut inv = inv;
            let kind = numbering::number_new_draft(r, &mut inv, "", "abcd")?;
            Ok((kind, inv))
        })
        .await;
    assert_eq!(kind, NewDraftNumber::Settings);
    assert!(!numbering::is_draft_placeholder(&inv.invoice_number));
    let has = app
        .read(move |r| numbering::numbers_by_series(r, Some(entity)))
        .await;
    assert!(!has);
}

#[tokio::test]
async fn module_off_refuses_a_placeholder_draft() {
    let app = app().await;
    let entity = add_entity(&app, "Acme Ltd", Some("ACME-{SEQ}")).await;
    let client = add_client(&app, "Client A", None).await;
    // An entity with a series, then the module is switched off: a DRAFT-… draft is not issued as it is.
    let series = add_series(
        &app,
        entity,
        Some(client),
        None,
        "CLIENTA-{SEQ}",
        "{SEQ}",
        false,
        1,
        "active",
    )
    .await;
    let _ = series;
    disable(&app, &["billing_entities"]).await;
    let inv = draft(entity, client, None);
    let before = app
        .read(move |r| {
            let mut inv = inv;
            let kind = numbering::number_new_draft(r, &mut inv, "", "abcd")?;
            Ok((kind, inv))
        })
        .await;
    assert_eq!(before.0, NewDraftNumber::Settings);
    let inv = draft(entity, client, None);
    let (outcome, _) = allocate(&app, inv, LeavingKind::Placeholder).await;
    assert!(matches!(outcome, Err(IssueNumberError::NumberNotAssigned)));
    enable_all(&app).await;
}

#[tokio::test]
async fn repeat_of_printed_number_needs_confirmation() {
    let app = app().await;
    let entity = add_entity(&app, "Acme Ltd", None).await;
    let client = add_client(&app, "Client A", None).await;
    add_series(
        &app,
        entity,
        Some(client),
        None,
        "CLIENTA-{SEQ}",
        "{SEQ}",
        false,
        20,
        "active",
    )
    .await;
    let old = add_invoice(
        &app,
        "OLD-13",
        "issued",
        Some(entity),
        client,
        None,
        Some("13"),
        "2026-10-01",
    )
    .await;
    let mut inv = draft(entity, client, None);
    inv.printed_number = Some("13".to_owned());
    inv.printed_number_edited = true;
    let (outcome, inv_after) = allocate(&app, inv.clone(), LeavingKind::Placeholder).await;
    let error = outcome.expect_err("duplicate printed number");
    assert_eq!(error.code(), "duplicate_printed_number");
    assert_eq!(
        error.text(),
        "This printed number is already used for this client"
    );
    assert_eq!(
        inv_after.invoice_number, "DRAFT-500",
        "the number is put back"
    );
    let payload = error.payload();
    assert_eq!(payload["printed_number"], "13");
    assert_eq!(payload["invoice_number"], "CLIENTA-20");
    assert_eq!(payload["duplicate_of"]["id"], old);
    assert_eq!(payload["duplicate_of"]["invoice_number"], "OLD-13");
    assert_eq!(payload["duplicate_of"]["issue_date"], "2026-10-01");
    assert!(
        numbering::issue_error_text(&error).contains("issue the invoice with Mark as issued first")
    );

    // Confirmed: issued anyway, and the duplicate is named.
    numbering::set_confirmed_repeat(&mut inv, Some("13"));
    let (outcome, inv_after) = allocate(&app, inv, LeavingKind::Placeholder).await;
    let result = outcome.unwrap().unwrap();
    assert_eq!(result.number, "CLIENTA-20");
    assert_eq!(result.printed, "13");
    assert_eq!(result.repeated.as_ref().map(|r| r.id), Some(old));
    assert_eq!(inv_after.invoice_number, "CLIENTA-20");
    assert_eq!(inv_after.printed_number.as_deref(), Some("13"));
}

#[tokio::test]
async fn confirmation_is_for_that_number_only() {
    let app = app().await;
    let entity = add_entity(&app, "Acme Ltd", None).await;
    let client = add_client(&app, "Client A", None).await;
    add_series(
        &app,
        entity,
        Some(client),
        None,
        "CLIENTA-{SEQ}",
        "{SEQ}",
        false,
        20,
        "active",
    )
    .await;
    add_invoice(
        &app,
        "OLD-13",
        "issued",
        Some(entity),
        client,
        None,
        Some("13"),
        "2026-10-01",
    )
    .await;
    let mut inv = draft(entity, client, None);
    inv.printed_number = Some("13".to_owned());
    inv.printed_number_edited = true;
    numbering::set_confirmed_repeat(&mut inv, Some("12"));
    let (outcome, _) = allocate(&app, inv, LeavingKind::Placeholder).await;
    assert!(matches!(
        outcome,
        Err(IssueNumberError::DuplicatePrintedNumber { .. })
    ));
}

#[tokio::test]
async fn repeat_rules_follow_bill_to_and_client() {
    let app = app().await;
    let entity = add_entity(&app, "Acme Ltd", None).await;
    let client = add_client(&app, "Client A", None).await;
    let bill_to = add_bill_to(&app, client, "Holding Ltd").await;
    let bill_to_b = add_bill_to(&app, client, "Trading Ltd").await;
    add_series(
        &app,
        entity,
        Some(client),
        None,
        "CLIENTA-{SEQ}",
        "{SEQ}",
        false,
        20,
        "active",
    )
    .await;
    // Same printed number on another Bill to: repeat (old: Bill to on one only is a repeat).
    add_invoice(
        &app,
        "OLD-13",
        "issued",
        Some(entity),
        client,
        None,
        Some("13"),
        "2026-10-01",
    )
    .await;
    let mut inv = draft(entity, client, Some(bill_to));
    inv.printed_number = Some("13".to_owned());
    inv.printed_number_edited = true;
    let (outcome, _) = allocate(&app, inv, LeavingKind::Placeholder).await;
    assert!(matches!(
        outcome,
        Err(IssueNumberError::DuplicatePrintedNumber { .. })
    ));

    // Same Bill to on both: compare only with the same legal entity.
    add_invoice(
        &app,
        "OLD-B",
        "issued",
        Some(entity),
        client,
        Some(bill_to),
        Some("B-1"),
        "2026-10-02",
    )
    .await;
    let mut inv = draft(entity, client, Some(bill_to));
    inv.printed_number = Some("B-1".to_owned());
    inv.printed_number_edited = true;
    let (outcome, _) = allocate(&app, inv, LeavingKind::Placeholder).await;
    assert!(matches!(
        outcome,
        Err(IssueNumberError::DuplicatePrintedNumber { .. })
    ));

    let mut inv = draft(entity, client, Some(bill_to_b));
    inv.printed_number = Some("B-1".to_owned());
    inv.printed_number_edited = true;
    let (outcome, _) = allocate(&app, inv, LeavingKind::Placeholder).await;
    assert!(outcome.unwrap().is_some(), "another Bill to is fine");
}

#[tokio::test]
async fn yearly_series_uses_issue_date_year() {
    let app = app().await;
    let entity = add_entity(&app, "Acme Ltd", None).await;
    add_series(
        &app,
        entity,
        None,
        None,
        "ACME-{YYYY}-{SEQ}",
        "{SEQ}",
        true,
        1,
        "active",
    )
    .await;
    let client = add_client(&app, "Client A", None).await;

    // Issued in 2026: ACME-2026-1 with the 2026 counter.
    let mut inv = draft(entity, client, None);
    inv.issue_date = Some(Date::parse("2026-12-31").unwrap());
    inv.period_end = Some(Date::parse("2026-11-30").unwrap());
    let (outcome, inv) = allocate(&app, inv, LeavingKind::Placeholder).await;
    assert_eq!(outcome.unwrap().unwrap().number, "ACME-2026-1");
    assert_eq!(inv.printed_number.as_deref(), Some("1"));

    // Issued in 2027: its own counter starts at 1 and {YYYY} is 2027.
    let mut inv = draft(entity, client, None);
    inv.issue_date = Some(Date::parse("2027-01-05").unwrap());
    inv.period_end = Some(Date::parse("2026-12-31").unwrap());
    let (outcome, _) = allocate(&app, inv, LeavingKind::Placeholder).await;
    assert_eq!(outcome.unwrap().unwrap().number, "ACME-2027-1");

    // A repeat compares invoices of the same issue-date year only.
    let series_id = app
        .read(move |r| {
            Ok(r.query_row(
                "SELECT id FROM billing_entity_number_series WHERE reset_yearly = 1",
                [],
                |x| x.get::<_, i64>(0),
            )?)
        })
        .await;
    assert_eq!(store_last_seq(&app, series_id, 2026).await, 1);
    assert_eq!(store_last_seq(&app, series_id, 2027).await, 1);
}

#[tokio::test]
async fn series_without_restart_uses_period_year() {
    let app = app().await;
    let entity = add_entity(&app, "Acme Ltd", None).await;
    add_series(
        &app,
        entity,
        None,
        None,
        "ACME-{YYYY}-{SEQ}",
        "{NUMBER}",
        false,
        1,
        "active",
    )
    .await;
    let client = add_client(&app, "Client A", None).await;
    let mut inv = draft(entity, client, None);
    inv.issue_date = Some(Date::parse("2027-01-05").unwrap());
    inv.period_end = Some(Date::parse("2026-12-31").unwrap());
    let (outcome, _) = allocate(&app, inv, LeavingKind::Placeholder).await;
    // Without a yearly restart {YYYY} is the month the invoice bills (December 2026).
    assert_eq!(outcome.unwrap().unwrap().number, "ACME-2026-1");
}

#[tokio::test]
async fn list_preview_gives_the_number_a_draft_will_get() {
    let app = app().await;
    let entity = add_entity(&app, "Acme Ltd", None).await;
    let client = add_client(&app, "Client A", None).await;
    add_series(
        &app,
        entity,
        Some(client),
        None,
        "CLIENTA-{SEQ}",
        "{NUMBER}",
        false,
        20,
        "active",
    )
    .await;
    let inv = draft(entity, client, None);
    let number = app
        .read(move |r| {
            let mut cache = WillBeCache::default();
            let first = numbering::will_be_number(r, &inv, &mut cache)?;
            let second = numbering::will_be_number(r, &inv, &mut cache)?;
            Ok((first, second))
        })
        .await;
    assert_eq!(number.0, "CLIENTA-20");
    assert_eq!(number.1, "CLIENTA-20");
    // An issued invoice has no preview.
    let mut issued = draft(entity, client, None);
    issued.status = "issued".to_owned();
    let none = app
        .read(move |r| {
            let mut cache = WillBeCache::default();
            numbering::will_be_number(r, &issued, &mut cache)
        })
        .await;
    assert_eq!(none, "");
}

#[tokio::test]
async fn draft_number_context_and_gap_warning() {
    let app = app().await;
    let entity = add_entity(&app, "Acme Ltd", None).await;
    let client = add_client(&app, "Client A", None).await;
    add_series(
        &app,
        entity,
        Some(client),
        None,
        "CLIENTA-{SEQ}",
        "{SEQ}",
        false,
        20,
        "active",
    )
    .await;
    let draft_inv = draft(entity, client, None);
    let draft_for_ctx = draft_inv.clone();
    let ctx = app
        .read(move |r| numbering::draft_number_context(r, &draft_for_ctx))
        .await
        .expect("context");
    assert!(ctx.placeholder);
    assert_eq!(ctx.series.as_ref().unwrap().number, "CLIENTA-20");
    assert_eq!(ctx.printed, "20");
    assert_eq!(ctx.series_label, "Client A");
    assert!(ctx.repeat.is_none());
    assert!(ctx.gap.is_none());

    // A draft set by hand below the counter would become a gap.
    let mut held = draft(entity, client, None);
    held.invoice_number = "CLIENTA-15".to_owned();
    let gap = app.read(move |r| numbering::gap_warning(r, &held)).await;
    assert_eq!(gap.as_deref(), Some("CLIENTA-15"));
    let mut high = draft(entity, client, None);
    high.invoice_number = "CLIENTA-25".to_owned();
    let no_gap = app.read(move |r| numbering::gap_warning(r, &high)).await;
    assert_eq!(no_gap, None);

    // number_before_sending: placeholder yes; an issued invoice no; a given number of a series entity yes.
    assert!(
        app.read(move |r| numbering::number_before_sending(r, &draft_inv))
            .await
    );
    let mut given = draft(entity, client, None);
    given.invoice_number = "CLIENTA-25".to_owned();
    let given_for_check = given.clone();
    assert!(
        app.read(move |r| numbering::number_before_sending(r, &given_for_check))
            .await
    );
    let mut issued = given.clone();
    issued.status = "issued".to_owned();
    assert!(
        !app.read(move |r| numbering::number_before_sending(r, &issued))
            .await
    );
}

#[tokio::test]
async fn assign_from_series_preview_lists_the_numbers() {
    let app = app().await;
    let entity = add_entity(&app, "Acme Ltd", None).await;
    let client = add_client(&app, "Client A", None).await;
    add_series(
        &app,
        entity,
        Some(client),
        None,
        "CLIENTA-{SEQ}",
        "{NUMBER}",
        false,
        20,
        "active",
    )
    .await;
    let other = add_client(&app, "Client B", None).await;
    let mut first = draft(entity, client, None);
    first.id = Some(1);
    let mut second = draft(entity, client, None);
    second.id = Some(2);
    let mut skipped = draft(entity, other, None);
    skipped.id = Some(3);
    let preview = app
        .read(move |r| numbering::assign_from_series_preview(r, &[first, second, skipped]))
        .await;
    assert_eq!(preview.skipped, 1);
    assert_eq!(preview.rows.len(), 2);
    assert_eq!(preview.rows[0].to, "CLIENTA-20");
    assert_eq!(preview.rows[1].to, "CLIENTA-21");
    assert_eq!(preview.rows[0].from, "DRAFT-500");
}

#[tokio::test]
async fn number_preview_payload_tells_the_form() {
    let app = app().await;
    let admin = app.admin().await;
    let entity = add_entity(&app, "Acme Ltd", None).await;
    let client = add_client(&app, "Client A", None).await;
    let series = add_series(
        &app,
        entity,
        Some(client),
        None,
        "CLIENTA-{SEQ}",
        "{SEQ}",
        false,
        20,
        "active",
    )
    .await;
    // One issued invoice of the series, printed 24.
    let old = add_invoice(
        &app,
        "OLD-7",
        "issued",
        Some(entity),
        client,
        None,
        Some("24"),
        "2026-10-01",
    )
    .await;
    app.write(move |tx| {
        tx.execute(
            "UPDATE invoices SET number_series_id = ?1 WHERE id = ?2",
            params![series, old],
        )?;
        Ok(())
    })
    .await;

    let reply = admin
        .get(&format!(
            "/api/v1/legal-entities/{entity}/number-preview?client_id={client}&issue_date=2026-11-30&period_end=2026-11-30"
        ))
        .await;
    assert_eq!(reply.status, 200, "{}", reply.text());
    // As the old door: the preview's own `series` (its label) stays after the initial True.
    assert_eq!(reply.json["series"], "Client A");
    assert_eq!(reply.json["number"], "CLIENTA-20");
    assert_eq!(reply.json["printed"], "20");
    assert_eq!(reply.json["label"], "Client A");
    assert_eq!(reply.json["is_default"], false);
    assert_eq!(reply.json["entity_url_id"], entity);
    assert_eq!(reply.json["previous"]["number"], "OLD-7");
    assert_eq!(reply.json["previous"]["printed"], "24");

    // Typed number: taken? fits? skips? repeat of the printed number?
    let reply = admin
        .get(&format!(
            "/api/v1/legal-entities/{entity}/number-preview?client_id={client}&issue_date=2026-11-30&number=CLIENTA-24"
        ))
        .await;
    assert_eq!(reply.json["typed"]["taken"], Value::Null);
    assert_eq!(reply.json["typed"]["fits"], true);
    assert_eq!(reply.json["typed"]["printed"], "24");
    assert_eq!(reply.json["typed"]["skips"], "This skips 20 to 23.");
    assert_eq!(reply.json["repeat_printed"], "24");
    assert_eq!(reply.json["repeat"]["number"], "OLD-7");

    let reply = admin
        .get(&format!(
            "/api/v1/legal-entities/{entity}/number-preview?client_id={client}&issue_date=2026-11-30&number=OTHER-1"
        ))
        .await;
    assert_eq!(reply.json["typed"]["fits"], false);
    assert_eq!(reply.json["typed"]["printed"], "OTHER-1");

    // No series: settings number.
    let other = add_entity(&app, "Other Ltd", None).await;
    let reply = admin
        .get(&format!(
            "/api/v1/legal-entities/{other}/number-preview?client_id={client}"
        ))
        .await;
    assert_eq!(reply.json["series"], false);
}

#[tokio::test]
async fn number_error_payloads_and_texts() {
    let not_assigned = IssueNumberError::NumberNotAssigned;
    assert_eq!(not_assigned.code(), "number_not_assigned");
    assert_eq!(
        not_assigned.text(),
        "The invoice has no number yet: issue it with Mark as issued first"
    );
    assert_eq!(not_assigned.payload()["error"], "number_not_assigned");
    let just_taken = IssueNumberError::NumberJustTaken;
    assert_eq!(just_taken.text(), "This number was just taken, try again");
    let duplicate = IssueNumberError::DuplicatePrintedNumber {
        printed: "13".to_owned(),
        number: "CLIENTA-20".to_owned(),
        other_id: 7,
        other_number: "OLD-13".to_owned(),
        other_date: Date::parse("2026-10-01").ok(),
    };
    assert_eq!(
        duplicate.payload()["duplicate_of"]["invoice_number"],
        "OLD-13"
    );
    assert!(
        numbering::issue_error_text(&duplicate)
            .starts_with("No. 13 is already used for this client (invoice OLD-13)")
    );

    let result = NumberingResult {
        number: "CLIENTA-21".to_owned(),
        printed: "21".to_owned(),
        held_by: None,
        draft_said: Some("CLIENTA-20".to_owned()),
        repeated: None,
        old_number: "DRAFT-1".to_owned(),
    };
    assert_eq!(
        numbering::numbering_message(&result),
        "Issued as CLIENTA-21 (No. 21). The draft said CLIENTA-20, but CLIENTA-20 was issued first from another draft."
    );
    assert!(numbering::number_copies("DRAFT-1", "CLIENTA-20").is_some());
    assert!(numbering::number_copies("CLIENTA-20", "CLIENTA-20").is_none());
    assert_eq!(numbering::name_new_draft(9, "DRAFT-abcd"), "DRAFT-9");
    assert_eq!(numbering::name_new_draft(9, "CLIENTA-20"), "CLIENTA-20");
    assert!(!numbering::draft_token().is_empty());
}

#[tokio::test]
async fn a_draft_number_and_printed_as_follow_the_form() {
    let app = app().await;
    let entity = add_entity(&app, "Acme Ltd", None).await;
    let client = add_client(&app, "Client A", None).await;
    add_series(
        &app,
        entity,
        Some(client),
        None,
        "CLIENTA-{SEQ}",
        "{SEQ}",
        false,
        20,
        "active",
    )
    .await;
    let inv = draft(entity, client, None);
    let (kind, inv) = app
        .read(move |r| {
            let mut inv = inv;
            let kind = numbering::number_new_draft(r, &mut inv, "MANUAL-7", "abcd")?;
            Ok((kind, inv))
        })
        .await;
    assert_eq!(kind, NewDraftNumber::Set("MANUAL-7".to_owned()));
    assert_eq!(inv.invoice_number, "MANUAL-7");

    let inv = draft(entity, client, None);
    let (kind, inv) = app
        .read(move |r| {
            let mut inv = inv;
            let kind = numbering::number_new_draft(r, &mut inv, "", "abcd")?;
            Ok((kind, inv))
        })
        .await;
    assert_eq!(kind, NewDraftNumber::Series("DRAFT-500".to_owned()));
    assert_eq!(inv.invoice_number, "DRAFT-500");

    // apply_printed_from_form: changed from shown is kept; emptied is cleared; left as shown does nothing.
    let mut inv = draft(entity, client, None);
    numbering::apply_printed_from_form(&mut inv, Some(" 20/A "), Some("20"));
    assert_eq!(inv.printed_number.as_deref(), Some("20/A"));
    assert!(inv.printed_number_edited);
    numbering::apply_printed_from_form(&mut inv, Some(""), Some("20"));
    assert_eq!(inv.printed_number, None);
    assert!(!inv.printed_number_edited);
    numbering::apply_printed_from_form(&mut inv, Some("20"), Some("20"));
    assert_eq!(inv.printed_number, None);
    numbering::apply_printed_from_form(&mut inv, None, None);
    assert_eq!(inv.printed_number, None);
}

#[tokio::test]
async fn counters_start_move_up_and_set() {
    let app = app().await;
    let entity = add_entity(&app, "Acme Ltd", None).await;
    let client = add_client(&app, "Client A", None).await;
    let series = app
        .write(move |tx| {
            let now = tx.now();
            tx.execute(
                "INSERT INTO billing_entity_number_series (billing_entity_id, client_id, number_format,
                     printed_format, reset_yearly, status, created_at, updated_at)
                 VALUES (?1, ?2, 'COUNTER-{SEQ}', '{NUMBER}', 0, 'active', ?3, ?3)",
                params![entity, client, now],
            )?;
            Ok(tx.last_insert_rowid())
        })
        .await;
    // A counter row starts at 0; insert_counter says who made it; raising never lowers it.
    let made = app
        .write(move |tx| store::insert_counter(tx, series, 0, 5))
        .await;
    assert!(made);
    let again = app
        .write(move |tx| store::insert_counter(tx, series, 0, 9))
        .await;
    assert!(!again);
    assert_eq!(store_last_seq(&app, series, 0).await, 5);
    app.write(move |tx| store::claim_seq(tx, series, 0, Some(8)))
        .await;
    assert_eq!(store_last_seq(&app, series, 0).await, 8);
    app.write(move |tx| store::claim_seq(tx, series, 0, Some(3)))
        .await;
    assert_eq!(store_last_seq(&app, series, 0).await, 8);
    let mut next = std::collections::BTreeMap::new();
    next.insert(0, 12);
    app.write(move |tx| store::save_next_seqs(tx, series, &next))
        .await;
    assert_eq!(store_last_seq(&app, series, 0).await, 11);
}

#[tokio::test]
async fn two_drafts_in_one_transaction_share_the_flush_state() {
    let app = app().await;
    let entity = add_entity(&app, "Acme Ltd", None).await;
    let client = add_client(&app, "Client A", None).await;
    add_series(
        &app,
        entity,
        Some(client),
        None,
        "CLIENTA-{SEQ}",
        "{NUMBER}",
        false,
        20,
        "active",
    )
    .await;
    let numbers = app
        .write(move |tx| {
            let mut state = numbering::FlushState::default();
            let mut first = draft(entity, client, None);
            let mut second = draft(entity, client, None);
            let one = numbering::allocate_for_invoice_with_state(
                tx,
                &mut first,
                LeavingKind::Placeholder,
                &mut state,
            )?;
            let two = numbering::allocate_for_invoice_with_state(
                tx,
                &mut second,
                LeavingKind::Placeholder,
                &mut state,
            )?;
            Ok((
                one.ok().flatten().map(|r| r.number),
                two.ok().flatten().map(|r| r.number),
                state.numbers.len(),
                state.last_seq.get(&(1, 0)).copied(),
            ))
        })
        .await;
    assert_eq!(numbers.0.as_deref(), Some("CLIENTA-20"));
    assert_eq!(numbers.1.as_deref(), Some("CLIENTA-21"));
    assert_eq!(numbers.2, 2);
}

#[tokio::test]
async fn already_notified_reads_the_client_notification() {
    let app = app().await;
    let client = add_client(&app, "Client A", None).await;
    let notified = app
        .read(move |r| numbering::already_notified(r, 7, client))
        .await;
    assert!(!notified);
    app.write(move |tx| {
        let now = tx.now();
        tx.execute(
            "INSERT INTO client_notifications (client_id, type, title, message, link_url, extra_data, created_at)
             VALUES (?1, 'invoice_created', 'New invoice', 'Invoice 7', '/client-portal/invoices/7', '{\"invoice_id\":7}', ?2)",
            params![client, now],
        )?;
        Ok(())
    })
    .await;
    let notified = app
        .read(move |r| numbering::already_notified(r, 7, client))
        .await;
    assert!(notified);
    let other = app
        .read(move |r| numbering::already_notified(r, 8, client))
        .await;
    assert!(!other);
}

#[tokio::test]
async fn form_context_helpers_follow_the_old_rules() {
    let app = app().await;
    let entity = add_entity(&app, "Acme Ltd", Some("ACME-{SEQ}")).await;
    let client = add_client(&app, "Client A", None).await;
    let project = app
        .write(move |tx| {
            let now = tx.now();
            tx.execute(
                "INSERT INTO projects (name, client_id, created_at, updated_at) VALUES ('Lease', ?1, ?2, ?2)",
                params![client, now],
            )?;
            Ok(tx.last_insert_rowid())
        })
        .await;
    // Account for the form context.
    let account = app
        .write(move |tx| {
            store::create_account(
                tx,
                entity,
                &store::AccountInput {
                    currency: Some("usd".into()),
                    iban: Some("DE89 3704 0044 0532 0130 00".into()),
                    bank_name: Some("Example Bank".into()),
                    status: Some("active".into()),
                    details_text: Some("Account (IBAN): {IBAN}".into()),
                },
            )
        })
        .await;
    assert_eq!(account.iban, "DE89370400440532013000");
    assert_eq!(
        account.printed_text(),
        "Account (IBAN): DE89370400440532013000"
    );
    assert_eq!(account.label(), "Example Bank · USD · DE89…3000");
    assert_eq!(account.iban_short(), "DE89…3000");

    // Entity defaults never include notes.
    let e = app.read(move |r| store::get_entity(r, entity)).await;
    let defaults = forms::entity_defaults(&e);
    assert_eq!(defaults.vat_category, "");
    assert_eq!(defaults.tax_rate, "");
    assert_eq!(serde_json::to_value(&defaults).unwrap().get("notes"), None);

    // form_context: entities, number preview, accounts, seller, project clients.
    // The Add page's number_format became the default series, not the entity's legacy format column.
    let ctx = app
        .read(move |r| {
            forms::form_context(
                r,
                &[(project, client)],
                Some(Date::parse("2026-11-11").unwrap()),
                None,
            )
        })
        .await;
    assert!(ctx.billing_enabled);
    assert_eq!(ctx.billing_entities.len(), 1);
    let data = &ctx.billing_entity_data[&entity.to_string()];
    assert_eq!(data.name, "Acme Ltd");
    assert_eq!(data.number, "");
    assert!(data.series);
    // With the legacy format column set, the form previews its next number.
    app.write(move |tx| {
        tx.execute(
            "UPDATE billing_entities SET number_format = 'LEG-{SEQ}' WHERE id = ?1",
            [entity],
        )?;
        Ok(())
    })
    .await;
    let ctx = app
        .read(move |r| {
            forms::form_context(
                r,
                &[(project, client)],
                Some(Date::parse("2026-11-11").unwrap()),
                None,
            )
        })
        .await;
    let data = &ctx.billing_entity_data[&entity.to_string()];
    assert_eq!(data.number, "LEG-1");
    assert_eq!(data.accounts.len(), 1);
    assert_eq!(data.accounts[0].label, "Example Bank · USD · DE89…3000");
    assert_eq!(data.seller.legal_name, "Acme Ltd LTD");
    assert_eq!(ctx.billing_project_clients[&project.to_string()], client);

    // resolve_from_form: entity and account rules.
    let good = app
        .read(move |r| forms::resolve_from_form(r, Some(entity), Some(account.id), "USD"))
        .await;
    assert!(good.entity.is_some() && good.account.is_some() && good.error.is_none());
    let wrong_currency = app
        .read(move |r| forms::resolve_from_form(r, Some(entity), Some(account.id), "EUR"))
        .await;
    assert_eq!(
        wrong_currency.error,
        Some("Payment account currency does not match the invoice currency")
    );
    let missing = app
        .read(|r| forms::resolve_from_form(r, Some(9999), None, "USD"))
        .await;
    assert_eq!(missing.error, Some("Selected legal entity not found"));
    let none = app
        .read(|r| forms::resolve_from_form(r, None, None, "USD"))
        .await;
    assert!(none.entity.is_none() && none.account.is_none() && none.error.is_none());

    // apply_to_invoice copies the seller snapshot and payment text.
    let applied = forms::apply_to_invoice(Some(&e), Some(&account));
    assert_eq!(applied.billing_entity_id, Some(entity));
    assert_eq!(applied.payment_account_id, Some(account.id));
    assert_eq!(
        applied.seller_snapshot.as_ref().unwrap().legal_name,
        "Acme Ltd LTD"
    );
    assert!(
        applied
            .payment_details_text
            .as_deref()
            .unwrap()
            .contains("DE89370400440532013000")
    );

    // SellerSettings maps the old company_* names.
    let settings = forms::SellerSettings::for_invoice(
        applied.seller_snapshot.as_ref(),
        applied.payment_details_text.as_deref(),
        Some(&account.iban),
    )
    .unwrap();
    assert_eq!(settings.company_name(), "Acme Ltd LTD");
    assert_eq!(settings.company_iban(), "DE89370400440532013000");
    assert!(
        settings
            .company_bank_info()
            .contains("Account (IBAN): DE89370400440532013000")
    );
    assert_eq!(settings.field("company_bic").as_deref(), Some(""));
    assert_eq!(settings.field("no_such_field"), None);
    assert!(forms::SellerSettings::for_invoice(None, None, None).is_none());

    // default_entity_ids_by_client / latest_invoice_by_entity / default_entity_for_client.
    let inv = add_invoice(
        &app,
        "A-1",
        "draft",
        Some(entity),
        client,
        None,
        None,
        "2026-11-11",
    )
    .await;
    let _ = inv;
    let entity_ids = app.read(forms::default_entity_ids_by_client).await;
    assert_eq!(entity_ids.get(&client), Some(&entity));
    let default = app
        .read(move |r| forms::default_entity_for_client(r, client))
        .await;
    assert_eq!(default.map(|e| e.id), Some(entity));
    let latest = app.read(forms::latest_invoice_by_entity).await;
    assert_eq!(latest[&entity].number, "A-1");
    let latest_client = app
        .read(move |r| forms::latest_invoice_by_client(r, &[client]))
        .await;
    assert_eq!(latest_client[&client].number, "A-1");
    let today = app.read(forms::default_issue_date).await;
    assert_eq!(today, Date::parse("2026-03-04").unwrap());

    // rules helpers
    assert_eq!(
        rules::billing_period(Date::parse("2027-01-05").unwrap()),
        (2026, 12)
    );
    assert_eq!(
        rules::clean_field(Some("  abc  "), Some(2)).as_deref(),
        Some("ab")
    );
    assert_eq!(rules::status_or_active(Some("weird")), "active");
}
