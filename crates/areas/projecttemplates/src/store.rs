//! Reading and writing `project_templates`, the table of this area.

use serde::{Deserialize, Serialize};
use serde_json::json;
use ts_rs::TS;
use twb_core::rusqlite::{Connection, OptionalExtension, Row, params};
use twb_core::{
    Change, Dec4, Error, Filter, Instant, ListQuery, ListSpec, Page, Reader, Result, Tx, User, list,
};
use twb_projects::rules::BillingType;
use twb_projects::store::{self as projects, NewProject};

fn default_priority() -> String {
    "medium".to_owned()
}

fn default_status() -> String {
    "todo".to_owned()
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
pub struct TemplateTask {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default = "default_priority")]
    pub priority: String,
    #[serde(default = "default_status")]
    pub status: String,
    #[serde(default)]
    pub estimated_hours: Option<Dec4>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, TS)]
pub struct TemplateConfig {
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub billable: Option<bool>,
    #[serde(default)]
    pub billing_type: Option<String>,
    #[serde(default)]
    pub hourly_rate: Option<Dec4>,
    #[serde(default)]
    pub billing_ref: Option<String>,
    #[serde(default)]
    pub code: Option<String>,
    #[serde(default)]
    pub estimated_hours: Option<Dec4>,
    #[serde(default)]
    pub budget_amount: Option<Dec4>,
    #[serde(default)]
    pub budget_threshold_percent: Option<i64>,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct Template {
    pub id: i64,
    pub name: String,
    pub description: Option<String>,
    pub config: TemplateConfig,
    pub tasks: Vec<TemplateTask>,
    pub category: Option<String>,
    pub tags: Vec<String>,
    pub is_public: bool,
    pub created_by: i64,
    pub usage_count: i64,
    pub last_used_at: Option<Instant>,
    pub created_at: Instant,
    pub updated_at: Instant,
}

const COLUMNS: &str = "id, name, description, config, tasks, category, tags, is_public, created_by, usage_count, last_used_at, created_at, updated_at";

fn parse_config(text: &str) -> TemplateConfig {
    serde_json::from_str(text).unwrap_or_default()
}

fn parse_tasks(text: &Option<String>) -> Vec<TemplateTask> {
    text.as_deref()
        .and_then(|s| serde_json::from_str::<Vec<TemplateTask>>(s).ok())
        .unwrap_or_default()
}

fn parse_tags(text: &Option<String>) -> Vec<String> {
    text.as_deref()
        .and_then(|s| serde_json::from_str::<Vec<String>>(s).ok())
        .unwrap_or_default()
}

fn read_template(row: &Row) -> twb_core::rusqlite::Result<Template> {
    let config: String = row.get(3)?;
    let tasks: Option<String> = row.get(4)?;
    let tags: Option<String> = row.get(6)?;
    Ok(Template {
        id: row.get(0)?,
        name: row.get(1)?,
        description: row.get(2)?,
        config: parse_config(&config),
        tasks: parse_tasks(&tasks),
        category: row.get(5)?,
        tags: parse_tags(&tags),
        is_public: row.get(7)?,
        created_by: row.get(8)?,
        usage_count: row.get(9)?,
        last_used_at: row.get(10)?,
        created_at: row.get(11)?,
        updated_at: row.get(12)?,
    })
}

pub fn find(c: &Connection, id: i64) -> Result<Option<Template>> {
    Ok(c.query_row(
        &format!("SELECT {COLUMNS} FROM project_templates WHERE id = ?1"),
        [id],
        read_template,
    )
    .optional()?)
}

/// A template this person may see: own, public, or any for an admin.
pub fn visible_template(r: &Reader, user: &User, id: i64) -> Result<Template> {
    let Some(template) = find(r, id)? else {
        return Err(Error::not_found("Project template not found"));
    };
    if !user.is_admin && !template.is_public && template.created_by != user.id {
        return Err(Error::not_found("Project template not found"));
    }
    Ok(template)
}

pub fn categories(r: &Reader) -> Result<Vec<String>> {
    let mut q = r.prepare(
        "SELECT DISTINCT category FROM project_templates
         WHERE category IS NOT NULL AND trim(category) <> '' ORDER BY category",
    )?;
    let rows = q.query_map([], |x| x.get(0))?;
    Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
}

pub struct Filters {
    pub category: Option<String>,
    pub public_only: bool,
}

pub fn page(
    r: &Reader,
    user: &User,
    filters: &Filters,
    query: &ListQuery,
) -> Result<Page<Template>> {
    const SPEC: ListSpec = ListSpec {
        select: COLUMNS,
        from: "project_templates",
        sort: &[
            ("name", "name"),
            ("category", "category"),
            ("usage_count", "usage_count"),
            ("created_at", "created_at"),
            ("updated_at", "updated_at"),
        ],
        price_sort: &[],
        cost_sort: &[],
        default_sort: "-usage_count",
        search: &["name", "description"],
    };
    let mut filter = Filter::new();
    if !user.is_admin {
        filter.bind("(created_by = ? OR is_public = 1)", user.id);
    }
    if let Some(category) = filters
        .category
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        filter.bind("category = ?", category.to_owned());
    }
    if filters.public_only {
        filter.and("is_public = 1");
    }
    list(r, user, &SPEC, query, filter, read_template)
}

fn clean_name(name: &str) -> Result<String> {
    let name = name.trim();
    if name.is_empty() {
        return Err(Error::field("name", "Template name is required"));
    }
    if name.chars().count() > 200 {
        return Err(Error::field(
            "name",
            "A template name can be at most 200 characters.",
        ));
    }
    Ok(name.to_owned())
}

fn clean_tags(tags: &[String]) -> Vec<String> {
    tags.iter()
        .map(|t| t.trim().to_owned())
        .filter(|t| !t.is_empty())
        .collect()
}

fn normalize_tasks(tasks: &[TemplateTask]) -> Vec<TemplateTask> {
    let mut out = Vec::new();
    for task in tasks {
        let name = task.name.trim();
        if name.is_empty() {
            continue;
        }
        let priority = match task.priority.trim().to_ascii_lowercase().as_str() {
            "low" => "low",
            "high" => "high",
            _ => "medium",
        };
        let status = match task.status.trim().to_ascii_lowercase().as_str() {
            "in_progress" => "in_progress",
            "done" => "done",
            "cancelled" => "cancelled",
            _ => "todo",
        };
        out.push(TemplateTask {
            name: name.to_owned(),
            description: task
                .description
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_owned),
            priority: priority.to_owned(),
            status: status.to_owned(),
            estimated_hours: task.estimated_hours.filter(|h| !h.is_negative()),
        });
    }
    out
}

fn money(value: Option<Dec4>, field: &str, label: &str) -> Result<Option<Dec4>> {
    match value {
        None => Ok(None),
        Some(v) if v.is_negative() => {
            Err(Error::field(field, format!("{label} cannot be negative.")))
        }
        Some(v) => Ok(Some(v.round_to(2)?)),
    }
}

fn hours(value: Option<Dec4>) -> Result<Option<Dec4>> {
    match value {
        None => Ok(None),
        Some(v) if v.is_negative() => Err(Error::field(
            "estimated_hours",
            "Estimated hours cannot be negative.",
        )),
        Some(v) => Ok(Some(v.round_to(2)?)),
    }
}

#[allow(clippy::too_many_arguments)]
fn config_from(
    description: &Option<String>,
    billable: Option<bool>,
    billing_type: Option<&str>,
    old_type: BillingType,
    hourly_rate: Option<Dec4>,
    billing_ref: Option<String>,
    code: Option<String>,
    estimated_hours: Option<Dec4>,
    budget_amount: Option<Dec4>,
    budget_threshold_percent: Option<i64>,
) -> Result<TemplateConfig> {
    let kind = match billing_type {
        Some(text) => BillingType::parse(text)?,
        None => match billable {
            Some(true) => match old_type {
                BillingType::Fixed => BillingType::Fixed,
                _ => BillingType::Hourly,
            },
            Some(false) => BillingType::Nonbillable,
            None => old_type,
        },
    };
    let threshold = match budget_threshold_percent {
        Some(v) if !(0..=100).contains(&v) => {
            return Err(Error::field(
                "budget_threshold_percent",
                "Enter a budget threshold percent from 0 to 100.",
            ));
        }
        Some(v) => v,
        None => 80,
    };
    let billing_ref = match billing_ref {
        Some(text) if text.chars().count() > 100 => {
            return Err(Error::field(
                "billing_ref",
                "A billing reference can be at most 100 characters.",
            ));
        }
        other => other,
    };
    Ok(TemplateConfig {
        description: description.clone(),
        billable: Some(kind != BillingType::Nonbillable),
        billing_type: Some(kind.as_str().to_owned()),
        hourly_rate: money(hourly_rate, "hourly_rate", "Hourly rate")?,
        billing_ref,
        code,
        estimated_hours: hours(estimated_hours)?,
        budget_amount: money(budget_amount, "budget_amount", "Budget amount")?,
        budget_threshold_percent: Some(threshold),
    })
}

pub struct NewTemplate {
    pub name: String,
    pub description: Option<String>,
    pub category: Option<String>,
    pub tags: Vec<String>,
    pub is_public: bool,
    pub billable: Option<bool>,
    pub billing_type: Option<String>,
    pub hourly_rate: Option<Dec4>,
    pub estimated_hours: Option<Dec4>,
    pub budget_amount: Option<Dec4>,
    pub budget_threshold_percent: Option<i64>,
    pub billing_ref: Option<String>,
    pub code: Option<String>,
    pub tasks: Vec<TemplateTask>,
    pub config: Option<TemplateConfig>,
}

fn merge_config(base: &mut TemplateConfig, other: &TemplateConfig) {
    if other.description.is_some() {
        base.description = other.description.clone();
    }
    if other.billable.is_some() {
        base.billable = other.billable;
    }
    if other.billing_type.is_some() {
        base.billing_type = other.billing_type.clone();
    }
    if other.hourly_rate.is_some() {
        base.hourly_rate = other.hourly_rate;
    }
    if other.billing_ref.is_some() {
        base.billing_ref = other.billing_ref.clone();
    }
    if other.code.is_some() {
        base.code = other.code.clone();
    }
    if other.estimated_hours.is_some() {
        base.estimated_hours = other.estimated_hours;
    }
    if other.budget_amount.is_some() {
        base.budget_amount = other.budget_amount;
    }
    if other.budget_threshold_percent.is_some() {
        base.budget_threshold_percent = other.budget_threshold_percent;
    }
}

pub fn create(tx: &Tx, user: &User, new: NewTemplate) -> Result<Template> {
    if !(user.is_admin || user.can("create_projects")) {
        return Err(Error::forbidden());
    }
    let name = clean_name(&new.name)?;
    let description = new
        .description
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty());
    let category = new
        .category
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty());
    let code = twb_projects::rules::clean_code(new.code)?;
    let config = config_from(
        &description,
        new.billable,
        new.billing_type.as_deref(),
        BillingType::Hourly,
        new.hourly_rate,
        new.billing_ref
            .map(|s| s.trim().to_owned())
            .filter(|s| !s.is_empty()),
        code,
        new.estimated_hours,
        new.budget_amount,
        new.budget_threshold_percent,
    )?;
    let mut config = config;
    if let Some(extra) = new.config {
        merge_config(&mut config, &extra);
        if config.description.is_none() {
            config.description = description.clone();
        }
        if let Some(kind) = config.billing_type.as_deref() {
            let parsed = BillingType::parse(kind)?;
            config.billing_type = Some(parsed.as_str().to_owned());
            config.billable = Some(parsed != BillingType::Nonbillable);
        }
    }
    let tasks = normalize_tasks(&new.tasks);
    let tags = clean_tags(&new.tags);
    let now = tx.now();
    tx.execute(
        "INSERT INTO project_templates (name, description, config, tasks, category, tags, is_public, created_by,
             usage_count, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, 0, ?9, ?9)",
        params![
            name,
            description,
            serde_json::to_string(&config)?,
            serde_json::to_string(&tasks)?,
            category,
            serde_json::to_string(&tags)?,
            new.is_public,
            user.id,
            now,
        ],
    )?;
    let id = tx.last_insert_rowid();
    let template = find(tx, id)?.ok_or_else(|| Error::internal("template not saved"))?;
    tx.log(Change::created("project_template", id, &template.name).after(&template))?;
    tx.event(
        "project_template.created",
        json!({"id": id, "template_id": id, "template_name": template.name}),
    )?;
    Ok(template)
}

pub struct TemplateEdit {
    pub name: Option<String>,
    pub description: Option<Option<String>>,
    pub category: Option<Option<String>>,
    pub tags: Option<Vec<String>>,
    pub is_public: Option<bool>,
    pub billable: Option<bool>,
    pub billing_type: Option<String>,
    pub hourly_rate: Option<Option<Dec4>>,
    pub estimated_hours: Option<Option<Dec4>>,
    pub budget_amount: Option<Option<Dec4>>,
    pub budget_threshold_percent: Option<i64>,
    pub billing_ref: Option<Option<String>>,
    pub code: Option<Option<String>>,
    pub tasks: Option<Vec<TemplateTask>>,
    pub config: Option<TemplateConfig>,
}

fn edit_config(
    old: &TemplateConfig,
    description: &Option<String>,
    edit: &TemplateEdit,
) -> Result<TemplateConfig> {
    let old_type = old
        .billing_type
        .as_deref()
        .and_then(|t| BillingType::parse(t).ok())
        .unwrap_or_else(|| {
            if old.billable.unwrap_or(true) {
                BillingType::Hourly
            } else {
                BillingType::Nonbillable
            }
        });
    let mut base = old.clone();
    if let Some(extra) = &edit.config {
        merge_config(&mut base, extra);
    }
    let hourly = match edit.hourly_rate {
        Some(value) => value,
        None => base.hourly_rate,
    };
    let budget = match edit.budget_amount {
        Some(value) => value,
        None => base.budget_amount,
    };
    let est = match edit.estimated_hours {
        Some(value) => value,
        None => base.estimated_hours,
    };
    let billing_ref = match &edit.billing_ref {
        Some(value) => value.clone(),
        None => base.billing_ref.clone(),
    };
    let code = match &edit.code {
        Some(Some(text)) => twb_projects::rules::clean_code(Some(text.clone()))?,
        Some(None) => None,
        None => base.code.clone(),
    };
    let billing_type = edit.billing_type.clone().or(base.billing_type.clone());
    let billable = edit.billable.or(base.billable);
    let threshold = edit
        .budget_threshold_percent
        .or(base.budget_threshold_percent)
        .or(Some(80));
    let mut config = config_from(
        description,
        billable,
        billing_type.as_deref(),
        old_type,
        hourly,
        billing_ref,
        code,
        est,
        budget,
        threshold,
    )?;
    config.description = description.clone();
    Ok(config)
}

pub fn update(tx: &Tx, user: &User, id: i64, edit: TemplateEdit) -> Result<Template> {
    let Some(old) = find(tx, id)? else {
        return Err(Error::not_found("Template not found"));
    };
    if old.created_by != user.id {
        return Err(Error::forbidden());
    }
    let name = match &edit.name {
        Some(name) => clean_name(name)?,
        None => old.name.clone(),
    };
    let description = match &edit.description {
        Some(value) => value
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned),
        None => old.description.clone(),
    };
    let category = match &edit.category {
        Some(value) => value
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned),
        None => old.category.clone(),
    };
    let config = edit_config(&old.config, &description, &edit)?;
    let tasks = match edit.tasks {
        Some(tasks) => normalize_tasks(&tasks),
        None => old.tasks.clone(),
    };
    let tags = match edit.tags {
        Some(tags) => clean_tags(&tags),
        None => old.tags.clone(),
    };
    let is_public = edit.is_public.unwrap_or(old.is_public);
    tx.execute(
        "UPDATE project_templates SET name = ?1, description = ?2, config = ?3, tasks = ?4, category = ?5,
             tags = ?6, is_public = ?7, updated_at = ?8 WHERE id = ?9",
        params![
            name,
            description,
            serde_json::to_string(&config)?,
            serde_json::to_string(&tasks)?,
            category,
            serde_json::to_string(&tags)?,
            is_public,
            tx.now(),
            id,
        ],
    )?;
    let new = find(tx, id)?.ok_or_else(|| Error::internal("template not saved"))?;
    tx.log(
        Change::updated("project_template", id, &new.name)
            .before(&old)
            .after(&new),
    )?;
    tx.event(
        "project_template.updated",
        json!({"id": id, "template_id": id, "template_name": new.name}),
    )?;
    Ok(new)
}

pub fn delete(tx: &Tx, user: &User, id: i64) -> Result<()> {
    let Some(old) = find(tx, id)? else {
        return Err(Error::not_found("Template not found"));
    };
    if old.created_by != user.id {
        return Err(Error::forbidden());
    }
    tx.execute("DELETE FROM project_templates WHERE id = ?1", [id])?;
    tx.log(Change::deleted("project_template", id, &old.name).before(&old))?;
    tx.event(
        "project_template.deleted",
        json!({"id": id, "template_id": id, "template_name": old.name}),
    )?;
    Ok(())
}

pub struct FromTemplateInput {
    pub client_id: Option<i64>,
    pub name: Option<String>,
    pub hourly_rate: Option<Dec4>,
    pub billing_ref: Option<String>,
    pub code: Option<String>,
}

fn config_dec(value: Option<Dec4>) -> Option<Dec4> {
    value.filter(|v| !v.is_negative())
}

/// Create a project from a template, with its settings and its tasks; count one more use.
pub fn create_project_from_template(
    tx: &Tx,
    user: &User,
    template_id: i64,
    input: FromTemplateInput,
) -> Result<(projects::Project, Template)> {
    if !(user.is_admin || user.can("create_projects")) {
        return Err(Error::forbidden());
    }
    let template = visible_template(tx, user, template_id)?;
    let Some(client_id) = input.client_id else {
        return Err(Error::field("client_id", "Please select a client."));
    };
    let config = &template.config;
    let kind = match config.billing_type.as_deref() {
        Some(text) if !text.trim().is_empty() => BillingType::parse(text)?,
        _ => {
            if config.billable.unwrap_or(true) {
                BillingType::Hourly
            } else {
                BillingType::Nonbillable
            }
        }
    };
    let name = input
        .name
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .unwrap_or_else(|| template.name.clone());
    let hourly_rate = match input.hourly_rate {
        Some(value) => Some(value),
        None => config_dec(config.hourly_rate),
    };
    let billing_ref = match input.billing_ref {
        Some(text) if !text.trim().is_empty() => Some(text.trim().to_owned()),
        _ => config.billing_ref.clone(),
    };
    let code = match input.code {
        Some(text) if !text.trim().is_empty() => Some(text.trim().to_owned()),
        _ => config.code.clone(),
    };
    let new = NewProject {
        name,
        client_id: Some(client_id),
        quote_id: None,
        description: config
            .description
            .clone()
            .or_else(|| template.description.clone()),
        billing_type: Some(kind),
        billable: None,
        is_fixed_fee: None,
        hourly_rate,
        billing_ref,
        code,
        status: None,
        estimated_hours: config_dec(config.estimated_hours),
        budget_amount: config_dec(config.budget_amount),
        budget_threshold_percent: config.budget_threshold_percent,
        color: None,
        custom_fields: None,
    };
    let project = projects::create(tx, user, new)?;

    let now = tx.now();
    for task in &template.tasks {
        if task.name.trim().is_empty() {
            continue;
        }
        twb_tasks::store::save_task(
            tx,
            None,
            twb_tasks::store::TaskSave {
                id: None,
                name: Some(task.name.trim().to_owned()),
                project_id: Some(project.id),
                description: task.description.clone(),
                status: Some("todo".to_owned()),
                priority: Some(
                    twb_tasks::rules::Priority::parse(&task.priority)
                        .unwrap_or(twb_tasks::rules::Priority::Medium),
                ),
                estimated_hours: task.estimated_hours,
                due_date: None,
                assignee_ids: None,
                tags: None,
                milestone_id: None,
                color: None,
                default_billable: None,
                created_by: Some(user.id),
            },
        )?;
    }
    tx.execute(
        "UPDATE project_templates SET usage_count = usage_count + 1, last_used_at = ?1, updated_at = ?1 WHERE id = ?2",
        params![now, template_id],
    )?;
    let template = find(tx, template_id)?.ok_or_else(|| Error::not_found("Template not found"))?;
    tx.log(
        Change::updated("project_template", template_id, &template.name).describe(format!(
            "Used template \"{}\" for project \"{}\"",
            template.name, project.name
        )),
    )?;
    Ok((project, template))
}
