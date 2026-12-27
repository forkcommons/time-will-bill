//! The project forecast AI narrative. The provider call is the shared AI helper of the `ai`
//! area, reached through the registry; when that area is not part of the program the forecast
//! says the helper is not configured. Old program: `ForecastService.get_ai_forecast`.

use serde_json::{Value, json};
use twb_core::registry::AiPrompt;
use twb_core::{Ctx, Date, Reader, Result};

use crate::forecast::{AiInsights, Forecast};

/// Is the AI helper switched on (the cheap probe of the old `LLMService().is_enabled()`)?
pub fn is_enabled(r: &Reader) -> Result<bool> {
    match r.registry().ai() {
        Some(hook) => (hook.is_enabled)(r),
        None => Ok(false),
    }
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

/// The error code of the shared AI helper that the forecast reports. Unknown errors keep the
/// old forecast word `ai_unreachable`, so a broken provider is never shown as "not configured".
fn error_code(code: &str) -> &'static str {
    match code {
        "ai_disabled" => "ai_disabled",
        "ai_not_configured" => "ai_not_configured",
        "ai_missing_api_key" => "ai_missing_api_key",
        "ai_timeout" => "ai_timeout",
        "ai_provider_error" => "ai_provider_error",
        "ai_invalid_response" => "ai_invalid_response",
        _ => "ai_unreachable",
    }
}

/// `get_ai_forecast`: ask the configured model for a short narrative, risks and recommendations.
pub async fn ai_insights(
    c: &Ctx,
    project: &twb_projects::store::RawProject,
    forecast: &Forecast,
    today: Date,
) -> Result<AiInsights> {
    let Some(hook) = c.app.registry().ai().cloned() else {
        return Ok(failed("ai_not_configured"));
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
    let messages = json!([
        {"role": "system", "content": "You are a project forecasting assistant. Respond only with the requested JSON."},
        {"role": "user", "content": prompt},
    ]);
    let content = match (hook.complete)(
        c.app.clone(),
        AiPrompt {
            messages,
            max_tokens: 400,
        },
    )
    .await
    {
        Ok(content) => content,
        Err(e) => return Ok(failed(error_code(e.code))),
    };
    let Some(parsed) = crate::rules::parse_ai_json(&content) else {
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
