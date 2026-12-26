//! Area `ai`: the optional AI helper (chat, context preview, summaries, confirmed actions,
//! suggestion chips, note autocomplete) and receipt reading with the chosen service.
//! The old program: `app/services/llm_service.py`, `ai_suggestion_service.py`,
//! `ai_categorization_service.py`, `app/utils/ocr.py` and `enhanced_ocr_service.py`.

pub mod api;
pub mod categorize;
pub mod context;
pub mod llm;
pub mod receipt;
pub mod suggest;

use twb_core::{Area, Need};

pub fn area() -> Area {
    Area::new("ai")
        .settings_page(
            "ai",
            &[
                "ai_enabled",
                "ai_provider",
                "ai_base_url",
                "ai_model",
                "ai_api_key",
                "ai_routing_strategy",
                "ai_timeout_seconds",
                "ai_context_limit",
                "ai_system_prompt",
                "allow_private_addresses",
            ],
        )
        .routes(|r| {
            r.get(
                "/api/ai/context-preview",
                Need::signed_in(),
                api::context_preview,
            )
            .get(
                "/api/v1/ai/context-preview",
                Need::signed_in().token("read:ai"),
                api::v1_context_preview,
            )
            .post("/api/ai/test", Need::admin_or("manage_settings"), api::test)
            .post("/api/ai/chat", Need::signed_in(), api::chat)
            .post(
                "/api/v1/ai/chat",
                Need::signed_in().token("write:ai"),
                api::v1_chat,
            )
            .post(
                "/api/ai/actions/confirm",
                Need::signed_in(),
                api::confirm_action,
            )
            .post(
                "/api/v1/ai/actions/confirm",
                Need::signed_in().token("write:ai"),
                api::v1_confirm_action,
            )
            .post(
                "/api/v1/ai/summarize-entries",
                Need::signed_in().token("read:ai"),
                api::summarize_entries,
            )
            .get("/api/ai/suggest", Need::signed_in(), api::suggest)
            .get(
                "/api/v1/ai/suggest",
                Need::signed_in().token("read:ai"),
                api::suggest,
            )
            .get(
                "/api/timer/notes-suggestions",
                Need::signed_in(),
                api::notes_suggestions,
            )
            .post(
                "/api/v1/ai/read-receipt",
                Need::signed_in().token("read:ai"),
                api::read_receipt,
            )
        })
}

twb_core::export_types!(
    "ai",
    llm::ProviderPublic,
    llm::Action,
    llm::ChatReply,
    llm::TestReply,
    llm::DateRangeReply,
    llm::SummarizeReply,
    llm::ConfirmResult,
    context::Context,
    context::ContextUser,
    context::ContextSummary,
    context::ContextEntry,
    context::ContextTask,
    context::ContextProject,
    context::ContextPreview,
    suggest::Suggestion,
    suggest::SuggestionItem,
    suggest::ProjectSuggestion,
    categorize::Categorization,
    categorize::ProjectGuess,
    categorize::TaskGuess,
    receipt::ReceiptItem,
    receipt::ReceiptData,
    receipt::ReceiptSuggestions,
    receipt::ReadReceiptReply,
    api::ContextReply,
    api::SuggestReply,
    api::NotesReply,
);
