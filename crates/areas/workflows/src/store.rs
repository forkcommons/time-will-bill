//! Reading and writing `workflow_rules`, `workflow_templates` and `workflow_executions`, as the
//! old `app/models/workflow.py`, `app/routes/workflows.py` and `app/services/workflow_template_service.py`.

use serde::Serialize;
use serde_json::Value;
use ts_rs::TS;
use twb_core::rusqlite::{OptionalExtension, Row, params};
use twb_core::{Change, Error, Instant, Reader, Result, Tx, User};

/// One rule of the old `WorkflowRule.to_dict()`.
#[derive(Debug, Clone, Serialize, TS)]
pub struct Rule {
    pub id: i64,
    pub name: String,
    pub description: Option<String>,
    pub trigger_type: String,
    pub trigger_conditions: Value,
    pub actions: Value,
    pub enabled: bool,
    pub priority: i64,
    pub user_id: i64,
    pub created_by: i64,
    pub created_at: Instant,
    pub updated_at: Instant,
    pub last_executed_at: Option<Instant>,
    pub execution_count: i64,
}

/// One template of the old `WorkflowTemplate.to_dict()`.
#[derive(Debug, Clone, Serialize, TS)]
pub struct Template {
    pub id: i64,
    pub name: String,
    pub description: Option<String>,
    pub category: Option<String>,
    pub tags: Value,
    pub trigger_type: String,
    pub trigger_conditions: Value,
    pub actions: Value,
    pub is_public: bool,
    pub created_by: i64,
    pub usage_count: i64,
    pub last_used_at: Option<Instant>,
    pub created_at: Instant,
    pub updated_at: Instant,
}

/// One run of the old `WorkflowExecution.to_dict()`.
#[derive(Debug, Clone, Serialize, TS)]
pub struct Execution {
    pub id: i64,
    pub rule_id: i64,
    pub executed_at: Instant,
    pub success: bool,
    pub error_message: Option<String>,
    pub result: Value,
    pub trigger_event: Value,
    pub execution_time_ms: Option<i64>,
}

// ==================== Rules ====================

pub(crate) const RULE_COLUMNS: &str =
    "id, name, description, trigger_type, trigger_conditions, actions, enabled,
    priority, user_id, created_by, created_at, updated_at, last_executed_at, execution_count";

fn json_or(text: Option<String>, empty: Value) -> Value {
    match text {
        Some(text) => serde_json::from_str(&text).unwrap_or(empty),
        None => empty,
    }
}

pub(crate) fn rule_from_row(x: &Row) -> twb_core::rusqlite::Result<Rule> {
    Ok(Rule {
        id: x.get(0)?,
        name: x.get(1)?,
        description: x.get(2)?,
        trigger_type: x.get(3)?,
        trigger_conditions: json_or(x.get(4)?, Value::Null),
        actions: json_or(x.get(5)?, Value::Array(Vec::new())),
        enabled: x.get(6)?,
        priority: x.get(7)?,
        user_id: x.get(8)?,
        created_by: x.get(9)?,
        created_at: x.get(10)?,
        updated_at: x.get(11)?,
        last_executed_at: x.get(12)?,
        execution_count: x.get(13)?,
    })
}

/// The old `WorkflowRule.query.filter(user_id == current).order_by(priority.desc(), created_at.desc())`.
pub fn list_for_user(r: &Reader, user_id: i64) -> Result<Vec<Rule>> {
    let mut q = r.prepare(&format!(
        "SELECT {RULE_COLUMNS} FROM workflow_rules WHERE user_id = ?1 ORDER BY priority DESC, created_at DESC, id DESC"
    ))?;
    let rows = q.query_map([user_id], rule_from_row)?;
    Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
}

pub fn find(r: &Reader, id: i64) -> Result<Option<Rule>> {
    Ok(r.query_row(
        &format!("SELECT {RULE_COLUMNS} FROM workflow_rules WHERE id = ?1"),
        [id],
        rule_from_row,
    )
    .optional()?)
}

pub fn get(r: &Reader, id: i64) -> Result<Rule> {
    find(r, id)?.ok_or_else(|| Error::not_found("Workflow not found"))
}

/// A rule that this person may see: the owner or an administrator. Another rule is not found.
pub fn visible(r: &Reader, user: &User, id: i64) -> Result<Rule> {
    let rule = get(r, id)?;
    if rule.user_id != user.id && !user.is_admin {
        return Err(Error::not_found("Workflow not found"));
    }
    Ok(rule)
}

pub struct NewRule {
    pub name: String,
    pub description: Option<String>,
    pub trigger_type: String,
    pub trigger_conditions: Value,
    pub actions: Value,
    pub enabled: bool,
    pub priority: i64,
}

/// The old `_apply_workflow_fields` on a new rule.
pub fn create_rule(tx: &Tx, user: &User, new: NewRule) -> Result<Rule> {
    let name = new.name.trim();
    if name.is_empty() {
        return Err(Error::field("name", "Workflow name is required"));
    }
    if new.trigger_type.trim().is_empty() {
        return Err(Error::field("trigger_type", "Choose a trigger"));
    }
    let now = tx.now();
    let conditions = if new.trigger_conditions.is_null() {
        None
    } else {
        Some(new.trigger_conditions.to_string())
    };
    let actions = if new.actions.is_null() {
        "[]".to_owned()
    } else {
        new.actions.to_string()
    };
    tx.execute(
        "INSERT INTO workflow_rules (name, description, trigger_type, trigger_conditions, actions, enabled,
             priority, user_id, created_by, created_at, updated_at, execution_count)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?8, ?9, ?9, 0)",
        params![
            name,
            new.description,
            new.trigger_type.trim(),
            conditions,
            actions,
            new.enabled,
            new.priority,
            user.id,
            now,
        ],
    )?;
    let rule = get(tx, tx.last_insert_rowid())?;
    tx.log(Change::created("workflow_rule", rule.id, &rule.name).after(&rule))?;
    Ok(rule)
}

/// Every field `None` stays as it is.
#[derive(Default)]
pub struct RuleEdit {
    pub name: Option<String>,
    pub description: Option<Option<String>>,
    pub trigger_type: Option<String>,
    pub trigger_conditions: Option<Value>,
    pub actions: Option<Value>,
    pub enabled: Option<bool>,
    pub priority: Option<i64>,
}

pub fn update_rule(tx: &Tx, user: &User, id: i64, edit: RuleEdit) -> Result<Rule> {
    let old = visible(tx, user, id)?;
    let name = match edit.name {
        Some(name) => {
            let trimmed = name.trim();
            if trimmed.is_empty() {
                return Err(Error::field("name", "Workflow name is required"));
            }
            trimmed.to_owned()
        }
        None => old.name.clone(),
    };
    let trigger_type = match edit.trigger_type {
        Some(t) if t.trim().is_empty() => {
            return Err(Error::field("trigger_type", "Choose a trigger"));
        }
        Some(t) => t.trim().to_owned(),
        None => old.trigger_type.clone(),
    };
    let description = match edit.description {
        Some(value) => value,
        None => old.description.clone(),
    };
    let conditions = match edit.trigger_conditions {
        Some(Value::Null) => None,
        Some(value) => Some(value.to_string()),
        None => match &old.trigger_conditions {
            Value::Null => None,
            other => Some(other.to_string()),
        },
    };
    let actions = match edit.actions {
        Some(value) => value.to_string(),
        None => old.actions.to_string(),
    };
    let enabled = edit.enabled.unwrap_or(old.enabled);
    let priority = edit.priority.unwrap_or(old.priority);
    tx.execute(
        "UPDATE workflow_rules SET name = ?1, description = ?2, trigger_type = ?3, trigger_conditions = ?4,
             actions = ?5, enabled = ?6, priority = ?7, updated_at = ?8 WHERE id = ?9",
        params![
            name,
            description,
            trigger_type,
            conditions,
            actions,
            enabled,
            priority,
            tx.now(),
            id
        ],
    )?;
    let rule = get(tx, id)?;
    tx.log(
        Change::updated("workflow_rule", id, &rule.name)
            .before(&old)
            .after(&rule),
    )?;
    Ok(rule)
}

pub fn toggle_rule(tx: &Tx, user: &User, id: i64) -> Result<Rule> {
    let old = visible(tx, user, id)?;
    tx.execute(
        "UPDATE workflow_rules SET enabled = ?1, updated_at = ?2 WHERE id = ?3",
        params![!old.enabled, tx.now(), id],
    )?;
    let rule = get(tx, id)?;
    tx.log(
        Change::updated("workflow_rule", id, &rule.name)
            .before(&old)
            .after(&rule),
    )?;
    Ok(rule)
}

pub fn delete_rule(tx: &Tx, user: &User, id: i64) -> Result<()> {
    let old = visible(tx, user, id)?;
    tx.execute("DELETE FROM workflow_executions WHERE rule_id = ?1", [id])?;
    tx.execute("DELETE FROM workflow_rules WHERE id = ?1", [id])?;
    tx.log(Change::deleted("workflow_rule", id, &old.name).before(&old))
}

// ==================== Executions ====================

const EXECUTION_COLUMNS: &str =
    "id, rule_id, executed_at, success, error_message, result, trigger_event, execution_time_ms";

fn execution_from_row(x: &Row) -> twb_core::rusqlite::Result<Execution> {
    Ok(Execution {
        id: x.get(0)?,
        rule_id: x.get(1)?,
        executed_at: x.get(2)?,
        success: x.get(3)?,
        error_message: x.get(4)?,
        result: json_or(x.get(5)?, Value::Null),
        trigger_event: json_or(x.get(6)?, Value::Null),
        execution_time_ms: x.get(7)?,
    })
}

/// Writes one run and, when `counts` is true, moves the last run and the count of the rule.
pub struct RunRecord<'a> {
    pub success: bool,
    pub error_message: Option<&'a str>,
    pub result: Option<&'a Value>,
    pub trigger_event: &'a Value,
    pub execution_time_ms: Option<i64>,
    /// Move the last run and the count of the rule (not on the error path, as before).
    pub counts: bool,
}

pub fn record_execution(tx: &Tx, rule_id: i64, run: RunRecord<'_>) -> Result<Execution> {
    let now = tx.now();
    let result_text = run.result.map(Value::to_string);
    tx.execute(
        "INSERT INTO workflow_executions (rule_id, executed_at, success, error_message, result, trigger_event, execution_time_ms)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        params![
            rule_id,
            now,
            run.success,
            run.error_message,
            result_text,
            run.trigger_event.to_string(),
            run.execution_time_ms,
        ],
    )?;
    let id = tx.last_insert_rowid();
    if run.counts {
        tx.execute(
            "UPDATE workflow_rules SET last_executed_at = ?1, execution_count = execution_count + 1 WHERE id = ?2",
            params![now, rule_id],
        )?;
    }
    Ok(tx.query_row(
        &format!("SELECT {EXECUTION_COLUMNS} FROM workflow_executions WHERE id = ?1"),
        [id],
        execution_from_row,
    )?)
}

/// The old `GET /api/v1/workflows/executions`: the runs of this person's rules, or of all rules
/// for an administrator. `limit` is 1 to 200, default 50.
pub fn list_executions(
    r: &Reader,
    user: &User,
    rule_id: Option<i64>,
    limit: i64,
) -> Result<Vec<Execution>> {
    let mut cond = String::from("1=1");
    let mut values: Vec<i64> = Vec::new();
    if !user.is_admin {
        cond.push_str(" AND w.user_id = ?");
        values.push(user.id);
    }
    if let Some(id) = rule_id {
        cond.push_str(" AND e.rule_id = ?");
        values.push(id);
    }
    values.push(limit);
    let sql = format!(
        "SELECT e.id, e.rule_id, e.executed_at, e.success, e.error_message, e.result, e.trigger_event, e.execution_time_ms
         FROM workflow_executions e JOIN workflow_rules w ON w.id = e.rule_id
         WHERE {cond} ORDER BY e.executed_at DESC, e.id DESC LIMIT ?{}",
        values.len()
    );
    let mut q = r.prepare(&sql)?;
    let rows = q.query_map(
        twb_core::rusqlite::params_from_iter(values),
        execution_from_row,
    )?;
    Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
}

/// The newest run of each rule of those ids, for the list screen.
pub fn last_executions(r: &Reader, rule_ids: &[i64]) -> Result<Vec<Execution>> {
    if rule_ids.is_empty() {
        return Ok(Vec::new());
    }
    let placeholders = rule_ids.iter().map(|_| "?").collect::<Vec<_>>().join(",");
    let sql = format!(
        "SELECT {EXECUTION_COLUMNS} FROM workflow_executions
         WHERE id IN (SELECT max(id) FROM workflow_executions WHERE rule_id IN ({placeholders}) GROUP BY rule_id)"
    );
    let mut q = r.prepare(&sql)?;
    let rows = q.query_map(
        twb_core::rusqlite::params_from_iter(rule_ids.iter()),
        execution_from_row,
    )?;
    Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
}

// ==================== Templates ====================

const TEMPLATE_COLUMNS: &str =
    "id, name, description, category, tags, trigger_type, trigger_conditions, actions,
    is_public, created_by, usage_count, last_used_at, created_at, updated_at";

fn template_from_row(x: &Row) -> twb_core::rusqlite::Result<Template> {
    Ok(Template {
        id: x.get(0)?,
        name: x.get(1)?,
        description: x.get(2)?,
        category: x.get(3)?,
        tags: json_or(x.get(4)?, Value::Array(Vec::new())),
        trigger_type: x.get(5)?,
        trigger_conditions: json_or(x.get(6)?, Value::Array(Vec::new())),
        actions: json_or(x.get(7)?, Value::Array(Vec::new())),
        is_public: x.get(8)?,
        created_by: x.get(9)?,
        usage_count: x.get(10)?,
        last_used_at: x.get(11)?,
        created_at: x.get(12)?,
        updated_at: x.get(13)?,
    })
}

/// The old `WorkflowTemplateService.list_available`: an administrator sees all templates, other
/// people see the public ones and their own, by category and name.
pub fn list_templates(r: &Reader, user: &User) -> Result<Vec<Template>> {
    let rows = if user.is_admin {
        let mut q = r.prepare(&format!(
            "SELECT {TEMPLATE_COLUMNS} FROM workflow_templates ORDER BY category, name"
        ))?;
        let rows = q.query_map([], template_from_row)?;
        rows.collect::<twb_core::rusqlite::Result<Vec<_>>>()?
    } else {
        let mut q = r.prepare(&format!(
            "SELECT {TEMPLATE_COLUMNS} FROM workflow_templates
             WHERE is_public = 1 OR created_by = ?1 ORDER BY category, name"
        ))?;
        let rows = q.query_map([user.id], template_from_row)?;
        rows.collect::<twb_core::rusqlite::Result<Vec<_>>>()?
    };
    Ok(rows)
}

pub fn find_template(r: &Reader, id: i64) -> Result<Option<Template>> {
    Ok(r.query_row(
        &format!("SELECT {TEMPLATE_COLUMNS} FROM workflow_templates WHERE id = ?1"),
        [id],
        template_from_row,
    )
    .optional()?)
}

pub fn get_template(r: &Reader, id: i64) -> Result<Template> {
    find_template(r, id)?.ok_or_else(|| Error::not_found("Workflow template not found"))
}

pub struct NewTemplate {
    pub name: String,
    pub description: Option<String>,
    pub category: Option<String>,
    pub tags: Value,
    pub trigger_type: String,
    pub trigger_conditions: Value,
    pub actions: Value,
    pub is_public: bool,
}

pub fn create_template(tx: &Tx, user: &User, new: NewTemplate) -> Result<Template> {
    let name = new.name.trim();
    if name.is_empty() {
        return Err(Error::field("name", "Template name is required"));
    }
    if new.trigger_type.trim().is_empty() {
        return Err(Error::field("trigger_type", "Choose a trigger"));
    }
    let now = tx.now();
    tx.execute(
        "INSERT INTO workflow_templates (name, description, category, tags, trigger_type, trigger_conditions,
             actions, is_public, created_by, usage_count, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, 0, ?10, ?10)",
        params![
            name,
            new.description,
            new.category,
            new.tags.to_string(),
            new.trigger_type.trim(),
            new.trigger_conditions.to_string(),
            new.actions.to_string(),
            new.is_public,
            user.id,
            now,
        ],
    )?;
    let template = get_template(tx, tx.last_insert_rowid())?;
    tx.log(Change::created("workflow_template", template.id, &template.name).after(&template))?;
    Ok(template)
}

#[derive(Default)]
pub struct TemplateEdit {
    pub name: Option<String>,
    pub description: Option<Option<String>>,
    pub category: Option<Option<String>>,
    pub tags: Option<Value>,
    pub trigger_type: Option<String>,
    pub trigger_conditions: Option<Value>,
    pub actions: Option<Value>,
    pub is_public: Option<bool>,
}

pub fn update_template(tx: &Tx, id: i64, edit: TemplateEdit) -> Result<Template> {
    let old = get_template(tx, id)?;
    let name = match edit.name {
        Some(name) => {
            let trimmed = name.trim();
            if trimmed.is_empty() {
                return Err(Error::field("name", "Template name is required"));
            }
            trimmed.to_owned()
        }
        None => old.name.clone(),
    };
    let trigger_type = match edit.trigger_type {
        Some(t) if t.trim().is_empty() => {
            return Err(Error::field("trigger_type", "Choose a trigger"));
        }
        Some(t) => t.trim().to_owned(),
        None => old.trigger_type.clone(),
    };
    tx.execute(
        "UPDATE workflow_templates SET name = ?1, description = ?2, category = ?3, tags = ?4,
             trigger_type = ?5, trigger_conditions = ?6, actions = ?7, is_public = ?8, updated_at = ?9
         WHERE id = ?10",
        params![
            name,
            edit.description.unwrap_or_else(|| old.description.clone()),
            edit.category.unwrap_or_else(|| old.category.clone()),
            edit.tags.unwrap_or_else(|| old.tags.clone()).to_string(),
            trigger_type,
            edit.trigger_conditions
                .unwrap_or_else(|| old.trigger_conditions.clone())
                .to_string(),
            edit.actions.unwrap_or_else(|| old.actions.clone()).to_string(),
            edit.is_public.unwrap_or(old.is_public),
            tx.now(),
            id,
        ],
    )?;
    let template = get_template(tx, id)?;
    tx.log(
        Change::updated("workflow_template", id, &template.name)
            .before(&old)
            .after(&template),
    )?;
    Ok(template)
}

pub fn delete_template(tx: &Tx, id: i64) -> Result<()> {
    let old = get_template(tx, id)?;
    tx.execute("DELETE FROM workflow_templates WHERE id = ?1", [id])?;
    tx.log(Change::deleted("workflow_template", id, &old.name).before(&old))
}

/// The old `clone_to_rule`: makes an own, enabled rule of a public or own template, and counts the
/// use of the template.
pub fn clone_to_rule(tx: &Tx, user: &User, template_id: i64, name: Option<String>) -> Result<Rule> {
    let template = get_template(tx, template_id)?;
    if !template.is_public && template.created_by != user.id {
        return Err(Error::forbidden());
    }
    let rule_name = name
        .map(|n| n.trim().to_owned())
        .filter(|n| !n.is_empty())
        .unwrap_or_else(|| template.name.clone());
    let price_keys = tx.registry().price_keys();
    let cost_keys = tx.registry().cost_keys();
    let mut conditions = if template.trigger_conditions.is_null() {
        Value::Array(Vec::new())
    } else {
        template.trigger_conditions.clone()
    };
    let mut actions = if template.actions.is_null() {
        Value::Array(Vec::new())
    } else {
        template.actions.clone()
    };
    crate::rules::strip_hidden_money(
        &mut conditions,
        user.see_prices(),
        user.see_costs(),
        &price_keys,
        &cost_keys,
    );
    crate::rules::strip_hidden_money(
        &mut actions,
        user.see_prices(),
        user.see_costs(),
        &price_keys,
        &cost_keys,
    );
    let rule = create_rule(
        tx,
        user,
        NewRule {
            name: rule_name,
            description: template.description.clone(),
            trigger_type: template.trigger_type.clone(),
            trigger_conditions: conditions,
            actions,
            enabled: true,
            priority: 0,
        },
    )?;
    let now = tx.now();
    tx.execute(
        "UPDATE workflow_templates SET usage_count = usage_count + 1, last_used_at = ?1, updated_at = ?1 WHERE id = ?2",
        params![now, template_id],
    )?;
    Ok(rule)
}
