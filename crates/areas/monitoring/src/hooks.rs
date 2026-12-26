//! The hooks the monitoring area gives to core: request metrics, error reports, outbound call
//! metrics, the `traceparent` reply header and the flush on a clean stop.

use serde_json::json;
use twb_core::{App, HookFuture, Hooks, OutsideCall, ReplyHeaders, RequestInfo, ServerError};

fn after_request(app: &App, info: RequestInfo) -> HookFuture {
    let app = app.clone();
    Box::pin(async move {
        crate::metrics::record_http_request(
            &app,
            &info.method,
            &info.route,
            info.status,
            info.duration_seconds,
        )
        .await
    })
}

fn server_error(app: &App, info: RequestInfo, error: ServerError) -> HookFuture {
    let app = app.clone();
    Box::pin(async move {
        // Never the full address, the query or the body.
        let context = json!({
            "method": info.method,
            "route": info.route,
            "status": info.status
        });
        crate::sentry::capture_error(&app, &error.code, &error.message, Some(&context), "error")
            .await
            .map(|_| ())
    })
}

fn outside_call(app: &App, call: OutsideCall) -> HookFuture {
    let app = app.clone();
    Box::pin(async move {
        crate::metrics::observe_outbound_http(&app, &call.host, call.outcome, call.duration_seconds)
            .await
    })
}

fn reply_headers(app: &App, _info: &RequestInfo) -> ReplyHeaders {
    crate::otel::reply_traceparent_headers(app)
}

fn stop(app: &App) -> HookFuture {
    let app = app.clone();
    Box::pin(async move { crate::shutdown(&app).await })
}

pub fn hooks() -> Hooks {
    Hooks {
        after_request: Some(after_request),
        server_error: Some(server_error),
        outside_call: Some(outside_call),
        reply_headers: Some(reply_headers),
        stop: Some(stop),
    }
}
