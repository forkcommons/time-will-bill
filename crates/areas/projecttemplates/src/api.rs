//! The doors of the project templates area. Old doors: `/api/v1/project-templates`,
//! `/project-templates` pages.

use std::collections::HashMap;

use serde::{Deserialize, Deserializer};
use serde_json::{Value, json};
use ts_rs::TS;
use twb_core::axum::http::StatusCode;
use twb_core::{Ctx, Dec4, Json, ListQuery, Path, Query, Result};

use crate::store::{self, Filters, FromTemplateInput, NewTemplate, TemplateEdit, TemplateTask};

fn sent<'de, D, T>(d: D) -> std::result::Result<Option<Option<T>>, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de>,
{
    Option::<T>::deserialize(d).map(Some)
}

fn parse_tags(value: &Value) -> Vec<String> {
    match value {
        Value::Array(items) => items
            .iter()
            .filter_map(|v| v.as_str().map(|s| s.trim().to_owned()))
            .filter(|s| !s.is_empty())
            .collect(),
        Value::String(text) => text
            .split(',')
            .map(|s| s.trim().to_owned())
            .filter(|s| !s.is_empty())
            .collect(),
        _ => Vec::new(),
    }
}

fn tags_or_text<'de, D>(d: D) -> std::result::Result<Vec<String>, D::Error>
where
    D: Deserializer<'de>,
{
    let value = Option::<Value>::deserialize(d)?;
    Ok(value.map(|v| parse_tags(&v)).unwrap_or_default())
}

fn opt_tags<'de, D>(d: D) -> std::result::Result<Option<Vec<String>>, D::Error>
where
    D: Deserializer<'de>,
{
    let value = Option::<Value>::deserialize(d)?;
    Ok(match value {
        None | Some(Value::Null) => None,
        Some(v) => Some(parse_tags(&v)),
    })
}

#[derive(Debug, Default, Deserialize, TS)]
pub struct TemplateInput {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub category: Option<String>,
    #[serde(default, deserialize_with = "tags_or_text")]
    pub tags: Vec<String>,
    #[serde(default)]
    pub is_public: Option<bool>,
    #[serde(default)]
    pub billable: Option<bool>,
    #[serde(default)]
    pub billing_type: Option<String>,
    #[serde(default)]
    pub hourly_rate: Option<Dec4>,
    #[serde(default)]
    pub estimated_hours: Option<Dec4>,
    #[serde(default)]
    pub budget_amount: Option<Dec4>,
    #[serde(default)]
    pub budget_threshold_percent: Option<i64>,
    #[serde(default)]
    pub billing_ref: Option<String>,
    #[serde(default)]
    pub code: Option<String>,
    #[serde(default)]
    pub tasks: Vec<TemplateTask>,
    #[serde(default)]
    pub config: Option<store::TemplateConfig>,
}

#[derive(Debug, Default, Deserialize, TS)]
pub struct TemplateChange {
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default, deserialize_with = "sent")]
    #[ts(optional)]
    pub description: Option<Option<String>>,
    #[serde(default, deserialize_with = "sent")]
    #[ts(optional)]
    pub category: Option<Option<String>>,
    #[serde(default, deserialize_with = "opt_tags")]
    #[ts(optional)]
    pub tags: Option<Vec<String>>,
    #[serde(default)]
    pub is_public: Option<bool>,
    #[serde(default)]
    pub billable: Option<bool>,
    #[serde(default)]
    pub billing_type: Option<String>,
    #[serde(default, deserialize_with = "sent")]
    #[ts(optional)]
    pub hourly_rate: Option<Option<Dec4>>,
    #[serde(default, deserialize_with = "sent")]
    #[ts(optional)]
    pub estimated_hours: Option<Option<Dec4>>,
    #[serde(default, deserialize_with = "sent")]
    #[ts(optional)]
    pub budget_amount: Option<Option<Dec4>>,
    #[serde(default)]
    pub budget_threshold_percent: Option<i64>,
    #[serde(default, deserialize_with = "sent")]
    #[ts(optional)]
    pub billing_ref: Option<Option<String>>,
    #[serde(default, deserialize_with = "sent")]
    #[ts(optional)]
    pub code: Option<Option<String>>,
    #[serde(default)]
    pub tasks: Option<Vec<TemplateTask>>,
    #[serde(default)]
    pub config: Option<store::TemplateConfig>,
}

fn flag(value: Option<&String>) -> bool {
    value.is_some_and(|v| {
        let v = v.trim().to_ascii_lowercase();
        matches!(v.as_str(), "true" | "1" | "on" | "yes")
    })
}

pub async fn list(
    c: Ctx,
    Query(params): Query<HashMap<String, String>>,
    Query(mut query): Query<ListQuery>,
) -> Result<Json<Value>> {
    let user = c.user()?;
    let filters = Filters {
        category: params.get("category").cloned(),
        public_only: flag(params.get("public")),
    };
    query.per_page = Some(query.per_page.unwrap_or(50).min(100));
    let page = c
        .read(move |r| {
            let page = store::page(r, &user, &filters, &query)?;
            let categories = store::categories(r)?;
            Ok((page, categories))
        })
        .await?;
    let (page, categories) = page;
    let mut value = page.also_as("project_templates")?;
    value["categories"] = json!(categories);
    Ok(Json(value))
}

pub async fn get(c: Ctx, Path(id): Path<i64>) -> Result<Json<Value>> {
    let user = c.user()?;
    let template = c
        .read(move |r| store::visible_template(r, &user, id))
        .await?;
    Ok(Json(json!({ "project_template": template })))
}

pub async fn create(c: Ctx, Json(input): Json<TemplateInput>) -> Result<(StatusCode, Json<Value>)> {
    let user = c.user()?;
    let new = NewTemplate {
        name: input.name,
        description: input.description,
        category: input.category,
        tags: input.tags,
        is_public: input.is_public.unwrap_or(false),
        billable: input.billable,
        billing_type: input.billing_type,
        hourly_rate: input.hourly_rate,
        estimated_hours: input.estimated_hours,
        budget_amount: input.budget_amount,
        budget_threshold_percent: input.budget_threshold_percent,
        billing_ref: input.billing_ref,
        code: input.code,
        tasks: input.tasks,
        config: input.config,
    };
    let template = c.write(move |tx| store::create(tx, &user, new)).await?;
    Ok((
        StatusCode::CREATED,
        Json(json!({
            "success": true,
            "message": "Template created successfully.",
            "template_id": template.id,
            "template_name": template.name,
            "created_by": template.created_by,
            "template": template,
        })),
    ))
}

pub async fn update(
    c: Ctx,
    Path(id): Path<i64>,
    Json(input): Json<TemplateChange>,
) -> Result<Json<Value>> {
    let user = c.user()?;
    let edit = TemplateEdit {
        name: input.name,
        description: input.description,
        category: input.category,
        tags: input.tags,
        is_public: input.is_public,
        billable: input.billable,
        billing_type: input.billing_type,
        hourly_rate: input.hourly_rate,
        estimated_hours: input.estimated_hours,
        budget_amount: input.budget_amount,
        budget_threshold_percent: input.budget_threshold_percent,
        billing_ref: input.billing_ref,
        code: input.code,
        tasks: input.tasks,
        config: input.config,
    };
    let template = c
        .write(move |tx| store::update(tx, &user, id, edit))
        .await?;
    Ok(Json(json!({
        "success": true,
        "message": "Template updated successfully.",
        "template": template,
    })))
}

pub async fn delete(c: Ctx, Path(id): Path<i64>) -> Result<Json<Value>> {
    let user = c.user()?;
    c.write(move |tx| store::delete(tx, &user, id)).await?;
    Ok(Json(json!({
        "success": true,
        "message": "Template deleted successfully.",
    })))
}

#[derive(Debug, Default, Deserialize, TS)]
pub struct CreateProjectInput {
    #[serde(default)]
    pub client_id: Option<i64>,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub hourly_rate: Option<Dec4>,
    #[serde(default)]
    pub billing_ref: Option<String>,
    #[serde(default)]
    pub code: Option<String>,
}

pub async fn create_project_from_template(
    c: Ctx,
    Path(id): Path<i64>,
    Json(input): Json<CreateProjectInput>,
) -> Result<(StatusCode, Json<Value>)> {
    let user = c.user()?;
    let (project, template) = c
        .write(move |tx| {
            store::create_project_from_template(
                tx,
                &user,
                id,
                FromTemplateInput {
                    client_id: input.client_id,
                    name: input.name,
                    hourly_rate: input.hourly_rate,
                    billing_ref: input.billing_ref,
                    code: input.code,
                },
            )
        })
        .await?;
    Ok((
        StatusCode::CREATED,
        Json(json!({
            "success": true,
            "message": "Project created from template successfully.",
            "project": project,
            "template": template,
        })),
    ))
}
