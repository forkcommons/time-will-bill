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
use crate::hooks::Hooks;
use crate::modules::module;
use crate::settings::Setting;
use crate::time::Date;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Rule {
    Public(&'static str),
    SignedIn,
    /// A signed-in person or a client of the client portal. The handler checks the client.
    Client,
    Admin,
    Permission(&'static str),
    AnyPermission(&'static [&'static str]),
    /// An admin, or a person with this permission.
    AdminOrPermission(&'static str),
}

/// The money inside a file that a door gives (CSV, Excel, PDF, XML, ZIP).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Money {
    /// Prices and amounts: `see_prices`.
    Prices,
    /// What work and goods cost: `see_costs`.
    Costs,
    PricesAndCosts,
}

impl Money {
    pub fn text(self) -> &'static str {
        match self {
            Money::Prices => "prices",
            Money::Costs => "costs",
            Money::PricesAndCosts => "prices and costs",
        }
    }

    /// 403 for a person who may not see what is in the file. A file cannot be filtered after it
    /// is made, so it is refused whole.
    pub fn check(self, user: &crate::user::User) -> crate::error::Result<()> {
        let prices = self != Money::Costs && !user.see_prices();
        let costs = self != Money::Prices && !user.see_costs();
        if !prices && !costs {
            return Ok(());
        }
        let what = if prices { "prices" } else { "costs" };
        Err(crate::error::Error::new(
            axum::http::StatusCode::FORBIDDEN,
            "forbidden",
            format!("You may not see {what}, so this file cannot be downloaded."),
        ))
    }
}

/// Who may use a route. Every route has one.
#[derive(Debug, Clone, Copy)]
pub struct Need {
    pub rule: Rule,
    /// The scope an API key needs. Without one, API keys cannot use the route.
    pub token: Option<&'static str>,
    /// Scopes an API key may have instead (the old `@require_api_token(("read:projects", "read:tasks"))`).
    pub token_any: &'static [&'static str],
    pub module: Option<&'static str>,
    pub(crate) before_setup: bool,
    /// Reply keys that stay visible to a person without `see_prices` on this door. Only for doors
    /// that give the person's own rows or the rows they may approve.
    pub shows: &'static [&'static str],
    /// Price or cost keys that this door still takes from a person without `see_prices` or
    /// `see_costs` (a saved form sends them back, or the person sets a price of an own row).
    /// Every other price or cost key is taken out of the request body before the handler sees it.
    pub takes: &'static [&'static str],
    /// The door gives a file with this money inside: closed to a person without the right. A
    /// client of the client portal and a visitor are not persons here.
    pub file_money: Option<Money>,
    /// The handler asks `Money::check` itself, because the door also gives a client its own file.
    pub file_money_in_handler: bool,
    /// When set, the door handles `Idempotency-Key` for API keys with this scope.
    pub idempotency: Option<&'static str>,
    /// No 20 MB body limit. The handler reads the body itself and limits it.
    pub(crate) streamed_body: bool,
    /// A smaller body limit for this door only. `None` uses the usual 20 MB.
    pub(crate) max_body: Option<usize>,
    /// An open door that never uses the session or an API key: every visitor gets the same reply
    /// as a person who is not signed in.
    pub(crate) no_session: bool,
    /// This door is open to a client of the client portal. Every other door is closed to a client.
    pub client: bool,
}

impl Need {
    const fn new(rule: Rule) -> Self {
        Self {
            rule,
            token: None,
            token_any: &[],
            module: None,
            before_setup: false,
            shows: &[],
            takes: &[],
            file_money: None,
            file_money_in_handler: false,
            idempotency: None,
            streamed_body: false,
            max_body: None,
            no_session: false,
            client: false,
        }
    }

    /// No sign-in. Say why, for the list of open doors. The handler checks what it needs itself.
    pub const fn public(reason: &'static str) -> Self {
        Self::new(Rule::Public(reason))
    }

    pub const fn signed_in() -> Self {
        Self::new(Rule::SignedIn)
    }

    /// A client door: a signed-in person or a client of the client portal. Closed to clients
    /// everywhere else, and opened here only.
    pub const fn client() -> Self {
        let mut need = Self::new(Rule::Client);
        need.client = true;
        need
    }

    /// Also lets a client of the client portal use this door (sign-out, the public portal doors,
    /// the portal API with its client token).
    pub const fn allows_client(mut self) -> Self {
        self.client = true;
        self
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

    /// An API key with any one of these scopes may use the door.
    pub const fn token_any(mut self, scopes: &'static [&'static str]) -> Self {
        self.token_any = scopes;
        self
    }

    /// Does this door take API keys at all?
    pub fn takes_keys(&self) -> bool {
        self.token.is_some() || !self.token_any.is_empty()
    }

    /// Does an API key with these scopes pass the scope check of this door?
    pub fn accepts_scope(&self, scopes: &str) -> bool {
        self.token
            .is_some_and(|s| crate::auth::scope_allows(scopes, s))
            || self
                .token_any
                .iter()
                .any(|s| crate::auth::scope_allows(scopes, s))
    }

    /// Every scope that opens this door, in the order declared.
    pub fn scopes(&self) -> Vec<&'static str> {
        let mut out: Vec<&'static str> = self.token.into_iter().collect();
        out.extend(self.token_any.iter().copied());
        out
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

    /// The door gives a file with prices or costs inside. Core answers 403 to a person without
    /// `see_prices` / `see_costs`, before the handler runs.
    pub const fn file_money(mut self, money: Money) -> Self {
        self.file_money = Some(money);
        self
    }

    /// As [`Need::file_money`], for a door that a person with portal access may also use to get the
    /// client's own file: the handler calls `Money::check` for the office's view.
    pub const fn file_money_in_handler(mut self, money: Money) -> Self {
        self.file_money = Some(money);
        self.file_money_in_handler = true;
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

    /// This door takes a body of at most this many bytes, instead of the usual 20 MB.
    /// Used for public sign-in doors that read a small XML answer.
    pub const fn body_limit(mut self, bytes: usize) -> Self {
        self.max_body = Some(bytes);
        self
    }

    /// An open door that is read without the session: a signed-in visitor sees exactly what a
    /// visitor without a session sees. Only for doors that are open to the public.
    pub const fn without_session(mut self) -> Self {
        self.no_session = true;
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

/// What another way of signing in (LDAP) says about a name and password given to `POST /api/v1/auth/login`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LoginCheck {
    /// Not this way: the base checks the password as usual.
    NotHandled,
    /// This way handles the name and refuses it: no local sign-in.
    Refused,
    /// The outside service checked the password: this is the person.
    Verified(i64),
}

pub type LoginCheckFuture = Pin<Box<dyn Future<Output = Result<LoginCheck>> + Send>>;
/// `(app, username, password, local user whose local password matched, that password matched)`.
pub type LoginCheckHook = fn(App, String, String, Option<i64>, bool) -> LoginCheckFuture;

pub type LogoutFuture = Pin<Box<dyn Future<Output = Result<Option<String>>> + Send>>;
/// The address of the sign-in service to sign out of too, when it has one.
pub type LogoutTarget = fn(App) -> LogoutFuture;

/// A note for the person after saved hours (the overwork note of the belgium area).
pub type SaveNote = fn(&Tx, i64, Date) -> Result<Option<serde_json::Value>>;
/// Called after a settings page is saved: `(tx, page id, what was sent)`.
pub type SettingsSaved = fn(&Tx, &str, &serde_json::Map<String, serde_json::Value>) -> Result<()>;

/// One step another area adds inside the transaction of a project delete: `(tx, project id)`.
/// The `tasks` area deletes the tasks and milestones; the `chat` area clears its project channel.
pub type ProjectDelete = fn(&Tx, i64) -> Result<()>;

#[derive(Clone, Copy)]
pub(crate) struct ProjectDeleteHook {
    pub name: &'static str,
    pub run: ProjectDelete,
}

impl ProjectDeleteHook {
    pub fn matches(&self, name: &str) -> bool {
        match self.name.strip_suffix('*') {
            Some(start) => name.starts_with(start),
            None => name == self.name,
        }
    }
}
/// One step another area adds inside the transaction of a project copy:
/// `(tx, source project id, new project id, actor id)`.
pub type ProjectCopy = fn(&Tx, i64, i64, i64) -> Result<()>;

/// A listener that runs inside the transaction of another area, when it calls `Tx::in_tx` with
/// this name (or pattern ending `*`). The value it answers is handed back to the caller.
pub type InTxListener = fn(&Tx, &serde_json::Value) -> Result<serde_json::Value>;

/// One chat completion through the office AI helper.
#[derive(Debug, Clone)]
pub struct AiPrompt {
    pub messages: serde_json::Value,
    pub max_tokens: u32,
}
pub type AiCompleteFuture = Pin<Box<dyn Future<Output = Result<String>> + Send>>;
/// `(app, prompt)`: sends the prompt to the configured provider and gives the reply text.
/// An error keeps its stable code (`ai_disabled`, `ai_not_configured`, `ai_missing_api_key`,
/// `ai_timeout`, `ai_unreachable`, `ai_provider_error`, `ai_invalid_response`).
pub type AiComplete = Arc<dyn Fn(App, AiPrompt) -> AiCompleteFuture + Send + Sync>;

/// The one AI helper of the office, from the `ai` area. Other areas call it through the
/// registry, so chat, the project forecast and the AI doors use the same provider call.
#[derive(Clone)]
pub struct AiHook {
    /// `LLMService().is_enabled()`: is the helper switched on?
    pub is_enabled: fn(&crate::db::Reader) -> Result<bool>,
    /// `ensure_enabled`: `ai_disabled`, `ai_not_configured` or `ai_missing_api_key`.
    pub check_ready: fn(&crate::db::Reader) -> Result<()>,
    /// The public provider settings (no secret key), as the old `public_dict`.
    pub public_dict: fn(&crate::db::Reader) -> Result<serde_json::Value>,
    /// The office system prompt and context limit.
    pub system_prompt: fn(&crate::db::Reader) -> Result<String>,
    pub context_limit: fn(&crate::db::Reader) -> Result<i64>,
    /// One chat completion, after the enabled, configured and key checks.
    pub complete: AiComplete,
}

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

#[derive(Clone, Copy)]
pub(crate) struct InTxHook {
    pub pattern: &'static str,
    pub run: InTxListener,
}

impl InTxHook {
    pub fn matches(&self, name: &str) -> bool {
        match self.pattern.strip_suffix('*') {
            Some(start) => name.starts_with(start),
            None => name == self.pattern,
        }
    }
}

/// A finished bill PDF made by the design area's hook.
#[derive(Clone, Debug)]
pub struct PrintedBill {
    pub bytes: Vec<u8>,
    pub number: String,
    pub not_attached: Vec<String>,
}

/// Future of [`BillPrintHook::render`].
pub type PrintedFuture = Pin<Box<dyn Future<Output = Result<PrintedBill>> + Send>>;

/// Freezes a bill's design when it leaves draft: `(reference, version_id)`, or `None` when frozen.
pub type BillFreeze =
    Arc<dyn Fn(&crate::db::Reader, i64) -> Result<Option<(String, Option<i64>)>> + Send + Sync>;
/// Prints a bill: program, bill id, page size, whether it goes out now.
pub type BillRender = Arc<dyn Fn(App, i64, String, bool) -> PrintedFuture + Send + Sync>;

/// What the `design` area adds to `bills`: printing a bill with its chosen template and
/// freezing that template when the bill leaves draft. `bills` calls it through the registry
/// so the two areas keep their own layer.
#[derive(Clone)]
pub struct BillPrintHook {
    /// `(reference, version_id)` to freeze on a bill leaving draft, or `None` when frozen.
    pub freeze: BillFreeze,
    /// Print the bill with the template it resolves to now.
    pub render: BillRender,
}

/// The online payment gateways a public bill page shows a Pay button for: `(provider, name)`.
pub type BillGateways =
    Arc<dyn Fn(&crate::db::Reader) -> Result<Vec<(String, String)>> + Send + Sync>;

/// What the `onlinepay` area adds to `bills`: the active gateways of the private bill page.
/// `bills` calls it through the registry so the two areas keep their own layer.
#[derive(Clone)]
pub struct BillPayHook {
    pub gateways: BillGateways,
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
    bill_print: Option<BillPrintHook>,
    bill_pay: Option<BillPayHook>,
    hooks: Option<Hooks>,
    login_check: Option<LoginCheckHook>,
    logout_target: Option<LogoutTarget>,
    save_note: Option<SaveNote>,
    settings_saved: Option<SettingsSaved>,
    project_deletes: Vec<ProjectDeleteHook>,
    project_copies: Vec<ProjectCopy>,
    in_tx: Vec<InTxHook>,
    ai: Option<AiHook>,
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
            bill_print: None,
            bill_pay: None,
            hooks: None,
            login_check: None,
            logout_target: None,
            save_note: None,
            settings_saved: None,
            project_deletes: Vec::new(),
            project_copies: Vec::new(),
            in_tx: Vec::new(),
            ai: None,
        }
    }

    /// A listener that runs inside the transaction of an area below this one, when that area calls
    /// `Tx::in_tx` with this name. For writes upward in the line order (ARCHITECTURE.md line 24).
    /// The listener runs once per call and is not retried. A failure fails the whole write, so
    /// nothing is left half done. A call with no listener fails the write.
    pub fn on_in_tx(mut self, pattern: &'static str, run: InTxListener) -> Area {
        self.in_tx.push(InTxHook { pattern, run });
        self
    }

    /// A named step inside the transaction of a project delete (tasks, milestones, chat channel,
    /// bills, comments, stock). A project delete fails when a step it calls has no listener.
    pub fn project_delete(mut self, name: &'static str, step: ProjectDelete) -> Area {
        self.project_deletes
            .push(ProjectDeleteHook { name, run: step });
        self
    }

    /// A step inside the transaction of a project copy (tasks and their assignees).
    pub fn project_copy(mut self, step: ProjectCopy) -> Area {
        self.project_copies.push(step);
        self
    }

    /// The office AI helper (`ai` area, one area only).
    pub fn ai(mut self, hook: AiHook) -> Area {
        self.ai = Some(hook);
        self
    }

    /// The CORS and idempotency rules of the REST API. One area only (`apikeys`).
    pub fn api_hooks(mut self, hooks: ApiHooks) -> Area {
        self.api_hooks = Some(hooks);
        self
    }

    /// Printing a bill and freezing its design when it leaves draft. One area only (`design`).
    pub fn bill_print(mut self, hook: BillPrintHook) -> Area {
        self.bill_print = Some(hook);
        self
    }

    /// The gateways of a public bill page. One area only (`onlinepay`).
    pub fn bill_pay(mut self, hook: BillPayHook) -> Area {
        self.bill_pay = Some(hook);
        self
    }

    /// Hooks that run after a request, after a server error, after an outside call, before a
    /// reply (headers) and on a clean stop. One area only (`monitoring`).
    pub fn hooks(mut self, hooks: Hooks) -> Area {
        self.hooks = Some(hooks);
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

    /// The area that checks passwords of another sign-in service (LDAP) at `POST /api/v1/auth/login`.
    /// One area only.
    pub fn login_check(mut self, check: LoginCheckHook) -> Area {
        self.login_check = Some(check);
        self
    }

    /// The sign-in service to sign out of too (OIDC end session). One area only.
    pub fn logout_target(mut self, target: LogoutTarget) -> Area {
        self.logout_target = Some(target);
        self
    }

    /// A note for the person after saved hours. One area only.
    pub fn save_note(mut self, note: SaveNote) -> Area {
        self.save_note = Some(note);
        self
    }

    /// Runs after a settings page is saved. One area only.
    pub fn settings_saved(mut self, hook: SettingsSaved) -> Area {
        self.settings_saved = Some(hook);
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
    pub(crate) login_check: Option<LoginCheckHook>,
    pub(crate) logout_target: Option<LogoutTarget>,
    pub(crate) save_note: Option<SaveNote>,
    pub(crate) settings_saved: Option<SettingsSaved>,
    pub(crate) jobs: Vec<Job>,
    pub events: BTreeSet<&'static str>,
    pub(crate) listeners: Vec<Listener>,
    pub(crate) event_areas: BTreeMap<&'static str, EventArea>,
    pub(crate) all_price_keys: HashSet<&'static str>,
    pub(crate) all_cost_keys: HashSet<&'static str>,
    pub(crate) settings_columns: HashSet<String>,
    pub(crate) user_columns: HashSet<String>,
    pub(crate) api_hooks: Option<ApiHooks>,
    pub(crate) bill_print: Option<BillPrintHook>,
    pub(crate) bill_pay: Option<BillPayHook>,
    pub(crate) hooks: Option<Hooks>,
    pub(crate) project_deletes: Vec<ProjectDeleteHook>,
    pub(crate) project_copies: Vec<ProjectCopy>,
    pub(crate) in_tx: Vec<InTxHook>,
    ai: Option<AiHook>,
}

impl Registry {
    /// The steps other areas added inside a project delete transaction.
    pub(crate) fn project_delete_hooks(&self) -> &[ProjectDeleteHook] {
        &self.project_deletes
    }

    /// The steps other areas added inside a project copy transaction.
    pub fn project_copies(&self) -> &[ProjectCopy] {
        &self.project_copies
    }

    /// The listeners that run inside the transaction of another area (`Tx::in_tx`).
    pub(crate) fn in_tx_listeners(&self) -> &[InTxHook] {
        &self.in_tx
    }

    /// Does a listener of an area match this `Tx::in_tx` name?
    pub fn has_in_tx_listener(&self, name: &str) -> bool {
        self.in_tx.iter().any(|listener| listener.matches(name))
    }

    /// Does an area add a step for this `Tx::project_delete` name?
    pub fn has_project_delete_hook(&self, name: &str) -> bool {
        self.project_deletes.iter().any(|hook| hook.matches(name))
    }

    /// The office AI helper, when the `ai` area is part of the program.
    pub fn ai(&self) -> Option<&AiHook> {
        self.ai.as_ref()
    }

    /// The bill printing hook of the design area, when that area is part of the program.
    pub fn bill_print(&self) -> Option<&BillPrintHook> {
        self.bill_print.as_ref()
    }

    /// The public bill page payment hook of the onlinepay area, when that area is part of the program.
    pub fn bill_pay(&self) -> Option<&BillPayHook> {
        self.bill_pay.as_ref()
    }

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

    /// The note after saved hours, when an area declared one.
    pub fn save_note(&self) -> Option<SaveNote> {
        self.save_note
    }

    /// The hook after a settings page was saved, when an area declared one.
    pub fn settings_saved(&self) -> Option<SettingsSaved> {
        self.settings_saved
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
            login_check: None,
            logout_target: None,
            save_note: None,
            settings_saved: None,
            jobs: Vec::new(),
            events: BTreeSet::new(),
            listeners: Vec::new(),
            event_areas: BTreeMap::new(),
            all_price_keys: ALWAYS_PRICE.into(),
            all_cost_keys: ALWAYS_COST.into(),
            settings_columns: HashSet::new(),
            user_columns: HashSet::new(),
            api_hooks: None,
            bill_print: None,
            bill_pay: None,
            hooks: None,
            project_deletes: Vec::new(),
            project_copies: Vec::new(),
            in_tx: Vec::new(),
            ai: None,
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
            if let Some(hook) = area.bill_print
                && r.bill_print.replace(hook).is_some()
            {
                errors.push(format!("{name}: the bill printing hook is declared twice"));
            }
            if let Some(hook) = area.bill_pay
                && r.bill_pay.replace(hook).is_some()
            {
                errors.push(format!("{name}: the bill pay hook is declared twice"));
            }
            if let Some(hooks) = area.hooks {
                if hooks.is_empty() {
                    errors.push(format!("{name}: the hooks are declared with none set"));
                } else if r.hooks.replace(hooks).is_some() {
                    errors.push(format!("{name}: the hooks are declared twice"));
                }
            }
            if let Some(check) = area.login_check
                && r.login_check.replace(check).is_some()
            {
                errors.push(format!("{name}: the sign-in check is declared twice"));
            }
            if let Some(target) = area.logout_target
                && r.logout_target.replace(target).is_some()
            {
                errors.push(format!("{name}: the sign-out target is declared twice"));
            }
            if let Some(note) = area.save_note
                && r.save_note.replace(note).is_some()
            {
                errors.push(format!("{name}: the saved-hours note is declared twice"));
            }
            if let Some(hook) = area.settings_saved
                && r.settings_saved.replace(hook).is_some()
            {
                errors.push(format!("{name}: the settings-saved hook is declared twice"));
            }
            if let Some(hook) = area.ai
                && r.ai.replace(hook).is_some()
            {
                errors.push(format!("{name}: the AI hook is declared twice"));
            }
            r.project_deletes.extend(area.project_deletes);
            r.project_copies.extend(area.project_copies);
            r.in_tx.extend(area.in_tx);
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
            if route.need.no_session && !matches!(route.need.rule, Rule::Public(_)) {
                errors.push(format!(
                    "{area}: {} {} is read without the session but is not public",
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

    fn stop_hook(_: &App) -> crate::hooks::HookFuture {
        Box::pin(async { Ok(()) })
    }

    #[test]
    fn hooks_are_declared_by_one_area_and_never_empty() {
        let hooks = || crate::hooks::Hooks {
            stop: Some(stop_hook),
            ..Default::default()
        };
        assert!(Registry::build(vec![Area::new("a").hooks(hooks())]).is_ok());
        let err = match Registry::build(vec![
            Area::new("alpha").hooks(hooks()),
            Area::new("beta").hooks(hooks()),
        ]) {
            Ok(_) => panic!("two areas with hooks must stop the build"),
            Err(err) => err,
        };
        assert!(err.contains("beta"), "{err}");
        assert!(err.contains("hooks are declared twice"), "{err}");
        let empty =
            match Registry::build(vec![Area::new("a").hooks(crate::hooks::Hooks::default())]) {
                Ok(_) => panic!("hooks with none set are a mistake"),
                Err(err) => err,
            };
        assert!(empty.contains("none set"), "{empty}");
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
