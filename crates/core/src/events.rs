//! Events written by `tx.event` go to the listeners and to the live screens after the commit. An event
//! stays in the database until every listener took it, so nothing is lost when the program stops.

use std::future::Future;

use rusqlite::OptionalExtension;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use ts_rs::TS;

use crate::app::App;
use crate::auth;
use crate::db::Reader;
use crate::error::{Error, Result};
use crate::modules;
use crate::registry::{Listener, Rule};
use crate::time::Instant;

#[derive(Debug, Clone)]
pub struct Event {
    pub id: i64,
    pub name: String,
    pub payload: Value,
    pub actor_id: Option<i64>,
    pub at: Instant,
}

/// What a screen is told: `{"event": name, "data": {"id": ..}}`. Never the whole payload, which may hold
/// what this person must not see.
#[derive(Debug, Clone, Serialize)]
pub struct LiveMessage {
    pub event: String,
    pub data: Value,
}

/// Who is told on the live screens, beyond "may use the area of the event". Every part that is set
/// must hold. The message itself is only the name and the id.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Audience {
    permission: Option<String>,
    user_id: Option<i64>,
    or_permission: Option<String>,
    project_id: Option<i64>,
    client_id: Option<i64>,
}

impl Audience {
    pub fn new() -> Audience {
        Audience::default()
    }

    /// Only people with this permission.
    pub fn permission(mut self, name: &str) -> Audience {
        self.permission = Some(name.to_owned());
        self
    }

    /// Only this person (and, with [`Audience::or_can`], those who see the rows of all).
    pub fn user(mut self, id: i64) -> Audience {
        self.user_id = Some(id);
        self
    }

    /// Besides the person of [`Audience::user`], people with this permission.
    pub fn or_can(mut self, permission: &str) -> Audience {
        self.or_permission = Some(permission.to_owned());
        self
    }

    /// Only people who may see this project.
    pub fn project(mut self, id: i64) -> Audience {
        self.project_id = Some(id);
        self
    }

    /// Only people who may see this client.
    pub fn client(mut self, id: i64) -> Audience {
        self.client_id = Some(id);
        self
    }
}

/// What goes to the open live streams.
#[derive(Debug, Clone)]
pub(crate) enum Signal {
    Event {
        message: LiveMessage,
        audience: Audience,
    },
    /// Somebody signed out or may do less: every stream looks at its session again.
    Check,
}

/// Whether this person is told. `None`: the session is over, the stream must end.
pub(crate) fn may_hear(r: &Reader, token: &str, signal: Option<&Signal>) -> Result<Option<bool>> {
    let Some(auth::SessionWho::User { user, .. }) = auth::session_user(r, token)? else {
        // A client session (or an ended session) has no office live stream.
        return Ok(None);
    };
    let must_change: bool = r.query_row(
        "SELECT password_change_required FROM users WHERE id = ?1",
        [user.id],
        |x| x.get(0),
    )?;
    if must_change {
        return Ok(None);
    }
    let Some(Signal::Event { message, audience }) = signal else {
        return Ok(Some(false));
    };
    let Some(area) = r.registry().event_areas.get(message.event.as_str()) else {
        return Ok(Some(false));
    };
    if let Some(module) = area.module {
        let disabled: String = r.setting("disabled_module_ids")?;
        let who = modules::Who {
            is_admin: user.is_admin,
            is_super_admin: user.is_super_admin,
            hidden_by_role: &user.hidden_modules_by_role,
        };
        if !modules::is_enabled(
            module,
            &serde_json::from_str(&disabled).unwrap_or_default(),
            &who,
        ) {
            return Ok(Some(false));
        }
    }
    let uses = user.is_admin
        || area.readers.iter().any(|rule| match rule {
            Rule::SignedIn => true,
            Rule::Permission(p) => user.can(p),
            Rule::AnyPermission(list) => user.can_any(list),
            Rule::AdminOrPermission(p) => user.can(p),
            Rule::Admin | Rule::Public(_) | Rule::Client => false,
        });
    let mut may = uses
        && audience.permission.as_deref().is_none_or(|p| user.can(p))
        && audience.user_id.is_none_or(|id| {
            id == user.id
                || audience
                    .or_permission
                    .as_deref()
                    .is_some_and(|p| user.can(p))
        });
    if may && (audience.project_id.is_some() || audience.client_id.is_some()) {
        let scope = user.scope(r)?;
        may = audience
            .project_id
            .is_none_or(|id| scope.allows_project(id))
            && audience.client_id.is_none_or(|id| scope.allows_client(id));
    }
    Ok(Some(may))
}

/// Whether a client of the client portal is told about an event on the portal live stream: the
/// event belongs to an area with a client door (`Rule::Client`), its module is on, and its audience
/// is that client alone.
pub(crate) fn client_may_hear(
    r: &Reader,
    client_id: i64,
    message: &LiveMessage,
    audience: &Audience,
) -> Result<bool> {
    let Some(area) = r.registry().event_areas.get(message.event.as_str()) else {
        return Ok(false);
    };
    if !area.readers.iter().any(|rule| matches!(rule, Rule::Client)) {
        return Ok(false);
    }
    if let Some(module) = area.module {
        let disabled: String = r.setting("disabled_module_ids")?;
        let who = modules::Who {
            is_admin: false,
            is_super_admin: false,
            hidden_by_role: &[],
        };
        if !modules::is_enabled(
            module,
            &serde_json::from_str(&disabled).unwrap_or_default(),
            &who,
        ) {
            return Ok(false);
        }
    }
    if audience.permission.is_some() || audience.user_id.is_some() || audience.project_id.is_some()
    {
        return Ok(false);
    }
    Ok(audience.client_id == Some(client_id))
}

/// The waits after a failed try, in seconds: growing from seconds to hours, about two days in all.
/// After the last one the event is given up.
const WAITS: [i64; 11] = [
    5, 30, 120, 600, 1800, 3600, 7200, 14_400, 28_800, 57_600, 57_600,
];

/// Runs a listener or a job in its own task, so that a panic in it is a failure like any other and
/// does not end the loop that called it.
pub(crate) async fn contained(
    work: impl Future<Output = Result<()>> + Send + 'static,
) -> Result<()> {
    tokio::spawn(work)
        .await
        .unwrap_or_else(|e| Err(Error::internal(format!("the task stopped: {e}"))))
}

/// Gives new events their list of listeners, and tells the live screens.
async fn take_in(app: &App) -> Result<bool> {
    let new: Vec<(i64, String, i64, i64, Audience)> = app
        .read(|r| {
            let mut q = r.prepare(
                "SELECT id, name, attempts, payload, audience FROM core_events e
                 WHERE done_at IS NULL AND NOT EXISTS (SELECT 1 FROM core_deliveries d WHERE d.event_id = e.id)
                 ORDER BY id LIMIT 100",
            )?;
            let rows = q.query_map([], |x| {
                let audience: Option<String> = x.get(4)?;
                // A value that cannot be read tells nobody.
                let audience = match audience {
                    None => Audience::default(),
                    Some(text) => serde_json::from_str(&text)
                        .unwrap_or_else(|_| Audience::default().user(0)),
                };
                // The live screens only need the id. Payloads may hold a text id or no id at all;
                // neither stops the delivery.
                let payload: String = x.get(3)?;
                let payload: Value = serde_json::from_str(&payload).unwrap_or(Value::Null);
                let row = payload.get("id").and_then(Value::as_i64).unwrap_or(0);
                Ok((x.get(0)?, x.get(1)?, x.get(2)?, row, audience))
            })?;
            Ok(rows.collect::<rusqlite::Result<_>>()?)
        })
        .await?;
    let any = !new.is_empty();
    for (id, name, attempts, row, audience) in new {
        if attempts == 0 {
            app.send_live(Signal::Event {
                message: LiveMessage {
                    event: name.clone(),
                    data: serde_json::json!({ "id": row }),
                },
                audience,
            });
        }
        let listeners: Vec<String> = app
            .registry()
            .listeners
            .iter()
            .filter(|l| l.matches(&name))
            .map(|l| l.name.clone())
            .collect();
        let now = app.now();
        app.write(move |tx| {
            for listener in &listeners {
                tx.execute(
                    "INSERT INTO core_deliveries (event_id, listener) VALUES (?1, ?2)",
                    (id, listener),
                )?;
            }
            tx.execute(
                "UPDATE core_events SET attempts = attempts + 1,
                     done_at = CASE WHEN ?1 THEN ?2 END WHERE id = ?3",
                (listeners.is_empty(), now, id),
            )?;
            Ok(())
        })
        .await?;
    }
    Ok(any)
}

/// The oldest open event of one listener, when its time has come. A later event waits behind it, so
/// that each listener sees the events in their order.
async fn hand_one(app: &App, listener: &Listener) -> Result<bool> {
    let (name, now) = (listener.name.clone(), app.now());
    let next: Option<(Event, i64)> = app
        .read(move |r| {
            Ok(r.query_row(
                "SELECT e.id, e.name, e.payload, e.actor_id, e.created_at, d.attempts, d.next_try_at
                 FROM core_deliveries d JOIN core_events e ON e.id = d.event_id
                 WHERE d.listener = ?1 AND d.done_at IS NULL AND d.given_up_at IS NULL
                 ORDER BY d.event_id LIMIT 1",
                [name],
                |x| {
                    let payload: String = x.get(2)?;
                    let event = Event {
                        id: x.get(0)?,
                        name: x.get(1)?,
                        payload: serde_json::from_str(&payload).unwrap_or(Value::Null),
                        actor_id: x.get(3)?,
                        at: x.get(4)?,
                    };
                    let due: Option<Instant> = x.get(6)?;
                    Ok(due.is_none_or(|t| t <= now).then_some((event, x.get(5)?)))
                },
            )
            .optional()?
            .flatten())
        })
        .await?;
    let Some((event, attempts)) = next else {
        return Ok(false);
    };
    let (run, app_for_it, event_for_it) = (listener.run.clone(), app.clone(), event.clone());
    let failure = contained(async move { run(app_for_it, event_for_it).await })
        .await
        .err()
        .map(|e| {
            tracing::warn!("listener {} failed on {}: {e}", listener.name, event.name);
            e.message
        });
    let (id, name, now) = (event.id, listener.name.clone(), app.now());
    let attempts = usize::try_from(attempts).unwrap_or(usize::MAX);
    app.write(move |tx| {
        let wait = failure.as_ref().and_then(|_| WAITS.get(attempts));
        tx.execute(
            "UPDATE core_deliveries SET attempts = attempts + 1, last_error = ?1,
                 done_at = CASE WHEN ?1 IS NULL THEN ?2 END, next_try_at = ?3,
                 given_up_at = CASE WHEN ?1 IS NOT NULL AND ?3 IS NULL THEN ?2 END
             WHERE event_id = ?4 AND listener = ?5",
            rusqlite::params![failure, now, wait.map(|w| now.add_seconds(*w)), id, name],
        )?;
        finish(tx, id)
    })
    .await?;
    Ok(true)
}

/// Marks the event when every listener took it.
fn finish(tx: &crate::db::Tx, id: i64) -> Result<()> {
    tx.execute(
        "UPDATE core_events SET done_at = ?1 WHERE id = ?2 AND done_at IS NULL
           AND NOT EXISTS (SELECT 1 FROM core_deliveries WHERE event_id = ?2 AND done_at IS NULL)",
        (tx.now(), id),
    )?;
    Ok(())
}

/// Gives waiting events to the listeners. Called by the background task; tests call it through `TestApp`.
pub(crate) async fn dispatch(app: &App) -> Result<()> {
    let _one_at_a_time = app.dispatch_lock().lock().await;
    // A listener that an older version had is not waited for.
    let known: Vec<String> = app
        .registry()
        .listeners
        .iter()
        .map(|l| l.name.clone())
        .collect();
    let known = serde_json::to_string(&known)?;
    app.write(move |tx| {
        let gone: Vec<i64> = {
            let mut q = tx.prepare(
                "UPDATE core_deliveries SET done_at = ?1 WHERE done_at IS NULL
                   AND listener NOT IN (SELECT value FROM json_each(?2)) RETURNING event_id",
            )?;
            q.query_map((tx.now(), known), |x| x.get(0))?
                .collect::<rusqlite::Result<_>>()?
        };
        gone.into_iter().try_for_each(|id| finish(tx, id))
    })
    .await?;
    loop {
        let mut more = take_in(app).await?;
        for listener in &app.registry().listeners {
            if app.stopping() {
                return Ok(());
            }
            more |= hand_one(app, listener).await?;
        }
        if !more {
            return Ok(());
        }
    }
}

/// When the next wait ends, for the background task.
pub(crate) async fn next_try(app: &App) -> Result<Option<Instant>> {
    app.read(|r| {
        Ok(r.query_row(
            "SELECT min(next_try_at) FROM core_deliveries WHERE done_at IS NULL AND given_up_at IS NULL",
            [],
            |x| x.get(0),
        )?)
    })
    .await
}

/// One event that a listener was given up on, for the system page.
#[derive(Debug, Clone, Serialize, TS)]
pub struct FailedEvent {
    pub id: i64,
    pub name: String,
    pub at: Instant,
    pub listener: String,
    pub error: Option<String>,
}

/// What an admin sees about the program itself: the system page shows it.
#[derive(Debug, Clone, Serialize, TS)]
pub struct SystemStatus {
    pub warnings: Vec<String>,
    pub failed_events: Vec<FailedEvent>,
}

/// Events that a listener was given up on, for the system page.
pub(crate) fn given_up(r: &Reader) -> Result<Vec<FailedEvent>> {
    let mut q = r.prepare(
        "SELECT e.id, e.name, e.created_at, d.listener, d.last_error
         FROM core_deliveries d JOIN core_events e ON e.id = d.event_id
         WHERE d.given_up_at IS NOT NULL ORDER BY e.id LIMIT 200",
    )?;
    let rows = q.query_map([], |x| {
        Ok(FailedEvent {
            id: x.get(0)?,
            name: x.get(1)?,
            at: x.get(2)?,
            listener: x.get(3)?,
            error: x.get(4)?,
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

/// "Try again" for a given-up event. `false`: there is none with this id.
pub(crate) fn try_again(tx: &crate::db::Tx, id: i64) -> Result<bool> {
    let changed = tx.execute(
        "UPDATE core_deliveries SET attempts = 0, next_try_at = NULL, given_up_at = NULL
         WHERE event_id = ?1 AND given_up_at IS NOT NULL",
        [id],
    )?;
    Ok(changed > 0)
}
