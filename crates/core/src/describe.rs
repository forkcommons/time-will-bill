//! What the program has: `twb --describe` and the OpenAPI text, both from the registry.

use serde_json::{Map, Value, json};

use crate::error::{Error, Result};
use crate::modules::MODULES;
use crate::registry::{Area, Registry, Rule};

fn need_text(rule: Rule) -> String {
    match rule {
        Rule::Public(reason) => format!("public: {reason}"),
        Rule::SignedIn => "signed_in".to_owned(),
        Rule::Client => "client".to_owned(),
        Rule::Admin => "admin".to_owned(),
        Rule::Permission(p) => format!("perm: {p}"),
        Rule::AnyPermission(list) => format!("any: {}", list.join(", ")),
        Rule::AdminOrPermission(p) => format!("admin or perm: {p}"),
    }
}

/// Routes, settings, jobs, events, permissions, modules, and tables with columns. Needs no data folder.
pub fn describe(areas: Vec<Area>) -> Result<Value> {
    let mut all = vec![crate::doors::core_area()];
    all.extend(areas);
    let r = Registry::build(all).map_err(Error::internal)?;
    let mut db = rusqlite::Connection::open_in_memory()?;
    twb_schema::migrate(&mut db, None).map_err(Error::internal)?;
    let tables: Map<String, Value> = twb_schema::tables(&db)
        .map_err(Error::internal)?
        .into_iter()
        .map(|(t, c)| (t, json!(c)))
        .collect();
    let routes: Vec<Value> = r
        .routes
        .iter()
        .map(|(route, area)| {
            json!({"method": route.method, "path": route.path, "area": area, "need": need_text(route.need.rule),
                   "token_scope": route.need.scopes().first().copied(), "token_scopes": route.need.scopes(),
                   "module": route.need.module,
                   "shows": route.need.shows, "takes": route.need.takes,
                   "client": route.need.client,
                   "file_money": route.need.file_money.map(crate::registry::Money::text),
                   "file_money_in_handler": route.need.file_money_in_handler,
                   "idempotency": route.need.idempotency})
        })
        .collect();
    let jobs: Vec<Value> = r
        .jobs
        .iter()
        .map(|j| json!({"name": j.name, "schedule": j.schedule}))
        .collect();
    Ok(json!({
        "routes": routes,
        "settings": r.settings.values().collect::<Vec<_>>(),
        "settings_pages": r.settings_pages.values().collect::<Vec<_>>(),
        "jobs": jobs,
        "price_keys": r.price_keys(),
        "cost_keys": r.cost_keys(),
        "events": r.events,
        "permissions": r.permissions.values().collect::<Vec<_>>(),
        "modules": MODULES,
        "tables": tables,
    }))
}

/// Paths, methods, path parts and who may call. Request and reply bodies are not described.
pub fn openapi(r: &Registry) -> Value {
    let mut paths = Map::new();
    for (route, area) in &r.routes {
        let parameters: Vec<Value> = route
            .path
            .split('/')
            .filter_map(|p| p.strip_prefix('{').and_then(|p| p.strip_suffix('}')))
            .map(|p| {
                let name = p.trim_start_matches('*');
                json!({"name": name, "in": "path", "required": true, "schema": {"type": "string"}})
            })
            .collect();
        let scopes = route.need.scopes();
        let security = if matches!(route.need.rule, Rule::Public(_)) {
            json!([])
        } else if scopes.is_empty() {
            json!([{"cookie": []}])
        } else {
            json!([{"cookie": []}, {"api_key": scopes}])
        };
        let method = route.method.to_ascii_lowercase();
        let entry = paths
            .entry(route.path.to_owned())
            .or_insert_with(|| json!({}));
        entry[&method] = json!({
            "operationId": format!("{method}_{}", route.path.trim_matches('/').replace(['/', '-', '{', '}', '.'], "_")),
            "tags": [area],
            "parameters": parameters,
            "security": security,
            "x-need": need_text(route.need.rule),
            "responses": {"default": {"description": "JSON. Errors: {error, code, fields}"}},
        });
    }
    json!({
        "openapi": "3.0.3",
        "info": {"title": "Time Will Bill API", "version": env!("CARGO_PKG_VERSION")},
        "paths": paths,
        "components": {"securitySchemes": {
            "cookie": {"type": "apiKey", "in": "cookie", "name": crate::auth::SESSION_COOKIE},
            "api_key": {"type": "http", "scheme": "bearer"},
        }},
    })
}
