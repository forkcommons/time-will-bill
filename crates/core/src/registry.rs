//! What each area brings: routes, permissions, settings, jobs, events, price keys, listeners.
//!
//! ```ignore
//! pub fn area() -> Area {
//!     Area::new("goals")
//!         .module("weekly_goals")
//!         .routes(|r| r.get("/api/v1/weekly-goals", Need::signed_in().token("read:users"), list))
//!         .events(&["weekly_goal.created"])
//! }
//! ```

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

use axum::handler::Handler;
use axum::routing::{MethodFilter, MethodRouter, on};
use serde::Serialize;

use crate::app::App;
use crate::db::Tx;
use crate::error::Result;
use crate::events::Event;
use crate::modules::module;
use crate::settings::Setting;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Rule {
    Public(&'static str),
    SignedIn,
    Admin,
    Permission(&'static str),
    AnyPermission(&'static [&'static str]),
    /// An admin, or a person with this permission.
    AdminOrPermission(&'static str),
}

/// Who may use a route. Every route has one.
#[derive(Debug, Clone, Copy)]
pub struct Need {
    pub rule: Rule,
    /// The scope an API key needs. Without one, API keys cannot use the route.
    pub token: Option<&'static str>,
    pub module: Option<&'static str>,
    pub(crate) before_setup: bool,
    /// Reply keys that stay visible to a person without `see_prices` on this door. Only for doors
    /// that give the person's own rows or the rows they may approve.
    pub shows: &'static [&'static str],
    /// Price or cost keys that this door still takes from a person without `see_prices` or
    /// `see_costs` (a saved form sends them back, or the person sets a price of an own row).
    /// Every other price or cost key is taken out of the request body before the handler sees it.
    pub takes: &'static [&'static str],
    /// When set, the door handles `Idempotency-Key` for API keys with this scope.
    pub idempotency: Option<&'static str>,
    /// No 20 MB body limit. The handler reads the body itself and limits it.
    pub(crate) streamed_body: bool,
}

impl Need {
    const fn new(rule: Rule) -> Self {
        Self {
            rule,
            token: None,
            module: None,
            before_setup: false,
            shows: &[],
            takes: &[],
            idempotency: None,
            streamed_body: false,
        }
    }

    /// No sign-in. Say why, for the list of open doors. The handler checks what it needs itself.
    pub const fn public(reason: &'static str) -> Self {
        Self::new(Rule::Public(reason))
    }

    pub const fn signed_in() -> Self {
        Self::new(Rule::SignedIn)
    }

    pub const fn admin() -> Self {
        Self::new(Rule::Admin)
    }

    /// An admin, or anybody with this permission (the old `admin_or_permission_required`).
    pub const fn admin_or(permission: &'static str) -> Self {
        Self::new(Rule::AdminOrPermission(permission))
    }

    pub const fn perm(permission: &'static str) -> Self {
        Self::new(Rule::Permission(permission))
    }

    pub const fn any(permissions: &'static [&'static str]) -> Self {
        Self::new(Rule::AnyPermission(permissions))
    }

    pub const fn token(mut self, scope: &'static str) -> Self {
        self.token = Some(scope);
        self
    }

    /// The module of this route, when it differs from the module of the area.
    pub const fn module(mut self, id: &'static str) -> Self {
        self.module = Some(id);
        self
    }

    pub(crate) const fn before_setup(mut self) -> Self {
        self.before_setup = true;
        self
    }

    /// Reply keys that stay visible to a person without `see_prices` on this door. Name only keys
    /// that are price keys of an area. Use it only on a door that gives the person's own rows or the
    /// rows they may approve.
    pub const fn shows(mut self, keys: &'static [&'static str]) -> Self {
        self.shows = keys;
        self
    }

    /// Price or cost keys that this door takes from a person who may not see them. Use it only on a
    /// door that sets the price or cost of the person's own row or of a row they may change.
    pub const fn takes(mut self, keys: &'static [&'static str]) -> Self {
        self.takes = keys;
        self
    }

    /// The door handles `Idempotency-Key` for API keys. The value is the old scope name, for example
    /// `post:time_entries`.
    pub const fn idempotent(mut self, scope: &'static str) -> Self {
        self.idempotency = Some(scope);
        self
    }

    /// The handler reads the body itself (streaming to disk), so the router does not stop it at 20 MB.
    pub const fn streamed_body(mut self) -> Self {
        self.streamed_body = true;
        self
    }
}

pub type CorsOrigins = fn(&str, &str) -> Vec<String>;
pub type CorsPreflight = fn(
    Option<&str>,
    &[String],
    &str,
    &str,
    Option<&str>,
    Option<&str>,
) -> Option<Vec<(String, String)>>;
pub type CorsOriginAllowed =
    fn(Option<&str>, &[String], &str, &str, Option<&str>, Option<&str>) -> bool;
/// What a door does before its handler runs with an `Idempotency-Key`.
#[derive(Debug, Clone)]
pub enum IdempotencyStart {
    /// No equal call before: the key is reserved and the handler runs.
    Proceed,
    /// An equal call before: its saved status and reply.
    Replay(u16, serde_json::Value),
    /// A request with the same key and another method, path or body.
    Mismatch,
    /// An equal call is still running.
    Conflict,
}

/// Reserves the key for this request (method, path and a hash of the body). The reply is kept
/// before the handler runs, so two equal calls at the same time cannot both run.
pub type IdempotencyBegin =
    fn(&crate::db::Tx, i64, &str, &str, &str, &str, &str) -> Result<IdempotencyStart>;
/// Keeps the reply of a reserved key for 24 hours.
pub type IdempotencyFinish =
    fn(&crate::db::Tx, i64, &str, &str, u16, &serde_json::Value) -> Result<()>;
/// Frees a reserved key when the handler failed.
pub type IdempotencyAbort = fn(&crate::db::Tx, i64, &str, &str) -> Result<()>;

/// The rules of the REST API that the area `apikeys` brings: CORS and idempotency keys.
#[derive(Clone, Copy)]
pub struct ApiHooks {
    /// The allowed origins from `cors_allowed_origins` and the office web address.
    pub cors_allowed_origins: CorsOrigins,
    /// `None` when the origin is not allowed.
    pub cors_preflight: CorsPreflight,
    pub cors_origin_allowed: CorsOriginAllowed,
    /// The trimmed key of an `Idempotency-Key` header, when it can be used.
    pub idempotency_key: fn(Option<&str>) -> Option<String>,
    pub idempotency_begin: IdempotencyBegin,
    pub idempotency_finish: IdempotencyFinish,
    pub idempotency_abort: IdempotencyAbort,
}

pub(crate) struct Route {
    pub method: &'static str,
    pub path: &'static str,
    pub need: Need,
    pub handler: MethodRouter<App>,
    /// A door of the base that gives way when an area declares the same one.
    stand_in: bool,
}

#[derive(Default)]
pub struct Routes(Vec<Route>);

macro_rules! method {
    ($fn:ident, $name:literal, $filter:ident) => {
        /// The path is the whole path; a variable part is written `{id}`.
        pub fn $fn<H, T>(&mut self, path: &'static str, need: Need, handler: H) -> &mut Self
        where
            H: Handler<T, App>,
            T: 'static,
        {
            self.0.push(Route {
                method: $name,
                path,
                need,
                handler: on(MethodFilter::$filter, handler),
                stand_in: false,
            });
            self
        }
    };
}

impl Routes {
    method!(get, "GET", GET);
    method!(post, "POST", POST);
    method!(put, "PUT", PUT);
    method!(patch, "PATCH", PATCH);
    method!(delete, "DELETE", DELETE);
}

impl Routes {
    /// The door just added gives way when an area declares the same one.
    pub(crate) fn until_an_area_has_it(&mut self) -> &mut Self {
        if let Some(route) = self.0.last_mut() {
            route.stand_in = true;
        }
        self
    }
}

/// Checks the code of the second step of a person. `Ok(false)`: wrong code.
pub type SecondStep = fn(&Tx, i64, &str) -> Result<bool>;

/// A page of settings at `/api/v1/settings/{id}`.
#[derive(Debug, Clone, Serialize)]
pub struct SettingsPage {
    pub id: &'static str,
    pub keys: &'static [&'static str],
    pub module: Option<&'static str>,
}

#[derive(Debug, Clone, Copy, Serialize)]
pub struct Permission {
    pub name: &'static str,
    pub description: &'static str,
    pub category: &'static str,
    /// The roles that get it: "admin", "manager", "user", "viewer", "subcontractor". `super_admin` has all.
    pub roles: &'static [&'static str],
}

#[derive(Debug, Clone, Copy, Serialize)]
pub enum Schedule {
    /// Every so many seconds.
    Every(u32),
    /// Once a day, from this time of the office clock.
    Daily { hour: u32, minute: u32 },
}

impl Schedule {
    /// The schedule in words, for the system page.
    pub fn describe(&self) -> String {
        match self {
            Schedule::Every(seconds) if *seconds % 3600 == 0 => {
                format!("every {} hours", seconds / 3600)
            }
            Schedule::Every(seconds) if *seconds % 60 == 0 => {
                format!("every {} minutes", seconds / 60)
            }
            Schedule::Every(seconds) => format!("every {seconds} seconds"),
            Schedule::Daily { hour, minute } => format!("daily at {hour:02}:{minute:02}"),
        }
    }
}

/// One job as the system page lists it: the name and the schedule in words.
#[derive(Debug, Clone, Serialize)]
pub struct JobSummary {
    pub name: &'static str,
    pub schedule: String,
}

pub(crate) type BoxFuture = Pin<Box<dyn Future<Output = Result<()>> + Send>>;

/// A clock job. It must be safe to run twice.
#[derive(Clone)]
pub struct Job {
    pub name: &'static str,
    pub schedule: Schedule,
    pub(crate) run: Arc<dyn Fn(App) -> BoxFuture + Send + Sync>,
}

impl Job {
    fn new<F, Fut>(name: &'static str, schedule: Schedule, run: F) -> Job
    where
        F: Fn(App) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = Result<()>> + Send + 'static,
    {
        Job {
            name,
            schedule,
            run: Arc::new(move |app| Box::pin(run(app))),
        }
    }

    pub fn every<F, Fut>(name: &'static str, seconds: u32, run: F) -> Job
    where
        F: Fn(App) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = Result<()>> + Send + 'static,
    {
        Job::new(name, Schedule::Every(seconds), run)
    }

    pub fn daily<F, Fut>(name: &'static str, hour: u32, minute: u32, run: F) -> Job
    where
        F: Fn(App) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = Result<()>> + Send + 'static,
    {
        Job::new(name, Schedule::Daily { hour, minute }, run)
    }
}

#[derive(Clone)]
pub(crate) struct Listener {
    pub pattern: &'static str,
    /// Under this name the database knows what the listener took: "area:pattern", with "#2" and so
    /// on for more of the same.
    pub name: String,
    pub run: Arc<dyn Fn(App, Event) -> BoxFuture + Send + Sync>,
}

impl Listener {
    pub fn matches(&self, name: &str) -> bool {
        match self.pattern.strip_suffix('*') {
            Some(start) => name.starts_with(start),
            None => name == self.pattern,
        }
    }
}

/// Everything one area brings.
pub struct Area {
    pub name: &'static str,
    module: Option<&'static str>,
    routes: Routes,
    permissions: Vec<Permission>,
    settings: Vec<Setting>,
    jobs: Vec<Job>,
    events: Vec<&'static str>,
    price_keys: Vec<&'static str>,
    cost_keys: Vec<&'static str>,
    listeners: Vec<Listener>,
    pages: Vec<(&'static str, &'static [&'static str])>,
    second_step: Option<SecondStep>,
    api_hooks: Option<ApiHooks>,
}

impl Area {
    pub fn new(name: &'static str) -> Area {
        Area {
            name,
            module: None,
            routes: Routes::default(),
            permissions: Vec::new(),
            settings: Vec::new(),
            jobs: Vec::new(),
            events: Vec::new(),
            price_keys: Vec::new(),
            cost_keys: Vec::new(),
            listeners: Vec::new(),
            pages: Vec::new(),
            second_step: None,
            api_hooks: None,
        }
    }

    /// The CORS and idempotency rules of the REST API. One area only (`apikeys`).
    pub fn api_hooks(mut self, hooks: ApiHooks) -> Area {
        self.api_hooks = Some(hooks);
        self
    }

    /// `GET` and `PUT /api/v1/settings/{id}` give and save these settings, by key. All keys are office
    /// settings, or all are settings of the person. For an office page a person needs `changed_by` of
    /// every key.
    pub fn settings_page(mut self, id: &'static str, keys: &'static [&'static str]) -> Area {
        self.pages.push((id, keys));
        self
    }

    /// The area that keeps the second step of sign-in. One area only.
    pub fn second_step(mut self, check: SecondStep) -> Area {
        self.second_step = Some(check);
        self
    }

    /// The module that switches the routes of this area on and off (see `MODULES`).
    pub fn module(mut self, id: &'static str) -> Area {
        self.module = Some(id);
        self
    }

    pub fn routes(mut self, f: impl FnOnce(&mut Routes) -> &mut Routes) -> Area {
        f(&mut self.routes);
        self
    }

    pub fn permission(mut self, permission: Permission) -> Area {
        self.permissions.push(permission);
        self
    }

    pub fn settings(mut self, list: &[Setting]) -> Area {
        self.settings.extend_from_slice(list);
        self
    }

    pub fn job(mut self, job: Job) -> Area {
        self.jobs.push(job);
        self
    }

    pub fn events(mut self, names: &[&'static str]) -> Area {
        self.events.extend_from_slice(names);
        self
    }

    /// JSON keys of this area that show a price or an amount. Hidden without `see_prices`, in the replies
    /// of every area: a price key name is a price everywhere.
    pub fn price_keys(mut self, keys: &[&'static str]) -> Area {
        self.price_keys.extend_from_slice(keys);
        self
    }

    /// JSON keys of this area that show a cost or a profit. Hidden without `see_costs`.
    pub fn cost_keys(mut self, keys: &[&'static str]) -> Area {
        self.cost_keys.extend_from_slice(keys);
        self
    }

    /// Runs after a commit, for events with this name (`"invoice.paid"`, `"invoice.*"`, `"*"`). It may run
    /// more than once for one event.
    pub fn listen<F, Fut>(mut self, pattern: &'static str, run: F) -> Area
    where
        F: Fn(App, Event) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = Result<()>> + Send + 'static,
    {
        let same = self
            .listeners
            .iter()
            .filter(|l| l.pattern == pattern)
            .count();
        let name = match same {
            0 => format!("{}:{pattern}", self.name),
            n => format!("{}:{pattern}#{}", self.name, n + 1),
        };
        self.listeners.push(Listener {
            pattern,
            name,
            run: Arc::new(move |app, e| Box::pin(run(app, e))),
        });
        self
    }
}

/// Keys whose meaning is the same everywhere; hidden in the reply of every area.
const ALWAYS_PRICE: [&str; 6] = [
    "hourly_rate",
    "billable_rate",
    "default_hourly_rate",
    "unit_price",
    "billable_amount",
    "budget_amount",
];
const ALWAYS_COST: [&str; 4] = ["cost_rate", "cost_amount", "labor_cost", "cost_per_hour"];

/// A path without the names of its parameters: `/a/{id}/b` and `/a/{x}/b` are the same door.
fn shape(path: &str) -> String {
    path.split('/')
        .map(|part| if part.starts_with('{') { "{}" } else { part })
        .collect::<Vec<_>>()
        .join("/")
}

/// Who is told about the events of one area on the live screens.
#[derive(Clone)]
pub(crate) struct EventArea {
    pub module: Option<&'static str>,
    /// The rules of its reading doors. With none, only admins are told.
    pub readers: Vec<Rule>,
}

/// All areas together.
pub struct Registry {
    pub(crate) routes: Vec<(Route, &'static str)>,
    pub permissions: BTreeMap<&'static str, Permission>,
    pub settings: BTreeMap<&'static str, Setting>,
    pub settings_pages: BTreeMap<&'static str, SettingsPage>,
    pub(crate) second_step: Option<SecondStep>,
    pub(crate) jobs: Vec<Job>,
    pub events: BTreeSet<&'static str>,
    pub(crate) listeners: Vec<Listener>,
    pub(crate) event_areas: BTreeMap<&'static str, EventArea>,
    pub(crate) all_price_keys: HashSet<&'static str>,
    pub(crate) all_cost_keys: HashSet<&'static str>,
    pub(crate) settings_columns: HashSet<String>,
    pub(crate) user_columns: HashSet<String>,
    pub(crate) api_hooks: Option<ApiHooks>,
}

impl Registry {
    /// Every job of every area, in the order they were declared.
    pub fn job_list(&self) -> Vec<JobSummary> {
        self.jobs
            .iter()
            .map(|j| JobSummary {
                name: j.name,
                schedule: j.schedule.describe(),
            })
            .collect()
    }

    /// Every price key declared by any area, sorted.
    pub fn price_keys(&self) -> Vec<&'static str> {
        let mut keys: Vec<&'static str> = self.all_price_keys.iter().copied().collect();
        keys.sort_unstable();
        keys
    }

    /// Every cost key declared by any area, sorted.
    pub fn cost_keys(&self) -> Vec<&'static str> {
        let mut keys: Vec<&'static str> = self.all_cost_keys.iter().copied().collect();
        keys.sort_unstable();
        keys
    }

    /// Puts the areas together. A mistake in a declaration is an error here, at the start and in every test.
    /// Every double declaration is collected, so one message names all of them.
    pub(crate) fn build(areas: Vec<Area>) -> Result<Registry, String> {
        let mut r = Registry {
            routes: Vec::new(),
            permissions: BTreeMap::new(),
            settings: BTreeMap::new(),
            settings_pages: BTreeMap::new(),
            second_step: None,
            jobs: Vec::new(),
            events: BTreeSet::new(),
            listeners: Vec::new(),
            event_areas: BTreeMap::new(),
            all_price_keys: ALWAYS_PRICE.into(),
            all_cost_keys: ALWAYS_COST.into(),
            settings_columns: HashSet::new(),
            user_columns: HashSet::new(),
            api_hooks: None,
        };
        for (name, description, category) in crate::seed_data::PERMISSIONS.iter().copied() {
            r.permissions.insert(
                name,
                Permission {
                    name,
                    description,
                    category,
                    roles: &[],
                },
            );
        }
        let mut errors: Vec<String> = Vec::new();
        let mut route_owner: std::collections::HashMap<(&'static str, String), &'static str> =
            std::collections::HashMap::new();
        let mut permission_owner: std::collections::HashMap<&'static str, &'static str> =
            std::collections::HashMap::new();
        let mut setting_owner: std::collections::HashMap<&'static str, &'static str> =
            std::collections::HashMap::new();
        let mut page_owner: std::collections::HashMap<&'static str, &'static str> =
            std::collections::HashMap::new();
        let mut job_owner: std::collections::HashMap<&'static str, &'static str> =
            std::collections::HashMap::new();
        let mut event_owner: std::collections::HashMap<&'static str, &'static str> =
            std::collections::HashMap::new();
        let mut used = Vec::new();
        let of_areas: HashSet<(&str, &str)> = areas
            .iter()
            .flat_map(|a| a.routes.0.iter())
            .filter(|route| !route.stand_in)
            .map(|route| (route.method, route.path))
            .collect();
        for area in areas {
            let name = area.name;
            for p in area.permissions {
                if let Some(first) = permission_owner.get(p.name) {
                    errors.push(format!(
                        "{name}: permission {} is declared twice (also in {first})",
                        p.name
                    ));
                    continue;
                }
                if r.permissions.insert(p.name, p).is_some() {
                    errors.push(format!("{name}: permission {} is declared twice", p.name));
                } else {
                    permission_owner.insert(p.name, name);
                }
            }
            for s in area.settings {
                if let Some(first) = setting_owner.get(s.key) {
                    errors.push(format!(
                        "{name}: setting {} is declared twice (also in {first})",
                        s.key
                    ));
                    continue;
                }
                if r.settings.contains_key(s.key) {
                    errors.push(format!("{name}: setting {} is declared twice", s.key));
                } else {
                    r.settings.insert(s.key, s);
                    setting_owner.insert(s.key, name);
                }
                used.push((name, Rule::Permission(s.changed_by)));
            }
            for (id, keys) in area.pages {
                if let Some(first) = page_owner.get(id) {
                    errors.push(format!(
                        "{name}: settings page {id} is declared twice (also in {first})"
                    ));
                    continue;
                }
                let page = SettingsPage {
                    id,
                    keys,
                    module: area.module,
                };
                r.settings_pages.insert(id, page);
                page_owner.insert(id, name);
            }
            if let Some(check) = area.second_step
                && r.second_step.replace(check).is_some()
            {
                errors.push(format!(
                    "{name}: the second step of sign-in is declared twice"
                ));
            }
            if let Some(hooks) = area.api_hooks
                && r.api_hooks.replace(hooks).is_some()
            {
                errors.push(format!("{name}: the API hooks are declared twice"));
            }
            for job in area.jobs {
                if let Some(first) = job_owner.get(job.name) {
                    errors.push(format!(
                        "{name}: job {} is declared twice (also in {first})",
                        job.name
                    ));
                    continue;
                }
                job_owner.insert(job.name, name);
                r.jobs.push(job);
            }
            // Who may use the area: who may read one of its doors.
            let readers = EventArea {
                module: area.module,
                readers: area
                    .routes
                    .0
                    .iter()
                    .filter(|x| x.method == "GET")
                    .map(|x| x.need.rule)
                    .collect(),
            };
            for e in area.events {
                if let Some(first) = event_owner.get(e) {
                    errors.push(format!(
                        "{name}: event {e} is declared twice (also in {first})"
                    ));
                    continue;
                }
                r.event_areas.insert(e, readers.clone());
                event_owner.insert(e, name);
                r.events.insert(e);
            }
            r.listeners.extend(area.listeners);
            r.all_price_keys.extend(&area.price_keys);
            r.all_cost_keys.extend(&area.cost_keys);
            for mut route in area.routes.0 {
                if route.stand_in && of_areas.contains(&(route.method, route.path)) {
                    continue;
                }
                route.need.module = route.need.module.or(area.module);
                if let Some(first) = route_owner.get(&(route.method, shape(route.path))) {
                    errors.push(format!(
                        "{name}: {} {} is declared twice (also in {first})",
                        route.method, route.path
                    ));
                    continue;
                }
                if !route.path.starts_with('/') {
                    errors.push(format!("{name}: {} must start with /", route.path));
                    continue;
                }
                if let Some(id) = route.need.module
                    && module(id).is_none()
                {
                    errors.push(format!("{name}: there is no module {id}"));
                    continue;
                }
                route_owner.insert((route.method, shape(route.path)), name);
                used.push((name, route.need.rule));
                r.routes.push((route, name));
            }
        }
        for page in r.settings_pages.values() {
            let found: Vec<_> = page.keys.iter().filter_map(|k| r.settings.get(k)).collect();
            if found.len() != page.keys.len()
                || found.is_empty()
                || found.iter().any(|s| s.person != found[0].person)
            {
                errors.push(format!(
                    "settings page {}: the keys must be declared settings, all of the office or all of a person",
                    page.id
                ));
            }
        }
        // A route that names keys that stay visible may only name price keys, and only on a door
        // that is not open to the public.
        for (route, area) in &r.routes {
            for key in route.need.shows {
                if !r.all_price_keys.contains(*key) {
                    errors.push(format!(
                        "{area}: {} {} shows {key}, which is not a price key",
                        route.method, route.path
                    ));
                }
            }
            if !route.need.shows.is_empty() && matches!(route.need.rule, Rule::Public(_)) {
                errors.push(format!(
                    "{area}: {} {} is public and cannot show prices",
                    route.method, route.path
                ));
            }
            for key in route.need.takes {
                if !r.all_price_keys.contains(*key) && !r.all_cost_keys.contains(*key) {
                    errors.push(format!(
                        "{area}: {} {} takes {key}, which is not a price or cost key",
                        route.method, route.path
                    ));
                }
            }
            if !route.need.takes.is_empty() && matches!(route.need.rule, Rule::Public(_)) {
                errors.push(format!(
                    "{area}: {} {} is public and cannot take prices",
                    route.method, route.path
                ));
            }
        }
        for (area, rule) in used {
            let wanted: &[&str] = match &rule {
                Rule::Permission(p) => std::slice::from_ref(p),
                Rule::AnyPermission(list) => list,
                Rule::AdminOrPermission(p) => std::slice::from_ref(p),
                _ => &[],
            };
            for p in wanted.iter().filter(|p| !r.permissions.contains_key(**p)) {
                errors.push(format!("{area}: there is no permission {p}"));
            }
        }
        if !errors.is_empty() {
            return Err(errors.join("\n"));
        }
        Ok(r)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn door() {}

    async fn job(_: App) -> Result<()> {
        Ok(())
    }

    fn fails(area: Area) -> String {
        Registry::build(vec![area]).map(|_| ()).unwrap_err()
    }

    #[test]
    fn every_double_is_named_in_one_message() {
        let permission = Permission {
            name: "same_perm",
            description: "same",
            category: "test",
            roles: &[],
        };
        let area = |name| {
            Area::new(name)
                .routes(|r| r.get("/same", Need::signed_in(), door))
                .permission(permission)
                .settings(&[Setting::bool("same_setting", true, "same")])
                .settings_page("same_page", &["same_setting"])
                .job(Job::every("same_job", 60, job))
                .events(&["same.event"])
        };
        let err = match Registry::build(vec![area("alpha"), area("beta")]) {
            Ok(_) => panic!("the doubles must stop the build"),
            Err(err) => err,
        };
        for needle in [
            "GET /same",
            "permission same_perm",
            "setting same_setting",
            "settings page same_page",
            "job same_job",
            "event same.event",
            "alpha",
            "beta",
        ] {
            assert!(err.contains(needle), "missing {needle:?} in:\n{err}");
        }
    }

    #[test]
    fn a_wrong_declaration_stops_the_start() {
        assert!(
            fails(Area::new("a").routes(|r| r.get("/x", Need::perm("no_such"), door)))
                .contains("no_such")
        );
        assert!(
            fails(
                Area::new("a")
                    .module("nope")
                    .routes(|r| r.get("/x", Need::signed_in(), door))
            )
            .contains("nope")
        );
        assert!(
            fails(
                Area::new("a").routes(|r| r.get("/x", Need::signed_in(), door).get(
                    "/x",
                    Need::admin(),
                    door
                ))
            )
            .contains("twice")
        );
        assert!(
            Registry::build(vec![Area::new("a").routes(|r| r.get(
                "/x",
                Need::perm("view_projects"),
                door
            ))])
            .is_ok()
        );
        // A shown key must be a price key of an area, and an open door cannot show prices.
        assert!(
            fails(Area::new("a").routes(|r| r.get(
                "/x",
                Need::signed_in().shows(&["amount"]),
                door
            )))
            .contains("amount")
        );
        assert!(
            Registry::build(vec![
                Area::new("a").price_keys(&["amount"]).routes(|r| r.get(
                    "/x",
                    Need::signed_in().shows(&["amount"]),
                    door
                ))
            ])
            .is_ok()
        );
        assert!(
            fails(Area::new("a").price_keys(&["amount"]).routes(|r| r.get(
                "/x",
                Need::public("open").shows(&["amount"]),
                door
            )))
            .contains("public")
        );
        // A taken key must be a price or cost key, and an open door cannot take prices.
        assert!(
            fails(Area::new("a").routes(|r| r.post(
                "/x",
                Need::signed_in().takes(&["amount"]),
                door
            )))
            .contains("amount")
        );
        assert!(
            Registry::build(vec![
                Area::new("a").cost_keys(&["margin"]).routes(|r| r.post(
                    "/x",
                    Need::signed_in().takes(&["margin"]),
                    door
                ))
            ])
            .is_ok()
        );
        assert!(
            fails(Area::new("a").price_keys(&["amount"]).routes(|r| r.post(
                "/x",
                Need::public("open").takes(&["amount"]),
                door
            )))
            .contains("public")
        );
    }
}
