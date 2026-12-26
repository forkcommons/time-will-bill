//! The OpenAPI text and the offline API documentation page at `/api/docs/`. No internet is needed:
//! the page carries its own style and is built from the registry of this program.

use std::collections::BTreeMap;

use twb_core::axum::response::Html;
use twb_core::serde_json::{Value, json};
use twb_core::{Ctx, Json, Result};

const INTRO: &str = "Time Will Bill REST API";

fn version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

/// `/api/openapi.json`: the registry as OpenAPI 3.0.3, with the old authentication notes.
pub async fn spec(c: Ctx) -> Result<Json<Value>> {
    let mut spec = twb_core::describe::openapi(c.app.registry());
    if let Some(root) = spec.as_object_mut() {
        root.insert(
            "info".to_owned(),
            json!({
                "title": INTRO,
                "version": version(),
                "description": "Time Will Bill REST API under /api/v1. Use an API key in the Authorization header \
                    (Bearer YOUR_API_TOKEN or Token YOUR_API_TOKEN) or in the X-API-Key header. \
                    API keys are limited to 100 calls a minute and 1000 calls an hour. \
                    List replies have items, total, page and per_page; errors have error, code and fields.",
            }),
        );
        root.insert(
            "servers".to_owned(),
            json!([{"url": "/", "description": "This program; API paths start with /api/v1."}]),
        );
        root.insert(
            "security".to_owned(),
            json!([{"BearerAuth": []}, {"ApiKeyAuth": []}, {"api_key": []}, {"cookie": []}]),
        );
        let schemes = json!({
            "BearerAuth": {"type": "http", "scheme": "bearer", "bearerFormat": "API Token",
                "description": "API key in Authorization: Bearer YOUR_API_TOKEN"},
            "ApiKeyAuth": {"type": "apiKey", "in": "header", "name": "X-API-Key",
                "description": "API key in the X-API-Key header"},
            "api_key": {"type": "apiKey", "in": "header", "name": "Authorization",
                "description": "API key, Bearer or Token scheme"},
            "cookie": {"type": "apiKey", "in": "cookie", "name": "twb_session"},
        });
        if let Some(components) = root.get_mut("components").and_then(Value::as_object_mut) {
            components.insert("securitySchemes".to_owned(), schemes);
        } else {
            root.insert("components".to_owned(), json!({"securitySchemes": schemes}));
        }
    }
    Ok(Json(spec))
}

fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(ch),
        }
    }
    out
}

fn path_parameters(path: &str) -> Vec<String> {
    path.split('/')
        .filter_map(|part| part.strip_prefix('{').and_then(|p| p.strip_suffix('}')))
        .map(|p| p.trim_start_matches('*').to_owned())
        .collect()
}

fn security_text(op: &Value) -> String {
    let Some(list) = op.get("security").and_then(Value::as_array) else {
        return String::new();
    };
    if list.is_empty() {
        return "Open door".to_owned();
    }
    let mut names = Vec::new();
    for scheme in list {
        if let Some(map) = scheme.as_object() {
            for (name, scopes) in map {
                let label = match name.as_str() {
                    "api_key" => "API key",
                    "cookie" => "Signed in",
                    "BearerAuth" => "API key",
                    "ApiKeyAuth" => "API key",
                    other => other,
                };
                let scopes = scopes
                    .as_array()
                    .map(|s| {
                        s.iter()
                            .filter_map(Value::as_str)
                            .collect::<Vec<_>>()
                            .join(", ")
                    })
                    .unwrap_or_default();
                if scopes.is_empty() {
                    names.push(label.to_owned());
                } else {
                    names.push(format!("{label} ({scopes})"));
                }
            }
        }
    }
    names.join(" or ")
}

fn render_route(method: &str, path: &str, op: &Value) -> String {
    let need = op
        .get("x-need")
        .and_then(Value::as_str)
        .unwrap_or("signed_in");
    let params = path_parameters(path);
    let security = security_text(op);
    let mut html = String::new();
    html.push_str("<article class=\"route\">");
    html.push_str(&format!(
        "<div class=\"line\"><span class=\"method {}\">{}</span><code class=\"path\">{}</code></div>",
        escape(&method.to_ascii_lowercase()),
        escape(&method.to_ascii_uppercase()),
        escape(path)
    ));
    html.push_str(&format!(
        "<p class=\"meta\">Who may call: <strong>{}</strong>{}{}</p>",
        escape(need),
        if security.is_empty() {
            String::new()
        } else {
            format!(" · {}", escape(&security))
        },
        if params.is_empty() {
            String::new()
        } else {
            format!(" · Path parts: {}", escape(&params.join(", ")))
        }
    ));
    html.push_str("</article>");
    html
}

fn render_page(spec: &Value) -> String {
    let mut groups: BTreeMap<String, Vec<(String, String, Value)>> = BTreeMap::new();
    if let Some(paths) = spec.get("paths").and_then(Value::as_object) {
        for (path, methods) in paths {
            let Some(methods) = methods.as_object() else {
                continue;
            };
            for (method, op) in methods {
                if !["get", "post", "put", "patch", "delete", "options"].contains(&method.as_str())
                {
                    continue;
                }
                let tag = op
                    .get("tags")
                    .and_then(Value::as_array)
                    .and_then(|tags| tags.first())
                    .and_then(Value::as_str)
                    .unwrap_or("api")
                    .to_owned();
                groups
                    .entry(tag)
                    .or_default()
                    .push((path.clone(), method.clone(), op.clone()));
            }
        }
    }
    for routes in groups.values_mut() {
        routes.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
    }
    let mut html = String::new();
    html.push_str("<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\">");
    html.push_str("<meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">");
    html.push_str(&format!("<title>{}</title>", escape(INTRO)));
    html.push_str(STYLE);
    html.push_str("</head><body><main>");
    html.push_str(&format!("<h1>{}</h1>", escape(INTRO)));
    html.push_str(
        "<p class=\"lead\">All API doors are under <code>/api/v1</code>. This page works without internet. \
         The machine-readable OpenAPI text is at <a href=\"/api/openapi.json\">/api/openapi.json</a>.</p>",
    );
    html.push_str("<section class=\"help\"><h2>How to call the API</h2>");
    html.push_str(
        "<p>Send an API key in the <code>Authorization</code> header with <code>Bearer</code> or \
         <code>Token</code>, or in the <code>X-API-Key</code> header. A signed-in browser session can call \
         the same doors. Every change from a browser session needs the <code>X-TWB</code> header.</p>",
    );
    html.push_str(
        "<p>Each API key has scopes such as <code>read:projects</code> or <code>write:time_entries</code>. \
         A door that needs a scope says so below. API keys are limited to 100 calls a minute and \
         1000 calls an hour by default. List doors take <code>page</code>, <code>per_page</code> (at most 100), \
         <code>sort</code> and <code>q</code>, and answer with <code>items</code>, <code>total</code>, \
         <code>page</code> and <code>per_page</code>.</p>",
    );
    html.push_str(
        "<p>Errors answer with <code>error</code>, <code>code</code> and <code>fields</code>. \
         Dates are <code>YYYY-MM-DD</code>; instants are UTC <code>YYYY-MM-DDTHH:MM:SSZ</code>. \
         A row that a person may not see answers 404.</p></section>",
    );
    html.push_str("<nav aria-label=\"API areas\"><h2>API areas</h2><ul>");
    for tag in groups.keys() {
        let anchor = format!("area-{}", tag.to_ascii_lowercase().replace(' ', "-"));
        html.push_str(&format!(
            "<li><a href=\"#{}\">{}</a></li>",
            escape(&anchor),
            escape(tag)
        ));
    }
    html.push_str("</ul></nav>");
    for (tag, routes) in &groups {
        let anchor = format!("area-{}", tag.to_ascii_lowercase().replace(' ', "-"));
        html.push_str(&format!(
            "<section class=\"area\" id=\"{}\"><h2>{}</h2>",
            escape(&anchor),
            escape(tag)
        ));
        for (path, method, op) in routes {
            html.push_str(&render_route(method, path, op));
        }
        html.push_str("</section>");
    }
    html.push_str("</main></body></html>");
    html
}

/// `GET /api/docs/` and every path under it: the offline documentation page.
pub async fn page(c: Ctx) -> Result<Html<String>> {
    let spec = spec(c).await?.0;
    Ok(Html(render_page(&spec)))
}

const STYLE: &str = r#"<style>
:root { color-scheme: light dark; --bg: #f7f7f5; --card: #ffffff; --text: #1c1c1a; --muted: #5d5d57; --line: #dcdcd5; --accent: #1b4d89; --get: #1b6b3a; --post: #1b4d89; --put: #8a5a00; --patch: #6a3d9a; --delete: #a12622; }
@media (prefers-color-scheme: dark) { :root { --bg: #171715; --card: #222220; --text: #f0f0ea; --muted: #b4b4aa; --line: #3b3b36; --accent: #8ab4f8; --get: #7bd88f; --post: #8ab4f8; --put: #f5c26b; --patch: #c9a2ff; --delete: #ff8a80; } }
* { box-sizing: border-box; }
body { margin: 0; background: var(--bg); color: var(--text); font: 16px/1.55 system-ui, -apple-system, "Segoe UI", sans-serif; }
main { max-width: 72rem; margin: 0 auto; padding: 1.5rem 1rem 4rem; }
h1 { font-size: 1.9rem; margin: 0 0 .5rem; }
h2 { font-size: 1.25rem; margin: 1.75rem 0 .75rem; }
p { margin: .5rem 0; }
a { color: var(--accent); }
code { font-family: ui-monospace, "Cascadia Mono", Consolas, monospace; font-size: .92em; overflow-wrap: anywhere; }
.lead { color: var(--muted); }
.help, .area { background: var(--card); border: 1px solid var(--line); border-radius: .6rem; padding: 1rem 1.1rem; margin: 1rem 0; }
nav ul { columns: 2; padding-inline-start: 1.2rem; }
nav li { break-inside: avoid; }
.route { border-top: 1px solid var(--line); padding: .7rem 0; }
.route:first-of-type { border-top: 0; }
.line { display: flex; flex-wrap: wrap; align-items: baseline; gap: .55rem; }
.method { display: inline-block; min-width: 4.2rem; text-align: center; font-weight: 700; font-size: .78rem; letter-spacing: .04em; padding: .15rem .45rem; border-radius: .3rem; color: #fff; }
.method.get { background: var(--get); }
.method.post { background: var(--post); }
.method.put { background: var(--put); }
.method.patch { background: var(--patch); }
.method.delete { background: var(--delete); }
.method.options { background: var(--muted); }
.path { font-weight: 600; }
.meta { color: var(--muted); font-size: .9rem; margin: .25rem 0 0; }
@media (max-width: 40rem) { nav ul { columns: 1; } main { padding: 1rem .75rem 3rem; } }
</style>"#;
