//! Hidden price and cost keys are taken out of request bodies before a handler sees them.

use twb_core::axum::http::Method;
use twb_core::serde_json::{Value, json};
use twb_core::testing::TestApp;
use twb_core::{Area, Ctx, Error, Json, Need, Result, Upload};

async fn json_echo(_: Ctx, Json(body): Json<Value>) -> Result<Json<Value>> {
    Ok(Json(json!({"raw": body.to_string()})))
}

async fn form_echo(_: Ctx, body: String) -> Result<Json<Value>> {
    if body.is_empty() {
        return Err(Error::invalid("no body"));
    }
    Ok(Json(json!({"raw": body})))
}

async fn upload_echo(_: Ctx, upload: Upload) -> Result<Json<Value>> {
    let mut fields: Vec<String> = upload.fields.into_keys().collect();
    fields.sort();
    let mut files: Vec<String> = upload.files.into_iter().map(|f| f.field).collect();
    files.sort();
    Ok(Json(json!({"fields": fields, "files": files})))
}

fn probe() -> Area {
    Area::new("probe")
        .price_keys(&["amount", "hourly_rate"])
        .cost_keys(&["margin"])
        .routes(|r| {
            r.post("/api/v1/probe/plain", Need::signed_in(), json_echo)
                .post(
                    "/api/v1/probe/takes",
                    Need::signed_in().takes(&["amount"]),
                    json_echo,
                )
                .post(
                    "/api/v1/probe/shows",
                    Need::signed_in().shows(&["hourly_rate"]),
                    json_echo,
                )
                .post("/api/v1/probe/form", Need::signed_in(), form_echo)
                .post(
                    "/api/v1/probe/form-takes",
                    Need::signed_in().takes(&["amount"]),
                    form_echo,
                )
                .post("/api/v1/probe/upload", Need::signed_in(), upload_echo)
                .post(
                    "/api/v1/probe/upload-takes",
                    Need::signed_in().takes(&["amount"]),
                    upload_echo,
                )
        })
}

fn multipart(boundary: &str, fields: &[(&str, &str)]) -> Vec<u8> {
    let mut body = String::new();
    for (name, value) in fields {
        body.push_str(&format!(
            "--{boundary}\r\nContent-Disposition: form-data; name=\"{name}\"\r\n\r\n{value}\r\n"
        ));
    }
    body.push_str(&format!("--{boundary}--\r\n"));
    body.into_bytes()
}

fn raw(reply: &twb_core::testing::Reply) -> Value {
    serde_json::from_str(reply.json["raw"].as_str().expect("raw body")).expect("json")
}

#[tokio::test]
async fn a_person_without_see_prices_cannot_send_a_price_or_cost_back_into_a_handler() {
    let app = TestApp::new(vec![probe()]).await;
    let admin = app.admin().await;
    let viewer = app.with_permissions(&["view_projects"]).await;
    let body = json!({
        "name": "x",
        "amount": 10,
        "hourly_rate": 5,
        "margin": 3,
        "nested": {"amount": 7, "keep": "y"},
        "list": [{"margin": 2, "ok": 1}]
    });

    // The admin sees everything: the handler gets the whole body.
    let all = admin.post("/api/v1/probe/plain", body.clone()).await;
    assert_eq!(all.status, 200, "{}", all.json);
    assert_eq!(raw(&all), body);

    // The viewer loses every price and cost key, at every depth.
    let stripped = viewer.post("/api/v1/probe/plain", body.clone()).await;
    assert_eq!(stripped.status, 200, "{}", stripped.json);
    assert_eq!(
        raw(&stripped),
        json!({"name": "x", "nested": {"keep": "y"}, "list": [{"ok": 1}]})
    );

    // A door that takes one key keeps that key and still drops the rest.
    let takes = viewer.post("/api/v1/probe/takes", body.clone()).await;
    assert_eq!(takes.status, 200, "{}", takes.json);
    assert_eq!(
        raw(&takes),
        json!({
            "name": "x",
            "amount": 10,
            "nested": {"amount": 7, "keep": "y"},
            "list": [{"ok": 1}]
        })
    );

    // A door that shows one key keeps that key and drops the rest.
    let shows = viewer.post("/api/v1/probe/shows", body).await;
    assert_eq!(shows.status, 200, "{}", shows.json);
    assert_eq!(
        raw(&shows),
        json!({"name": "x", "hourly_rate": 5, "nested": {"keep": "y"}, "list": [{"ok": 1}]})
    );
}

#[tokio::test]
async fn hidden_keys_are_taken_out_of_forms_and_uploads_too() {
    let app = TestApp::new(vec![probe()]).await;
    let viewer = app.with_permissions(&["view_projects"]).await;

    let form = &b"name=x&amount=10&hourly_rate=5&margin=3&nested%5Bamount%5D=7"[..];
    let plain = viewer
        .send(
            Method::POST,
            "/api/v1/probe/form",
            "application/x-www-form-urlencoded",
            form.to_vec(),
        )
        .await;
    assert_eq!(plain.status, 200, "{}", plain.json);
    let text = plain.json["raw"].as_str().unwrap();
    assert!(!text.contains("amount"), "{text}");
    assert!(!text.contains("hourly_rate"), "{text}");
    assert!(!text.contains("margin"), "{text}");
    assert!(text.contains("name=x"), "{text}");

    let takes = viewer
        .send(
            Method::POST,
            "/api/v1/probe/form-takes",
            "application/x-www-form-urlencoded",
            form.to_vec(),
        )
        .await;
    assert_eq!(takes.status, 200, "{}", takes.json);
    let text = takes.json["raw"].as_str().unwrap();
    assert!(text.contains("name=x"), "{text}");
    assert!(text.contains("amount=10"), "{text}");
    assert!(text.contains("nested%5Bamount%5D=7"), "{text}");
    assert!(!text.contains("hourly_rate"), "{text}");
    assert!(!text.contains("margin"), "{text}");

    let boundary = "twbBoundary";
    let body = multipart(
        boundary,
        &[
            ("name", "x"),
            ("amount", "10"),
            ("hourly_rate", "5"),
            ("margin", "3"),
        ],
    );
    let plain = viewer
        .send(
            Method::POST,
            "/api/v1/probe/upload",
            &format!("multipart/form-data; boundary={boundary}"),
            body.clone(),
        )
        .await;
    assert_eq!(plain.status, 200, "{}", plain.json);
    assert_eq!(plain.json["fields"], json!(["name"]));

    let takes = viewer
        .send(
            Method::POST,
            "/api/v1/probe/upload-takes",
            &format!("multipart/form-data; boundary={boundary}"),
            body,
        )
        .await;
    assert_eq!(takes.status, 200, "{}", takes.json);
    let fields: Vec<&str> = takes.json["fields"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap())
        .collect();
    assert_eq!(fields, vec!["amount", "name"]);
}
