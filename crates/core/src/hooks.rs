//! Hooks that an area registers in the registry, as `ApiHooks` does.
//!
//! Core calls them and knows nothing of the areas that register them. A hook that fails or is
//! slow never changes or holds up a reply: the hooks after a request, after a server error and
//! after an outside call run in a task of their own. `reply_headers` runs before the reply and
//! must be quick; `stop` runs on a clean stop and is waited for.

use std::future::Future;
use std::pin::Pin;

use crate::app::App;
use crate::db::Tx;
use crate::error::Result;

/// One finished request, as the hooks see it. Never the full address, the query or the body.
#[derive(Debug, Clone)]
pub struct RequestInfo {
    pub method: String,
    /// The route pattern, for example `/api/v1/projects/{id}`; `unmatched` when there is none.
    pub route: String,
    pub status: u16,
    pub duration_seconds: f64,
}

/// A call to another program through `core::http`.
#[derive(Debug, Clone)]
pub struct OutsideCall {
    /// The host name only, never the path, the query or the body.
    pub host: String,
    /// `ok` (status below 500), `http_error` (status 500 or more) or `error` (no reply).
    pub outcome: &'static str,
    pub status: Option<u16>,
    pub duration_seconds: f64,
}

/// The error behind an unhandled 5xx reply.
#[derive(Debug, Clone)]
pub struct ServerError {
    pub status: u16,
    pub code: String,
    pub message: String,
}

pub type HookFuture = Pin<Box<dyn Future<Output = Result<()>> + Send>>;
/// Headers to add to a reply: name and value.
pub type ReplyHeaders = Vec<(String, String)>;

/// The hooks an area brings. One area only (`monitoring`).
#[derive(Clone, Copy, Default)]
pub struct Hooks {
    /// After every reply went out.
    pub after_request: Option<fn(&App, RequestInfo) -> HookFuture>,
    /// After a reply with status 500 or more.
    pub server_error: Option<fn(&App, RequestInfo, ServerError) -> HookFuture>,
    /// After every call of `core::http`.
    pub outside_call: Option<fn(&App, OutsideCall) -> HookFuture>,
    /// Headers to add to every reply (for example `traceparent`). Must be quick.
    pub reply_headers: Option<fn(&App, &RequestInfo) -> ReplyHeaders>,
    /// On a clean stop, before the program ends.
    pub stop: Option<fn(&App) -> HookFuture>,
    /// An office setting changed: its key, inside the same transaction. With an empty key the
    /// program opened and the settings are loaded. Must be quick; a failure changes nothing.
    pub settings_changed: Option<fn(&Tx, &str)>,
}

impl Hooks {
    pub fn is_empty(&self) -> bool {
        self.after_request.is_none()
            && self.server_error.is_none()
            && self.outside_call.is_none()
            && self.reply_headers.is_none()
            && self.stop.is_none()
            && self.settings_changed.is_none()
    }
}
