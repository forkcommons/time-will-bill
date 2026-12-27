//! The AI helper: provider settings, the chat completion call, context messages, summaries and
//! confirmed actions. The old program: `app/services/llm_service.py`.

use std::time::Duration;

use regex::Regex;
use serde::Serialize;
use serde_json::{Value, json};
use ts_rs::TS;
use twb_core::axum::http::StatusCode;
use twb_core::http::Request;
use twb_core::{App, Ctx, Dec4, Error, Instant, Reader, Result, User};

use crate::context::{self, Context, ContextEntry, ContextPreview};

struct Preset {
    name: &'static str,
    base_url: &'static str,
    default_model: &'static str,
    requires_key: bool,
    chat_path: &'static str,
}

const PRESETS: &[Preset] = &[
    Preset {
        name: "ollama",
        base_url: "http://127.0.0.1:11434",
        default_model: "llama3.1",
        requires_key: false,
        chat_path: "/v1/chat/completions",
    },
    Preset {
        name: "openai",
        base_url: "https://api.openai.com",
        default_model: "gpt-4o-mini",
        requires_key: true,
        chat_path: "/v1/chat/completions",
    },
    Preset {
        name: "anthropic",
        base_url: "https://api.anthropic.com",
        default_model: "claude-sonnet-4-5",
        requires_key: true,
        chat_path: "/v1/chat/completions",
    },
    Preset {
        name: "gemini",
        base_url: "https://generativelanguage.googleapis.com/v1beta/openai",
        default_model: "gemini-2.0-flash",
        requires_key: true,
        chat_path: "/chat/completions",
    },
    Preset {
        name: "orcarouter",
        base_url: "https://api.orcarouter.ai",
        default_model: "auto",
        requires_key: true,
        chat_path: "/v1/chat/completions",
    },
    Preset {
        name: "atlascloud",
        base_url: "https://api.atlascloud.ai",
        default_model: "deepseek-ai/deepseek-v4.1-flash",
        requires_key: true,
        chat_path: "/v1/chat/completions",
    },
    Preset {
        name: "litellm",
        base_url: "",
        default_model: "",
        requires_key: false,
        chat_path: "/v1/chat/completions",
    },
    Preset {
        name: "openai_compatible",
        base_url: "",
        default_model: "",
        requires_key: true,
        chat_path: "/v1/chat/completions",
    },
];

fn preset(provider: &str) -> &'static Preset {
    PRESETS
        .iter()
        .find(|p| p.name == provider)
        .unwrap_or(&PRESETS[7])
}

/// The AI helper settings of the office, with the addresses and default models filled in.
#[derive(Debug, Clone)]
pub struct AiConfig {
    pub enabled: bool,
    pub provider: String,
    pub base_url: String,
    pub model: String,
    api_key: String,
    pub timeout_seconds: u64,
    pub context_limit: i64,
    pub system_prompt: String,
    pub routing_strategy: String,
    pub requires_key: bool,
    chat_path: &'static str,
}

/// The safe view of the provider settings (`public_dict`). The key is never in it.
#[derive(Debug, Clone, Serialize, TS)]
pub struct ProviderPublic {
    pub enabled: bool,
    pub provider: String,
    pub base_url: String,
    pub model: String,
    pub api_key_set: bool,
    pub timeout_seconds: i64,
    pub context_limit: i64,
    pub routing_strategy: Option<String>,
}

/// One proposed action of the AI helper.
#[derive(Debug, Clone, Serialize, TS)]
pub struct Action {
    #[serde(rename = "type")]
    #[ts(rename = "type")]
    pub kind: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub label: Option<String>,
    #[serde(default)]
    #[ts(type = "Record<string, unknown>")]
    pub payload: Value,
}

/// `chat`: the reply, its actions and the context preview.
#[derive(Debug, Clone, Serialize, TS)]
pub struct ChatReply {
    pub reply: String,
    pub actions: Vec<Action>,
    pub context_preview: ContextPreview,
    pub provider: ProviderPublic,
}

/// `test_connection`: a short answer from the provider.
#[derive(Debug, Clone, Serialize, TS)]
pub struct TestReply {
    pub ok: bool,
    pub reply: String,
    pub provider: ProviderPublic,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct DateRangeReply {
    pub start: Instant,
    pub end: Instant,
}

/// `summarize_time_entries`: the summary and the numbers behind it.
#[derive(Debug, Clone, Serialize, TS)]
pub struct SummarizeReply {
    pub summary: String,
    pub user_id: i64,
    pub entry_count: i64,
    pub total_hours: Dec4,
    pub date_range: DateRangeReply,
    pub provider: ProviderPublic,
}

/// The answer of `confirm_action`.
#[derive(Debug, Clone, Serialize, TS)]
pub struct ConfirmResult {
    pub ok: bool,
    #[serde(rename = "type")]
    #[ts(rename = "type")]
    pub kind: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub timer: Option<ContextEntry>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub entry: Option<ContextEntry>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub summary: Option<String>,
}

/// An AI helper error with the stable code and the old extra keys.
pub fn ai_error(status: StatusCode, code: &'static str, message: impl Into<String>) -> Error {
    let text = message.into();
    Error::new(status, code, text.clone())
        .with("error_code", code)
        .with("message", text)
        .with("ok", false)
        .with("success", false)
}

/// Reads the office AI settings; the key is unsealed here and never leaves this server.
pub fn config(r: &Reader) -> Result<AiConfig> {
    let enabled: bool = r.setting("ai_enabled")?;
    let provider: String = r.setting("ai_provider")?;
    let mut provider = provider.trim().to_ascii_lowercase();
    if provider.is_empty() {
        provider = "ollama".to_owned();
    }
    if provider == "custom" {
        provider = "openai_compatible".to_owned();
    }
    if !PRESETS.iter().any(|p| p.name == provider) {
        provider = "ollama".to_owned();
    }
    let p = preset(&provider);
    let stored_base: String = r.setting("ai_base_url")?;
    let stored_base = stored_base.trim();
    let base_url = if stored_base.is_empty() {
        p.base_url.to_owned()
    } else {
        stored_base.trim_end_matches('/').to_owned()
    };
    let stored_model: String = r.setting("ai_model")?;
    let stored_model = stored_model.trim();
    let model = if stored_model.is_empty() {
        p.default_model.to_owned()
    } else {
        stored_model.to_owned()
    };
    let api_key = r.secret_setting("ai_api_key")?.trim().to_owned();
    let timeout: i64 = r.setting("ai_timeout_seconds")?;
    let context_limit: i64 = r.setting("ai_context_limit")?;
    let system_prompt: String = r.setting("ai_system_prompt")?;
    let routing: String = r.setting("ai_routing_strategy")?;
    let routing = routing.trim().to_ascii_lowercase();
    let routing_strategy = if matches!(routing.as_str(), "cost" | "quality" | "balanced") {
        routing
    } else {
        String::new()
    };
    Ok(AiConfig {
        enabled,
        provider,
        base_url,
        model,
        api_key,
        timeout_seconds: timeout.max(1) as u64,
        context_limit: context_limit.max(5),
        system_prompt: system_prompt.trim().to_owned(),
        routing_strategy,
        requires_key: p.requires_key,
        chat_path: p.chat_path,
    })
}

pub fn is_enabled(r: &Reader) -> Result<bool> {
    r.setting::<bool>("ai_enabled")
}

impl AiConfig {
    pub fn public_dict(&self) -> ProviderPublic {
        ProviderPublic {
            enabled: self.enabled,
            provider: self.provider.clone(),
            base_url: self.base_url.clone(),
            model: self.model.clone(),
            api_key_set: !self.api_key.is_empty(),
            timeout_seconds: self.timeout_seconds as i64,
            context_limit: self.context_limit,
            routing_strategy: Some(self.routing_strategy.clone()).filter(|s| !s.is_empty()),
        }
    }

    /// `ensure_enabled`: the error when the helper cannot be called.
    pub fn ensure_enabled(&self) -> Result<()> {
        if !self.enabled {
            return Err(ai_error(
                StatusCode::SERVICE_UNAVAILABLE,
                "ai_disabled",
                "AI helper is disabled.",
            ));
        }
        if self.model.is_empty() || self.base_url.is_empty() {
            return Err(ai_error(
                StatusCode::BAD_REQUEST,
                "ai_not_configured",
                "AI helper is not fully configured.",
            ));
        }
        if self.requires_key && self.api_key.is_empty() {
            return Err(ai_error(
                StatusCode::BAD_REQUEST,
                "ai_missing_api_key",
                "Hosted AI provider requires an API key.",
            ));
        }
        Ok(())
    }

    pub fn chat_url(&self) -> Result<String> {
        let base = self.base_url.trim_end_matches('/');
        if base.is_empty() {
            return Err(ai_error(
                StatusCode::BAD_REQUEST,
                "ai_not_configured",
                "AI helper is not fully configured.",
            ));
        }
        let path = if self.chat_path.starts_with("/v1/") && base.ends_with("/v1") {
            &self.chat_path[3..]
        } else {
            self.chat_path
        };
        Ok(format!("{base}{path}"))
    }
}

/// The AI hook that the other areas call through the registry: one provider call for all.
/// The `ai` area is the only one that reads the `ai_*` settings and talks to the provider.
pub fn hook() -> twb_core::registry::AiHook {
    use std::sync::Arc;
    use twb_core::registry::{AiHook, AiPrompt};
    AiHook {
        is_enabled,
        check_ready: |r| config(r)?.ensure_enabled(),
        public_dict: |r| Ok(serde_json::to_value(config(r)?.public_dict())?),
        system_prompt: |r| Ok(config(r)?.system_prompt),
        context_limit: |r| Ok(config(r)?.context_limit),
        complete: Arc::new(|app, prompt: AiPrompt| {
            Box::pin(async move {
                let cfg = app.read(config).await?;
                cfg.ensure_enabled()?;
                chat_completion(&app, &cfg, &prompt.messages, prompt.max_tokens).await
            })
        }),
    }
}

/// Calls `/chat/completions` on the configured provider and returns the reply text.
pub async fn chat_completion(
    app: &App,
    cfg: &AiConfig,
    messages: &Value,
    max_tokens: u32,
) -> Result<String> {
    let url = cfg.chat_url()?;
    let payload = json!({
        "model": cfg.model,
        "messages": messages,
        "temperature": 0.2,
        "max_tokens": max_tokens,
    });
    let mut request = Request::post(&url)
        .header("accept", "application/json")
        .json(&payload)?;
    if cfg.requires_key && !cfg.api_key.is_empty() {
        request = request.header("authorization", format!("Bearer {}", cfg.api_key));
    }
    if cfg.provider == "orcarouter" && !cfg.routing_strategy.is_empty() {
        request = request.header("x-routing-strategy", cfg.routing_strategy.clone());
    }
    if cfg.provider == "anthropic" && !cfg.api_key.is_empty() {
        request = request.header("anthropic-version", "2023-06-01");
    }
    let timeout = Duration::from_secs(cfg.timeout_seconds);
    request.timeout = Some(timeout);
    let started = std::time::Instant::now();
    let reply = match app.send(request).await {
        Ok(reply) => reply,
        Err(e) if e.code == "private_address" => return Err(e),
        Err(_) => {
            if started.elapsed() + Duration::from_millis(150) >= timeout {
                return Err(ai_error(
                    StatusCode::GATEWAY_TIMEOUT,
                    "ai_timeout",
                    "AI provider timed out.",
                ));
            }
            return Err(ai_error(
                StatusCode::BAD_GATEWAY,
                "ai_unreachable",
                "AI provider is not reachable.",
            ));
        }
    };
    if reply.status >= 400 {
        let status = StatusCode::from_u16(reply.status).unwrap_or(StatusCode::BAD_GATEWAY);
        return Err(ai_error(
            status,
            "ai_provider_error",
            "AI provider rejected the request.",
        ));
    }
    if !reply.ok() {
        return Err(ai_error(
            StatusCode::BAD_GATEWAY,
            "ai_invalid_response",
            "AI provider returned an invalid response.",
        ));
    }
    let data: Value = reply.json().map_err(|_| {
        ai_error(
            StatusCode::BAD_GATEWAY,
            "ai_invalid_response",
            "AI provider returned an invalid response.",
        )
    })?;
    Ok(data["choices"][0]["message"]["content"]
        .as_str()
        .unwrap_or("")
        .to_owned())
}

/// `test_connection`: ask the model for one short line.
pub async fn test_connection(c: &Ctx, cfg: &AiConfig) -> Result<TestReply> {
    cfg.ensure_enabled()?;
    let messages = json!([
        {"role": "system", "content": "Reply with a short confirmation only."},
        {"role": "user", "content": "Say Time Will Bill AI helper is connected."},
    ]);
    let reply = chat_completion(&c.app, cfg, &messages, 40).await?;
    Ok(TestReply {
        ok: true,
        reply: reply.trim().to_owned(),
        provider: cfg.public_dict(),
    })
}

fn history_messages(history: &Value) -> Vec<Value> {
    let Some(items) = history.as_array() else {
        return Vec::new();
    };
    let start = items.len().saturating_sub(8);
    let mut out = Vec::new();
    for item in &items[start..] {
        let role = item.get("role").and_then(Value::as_str);
        let content = item.get("content").and_then(Value::as_str);
        let (Some(role), Some(content)) = (role, content) else {
            continue;
        };
        if !matches!(role, "user" | "assistant") || content.trim().is_empty() {
            continue;
        }
        let content: String = content.chars().take(4000).collect();
        out.push(json!({"role": role, "content": content}));
    }
    out
}

fn build_messages(
    cfg: &AiConfig,
    prompt: &str,
    context: &Context,
    history: &Value,
) -> Result<Value> {
    let instructions = format!(
        "{}\n\nUse only the Time Will Bill context provided. If suggesting a write action, include a short explanation and a JSON block like {{\"actions\":[{{\"type\":\"create_time_entry\",\"label\":\"...\",\"payload\":{{...}}}}]}}. Supported action types are create_time_entry, start_timer, and summary. Never claim an action was executed.",
        cfg.system_prompt
    );
    let context_text = serde_json::to_string(context)?;
    let mut messages = vec![
        json!({"role": "system", "content": instructions}),
        json!({"role": "system", "content": format!("Time Will Bill context:\n{context_text}")}),
    ];
    messages.extend(history_messages(history));
    messages.push(json!({"role": "user", "content": prompt}));
    Ok(Value::Array(messages))
}

/// `_extract_actions`: JSON blocks in the reply that hold an `actions` list.
pub fn extract_actions(content: &str) -> Vec<Action> {
    let fenced = Regex::new(r"(?s)```(?:json)?\s*(\{.*?\})\s*```").expect("fixed pattern");
    let bare = Regex::new(r#"(?s)(\{\s*"actions"\s*:\s*\[.*?\]\s*\})"#).expect("fixed pattern");
    let candidates: Vec<String> = if fenced.is_match(content) {
        fenced
            .captures_iter(content)
            .filter_map(|c| c.get(1).map(|m| m.as_str().to_owned()))
            .collect()
    } else {
        bare.captures_iter(content)
            .filter_map(|c| c.get(1).map(|m| m.as_str().to_owned()))
            .collect()
    };
    let mut actions = Vec::new();
    for candidate in candidates {
        let Ok(parsed) = serde_json::from_str::<Value>(&candidate) else {
            continue;
        };
        let Some(list) = parsed.get("actions").and_then(Value::as_array) else {
            continue;
        };
        for item in list {
            let Some(object) = item.as_object() else {
                continue;
            };
            let Some(kind) = object.get("type").and_then(Value::as_str) else {
                continue;
            };
            if kind.is_empty() {
                continue;
            }
            actions.push(Action {
                kind: kind.to_owned(),
                label: object
                    .get("label")
                    .and_then(Value::as_str)
                    .map(str::to_owned),
                payload: object.get("payload").cloned().unwrap_or_else(|| json!({})),
            });
        }
        // The old helper stops at the first block that holds an actions list.
        break;
    }
    actions
}

/// `_ai_parse_suggestion_array`: best-effort JSON array from a model reply with prose.
pub fn parse_suggestion_array(content: &str) -> Vec<Value> {
    if content.trim().is_empty() {
        return Vec::new();
    }
    let fenced = Regex::new(r"(?s)```(?:json)?\s*(\[.*?\])\s*```").expect("fixed pattern");
    let candidate = if let Some(c) = fenced.captures(content) {
        c.get(1).map(|m| m.as_str().to_owned())
    } else {
        Regex::new(r"(?s)\[.*\]")
            .expect("fixed pattern")
            .find(content)
            .map(|m| m.as_str().to_owned())
    };
    let Some(candidate) = candidate else {
        return Vec::new();
    };
    match serde_json::from_str::<Value>(&candidate) {
        Ok(Value::Array(items)) => items.into_iter().filter(|i| i.is_object()).collect(),
        _ => Vec::new(),
    }
}

/// `_int_or_none`: a whole number from JSON, else none.
pub fn int_or_none(value: Option<&Value>) -> Option<i64> {
    match value? {
        Value::Number(n) => n.as_i64(),
        Value::String(s) => {
            let text = s.trim();
            if text.is_empty() {
                None
            } else {
                text.parse::<i64>().ok()
            }
        }
        _ => None,
    }
}

/// `_parse_datetime`: RFC 3339, or a wall clock time read as UTC.
pub fn parse_datetime(value: Option<&Value>) -> Option<Instant> {
    let text = value?.as_str()?.trim();
    if text.is_empty() {
        return None;
    }
    if let Ok(parsed) = chrono::DateTime::parse_from_rfc3339(text) {
        return Some(Instant::from_unix(parsed.timestamp()));
    }
    for format in [
        "%Y-%m-%dT%H:%M:%S",
        "%Y-%m-%dT%H:%M:%S%.f",
        "%Y-%m-%d %H:%M:%S",
        "%Y-%m-%d %H:%M:%S%.f",
    ] {
        if let Ok(parsed) = chrono::NaiveDateTime::parse_from_str(text, format) {
            return Some(Instant::from_unix(parsed.and_utc().timestamp()));
        }
    }
    if let Ok(date) = chrono::NaiveDate::parse_from_str(text, "%Y-%m-%d") {
        return Some(Instant::from_unix(
            date.and_hms_opt(0, 0, 0)?.and_utc().timestamp(),
        ));
    }
    None
}

fn parse_date_range(date_range: &Value) -> Result<(Instant, Instant)> {
    let Some(object) = date_range.as_object() else {
        return Err(ai_error(
            StatusCode::BAD_REQUEST,
            "validation_error",
            "date_range with start and end is required.",
        ));
    };
    let start = parse_datetime(object.get("start"));
    let end = parse_datetime(object.get("end"));
    let (Some(start), Some(end)) = (start, end) else {
        return Err(ai_error(
            StatusCode::BAD_REQUEST,
            "validation_error",
            "date_range.start and date_range.end must be ISO datetimes.",
        ));
    };
    if end < start {
        return Err(ai_error(
            StatusCode::BAD_REQUEST,
            "validation_error",
            "date_range.end must be on or after date_range.start.",
        ));
    }
    if end.seconds_since(start) > 366 * 86400 {
        return Err(ai_error(
            StatusCode::BAD_REQUEST,
            "validation_error",
            "date_range cannot exceed 366 days.",
        ));
    }
    Ok((start, end))
}

/// `chat`: context, messages, provider call, proposed actions.
pub async fn chat(c: &Ctx, user: &User, prompt: &str, history: &Value) -> Result<ChatReply> {
    let cfg = c.read(config).await?;
    cfg.ensure_enabled()?;
    let prompt = prompt.trim();
    if prompt.is_empty() {
        return Err(ai_error(
            StatusCode::BAD_REQUEST,
            "validation_error",
            "Prompt is required.",
        ));
    }
    let who = user.clone();
    let context_limit = cfg.context_limit;
    let context = c
        .read(move |r| context::build(r, &who, None, context_limit))
        .await?;
    let messages = build_messages(&cfg, prompt, &context, history)?;
    let content = chat_completion(&c.app, &cfg, &messages, 700).await?;
    let content = content.trim().to_owned();
    let actions = extract_actions(&content);
    Ok(ChatReply {
        reply: content,
        actions,
        context_preview: context::preview(&context),
        provider: cfg.public_dict(),
    })
}

/// A finished time entry line of the summary prompt.
struct SummaryRow {
    work_date: twb_core::Date,
    seconds: i64,
    project: Option<String>,
    task: Option<String>,
    notes: Option<String>,
}

/// `summarize_time_entries`: ask the model for a status summary of the finished entries.
pub async fn summarize(
    c: &Ctx,
    user: &User,
    date_range: &Value,
    target_user_id: Option<&Value>,
) -> Result<SummarizeReply> {
    let cfg = c.read(config).await?;
    cfg.ensure_enabled()?;
    let (start, end) = parse_date_range(date_range)?;
    let target = int_or_none(target_user_id);
    let subject = match target {
        Some(id) if id != user.id => {
            if !user.is_admin {
                return Err(ai_error(
                    StatusCode::FORBIDDEN,
                    "forbidden",
                    "You cannot summarize another user's entries.",
                ));
            }
            let loaded = c.read(move |r| User::load(r, id)).await?;
            loaded.ok_or_else(|| ai_error(StatusCode::NOT_FOUND, "not_found", "User not found."))?
        }
        _ => user.clone(),
    };
    let subject_id = subject.id;
    let subject_name = subject.username.clone();
    let rows: Vec<SummaryRow> = c
        .read(move |r| {
            let mut q = r.prepare(
                "SELECT t.work_date, coalesce(t.duration_seconds, 0), p.name, k.name, t.notes
                 FROM time_entries t LEFT JOIN projects p ON p.id = t.project_id
                 LEFT JOIN tasks k ON k.id = t.task_id
                 WHERE t.user_id = ?1 AND t.end_time IS NOT NULL AND t.start_time >= ?2 AND t.start_time <= ?3
                 ORDER BY t.start_time ASC LIMIT 500",
            )?;
            let mapped = q.query_map(twb_core::rusqlite::params![subject_id, start, end], |row| {
                Ok(SummaryRow {
                    work_date: row.get(0)?,
                    seconds: row.get(1)?,
                    project: row.get(2)?,
                    task: row.get(3)?,
                    notes: row.get(4)?,
                })
            })?;
            Ok(mapped.collect::<twb_core::rusqlite::Result<Vec<_>>>()?)
        })
        .await?;
    let total_seconds: i64 = rows.iter().map(|r| r.seconds).sum();
    let total_hours = Dec4::hours_from_seconds(total_seconds)
        .map(|h| h.round_to(2).unwrap_or(Dec4::ZERO))
        .unwrap_or(Dec4::ZERO);
    let mut lines = Vec::new();
    for row in &rows {
        let project_name = row.project.clone().unwrap_or_else(|| "—".to_owned());
        let label = match row.task.as_deref() {
            Some(task) if !task.is_empty() => format!("{project_name} / {task}"),
            _ => project_name,
        };
        let hours = Dec4::hours_from_seconds(row.seconds)
            .map(|h| h.round_to(2).unwrap_or(Dec4::ZERO))
            .unwrap_or(Dec4::ZERO);
        let note = row.notes.as_deref().unwrap_or("").trim();
        let note_part = if note.is_empty() {
            String::new()
        } else {
            format!(" — {}", note.chars().take(120).collect::<String>())
        };
        lines.push(format!(
            "- {}: {}, {}h{note_part}",
            row.work_date, label, hours
        ));
    }
    let entries_text = if lines.is_empty() {
        "(no completed entries in range)".to_owned()
    } else {
        lines.join("\n")
    };
    let start_day = start.chrono().date_naive();
    let end_day = end.chrono().date_naive();
    let prompt = format!(
        "Summarize this user's tracked work from {start_day} to {end_day} for a weekly status report. Group by project, note totals, and call out anything billable or notable. Use concise bullet points.\n\nUser: {subject_name}\nEntry count: {}\nTotal hours: {total_hours}\n\nEntries:\n{entries_text}",
        rows.len()
    );
    let messages = json!([
        {
            "role": "system",
            "content": "You summarize timesheets for managers. Be factual; do not invent projects or hours."
        },
        {"role": "user", "content": prompt},
    ]);
    let summary = chat_completion(&c.app, &cfg, &messages, 900).await?;
    Ok(SummarizeReply {
        summary: summary.trim().to_owned(),
        user_id: subject_id,
        entry_count: rows.len() as i64,
        total_hours,
        date_range: DateRangeReply { start, end },
        provider: cfg.public_dict(),
    })
}

fn python_truthy(value: &Value) -> bool {
    match value {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64().is_some_and(|v| v != 0.0),
        Value::String(s) => !s.is_empty(),
        Value::Array(a) => !a.is_empty(),
        Value::Object(o) => !o.is_empty(),
    }
}

fn action_failure(error: Error) -> Error {
    if error.code == "internal" {
        return error;
    }
    ai_error(StatusCode::BAD_REQUEST, error.code, error.message)
}

/// `confirm_action`: execute a proposed action only after the person confirmed it.
pub async fn confirm_action(c: &Ctx, user: &User, action: &Value) -> Result<ConfirmResult> {
    let kind = action.get("type").and_then(Value::as_str).unwrap_or("");
    let empty = json!({});
    let payload = action
        .get("payload")
        .filter(|p| p.is_object())
        .unwrap_or(&empty);

    match kind {
        "start_timer" => {
            let project_id = int_or_none(payload.get("project_id"));
            let task_id = int_or_none(payload.get("task_id"));
            let Some(project_id) = project_id else {
                return Err(ai_error(
                    StatusCode::BAD_REQUEST,
                    "validation_error",
                    "Project is required to start a timer.",
                ));
            };
            let notes = payload
                .get("notes")
                .and_then(Value::as_str)
                .map(str::to_owned);
            let actor = user.clone();
            let entry = c
                .write(move |tx| {
                    if !twb_time::store::may_track(tx, &actor, project_id)? {
                        return Err(ai_error(
                            StatusCode::FORBIDDEN,
                            "forbidden",
                            "You cannot access that project.",
                        ));
                    }
                    let entry = twb_time::store::start_timer(
                        tx,
                        &actor,
                        Some(project_id),
                        None,
                        task_id,
                        notes,
                        None,
                        None,
                    )
                    .map_err(action_failure)?;
                    Ok(entry)
                })
                .await?;
            Ok(ConfirmResult {
                ok: true,
                kind: "start_timer".to_owned(),
                timer: Some(context::entry_view(&entry)),
                entry: None,
                summary: None,
            })
        }
        "create_time_entry" => {
            let project_id = int_or_none(payload.get("project_id"));
            let task_id = int_or_none(payload.get("task_id"));
            if let Some(project_id) = project_id {
                let actor = user.clone();
                let allowed = c
                    .read(move |r| twb_time::store::may_track(r, &actor, project_id))
                    .await?;
                if !allowed {
                    return Err(ai_error(
                        StatusCode::FORBIDDEN,
                        "forbidden",
                        "You cannot access that project.",
                    ));
                }
            }
            let now = c.read(|r| Ok(r.now())).await?;
            let duration_minutes = int_or_none(payload.get("duration_minutes"))
                .filter(|m| *m != 0)
                .unwrap_or(60)
                .max(1);
            let end_time = parse_datetime(payload.get("end_time")).unwrap_or(now);
            let start_time = parse_datetime(payload.get("start_time"))
                .unwrap_or_else(|| end_time.add_seconds(-duration_minutes * 60));
            if end_time < start_time {
                return Err(ai_error(
                    StatusCode::BAD_REQUEST,
                    "validation_error",
                    "End time must be after start time.",
                ));
            }
            let notes = payload
                .get("notes")
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
                .or_else(|| {
                    payload
                        .get("description")
                        .and_then(Value::as_str)
                        .filter(|s| !s.is_empty())
                })
                .unwrap_or("");
            let tags = payload.get("tags").and_then(Value::as_str).unwrap_or("");
            let billable = payload.get("billable").map(python_truthy).unwrap_or(true);
            let notes = notes.to_owned();
            let tags = tags.to_owned();
            let actor = user.clone();
            let entry = c
                .write(move |tx| {
                    let mut new = twb_time::store::NewEntry::new(start_time);
                    new.project_id = project_id;
                    new.task_id = task_id;
                    new.end_time = Some(end_time);
                    new.notes = Some(notes);
                    new.tags = Some(tags);
                    new.billable = Some(billable);
                    new.source = "manual".to_owned();
                    twb_time::store::save_entry(tx, &actor, new).map_err(action_failure)
                })
                .await?;
            Ok(ConfirmResult {
                ok: true,
                kind: "create_time_entry".to_owned(),
                timer: None,
                entry: Some(context::entry_view(&entry)),
                summary: None,
            })
        }
        "summary" => Ok(ConfirmResult {
            ok: true,
            kind: "summary".to_owned(),
            timer: None,
            entry: None,
            summary: Some(
                payload
                    .get("text")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_owned(),
            ),
        }),
        _ => Err(ai_error(
            StatusCode::BAD_REQUEST,
            "unsupported_action",
            "Unsupported AI action.",
        )),
    }
}

/// `event_category_for_event_name` (old telemetry helper).
pub fn event_category_for_event_name(event_name: &str) -> String {
    if event_name.starts_with('$') {
        "analytics".to_owned()
    } else if let Some((prefix, _)) = event_name.split_once('.') {
        prefix.to_owned()
    } else {
        "general".to_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_chat_address_does_not_double_v1() {
        let cfg = |base: &str| AiConfig {
            enabled: true,
            provider: "openai_compatible".to_owned(),
            base_url: base.to_owned(),
            model: "m".to_owned(),
            api_key: String::new(),
            timeout_seconds: 30,
            context_limit: 40,
            system_prompt: String::new(),
            routing_strategy: String::new(),
            requires_key: false,
            chat_path: "/v1/chat/completions",
        };
        assert_eq!(
            cfg("https://api.example.test").chat_url().unwrap(),
            "https://api.example.test/v1/chat/completions"
        );
        assert_eq!(
            cfg("https://api.example.test/v1").chat_url().unwrap(),
            "https://api.example.test/v1/chat/completions"
        );
        assert!(cfg("").chat_url().is_err());
    }
}
