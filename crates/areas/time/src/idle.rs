//! The clock job `check_idle_timers`: the server-side idle timeout safety net (old scheduled_tasks.py).

use serde_json::json;
use twb_core::rusqlite::params;
use twb_core::{App, Audience, Result};

fn owner_audience(user_id: i64) -> Audience {
    Audience::new()
        .user(user_id)
        .or_can("view_all_time_entries")
}

use crate::rules;
use crate::store;

/// First pass: flag a timer with no heartbeat for `idle_timeout_minutes` ("Still working?").
/// Second pass, after a 5-minute grace: stop it (auto_stop) or mark it needs review.
/// Review mode also honours the optional safety cap `idle_auto_stop_hours`.
pub async fn check(app: App) -> Result<()> {
    app.write(|tx| {
        let idle_minutes: i64 = tx.setting("idle_timeout_minutes").unwrap_or(30).clamp(1, 480);
        let action_raw: String = tx
            .setting("idle_unanswered_action")
            .unwrap_or_else(|_| "review".to_owned());
        let action = if action_raw.trim().eq_ignore_ascii_case("auto_stop") {
            "auto_stop"
        } else {
            "review"
        };
        let auto_stop_hours: i64 = if action == "review" {
            tx.setting("idle_auto_stop_hours").unwrap_or(0)
        } else {
            0
        };
        let now = tx.now();
        let cutoff = now.add_seconds(-idle_minutes * 60);
        let stale: Vec<store::Entry> = store::all_active_timers(tx)?
            .into_iter()
            .filter(|e| {
                if e.paused {
                    return false;
                }
                let last = e.last_heartbeat_at.unwrap_or(e.start_time);
                last < cutoff
            })
            .collect();
        if stale.is_empty() {
            return Ok(());
        }
        let grace = 300i64;
        for entry in stale {
            let notified = entry.idle_notified_at;
            if notified.is_none() {
                tx.execute(
                    "UPDATE time_entries SET idle_notified_at = ?1, updated_at = ?1 WHERE id = ?2",
                    params![now, entry.id],
                )?;
                tx.event_for(
                    "time_entry.idle_timeout",
                    json!({
                        "id": entry.id, "entry_id": entry.id, "timer_id": entry.id, "user_id": entry.user_id,
                        "kind": "idle_timeout",
                        "idle_notified_at": now,
                        "idle_unanswered_action": action,
                        "message": if action == "auto_stop" {
                            "Your timer has been idle. Confirm you are still working or the timer will be stopped and the idle time kept."
                        } else {
                            "Your timer has been idle. Confirm you are still working or it will be flagged for review."
                        }
                    }),
                    &owner_audience(entry.user_id),
                )?;
                continue;
            }
            let notified = notified.unwrap_or(now);
            if now.seconds_since(notified) < grace {
                continue;
            }
            if action == "auto_stop" {
                let stop_at = rules::idle_credited_stop_time(
                    entry.last_heartbeat_at,
                    entry.start_time,
                    now,
                    idle_minutes,
                );
                store::stop_entry_at(tx, &entry, stop_at)?;
                tx.event_for(
                    "time_entry.idle_prompt_resolved",
                    json!({
                        "id": entry.id, "entry_id": entry.id, "user_id": entry.user_id,
                        "notified_at": notified, "answer": "timeout", "stopped": true
                    }),
                    &owner_audience(entry.user_id),
                )?;
            } else if entry.idle_flagged_at.is_none() {
                tx.execute(
                    "UPDATE time_entries SET idle_flagged_at = ?1, updated_at = ?1 WHERE id = ?2",
                    params![now, entry.id],
                )?;
                tx.event_for(
                    "time_entry.needs_review",
                    json!({
                        "id": entry.id, "entry_id": entry.id, "timer_id": entry.id, "user_id": entry.user_id,
                        "reason": "idle_needs_review",
                        "message": "Your timer kept running while you were idle and now needs review. Trim it to your last activity or keep the time."
                    }),
                    &owner_audience(entry.user_id),
                )?;
                tx.event_for(
                    "time_entry.idle_prompt_resolved",
                    json!({
                        "id": entry.id, "entry_id": entry.id, "user_id": entry.user_id,
                        "notified_at": notified, "answer": "timeout", "stopped": false
                    }),
                    &owner_audience(entry.user_id),
                )?;
            } else if auto_stop_hours > 0 {
                let flagged = entry.idle_flagged_at.unwrap_or(now);
                if now.seconds_since(flagged) >= auto_stop_hours * 3600 {
                    let stop_at = rules::idle_credited_stop_time(
                        entry.last_heartbeat_at,
                        entry.start_time,
                        now,
                        idle_minutes,
                    );
                    store::stop_entry_at(tx, &entry, stop_at)?;
                    // Keep the review flag so the person can still adjust the entry.
                    tx.execute(
                        "UPDATE time_entries SET idle_flagged_at = ?1, updated_at = ?1 WHERE id = ?2",
                        params![now, entry.id],
                    )?;
                    tx.event_for(
                        "time_entry.idle_prompt_resolved",
                        json!({
                            "id": entry.id, "entry_id": entry.id, "user_id": entry.user_id,
                            "notified_at": notified, "answer": "timeout", "stopped": true
                        }),
                        &owner_audience(entry.user_id),
                    )?;
                }
            }
        }
        Ok(())
    })
    .await
}
