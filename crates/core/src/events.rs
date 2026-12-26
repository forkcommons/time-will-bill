//! Events written by `tx.event` go to the listeners and to the live screens after the commit. An event
//! stays in the database until every listener took it, so nothing is lost when the program stops.

use serde::Serialize;
use serde_json::Value;

use crate::app::App;
use crate::error::Result;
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

const MAX_ATTEMPTS: i64 = 5;

/// Gives waiting events to the listeners. Called by the background task; tests call it through `TestApp`.
pub(crate) async fn dispatch(app: &App) -> Result<()> {
    let _one_at_a_time = app.dispatch_lock().lock().await;
    let mut after = 0;
    loop {
        let batch: Vec<(Event, i64)> = app
            .read(move |r| {
                let mut q = r.prepare(
                    "SELECT id, name, payload, actor_id, created_at, attempts FROM core_events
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
                    Ok((event, x.get(5)?))
                })?;
                Ok(rows.collect::<rusqlite::Result<_>>()?)
            })
            .await?;
        if batch.is_empty() {
            return Ok(());
        }
        for (event, attempts) in batch {
            after = event.id;
            if attempts == 0 {
                app.send_live(LiveMessage {
                    event: event.name.clone(),
                    data: serde_json::json!({ "id": event.payload["id"].as_i64() }),
                });
            }
            let mut failure = None;
            for listener in app
                .registry()
                .listeners
                .iter()
                .filter(|l| l.matches(&event.name))
            {
                if let Err(e) = (listener.run)(app.clone(), event.clone()).await {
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
