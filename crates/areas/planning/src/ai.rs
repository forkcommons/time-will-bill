//! The small part of the AI helper that the project forecast uses: it reads the AI settings and
//! calls the chat completions address the way `app/services/llm_service.py` does. The rest of the
//! AI helper belongs to the `ai` area.

use std::time::Duration;

use serde_json::{Value, json};
use twb_core::http::Request;
use twb_core::rusqlite::OptionalExtension;
use twb_core::{Ctx, Date, Reader, Result};

use crate::forecast::{AiInsights, Forecast};
use crate::rules;

struct Preset {
    name: &'static str,
    base_url: &'static str,
    default_model: &'static str,
    requires_key: bool,
    chat_path: &'static str,
    sdk: bool,
}

const PRESETS: &[Preset] = &[
    Preset {
        name: "ollama",
        base_url: "http://127.0.0.1:11434",
        default_model: "llama3.1",
        requires_key: false,
        chat_path: "/v1/chat/completions",
        sdk: false,
    },
    Preset {
        name: "openai",
        base_url: "https://api.openai.com",
        default_model: "gpt-4o-mini",
        requires_key: true,
        chat_path: "/v1/chat/completions",
        sdk: false,
    },
    Preset {
        name: "anthropic",
        base_url: "https://api.anthropic.com",
        default_model: "claude-sonnet-4-5",
        requires_key: true,
        chat_path: "/v1/chat/completions",
        sdk: false,
    },
    Preset {
        name: "gemini",
        base_url: "https://generativelanguage.googleapis.com/v1beta/openai",
        default_model: "gemini-2.0-flash",
        requires_key: true,
        chat_path: "/chat/completions",
        sdk: false,
    },
    Preset {
        name: "orcarouter",
        base_url: "https://api.orcarouter.ai",
        default_model: "auto",
        requires_key: true,
        chat_path: "/v1/chat/completions",
        sdk: false,
    },
    Preset {
        name: "atlascloud",
        base_url: "https://api.atlascloud.ai",
        default_model: "deepseek-ai/deepseek-v4.1-flash",
        requires_key: true,
        chat_path: "/v1/chat/completions",
        sdk: false,
    },
    Preset {
        name: "litellm",
        base_url: "",
        default_model: "",
        requires_key: false,
        chat_path: "/v1/chat/completions",
        sdk: true,
    },
    Preset {
        name: "openai_compatible",
        base_url: "",
        default_model: "",
        requires_key: true,
        chat_path: "/v1/chat/completions",
        sdk: false,
    },
];

fn preset(provider: &str) -> &'static Preset {
    PRESETS
        .iter()
        .find(|p| p.name == provider)
        .unwrap_or(&PRESETS[7])
}

/// The AI helper settings of the office.
pub struct AiConfig {
    pub enabled: bool,
    provider: String,
    base_url: String,
    model: String,
    api_key: String,
    timeout_seconds: u64,
    routing_strategy: String,
    requires_key: bool,
    chat_path: &'static str,
    sdk: bool,
}

/// Is the AI helper switched on (the cheap probe of the old `LLMService().is_enabled()`)?
pub fn is_enabled(r: &Reader) -> bool {
    config(r).map(|c| c.enabled).unwrap_or(false)
}

type SettingsRow = (
    Option<i64>,
    String,
    String,
    String,
    String,
    Option<i64>,
    String,
);

fn config(r: &Reader) -> Result<AiConfig> {
    let row: Option<SettingsRow> = r
        .query_row(
            "SELECT ai_enabled, coalesce(ai_provider, ''), coalesce(ai_base_url, ''), coalesce(ai_model, ''),
                    coalesce(ai_api_key, ''), ai_timeout_seconds, coalesce(ai_routing_strategy, '')
             FROM settings ORDER BY id LIMIT 1",
            [],
            |x| {
                Ok((
                    x.get(0)?,
                    x.get(1)?,
                    x.get(2)?,
                    x.get(3)?,
                    x.get(4)?,
                    x.get(5)?,
                    x.get(6)?,
                ))
            },
        )
        .optional()?;
    let (enabled, provider, base_url, model, key, timeout, routing) = row.unwrap_or_default();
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
    let stored_base = base_url.trim().to_owned();
    let base_url = if stored_base.is_empty() {
        p.base_url.to_owned()
    } else {
        stored_base
    };
    let stored_model = model.trim().to_owned();
    let model = if stored_model.is_empty() {
        p.default_model.to_owned()
    } else {
        stored_model
    };
    let raw_key = key.trim().to_owned();
    let api_key = if raw_key.is_empty() {
        String::new()
    } else {
        r.unseal(&raw_key).unwrap_or(raw_key)
    };
    let routing = routing.trim().to_ascii_lowercase();
    let routing_strategy = if matches!(routing.as_str(), "cost" | "quality" | "balanced") {
        routing
    } else {
        String::new()
    };
    Ok(AiConfig {
        enabled: matches!(enabled, Some(v) if v != 0),
        provider,
        base_url: base_url.trim_end_matches('/').to_owned(),
        model,
        api_key,
        timeout_seconds: timeout.unwrap_or(30).max(1) as u64,
        routing_strategy,
        requires_key: p.requires_key,
        chat_path: p.chat_path,
        sdk: p.sdk,
    })
}

/// `ensure_enabled`: the error code when the AI helper cannot be called.
fn check_ready(cfg: &AiConfig) -> std::result::Result<(), &'static str> {
    if !cfg.enabled {
        return Err("ai_disabled");
    }
    if cfg.model.is_empty() || (cfg.base_url.is_empty() && !cfg.sdk) {
        return Err("ai_not_configured");
    }
    if cfg.requires_key && cfg.api_key.is_empty() {
        return Err("ai_missing_api_key");
    }
    Ok(())
}

fn chat_url(cfg: &AiConfig) -> std::result::Result<String, &'static str> {
    let base = cfg.base_url.trim_end_matches('/');
    if base.is_empty() {
        return Err("ai_not_configured");
    }
    let path = if cfg.chat_path.starts_with("/v1/") && base.ends_with("/v1") {
        &cfg.chat_path[3..]
    } else {
        cfg.chat_path
    };
    Ok(format!("{base}{path}"))
}

fn failed(code: &str) -> AiInsights {
    AiInsights {
        ok: false,
        narrative: None,
        risks: Vec::new(),
        recommendations: Vec::new(),
        error: Some("AI service unavailable".to_owned()),
        error_code: Some(code.to_owned()),
    }
}

fn text_of(value: &Value) -> String {
    match value {
        Value::String(s) => s.clone(),
        Value::Null => String::new(),
        other => other.to_string(),
    }
}

fn short_list(value: Option<&Value>) -> Vec<String> {
    let Some(Value::Array(items)) = value else {
        return Vec::new();
    };
    items
        .iter()
        .filter(|item| matches!(item, Value::String(_) | Value::Number(_) | Value::Bool(_)))
        .map(text_of)
        .map(|s| s.trim().to_owned())
        .take(3)
        .collect()
}

/// `get_ai_forecast`: ask the configured model for a short narrative, risks and recommendations.
pub async fn ai_insights(
    c: &Ctx,
    project: &twb_projects::store::RawProject,
    forecast: &Forecast,
    today: Date,
) -> Result<AiInsights> {
    let cfg = c.read(config).await?;
    if let Err(code) = check_ready(&cfg) {
        return Ok(failed(code));
    }
    let url = match chat_url(&cfg) {
        Ok(url) => url,
        Err(code) => return Ok(failed(code)),
    };
    let context = json!({
        "project": {
            "name": project.name,
            "status": project.status,
            "estimated_hours": project.estimated_hours,
            "budget_amount": project.budget_amount,
            "deadline": Value::Null,
        },
        "forecast": forecast,
        "today": today.to_string(),
    });
    let prompt = format!(
        "You are a project management assistant. Based on the following project data and forecast, provide:\n\
         1. A 2-sentence executive summary of the project's health\n\
         2. Up to 3 specific risks (as a JSON array of short strings)\n\
         3. Up to 3 actionable recommendations (as a JSON array of short strings)\n\n\
         Respond ONLY with valid JSON in this exact shape:\n\
         {{\n  \"narrative\": \"...\",\n  \"risks\": [\"...\", \"...\"],\n  \"recommendations\": [\"...\", \"...\"]\n}}\n\n\
         Project data:\n{}",
        serde_json::to_string(&context)?
    );
    let body = json!({
        "model": cfg.model,
        "messages": [
            {"role": "system", "content": "You are a project forecasting assistant. Respond only with the requested JSON."},
            {"role": "user", "content": prompt},
        ],
        "temperature": 0.2,
        "max_tokens": 400,
    });
    let mut request = Request::post(&url)
        .header("accept", "application/json")
        .json(&body)?;
    if cfg.requires_key && !cfg.api_key.is_empty() {
        request = request.header("authorization", format!("Bearer {}", cfg.api_key));
    }
    if cfg.provider == "orcarouter" && !cfg.routing_strategy.is_empty() {
        request = request.header("x-routing-strategy", cfg.routing_strategy.clone());
    }
    if cfg.provider == "anthropic" && !cfg.api_key.is_empty() {
        request = request.header("anthropic-version", "2023-06-01");
    }
    request.timeout = Some(Duration::from_secs(cfg.timeout_seconds));
    let reply = match c.app.send(request).await {
        Ok(reply) => reply,
        Err(_) => return Ok(failed("ai_unreachable")),
    };
    if !reply.ok() {
        return Ok(failed("ai_provider_error"));
    }
    let data: Value = match reply.json() {
        Ok(value) => value,
        Err(_) => return Ok(failed("ai_invalid_response")),
    };
    let content = data["choices"][0]["message"]["content"]
        .as_str()
        .unwrap_or("")
        .to_owned();
    let Some(parsed) = rules::parse_ai_json(&content) else {
        return Ok(AiInsights {
            ok: false,
            narrative: None,
            risks: Vec::new(),
            recommendations: Vec::new(),
            error: Some("Could not parse AI response".to_owned()),
            error_code: Some("ai_parse_error".to_owned()),
        });
    };
    let narrative = match parsed.get("narrative") {
        Some(Value::Null) | None => String::new(),
        Some(Value::String(s)) => s.trim().to_owned(),
        Some(Value::Bool(false)) => String::new(),
        Some(value) => text_of(value).trim().to_owned(),
    };
    Ok(AiInsights {
        ok: true,
        narrative: Some(narrative),
        risks: short_list(parsed.get("risks")),
        recommendations: short_list(parsed.get("recommendations")),
        error: None,
        error_code: None,
    })
}
