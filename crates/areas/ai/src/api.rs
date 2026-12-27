//! The doors of the AI helper: context preview, test, chat, confirmed actions, summaries,
//! suggestions, recent notes and reading a receipt. Old paths stay; `/api/v1/` doors take API keys.

use std::collections::BTreeSet;

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use ts_rs::TS;
use twb_core::axum::body::to_bytes;
use twb_core::axum::extract::{FromRequest, Request};
use twb_core::axum::http::StatusCode;
use twb_core::rusqlite::OptionalExtension;
use twb_core::{Ctx, Error, Json, Query, Result, Upload, User};

use crate::context::{self, ContextPreview};
use crate::llm::{self, ConfirmResult, ProviderPublic, SummarizeReply, TestReply};
use crate::receipt::{self, ReadReceiptReply};
use crate::suggest::{self, SuggestionItem};

fn disabled() -> Error {
    llm::ai_error(
        StatusCode::SERVICE_UNAVAILABLE,
        "ai_disabled",
        "AI helper is disabled",
    )
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct ContextReply {
    pub context: ContextPreview,
    pub provider: ProviderPublic,
}

async fn preview(c: &Ctx, user: &User) -> Result<ContextReply> {
    let cfg = c.read(llm::config).await?;
    if !cfg.enabled {
        return Err(disabled());
    }
    let who = user.clone();
    let context_limit = cfg.context_limit;
    let context = c
        .read(move |r| context::build(r, &who, None, context_limit))
        .await?;
    Ok(ContextReply {
        context: context::preview(&context),
        provider: cfg.public_dict(),
    })
}

/// `GET /api/ai/context-preview`.
pub async fn context_preview(c: Ctx) -> Result<Json<Value>> {
    let user = c.user()?;
    let reply = preview(&c, &user).await?;
    Ok(Json(
        json!({"ok": true, "context": reply.context, "provider": reply.provider}),
    ))
}

/// `GET /api/v1/ai/context-preview` (API key scope `read:ai`).
pub async fn v1_context_preview(c: Ctx) -> Result<Json<Value>> {
    let user = c.user()?;
    let reply = preview(&c, &user).await?;
    Ok(Json(
        json!({"success": true, "context": reply.context, "provider": reply.provider}),
    ))
}

/// A JSON body that may be empty, as the old `request.get_json(silent=True) or {}`.
pub struct ChatBody<T>(pub T);

impl<T, S> FromRequest<S> for ChatBody<T>
where
    T: DeserializeOwned + Default,
    S: Send + Sync,
{
    type Rejection = Error;

    async fn from_request(req: Request, _state: &S) -> Result<Self> {
        let bytes = to_bytes(req.into_body(), 20 * 1024 * 1024)
            .await
            .map_err(|_| Error::invalid("The body could not be read."))?;
        if bytes.iter().all(|b| b.is_ascii_whitespace()) {
            return Ok(ChatBody(T::default()));
        }
        let value = serde_json::from_slice(&bytes)
            .map_err(|_| Error::invalid("The body is not valid JSON."))?;
        Ok(ChatBody(value))
    }
}

#[derive(Deserialize, Default)]
pub struct AiChatInput {
    prompt: Option<String>,
    history: Option<Value>,
}

/// `POST /api/ai/chat`: the AI helper chat with the context, history and actions.
pub async fn ai_chat(c: Ctx, ChatBody(input): ChatBody<AiChatInput>) -> Result<Json<Value>> {
    let user = c.user()?;
    let prompt = input.prompt.unwrap_or_default();
    let history = input
        .history
        .filter(|v| v.is_array())
        .unwrap_or_else(|| json!([]));
    let result = llm::chat(&c, &user, &prompt, &history).await?;
    let mut value = serde_json::to_value(result)?;
    if let Some(map) = value.as_object_mut() {
        map.insert("ok".to_owned(), Value::Bool(true));
    }
    Ok(Json(value))
}

/// `POST /api/v1/ai/chat` (API key scope `write:ai`).
pub async fn ai_chat_v1(c: Ctx, ChatBody(input): ChatBody<AiChatInput>) -> Result<Json<Value>> {
    let user = c.user()?;
    let prompt = input.prompt.unwrap_or_default();
    let history = input
        .history
        .filter(|v| v.is_array())
        .unwrap_or_else(|| json!([]));
    let result = llm::chat(&c, &user, &prompt, &history).await?;
    let mut value = serde_json::to_value(result)?;
    if let Some(map) = value.as_object_mut() {
        map.insert("success".to_owned(), Value::Bool(true));
    }
    Ok(Json(value))
}

/// `POST /api/ai/test`: a short confirmation from the provider.
pub async fn test(c: Ctx) -> Result<Json<TestReply>> {
    let _user = c.user()?;
    let cfg = c.read(llm::config).await?;
    let reply = llm::test_connection(&c, &cfg).await?;
    Ok(Json(reply))
}

#[derive(Debug, Deserialize)]
pub struct ActionInput {
    #[serde(default)]
    action: Option<Value>,
}

async fn confirm(c: Ctx, input: ActionInput) -> Result<ConfirmResult> {
    let user = c.user()?;
    let enabled = c.read(llm::is_enabled).await?;
    if !enabled {
        return Err(disabled());
    }
    let action = input.action.unwrap_or_else(|| json!({}));
    llm::confirm_action(&c, &user, &action).await
}

/// `POST /api/ai/actions/confirm`.
pub async fn confirm_action(c: Ctx, Json(input): Json<ActionInput>) -> Result<Json<Value>> {
    let result = confirm(c, input).await?;
    let mut value = serde_json::to_value(result)?;
    if let Some(map) = value.as_object_mut() {
        map.insert("ok".to_owned(), Value::Bool(true));
    }
    Ok(Json(value))
}

/// `POST /api/v1/ai/actions/confirm` (API key scope `write:ai`).
pub async fn v1_confirm_action(c: Ctx, Json(input): Json<ActionInput>) -> Result<Json<Value>> {
    let result = confirm(c, input).await?;
    let mut value = serde_json::to_value(result)?;
    if let Some(map) = value.as_object_mut() {
        map.insert("success".to_owned(), Value::Bool(true));
    }
    Ok(Json(value))
}

#[derive(Debug, Deserialize)]
pub struct SummarizeInput {
    #[serde(default)]
    date_range: Option<Value>,
    #[serde(default)]
    user_id: Option<Value>,
}

/// `POST /api/v1/ai/summarize-entries` (API key scope `read:ai`).
pub async fn summarize_entries(c: Ctx, Json(input): Json<SummarizeInput>) -> Result<Json<Value>> {
    let user = c.user()?;
    let enabled = c.read(llm::is_enabled).await?;
    if !enabled {
        return Err(disabled());
    }
    let range = input.date_range.unwrap_or_else(|| json!({}));
    let reply: SummarizeReply = llm::summarize(&c, &user, &range, input.user_id.as_ref()).await?;
    let mut value = serde_json::to_value(reply)?;
    if let Some(map) = value.as_object_mut() {
        map.insert("success".to_owned(), Value::Bool(true));
    }
    Ok(Json(value))
}

#[derive(Debug, Deserialize)]
pub struct SuggestQuery {
    q: Option<String>,
    rich: Option<String>,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct SuggestReply {
    pub ok: bool,
    pub suggestions: Vec<SuggestionItem>,
}

const RICH_PROMPT: &str = "Based on the user's recent time entries and assigned tasks, suggest the top 3 most likely next time entries. For each, return project_id, task_id (if any), notes, tags, billable. Return ONLY a JSON array, no prose.";

fn truthy(value: &Value) -> bool {
    match value {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64().is_some_and(|v| v != 0.0),
        Value::String(s) => !s.is_empty(),
        Value::Array(a) => !a.is_empty(),
        Value::Object(o) => !o.is_empty(),
    }
}

fn value_text(value: Option<&Value>) -> String {
    match value {
        None | Some(Value::Null) => String::new(),
        Some(Value::String(s)) => s.clone(),
        Some(other) => other.to_string(),
    }
}

/// `GET /api/ai/suggest?q=&rich=`.
pub async fn suggest(c: Ctx, Query(query): Query<SuggestQuery>) -> Result<Json<SuggestReply>> {
    let user = c.user()?;
    let q = query.q.unwrap_or_default().trim().to_owned();
    let rich = matches!(
        query
            .rich
            .as_deref()
            .unwrap_or("")
            .trim()
            .to_ascii_lowercase()
            .as_str(),
        "1" | "true" | "yes" | "on"
    );
    let user_id = user.id;
    let mut suggestions = c
        .read(move |r| suggest::deterministic_payload(r, user_id))
        .await?;
    if rich {
        let cfg = c.read(llm::config).await?;
        if cfg.enabled {
            match llm::chat(&c, &user, RICH_PROMPT, &json!([])).await {
                Ok(result) => {
                    let items = llm::parse_suggestion_array(&result.reply);
                    if !items.is_empty() {
                        let who = user.clone();
                        let extra = c.read(move |r| validate_rich(r, &who, &items)).await?;
                        suggestions.extend(extra);
                    }
                }
                Err(e) if suggest::is_ai_service_error(&e) => {
                    // The old endpoint never failed because the AI provider was unavailable.
                    tracing::info!("AI rich suggestions unavailable: {}", e.message);
                }
                Err(e) => return Err(e),
            }
        }
    }
    let mut seen: BTreeSet<(Option<i64>, Option<i64>)> = BTreeSet::new();
    let mut unique: Vec<SuggestionItem> = Vec::new();
    for item in suggestions {
        if seen.insert((item.project_id, item.task_id)) {
            unique.push(item);
        }
    }
    if !q.is_empty() {
        let ql = q.to_lowercase();
        unique.retain(|item| {
            item.project_name
                .as_deref()
                .unwrap_or("")
                .to_lowercase()
                .contains(&ql)
                || item.notes.to_lowercase().contains(&ql)
        });
    }
    unique.truncate(5);
    Ok(Json(SuggestReply {
        ok: true,
        suggestions: unique,
    }))
}

fn validate_rich(
    r: &twb_core::Reader,
    user: &User,
    items: &[Value],
) -> Result<Vec<SuggestionItem>> {
    let mut out = Vec::new();
    for item in items {
        let Some(project_id) = llm::int_or_none(item.get("project_id")) else {
            continue;
        };
        if !twb_time::store::may_track(r, user, project_id)? {
            continue;
        }
        let project_name: Option<String> = r
            .query_row(
                "SELECT name FROM projects WHERE id = ?1",
                [project_id],
                |x| x.get(0),
            )
            .optional()?;
        let Some(project_name) = project_name else {
            continue;
        };
        let mut task_id = llm::int_or_none(item.get("task_id"));
        let mut task_name: Option<String> = None;
        if let Some(id) = task_id {
            let found: Option<(String, i64)> = r
                .query_row(
                    "SELECT name, project_id FROM tasks WHERE id = ?1",
                    [id],
                    |x| Ok((x.get(0)?, x.get(1)?)),
                )
                .optional()?;
            match found {
                Some((name, owner)) if owner == project_id => task_name = Some(name),
                _ => task_id = None,
            }
        }
        out.push(SuggestionItem {
            project_id: Some(project_id),
            project_name: Some(project_name),
            task_id,
            task_name,
            notes: value_text(item.get("notes")).chars().take(1000).collect(),
            tags: value_text(item.get("tags")).chars().take(500).collect(),
            billable: item.get("billable").map(truthy).unwrap_or(true),
            confidence: "medium".to_owned(),
            source: "ai".to_owned(),
        });
    }
    Ok(out)
}

#[derive(Debug, Deserialize)]
pub struct NotesQuery {
    project_id: Option<i64>,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct NotesReply {
    pub ok: bool,
    pub suggestions: Vec<String>,
}

/// `GET /api/timer/notes-suggestions`: the old path, on the time area's function.
pub async fn notes_suggestions(c: Ctx, Query(q): Query<NotesQuery>) -> Result<Json<NotesReply>> {
    let user = c.user()?;
    let suggestions = c
        .read(move |r| twb_time::extras::notes_suggestions(r, user.id, q.project_id))
        .await?;
    Ok(Json(NotesReply {
        ok: true,
        suggestions,
    }))
}

/// `POST /api/v1/ai/read-receipt`: a picture (`receipt_file`) or JSON `{text}`; the guess only.
pub async fn read_receipt(
    c: Ctx,
    req: twb_core::axum::extract::Request,
) -> Result<Json<ReadReceiptReply>> {
    let user = c.user()?;
    let content_type = req
        .headers()
        .get("content-type")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_ascii_lowercase();
    if content_type.starts_with("multipart/form-data") {
        let upload = <Upload as FromRequest<()>>::from_request(req, &()).await?;
        if let Some(file) = upload
            .files
            .iter()
            .find(|f| f.field == "receipt_file")
            .or_else(|| upload.files.first())
        {
            if file.name.trim().is_empty() {
                return Err(Error::field(
                    "receipt_file",
                    "Choose a picture of the receipt, or paste its text.",
                ));
            }
            let reply = receipt::read_receipt(
                &c,
                &user,
                receipt::ReceiptInput::Image {
                    name: &file.name,
                    bytes: &file.bytes,
                },
            )
            .await?;
            return Ok(Json(reply));
        }
        let text = upload.fields.get("text").cloned().unwrap_or_default();
        if text.trim().is_empty() {
            return Err(Error::field(
                "receipt_file",
                "Choose a picture of the receipt, or paste its text.",
            ));
        }
        let reply = receipt::read_receipt(&c, &user, receipt::ReceiptInput::Text(&text)).await?;
        return Ok(Json(reply));
    }
    let uploaded = <twb_core::Json<Value> as FromRequest<()>>::from_request(req, &()).await?;
    let text = uploaded.0.get("text").and_then(Value::as_str).unwrap_or("");
    let reply = receipt::read_receipt(&c, &user, receipt::ReceiptInput::Text(text)).await?;
    Ok(Json(reply))
}
