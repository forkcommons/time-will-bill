//! The doors of the tax rules: the four of the old API, and two for the screen.

use serde::Serialize;
use ts_rs::TS;
use twb_core::axum::http::StatusCode;
use twb_core::serde_json::{Map, Value, json};
use twb_core::{Ctx, Date, Dec4, Error, Json, ListQuery, Path, Query, Result};

use crate::store::{self, Choice, TaxRule, Values};
use crate::words;

#[derive(Debug, Serialize, TS)]
pub struct Choices {
    pub clients: Vec<Choice>,
    pub projects: Vec<Choice>,
}

fn text(value: &Value, field: &str) -> Result<Option<String>> {
    match value {
        Value::Null => Ok(None),
        Value::String(s) => Ok(Some(s.trim().to_owned()).filter(|s| !s.is_empty())),
        _ => Err(Error::field(field, "Enter a text.")),
    }
}

fn id(value: &Value, field: &str) -> Result<Option<i64>> {
    let bad = || Error::field(field, "Choose an entry from the list.");
    match value {
        Value::Null => Ok(None),
        Value::Number(n) => n.as_i64().map(Some).ok_or_else(bad),
        Value::String(s) if s.trim().is_empty() => Ok(None),
        Value::String(s) => s.trim().parse().map(Some).map_err(|_| bad()),
        _ => Err(bad()),
    }
}

fn date(value: &Value, field: &str) -> Result<Option<Date>> {
    match text(value, field)? {
        None => Ok(None),
        Some(t) => Date::parse(&t)
            .map(Some)
            .map_err(|e| Error::field(field, e.message)),
    }
}

fn flag(value: &Value, field: &str, when_null: bool) -> Result<bool> {
    match value {
        Value::Null => Ok(when_null),
        _ => words::parse_flag(value, field).map_err(|e| Error::field(field, e.message)),
    }
}

fn rate(value: &Value) -> Result<Dec4> {
    words::parse_rate_value(value).map_err(|e| Error::field("rate_percent", e.message))
}

/// Puts the keys that were sent into `v`. A key that was not sent stays; `null` removes.
fn apply(v: &mut Values, sent: &Map<String, Value>) -> Result<()> {
    for (key, value) in sent {
        match key.as_str() {
            "name" => v.name = text(value, key)?.unwrap_or_default(),
            "country" => v.country = text(value, key)?,
            "region" => v.region = text(value, key)?,
            "tax_code" => v.tax_code = text(value, key)?,
            "client_id" => v.client_id = id(value, key)?,
            "project_id" => v.project_id = id(value, key)?,
            "rate_percent" => v.rate_percent = rate(value)?,
            "compound" => v.compound = flag(value, key, false)?,
            "inclusive" => v.inclusive = flag(value, key, false)?,
            "active" => v.active = flag(value, key, true)?,
            "start_date" => v.start_date = date(value, key)?,
            "end_date" => v.end_date = date(value, key)?,
            _ => {}
        }
    }
    Ok(())
}

pub async fn list(c: Ctx, Query(mut query): Query<ListQuery>) -> Result<Json<Value>> {
    let user = c.user()?;
    query.per_page = query.per_page.or(Some(twb_core::list::MAX_PER_PAGE));
    let page = c.read(move |r| store::page(r, &user, &query)).await?;
    Ok(Json(page.also_as("tax_rules")?))
}

pub async fn get(c: Ctx, Path(id): Path<i64>) -> Result<Json<TaxRule>> {
    Ok(Json(c.read(move |r| store::get(r, id)).await?))
}

pub async fn choices(c: Ctx) -> Result<Json<Choices>> {
    let choices = c
        .read(|r| {
            Ok(Choices {
                clients: store::choices(r, "clients")?,
                projects: store::choices(r, "projects")?,
            })
        })
        .await?;
    Ok(Json(choices))
}

pub async fn create(c: Ctx, Json(body): Json<Value>) -> Result<(StatusCode, Json<Value>)> {
    let empty = Map::new();
    let sent = body.as_object().unwrap_or(&empty);
    let missing: Vec<&str> = ["name", "rate_percent"]
        .into_iter()
        .filter(|f| match sent.get(*f) {
            None | Some(Value::Null) => true,
            Some(Value::String(s)) => s.trim().is_empty(),
            _ => false,
        })
        .collect();
    if !missing.is_empty() {
        let message = format!("Missing required fields: {}", missing.join(", "));
        return Err(missing.iter().fold(Error::invalid(message), |e, f| {
            e.and_field(*f, "This field is required.")
        }));
    }
    let mut values = Values {
        name: String::new(),
        country: None,
        region: None,
        client_id: None,
        project_id: None,
        tax_code: None,
        rate_percent: Dec4::ZERO,
        compound: false,
        inclusive: false,
        start_date: None,
        end_date: None,
        active: true,
    };
    apply(&mut values, sent)?;
    let rule = c.write(move |tx| store::create(tx, values)).await?;
    Ok((
        StatusCode::CREATED,
        Json(json!({"message": "Tax rule created successfully", "tax_rule": {"id": rule.id}})),
    ))
}

pub async fn update(c: Ctx, Path(id): Path<i64>, Json(body): Json<Value>) -> Result<Json<Value>> {
    c.write(move |tx| {
        store::update(tx, id, |values| match body.as_object() {
            Some(sent) => apply(values, sent),
            None => Ok(()),
        })
    })
    .await?;
    Ok(Json(json!({"message": "Tax rule updated successfully"})))
}

pub async fn delete(c: Ctx, Path(id): Path<i64>) -> Result<Json<Value>> {
    c.write(move |tx| store::delete(tx, id)).await?;
    Ok(Json(json!({"message": "Tax rule deleted successfully"})))
}
