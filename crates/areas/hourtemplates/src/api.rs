//! The doors of the hour templates. Old doors: `/api/v1/time-entry-templates` (API keys) and
//! `/api/templates` (the old screens' JSON).

use serde::de::Error as _;
use serde::{Deserialize, Deserializer};
use serde_json::{Map, Value, json};
use ts_rs::TS;
use twb_core::axum::http::StatusCode;
use twb_core::{Ctx, Error, Json, ListQuery, Path, Query, Result};

use crate::store::{self, Template, TemplatePage};

/// A whole number or null sent as a number or as text (a form sends text).
fn maybe_int<'de, D: Deserializer<'de>>(d: D) -> std::result::Result<Option<i64>, D::Error> {
    let value = Value::deserialize(d)?;
    match value {
        Value::Null => Ok(None),
        Value::Number(n) => n
            .as_i64()
            .map(Some)
            .ok_or_else(|| D::Error::custom("Enter a whole number.")),
        Value::String(s) => {
            let t = s.trim();
            if t.is_empty() {
                Ok(None)
            } else {
                t.parse::<i64>()
                    .map(Some)
                    .map_err(|_| D::Error::custom("Enter a whole number."))
            }
        }
        _ => Err(D::Error::custom("Enter a whole number.")),
    }
}

fn maybe_bool<'de, D: Deserializer<'de>>(d: D) -> std::result::Result<Option<bool>, D::Error> {
    let value = Value::deserialize(d)?;
    match value {
        Value::Null => Ok(None),
        Value::Bool(b) => Ok(Some(b)),
        Value::Number(n) => Ok(Some(n.as_i64().unwrap_or(0) != 0)),
        Value::String(s) => match s.trim().to_ascii_lowercase().as_str() {
            "true" | "1" | "yes" | "on" => Ok(Some(true)),
            "false" | "0" | "no" | "off" | "" => Ok(Some(false)),
            _ => Err(D::Error::custom("Choose yes or no.")),
        },
        _ => Err(D::Error::custom("Choose yes or no.")),
    }
}

/// The body of the old `POST /api/v1/time-entry-templates`.
#[derive(Debug, Deserialize, TS)]
pub struct TemplateInput {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    #[ts(optional)]
    pub description: Option<String>,
    #[serde(default, deserialize_with = "maybe_int")]
    #[ts(optional, type = "number | null")]
    pub project_id: Option<i64>,
    #[serde(default, deserialize_with = "maybe_int")]
    #[ts(optional, type = "number | null")]
    pub task_id: Option<i64>,
    #[serde(default, deserialize_with = "maybe_int")]
    #[ts(optional, type = "number | null")]
    pub default_duration_minutes: Option<i64>,
    #[serde(default)]
    #[ts(optional)]
    pub default_notes: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub tags: Option<String>,
    #[serde(default, deserialize_with = "maybe_bool")]
    #[ts(optional, type = "boolean | null")]
    pub billable: Option<bool>,
}

/// A field of a change sent as a number, a text, a true/false or `null`.
#[derive(Debug, Clone, Deserialize)]
#[serde(untagged)]
enum Sent {
    Null,
    Int(i64),
    Float(f64),
    Bool(bool),
    Text(String),
}

impl Sent {
    fn int(&self, field: &str) -> Result<Option<i64>> {
        match self {
            Sent::Null => Ok(None),
            Sent::Int(v) => Ok(Some(*v)),
            Sent::Float(v) if v.fract() == 0.0 => Ok(Some(*v as i64)),
            Sent::Bool(v) => Ok(Some(i64::from(*v))),
            Sent::Text(s) => {
                let t = s.trim();
                if t.is_empty() {
                    Ok(None)
                } else {
                    t.parse::<i64>()
                        .map(Some)
                        .map_err(|_| Error::field(field, "Enter a whole number."))
                }
            }
            _ => Err(Error::field(field, "Enter a whole number.")),
        }
    }

    fn text(&self) -> Option<String> {
        match self {
            Sent::Null => None,
            Sent::Int(v) => Some(v.to_string()),
            Sent::Float(v) => Some(v.to_string()),
            Sent::Bool(v) => Some(v.to_string()),
            Sent::Text(s) => Some(s.clone()),
        }
    }

    fn bool(&self, field: &str) -> Result<bool> {
        match self {
            Sent::Null => Ok(false),
            Sent::Bool(v) => Ok(*v),
            Sent::Int(v) => Ok(*v != 0),
            Sent::Float(v) => Ok(*v != 0.0),
            Sent::Text(s) => match s.trim().to_ascii_lowercase().as_str() {
                "true" | "1" | "yes" | "on" => Ok(true),
                "false" | "0" | "no" | "off" | "" => Ok(false),
                _ => Err(Error::field(field, "Choose yes or no.")),
            },
        }
    }
}

/// Reads the fields that are in the body, as the old update loop did.
fn edit_of(map: &Map<String, Value>) -> Result<store::Edit> {
    let sent = |key: &str| -> Result<Option<Sent>> {
        match map.get(key) {
            None => Ok(None),
            Some(value) => serde_json::from_value::<Sent>(value.clone())
                .map(Some)
                .map_err(|_| Error::field(key, "This value cannot be read.")),
        }
    };
    let mut edit = store::Edit::default();
    if let Some(value) = sent("name")? {
        edit.name = Some(value.text().unwrap_or_default());
    }
    if let Some(value) = sent("description")? {
        edit.description = Some(value.text());
    }
    if let Some(value) = sent("project_id")? {
        edit.project_id = Some(value.int("project_id")?);
    }
    if let Some(value) = sent("task_id")? {
        edit.task_id = Some(value.int("task_id")?);
    }
    if let Some(value) = sent("default_duration_minutes")? {
        edit.default_duration_minutes = Some(value.int("default_duration_minutes")?);
    }
    if let Some(value) = sent("default_notes")? {
        edit.default_notes = Some(value.text());
    }
    if let Some(value) = sent("tags")? {
        edit.tags = Some(value.text());
    }
    if let Some(value) = sent("billable")? {
        edit.billable = Some(value.bool("billable")?);
    }
    Ok(edit)
}

pub async fn list(c: Ctx, Query(query): Query<ListQuery>) -> Result<Json<TemplatePage>> {
    let user = c.user()?;
    let page = c.read(move |r| store::page(r, user.id, &query)).await?;
    Ok(Json(page))
}

pub async fn create(c: Ctx, Json(input): Json<TemplateInput>) -> Result<(StatusCode, Json<Value>)> {
    let user = c.user()?;
    let template = c
        .write(move |tx| {
            store::create(
                tx,
                &user,
                store::NewTemplate {
                    name: input.name,
                    description: input.description,
                    project_id: input.project_id,
                    task_id: input.task_id,
                    default_duration_minutes: input.default_duration_minutes,
                    default_notes: input.default_notes,
                    tags: input.tags,
                    billable: input.billable.unwrap_or(true),
                },
            )
        })
        .await?;
    Ok((
        StatusCode::CREATED,
        Json(json!({"message": "Template created successfully", "template": template})),
    ))
}

/// The owner or an admin, as the old API v1 (403 for the template of another person).
fn seen(template: &Template, user: &twb_core::User) -> Result<()> {
    if template.user_id != user.id && !user.is_admin {
        return Err(Error::new(
            StatusCode::FORBIDDEN,
            "forbidden",
            "Access denied",
        ));
    }
    Ok(())
}

pub async fn get(c: Ctx, Path(id): Path<i64>) -> Result<Json<Value>> {
    let user = c.user()?;
    let template = c
        .read(move |r| {
            let template = store::get(r, id)?;
            seen(&template, &user)?;
            Ok(template)
        })
        .await?;
    Ok(Json(json!({"template": template})))
}

pub async fn update(
    c: Ctx,
    Path(id): Path<i64>,
    Json(map): Json<Map<String, Value>>,
) -> Result<Json<Value>> {
    let user = c.user()?;
    let edit = edit_of(&map)?;
    let template = c
        .write(move |tx| store::update(tx, &user, id, edit))
        .await?;
    Ok(Json(
        json!({"message": "Template updated successfully", "template": template}),
    ))
}

pub async fn delete(c: Ctx, Path(id): Path<i64>) -> Result<Json<Value>> {
    let user = c.user()?;
    c.write(move |tx| store::delete(tx, &user, id)).await?;
    Ok(Json(json!({"message": "Template deleted successfully"})))
}

/// Old `GET /api/templates`: the templates of the signed-in person, most recently used first.
pub async fn own_templates(c: Ctx) -> Result<Json<Value>> {
    let user = c.user()?;
    let templates = c.read(move |r| store::list_own(r, user.id)).await?;
    Ok(Json(json!({"templates": templates})))
}

/// Old `GET /api/templates/<id>`: 404 when the template is not this person's.
pub async fn own_template(c: Ctx, Path(id): Path<i64>) -> Result<Json<Template>> {
    let user = c.user()?;
    let template = c
        .read(move |r| {
            let template = store::get(r, id)?;
            if template.user_id != user.id {
                return Err(Error::not_found("Template not found"));
            }
            Ok(template)
        })
        .await?;
    Ok(Json(template))
}

/// Old `POST /api/templates/<id>/use`: count a use and set `last_used_at`.
pub async fn use_template(c: Ctx, Path(id): Path<i64>) -> Result<Json<Value>> {
    let user = c.user()?;
    let template = c
        .write(move |tx| store::record_usage(tx, &user, id))
        .await?;
    Ok(Json(json!({"success": true, "template": template})))
}
