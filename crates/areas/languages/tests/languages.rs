//! Tests of the languages area through the real doors.

use twb_core::axum::http::Method;
use twb_core::serde_json::json;
use twb_core::testing::TestApp;
use twb_languages::rules;

async fn app() -> TestApp {
    TestApp::new(vec![twb_languages::area()]).await
}

fn location(reply: &twb_core::testing::Reply) -> String {
    reply
        .headers
        .get("location")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_owned()
}

#[tokio::test]
async fn the_language_list_shows_the_old_languages_and_the_default() {
    let app = app().await;
    let member = app.member().await;
    let reply = member.get("/api/v1/languages").await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    assert_eq!(reply.json["default_locale"], "en");
    assert_eq!(reply.json["current_locale"], "en");
    let languages = reply.json["languages"].as_array().expect("languages");
    assert_eq!(languages.len(), 11);
    let find = |code: &str| {
        languages
            .iter()
            .find(|l| l["code"] == code)
            .unwrap_or_else(|| panic!("missing {code}"))
    };
    assert_eq!(find("en")["name"], "English");
    assert_eq!(find("en")["default"], true);
    assert_eq!(find("ar")["name"], "العربية");
    assert_eq!(find("ar")["rtl"], true);
    assert_eq!(find("he")["rtl"], true);
    assert_eq!(find("de")["rtl"], false);

    assert_eq!(app.anonymous().get("/api/v1/languages").await.status, 401);
}

#[tokio::test]
async fn a_person_sets_the_own_language_with_the_api() {
    let app = app().await;
    let member = app.member().await;
    let reply = member
        .post("/api/v1/language", json!({"language": "ar"}))
        .await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    assert_eq!(reply.json["success"], true);
    assert_eq!(reply.json["language"], "ar");
    assert_eq!(reply.json["message"], "Language updated successfully");

    // The language is the person's setting, so the program sends it back in /api/v1/me.
    assert_eq!(
        member.get("/api/v1/me").await.json["settings"]["language"],
        "ar"
    );
    assert_eq!(
        member.get("/api/v1/languages").await.json["current_locale"],
        "ar"
    );

    // A wrong language changes nothing.
    let bad = member
        .post("/api/v1/language", json!({"language": "xx"}))
        .await;
    assert_eq!(bad.status, 400);
    assert_eq!(bad.json["error"], "Invalid language");
    assert_eq!(
        member.get("/api/v1/me").await.json["settings"]["language"],
        "ar"
    );

    // Only a signed-in person may set a language.
    assert_eq!(
        app.anonymous()
            .post("/api/v1/language", json!({"language": "de"}))
            .await
            .status,
        401
    );
}

#[tokio::test]
async fn the_admin_debug_door_shows_the_language_state_and_needs_an_admin() {
    let app = app().await;
    let admin = app.admin().await;
    let member = app.member().await;
    assert_eq!(member.get("/api/v1/debug/i18n").await.status, 403);
    let reply = admin.get("/api/v1/debug/i18n").await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    assert_eq!(reply.json["current_locale"], "en");
    assert_eq!(reply.json["default_locale"], "en");
    assert!(reply.json["session_language"].is_null());
    assert!(reply.json["user_language"].is_null());
    assert_eq!(reply.json["rtl"], false);
    assert_eq!(reply.json["nb_uses_no"], true);
    let files: Vec<&str> = reply.json["translation_files"]
        .as_array()
        .expect("files")
        .iter()
        .filter_map(|v| v.as_str())
        .collect();
    assert_eq!(files, rules::TRANSLATION_FILES.to_vec());
    assert_eq!(
        reply.json["languages"].as_array().expect("languages").len(),
        11
    );

    admin
        .post("/api/v1/language", json!({"language": "he"}))
        .await;
    let reply = admin.get("/api/v1/debug/i18n").await;
    assert_eq!(reply.json["user_language"], "he");
    assert_eq!(reply.json["current_locale"], "he");
    assert_eq!(reply.json["rtl"], true);
}

#[tokio::test]
async fn the_office_default_is_used_when_a_person_has_no_choice() {
    let app = app().await;
    let admin = app.admin().await;
    let member = app.member().await;
    assert_eq!(
        member
            .put(
                "/api/v1/settings/languages",
                json!({"default_locale": "fr"})
            )
            .await
            .status,
        403
    );
    let saved = admin
        .put(
            "/api/v1/settings/languages",
            json!({"default_locale": "fr"}),
        )
        .await;
    assert_eq!(saved.status, 200, "{}", saved.json);
    assert_eq!(saved.json["default_locale"], "fr");
    let read = admin.get("/api/v1/settings/languages").await;
    assert_eq!(read.json["default_locale"], "fr");

    let list = member.get("/api/v1/languages").await;
    assert_eq!(list.json["default_locale"], "fr");
    assert_eq!(list.json["current_locale"], "fr");
    // A person without a choice of their own sees the default of the office in /api/v1/me.
    assert_eq!(
        member.get("/api/v1/me").await.json["settings"]["language"],
        "fr"
    );
    assert_eq!(
        admin.get("/api/v1/me").await.json["settings"]["language"],
        "fr"
    );
    let french = list.json["languages"]
        .as_array()
        .expect("languages")
        .iter()
        .find(|l| l["code"] == "fr")
        .expect("fr");
    assert_eq!(french["default"], true);

    let bad = admin
        .put(
            "/api/v1/settings/languages",
            json!({"default_locale": "xx"}),
        )
        .await;
    assert_eq!(bad.status, 400);
    assert!(bad.json["fields"]["default_locale"].is_string());

    member
        .post("/api/v1/language", json!({"language": "de"}))
        .await;
    assert_eq!(
        member.get("/api/v1/languages").await.json["current_locale"],
        "de"
    );
    assert_eq!(
        member.get("/api/v1/me").await.json["settings"]["language"],
        "de"
    );
    assert_eq!(
        admin.get("/api/v1/me").await.json["settings"]["language"],
        "fr"
    );
}

#[tokio::test]
async fn the_old_language_links_set_the_language_and_go_back() {
    let app = app().await;
    let admin = app.admin().await;
    assert_eq!(
        admin.get("/api/v1/me").await.json["settings"]["language"],
        "en"
    );

    let member = app.member().await.with_header("referer", "/projects?x=1");
    let reply = member.get("/api/v1/set-language/es").await;
    assert_eq!(reply.status, 302);
    assert_eq!(location(&reply), "/projects?x=1");
    assert_eq!(
        member.get("/api/v1/me").await.json["settings"]["language"],
        "es"
    );

    let bad = member.get("/api/v1/set-language/zz").await;
    assert_eq!(bad.status, 302);
    assert_eq!(location(&bad), "/");
    assert_eq!(
        member.get("/api/v1/me").await.json["settings"]["language"],
        "es"
    );

    // A link from another site does not send the browser there.
    let outside = app
        .member()
        .await
        .with_header("referer", "https://evil.example/x");
    let reply = outside.get("/api/v1/set-language/it").await;
    assert_eq!(reply.status, 302);
    assert_eq!(location(&reply), "/");
    assert_eq!(
        outside.get("/api/v1/me").await.json["settings"]["language"],
        "it"
    );

    // A guest is sent back without an error.
    let guest = app.anonymous().with_header("referer", "/sign-in");
    let reply = guest.get("/api/v1/set-language/de").await;
    assert_eq!(reply.status, 302);
    assert_eq!(location(&reply), "/sign-in");
}

#[tokio::test]
async fn the_old_i18n_form_accepts_query_form_and_json() {
    let app = app().await;
    let admin = app.admin().await;
    admin
        .put(
            "/api/v1/settings/languages",
            json!({"default_locale": "fr"}),
        )
        .await;
    let member = app.member().await;

    let reply = member
        .clone()
        .with_header("referer", "/tasks")
        .get("/api/v1/i18n/set-language?lang=it")
        .await;
    assert_eq!(reply.status, 302);
    let loc = location(&reply);
    assert!(loc.starts_with("/tasks?_lang_refresh="), "{loc}");
    assert!(
        reply
            .headers
            .get("cache-control")
            .and_then(|v| v.to_str().ok())
            .is_some_and(|v| v.contains("no-store"))
    );
    assert_eq!(
        member.get("/api/v1/me").await.json["settings"]["language"],
        "it"
    );

    let reply = member
        .clone()
        .with_header("referer", "/tasks?x=1")
        .send(
            Method::POST,
            "/api/v1/i18n/set-language",
            "application/x-www-form-urlencoded",
            b"lang=pt".to_vec(),
        )
        .await;
    assert_eq!(reply.status, 302);
    let loc = location(&reply);
    assert!(loc.starts_with("/tasks?x=1&_lang_refresh="), "{loc}");
    assert_eq!(
        member.get("/api/v1/me").await.json["settings"]["language"],
        "pt"
    );

    let reply = member
        .clone()
        .with_header("referer", "/")
        .post("/api/v1/i18n/set-language", json!({"lang": "nl"}))
        .await;
    assert_eq!(reply.status, 302);
    let loc = location(&reply);
    assert!(loc.starts_with("/?_lang_refresh="), "{loc}");
    assert_eq!(
        member.get("/api/v1/me").await.json["settings"]["language"],
        "nl"
    );

    // An unknown language becomes the default of the office.
    let reply = member
        .clone()
        .with_header("referer", "/")
        .post("/api/v1/i18n/set-language", json!({"lang": "zz"}))
        .await;
    assert_eq!(reply.status, 302);
    assert_eq!(
        member.get("/api/v1/me").await.json["settings"]["language"],
        "fr"
    );

    // A guest gets the redirect and nothing else.
    let guest = app.anonymous().with_header("referer", "/sign-in");
    let reply = guest
        .post("/api/v1/i18n/set-language", json!({"lang": "de"}))
        .await;
    assert_eq!(reply.status, 302);
    assert!(location(&reply).starts_with("/sign-in?_lang_refresh="));
}

#[test]
fn the_language_files_exist_in_the_screens() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../web/src/lang");
    for code in rules::LANGUAGE_CODES {
        if code == "en" {
            // English is the key text itself.
            continue;
        }
        let path = root.join(format!("{code}.json"));
        let text = std::fs::read_to_string(&path)
            .unwrap_or_else(|e| panic!("{} is missing: {e}", path.display()));
        let parsed: serde_json::Value = serde_json::from_str(&text)
            .unwrap_or_else(|e| panic!("{} is not JSON: {e}", path.display()));
        assert!(parsed.is_object(), "{} must hold an object", path.display());
    }
    // Norwegian Bokmål (`nb`) is the `no` file of the new screens.
    assert!(root.join("no.json").is_file());
    assert!(!root.join("nb.json").exists());
}

#[tokio::test]
async fn the_old_language_links_refuse_a_forged_change() {
    let app = app().await;
    let admin = app.admin().await;
    let member = app.member().await;
    assert_eq!(
        member.get("/api/v1/me").await.json["settings"]["language"],
        "en"
    );
    // A GET without the X-TWB header must not change a signed-in person's language.
    let forged = member.clone().without_header("x-twb");
    let reply = forged.get("/api/v1/set-language/de").await;
    assert_eq!(reply.status, 403);
    assert_eq!(
        member.get("/api/v1/me").await.json["settings"]["language"],
        "en"
    );
    let reply = forged.get("/api/v1/i18n/set-language?lang=fr").await;
    assert_eq!(reply.status, 403);
    assert_eq!(
        member.get("/api/v1/me").await.json["settings"]["language"],
        "en"
    );
    // The same through the request with the header works.
    assert_eq!(member.get("/api/v1/set-language/de").await.status, 302);
    assert_eq!(
        member.get("/api/v1/me").await.json["settings"]["language"],
        "de"
    );
    // A guest has no session cookie, so no forged change is possible.
    let guest = app.anonymous().without_header("x-twb");
    assert_eq!(guest.get("/api/v1/set-language/fr").await.status, 302);
    let _ = admin;
}
