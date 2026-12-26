//! The screens (`web/dist`), packed into the program.

use rust_embed::RustEmbed;
use twb_core::axum::body::Body;
use twb_core::axum::http::{Method, StatusCode, Uri, header};
use twb_core::axum::response::{IntoResponse, Response};

#[derive(RustEmbed)]
#[folder = "../../web/dist"]
#[allow_missing = true]
struct Dist;

const MISSING: &str = "<!doctype html><html lang=\"en\"><meta charset=\"utf-8\"><title>Time Will Bill</title>\
<h1>The screens are not in this program</h1><p>The program runs, but it was built without its screens. \
Build them first (in the folder web: npm run build), then build the program again.</p></html>";

fn file(path: &str) -> Option<Response> {
    let found = Dist::get(path)?;
    // Built files under assets/ carry a hash in the name and never change.
    let cache = if path.starts_with("assets/") {
        "public, max-age=31536000, immutable"
    } else {
        "no-cache"
    };
    let kind = found.metadata.mimetype().to_owned();
    Some(
        (
            [
                (header::CONTENT_TYPE, kind),
                (header::CACHE_CONTROL, cache.to_owned()),
            ],
            Body::from(found.data.into_owned()),
        )
            .into_response(),
    )
}

/// A file of the screens, else the start page for any screen path such as `/goals/3`.
pub(crate) async fn serve(method: Method, uri: Uri) -> Response {
    let path = uri.path().trim_start_matches('/');
    if !matches!(method, Method::GET | Method::HEAD) || path == "api" {
        return StatusCode::NOT_FOUND.into_response();
    }
    if let Some(found) = file(path) {
        return found;
    }
    let looks_like_file = path
        .rsplit('/')
        .next()
        .is_some_and(|last| last.contains('.'));
    if path.starts_with("assets/") || looks_like_file {
        return StatusCode::NOT_FOUND.into_response();
    }
    file("index.html").unwrap_or_else(|| {
        (
            [(header::CONTENT_TYPE, "text/html; charset=utf-8")],
            MISSING,
        )
            .into_response()
    })
}
