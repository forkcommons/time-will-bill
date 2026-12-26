//! The program around the core: all areas, the screens, security headers, compression.

mod areas;
mod screens;

pub use areas::all as areas;

use tower_http::compression::CompressionLayer;
use twb_core::App;
use twb_core::axum::Router;
use twb_core::axum::extract::Request;
use twb_core::axum::http::{HeaderName, HeaderValue, header};
use twb_core::axum::middleware::{Next, from_fn, from_fn_with_state};
use twb_core::axum::response::Response;

/// Only what comes with the program may run. Pictures may also be `data:` and `blob:` (previews);
/// React sets style attributes, but no style or script blocks.
const CSP: &str = "default-src 'self'; script-src 'self'; style-src 'self'; style-src-attr 'unsafe-inline'; \
img-src 'self' data: blob:; font-src 'self'; connect-src 'self'; frame-src 'self' blob:; worker-src 'self' blob:; \
object-src 'none'; base-uri 'self'; form-action 'self'; frame-ancestors 'self'";

async fn security_headers(request: Request, next: Next) -> Response {
    let api = request.uri().path().starts_with("/api/");
    let https = request
        .headers()
        .get("x-forwarded-proto")
        .is_some_and(|v| v == "https");
    let mut response = next.run(request).await;
    let headers = response.headers_mut();
    let mut set = |name: HeaderName, value: &'static str| {
        headers
            .entry(name)
            .or_insert(HeaderValue::from_static(value));
    };
    set(header::CONTENT_SECURITY_POLICY, CSP);
    set(header::X_CONTENT_TYPE_OPTIONS, "nosniff");
    set(header::X_FRAME_OPTIONS, "SAMEORIGIN");
    set(header::REFERRER_POLICY, "same-origin");
    set(
        HeaderName::from_static("cross-origin-opener-policy"),
        "same-origin",
    );
    set(
        HeaderName::from_static("permissions-policy"),
        "camera=(self), geolocation=(self), microphone=()",
    );
    if https {
        set(header::STRICT_TRANSPORT_SECURITY, "max-age=31536000");
    }
    if api {
        set(header::CACHE_CONTROL, "no-store");
    }
    response
}

/// Everything the browser can ask for. The screens go through the same request hooks as the API.
pub fn site(app: &App) -> Router {
    let screens = Router::new()
        .fallback(screens::serve)
        .layer(from_fn_with_state(
            app.clone(),
            twb_core::web::request_hooks,
        ));
    app.router()
        .fallback_service(screens)
        .layer(from_fn(security_headers))
        .layer(CompressionLayer::new())
}
