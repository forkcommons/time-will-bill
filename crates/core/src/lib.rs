//! The base of Time Will Bill. An area crate uses this and nothing else of the program's insides.
//! See `crates/areas/README.md` for how to write an area.

#![forbid(unsafe_code)]

pub mod agent_access;
mod app;
pub mod auth;
pub mod db;
pub mod dec;
pub mod describe;
mod doors;
pub mod error;
pub mod events;
pub mod files;
pub mod hooks;
pub mod http;
pub mod jobs;
pub mod list;
pub mod mail;
mod module_data;
pub mod modules;
mod perf;
mod private;
pub mod push;
pub mod registry;
pub mod seal;
mod seed;
mod seed_data;
pub mod settings;
pub mod table;
#[cfg(any(test, feature = "testing"))]
pub mod testing;
pub mod time;
pub mod types;
pub mod user;
pub mod web;

pub use app::{App, Options, SETUP_LINK_FILE, setup_link_command};

/// The value of `users.two_factor_secret` after a restore without the old secret key: this person
/// still needs the second step and sets it up again after signing in.
pub const TWO_FACTOR_RESET_MARKER: &str = "twb:set-up-two-step-again";
pub use db::{Actor, Change, Db, Reader, Tx};
pub use dec::{Dec4, Dec8, currency_decimals, is_currency, rate_text};
pub use error::{Error, Result};
pub use events::{Audience, Event, FailedEvent, SystemStatus};
pub use hooks::{HookFuture, Hooks, OutsideCall, ReplyHeaders, RequestInfo, ServerError};
pub use list::{Filter, ListQuery, ListSpec, Page, list};
pub use mail::Mail;
pub use registry::{
    Area, BillPayHook, BillPrintHook, Job, JobSummary, LoginCheck, Money, Need, Permission,
    PrintedBill, Routes, Schedule, SecondStep, SettingsPage,
};
pub use settings::Setting;
pub use time::{Clock, Date, Instant, Tz};
pub use user::{Scope, User};
pub use web::{Ctx, Json, Path, Query, Upload};

// For areas, so that all use the same versions.
pub use axum;
pub use rusqlite;
pub use serde_json;
pub use tokio;
pub use ts_rs;
