//! The doors of the frame: notices, editor pictures, keyboard shortcuts and the menu switches.

use std::collections::BTreeMap;

use rusqlite::OptionalExtension;
use serde::Serialize;
use ts_rs::TS;
use twb_core::axum::http::StatusCode;
use twb_core::axum::response::Response;
use twb_core::serde_json::{Map, Value, json};
use twb_core::{Ctx, Error, Json, Path, Reader, Result, Tx, Upload, files, serde_json};

use crate::notify::{self, Notifications};
use crate::shortcuts::{self, ShortcutConfig};

/// GET /api/v1/notifications
pub async fn notifications(c: Ctx) -> Result<Json<Notifications>> {
    let user = c.user()?;
    let reply = c
        .write(move |tx| {
            let now = tx.now();
            notify::build_for_user(tx, &user, now)
        })
        .await?;
    Ok(Json(reply))
}

/// POST /api/v1/notifications/dismiss
pub async fn dismiss_notification(c: Ctx, Json(body): Json<Value>) -> Result<Json<Value>> {
    let user = c.user()?;
    let kind = body
        .get("kind")
        .and_then(Value::as_str)
        .map(|k| k.trim().to_owned())
        .filter(|k| !k.is_empty())
        .ok_or_else(|| Error::invalid("kind is required"))?;
    let given = body
        .get("local_date")
        .and_then(Value::as_str)
        .map(|d| d.trim().to_owned())
        .filter(|d| !d.is_empty());
    let ok = c
        .write(move |tx| {
            let local_date = match given {
                Some(d) => d.chars().take(10).collect::<String>(),
                None => tx.today_for(&user)?.to_string(),
            };
            notify::dismiss(tx, user.id, &kind, &local_date)
        })
        .await?;
    if !ok {
        return Err(Error::invalid("invalid kind or local_date"));
    }
    Ok(Json(json!({ "success": true })))
}

fn image_extension(name: &str) -> Option<String> {
    let (_, ext) = name.rsplit_once('.')?;
    Some(ext.to_ascii_lowercase())
}

fn allowed_image(name: &str) -> bool {
    matches!(
        image_extension(name).as_deref(),
        Some("png" | "jpg" | "jpeg" | "gif" | "webp")
    )
}

fn editor_url(stored_path: &str) -> String {
    let file = stored_path.rsplit('/').next().unwrap_or(stored_path);
    format!("/uploads/editor/{file}")
}

/// POST /api/v1/uploads/images (one file in "image")
pub async fn upload_image(c: Ctx, upload: Upload) -> Result<Json<Value>> {
    let file = upload
        .files
        .into_iter()
        .find(|f| f.field == "image" && !f.name.is_empty())
        .ok_or_else(|| Error::invalid("No image provided"))?;
    if !allowed_image(&file.name) {
        return Err(Error::invalid("Invalid file type"));
    }
    let stored = c
        .app
        .files()
        .save("editor", &file.name, &file.bytes, files::Rules::IMAGES)
        .await?;
    Ok(Json(
        json!({ "success": true, "url": editor_url(&stored.path) }),
    ))
}

/// POST /api/v1/uploads/images/bulk (several files in "images")
pub async fn upload_images_bulk(c: Ctx, upload: Upload) -> Result<Json<Value>> {
    let files_in: Vec<_> = upload
        .files
        .into_iter()
        .filter(|f| f.field == "images")
        .collect();
    if files_in.is_empty() || files_in.iter().all(|f| f.name.is_empty()) {
        return Err(Error::invalid("No images provided"));
    }
    let mut urls: Vec<String> = Vec::new();
    let mut errors: Vec<String> = Vec::new();
    for (idx, file) in files_in.into_iter().enumerate() {
        if file.name.is_empty() {
            continue;
        }
        if !allowed_image(&file.name) {
            errors.push(format!(
                "File {} ({}): Invalid file type",
                idx + 1,
                file.name
            ));
            continue;
        }
        match c
            .app
            .files()
            .save("editor", &file.name, &file.bytes, files::Rules::IMAGES)
            .await
        {
            Ok(stored) => urls.push(editor_url(&stored.path)),
            Err(_) => errors.push(format!("File {} ({}): upload failed", idx + 1, file.name)),
        }
    }
    if urls.is_empty() && !errors.is_empty() {
        return Err(Error::new(
            StatusCode::BAD_REQUEST,
            "validation_error",
            "All uploads failed",
        )
        .with("details", json!(errors)));
    }
    let mut reply = Map::new();
    reply.insert("success".to_owned(), Value::Bool(true));
    reply.insert("urls".to_owned(), json!(urls));
    if !errors.is_empty() {
        reply.insert("warnings".to_owned(), json!(errors));
    }
    Ok(Json(Value::Object(reply)))
}

/// GET /uploads/editor/{name}: a picture that the markdown editor saved.
pub async fn editor_image(c: Ctx, Path(name): Path<String>) -> Result<Response> {
    c.app
        .files()
        .download(&format!("editor/{name}"), &name)
        .await
}

fn stored_overrides(r: &Reader, user_id: i64) -> Result<BTreeMap<String, String>> {
    let text: Option<String> = r
        .query_row(
            "SELECT keyboard_shortcuts_overrides FROM users WHERE id = ?1",
            [user_id],
            |row| row.get(0),
        )
        .optional()?
        .flatten();
    Ok(shortcuts::parse_stored(text.as_deref()))
}

fn save_overrides(tx: &Tx, user_id: i64, overrides: &BTreeMap<String, String>) -> Result<()> {
    let text = serde_json::to_string(overrides)?;
    tx.execute(
        "UPDATE users SET keyboard_shortcuts_overrides = ?1 WHERE id = ?2",
        twb_core::rusqlite::params![text, user_id],
    )?;
    Ok(())
}

/// GET /api/v1/settings/keyboard-shortcuts
pub async fn shortcuts_get(c: Ctx) -> Result<Json<ShortcutConfig>> {
    let user = c.user()?;
    let config = c
        .read(move |r| {
            let own = stored_overrides(r, user.id)?;
            Ok(shortcuts::config(own))
        })
        .await?;
    Ok(Json(config))
}

/// POST /api/v1/settings/keyboard-shortcuts: body `{"overrides": {"id": "key"}}`.
pub async fn shortcuts_save(c: Ctx, Json(body): Json<Value>) -> Result<Json<ShortcutConfig>> {
    let user = c.user()?;
    let field = body.get("overrides");
    if field.is_some_and(|v| !v.is_null() && !v.is_object()) {
        return Err(Error::invalid("overrides must be an object"));
    }
    let mut input: BTreeMap<String, String> = BTreeMap::new();
    if let Some(obj) = field.and_then(Value::as_object) {
        for (id, value) in obj {
            input.insert(id.clone(), value.as_str().unwrap_or("").to_owned());
        }
    }
    let (shortcuts_list, to_save) = shortcuts::validate_overrides(&input)?;
    let saved = to_save.clone();
    c.write(move |tx| save_overrides(tx, user.id, &to_save))
        .await?;
    Ok(Json(ShortcutConfig {
        shortcuts: shortcuts_list,
        overrides: saved,
    }))
}

/// POST /api/v1/settings/keyboard-shortcuts/reset
pub async fn shortcuts_reset(c: Ctx) -> Result<Json<ShortcutConfig>> {
    let user = c.user()?;
    c.write(move |tx| {
        tx.execute(
            "UPDATE users SET keyboard_shortcuts_overrides = NULL WHERE id = ?1",
            [user.id],
        )?;
        Ok(())
    })
    .await?;
    Ok(Json(shortcuts::config(BTreeMap::new())))
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct MenuSwitch {
    pub key: String,
    pub label: String,
    pub value: bool,
}

#[derive(Debug, Serialize, TS)]
pub struct MenuSwitches {
    pub switches: Vec<MenuSwitch>,
}

fn switches(r: &Reader, user_id: i64) -> Result<MenuSwitches> {
    let mut list = Vec::new();
    for s in r
        .registry()
        .settings
        .values()
        .filter(|s| s.person && s.key.starts_with("ui_show_"))
    {
        list.push(MenuSwitch {
            key: s.key.to_owned(),
            label: s.label.to_owned(),
            value: r.person_setting::<bool>(user_id, s.key)?,
        });
    }
    Ok(MenuSwitches { switches: list })
}

/// GET /api/v1/settings/menu: the menu switches that areas declared, with this person's values.
pub async fn menu_switches(c: Ctx) -> Result<Json<MenuSwitches>> {
    let user = c.user()?;
    let reply = c.read(move |r| switches(r, user.id)).await?;
    Ok(Json(reply))
}

/// PUT /api/v1/settings/menu: body `{"ui_show_x": false, ...}` for one or more switches.
pub async fn save_menu_switches(c: Ctx, Json(body): Json<Value>) -> Result<Json<MenuSwitches>> {
    let user = c.user()?;
    let obj = body
        .as_object()
        .ok_or_else(|| Error::invalid("Send the switches as an object."))?;
    let mut wanted: Vec<(String, bool)> = Vec::new();
    for (key, value) in obj {
        let known = c
            .read({
                let key = key.clone();
                move |r| {
                    Ok(r.registry()
                        .settings
                        .get(key.as_str())
                        .is_some_and(|s| s.person && s.key.starts_with("ui_show_")))
                }
            })
            .await?;
        if !known {
            return Err(Error::field(
                "key",
                format!("There is no menu switch {key}."),
            ));
        }
        let on = value
            .as_bool()
            .ok_or_else(|| Error::field(key.clone(), "Choose yes or no."))?;
        wanted.push((key.clone(), on));
    }
    let reply = c
        .write(move |tx| {
            for (key, on) in &wanted {
                tx.set_person_setting(user.id, key, if *on { "true" } else { "false" })?;
            }
            switches(tx, user.id)
        })
        .await?;
    Ok(Json(reply))
}
