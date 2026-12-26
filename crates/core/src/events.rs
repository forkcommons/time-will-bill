//! Events written by `tx.event` go to the listeners and to the live screens after the commit. An event
//! stays in the database until every listener took it, so nothing is lost when the program stops.

use std::future::Future;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::app::App;
use crate::auth;
use crate::db::Reader;
use crate::modules;
use crate::registry::Rule;
use crate::error::{Error, Result};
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
    let Some((user, _)) = auth::session_user(r, token)? else {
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
        if !modules::is_enabled(module, &serde_json::from_str(&disabled).unwrap_or_default(), &who) {
            return Ok(Some(false));
        }
    }
    let uses = user.is_admin
        || area.readers.iter().any(|rule| match rule {
            Rule::SignedIn => true,
            Rule::Permission(p) => user.can(p),
            Rule::AnyPermission(list) => user.can_any(list),
            Rule::Admin | Rule::Public(_) => false,
        });
    let mut may = uses
        && audience.permission.as_deref().is_none_or(|p| user.can(p))
        && audience.user_id.is_none_or(|id| {
            id == user.id || audience.or_permission.as_deref().is_some_and(|p| user.can(p))
        });
    if may && (audience.project_id.is_some() || audience.client_id.is_some()) {
        let scope = user.scope(r)?;
        may = audience.project_id.is_none_or(|id| scope.allows_project(id))
            && audience.client_id.is_none_or(|id| scope.allows_client(id));
    }
    Ok(Some(may))
}

const MAX_ATTEMPTS: i64 = 5;

/// Runs a listener or a job in its own task, so that a panic in it is a failure like any other and
/// does not end the loop that called it.
pub(crate) async fn contained(work: impl Future<Output = Result<()>> + Send + 'static) -> Result<()> {
    tokio::spawn(work)
        .await
        .unwrap_or_else(|e| Err(Error::internal(format!("the task stopped: {e}"))))
}

/// Gives waiting events to the listeners. Called by the background task; tests call it through `TestApp`.
pub(crate) async fn dispatch(app: &App) -> Result<()> {
    let _one_at_a_time = app.dispatch_lock().lock().await;
    let mut after = 0;
    loop {
        let batch: Vec<(Event, i64, Audience)> = app
            .read(move |r| {
                let mut q = r.prepare(
                    "SELECT id, name, payload, actor_id, created_at, attempts, audience FROM core_events
                     WHERE done_at IS NULL AND id > ?1 AND attempts < ?2 ORDER BY id LIMIT 100",
                )?;
                let rows = q.query_map((after, MAX_ATTEMPTS), |x| {
                    let payload: String = x.get(2)?;
                    let event = Event {
                        id: x.get(0)?,
                        name: x.get(1)?,
                        payload: serde_json::from_str(&payload).unwrap_or(Value::Null),
                        actor_id: x.get(3)?,
                        at: x.get(4)?,
                    };
                    let audience: Option<String> = x.get(6)?;
                    // A value that cannot be read tells nobody.
                    let audience = match audience {
                        None => Audience::default(),
                        Some(text) => serde_json::from_str(&text)
                            .unwrap_or_else(|_| Audience::default().user(0)),
                    };
                    Ok((event, x.get(5)?, audience))
                })?;
                Ok(rows.collect::<rusqlite::Result<_>>()?)
            })
            .await?;
        if batch.is_empty() {
            return Ok(());
        }
        for (event, attempts, audience) in batch {
            after = event.id;
            if attempts == 0 {
                app.send_live(Signal::Event {
                    message: LiveMessage {
                        event: event.name.clone(),
                        data: serde_json::json!({ "id": event.payload["id"].as_i64() }),
                    },
                    audience,
                });
            }
            let mut failure = None;
            for listener in app
                .registry()
                .listeners
                .iter()
                .filter(|l| l.matches(&event.name))
            {
                let (run, app_for_it, event_for_it) =
                    (listener.run.clone(), app.clone(), event.clone());
                if let Err(e) = contained(async move { run(app_for_it, event_for_it).await }).await {
                    tracing::warn!("listener for {} failed: {e}", event.name);
                    failure = Some(e.message);
                }
            }
            let id = event.id;
            let now = app.now();
            app.write(move |tx| {
                tx.execute(
                    "UPDATE core_events SET attempts = attempts + 1, last_error = ?1,
                         done_at = CASE WHEN ?1 IS NULL THEN ?2 END WHERE id = ?3",
                    rusqlite::params![failure, now, id],
                )?;
                Ok(())
            })
            .await?;
        }
    }
}
