//! A note for the person when a day's logged hours go past their usual day or past 12 hours
//! (old `app/utils/overwork_notes.py`). The entry is always saved; the note only tells the person.
//! There are three texts per level, shown in turn; the turn is kept in memory as the old Flask
//! session kept it.

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

use serde::{Deserialize, Serialize};
use ts_rs::TS;
use twb_core::rusqlite::OptionalExtension;
use twb_core::{Ctx, Date, Dec4, Json, Query, Reader, Result};
use twb_core::Tx as TwbTx;

/// Old `STRONG_HOURS`.
pub const STRONG_HOURS: Dec4 = Dec4::from_raw(120_000);

/// Old `NOTES`: three texts for each level, with `%(hours)s` and `%(day)s`.
pub const NOTES: &[(&str, [&str; 3])] = &[
    (
        "overtime",
        [
            "Saved. That's %(hours)s %(day)s – more than a usual day. Overtime counts, so it's logged as is.",
            "Saved. %(hours)s %(day)s – a long one. Hope it was worth it, and that the next day is lighter.",
            "Saved. %(hours)s %(day)s. Overtime noted – go get some air.",
        ],
    ),
    (
        "long_day",
        [
            "Saved. %(hours)s %(day)s is a lot. Logging it is right, but this pace doesn't last – take a proper break, and if it keeps happening, tell your lead so the plan can change.",
            "Saved, but hey – %(hours)s in one day. Nothing should be on fire enough for this to be normal. Close the laptop, eat something, get some sleep. The work will still be here tomorrow.",
            "%(hours)s %(day)s. Logged. Now please stop – the release will survive an evening without you.",
        ],
    ),
];

/// The note the old API sent under `notice`.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
pub struct OverworkNote {
    pub level: String,
    pub hours: Dec4,
    pub text: String,
}

fn texts(level: &str) -> Option<&'static [&'static str; 3]> {
    NOTES
        .iter()
        .find(|(name, _)| *name == level)
        .map(|(_, t)| t)
}

fn turns() -> &'static Mutex<HashMap<(i64, String), usize>> {
    static TURNS: OnceLock<Mutex<HashMap<(i64, String), usize>>> = OnceLock::new();
    TURNS.get_or_init(|| Mutex::new(HashMap::new()))
}

/// Old `day_hours`: finished hours the person has on `day` (entries count on the day they start).
pub fn day_hours(r: &Reader, user_id: i64, day: Date) -> Result<Dec4> {
    let seconds: i64 = r.query_row(
        "SELECT coalesce(sum(duration_seconds), 0) FROM time_entries
         WHERE user_id = ?1 AND work_date = ?2",
        twb_core::rusqlite::params![user_id, day],
        |x| x.get(0),
    )?;
    Dec4::hours_from_seconds(seconds.max(0))
}

/// Old `level_for`: `long_day` past 12 hours, `overtime` past the norm (8 hours when none is set).
pub fn level_for(hours: Dec4, norm: Option<Dec4>) -> Option<&'static str> {
    let norm = norm.unwrap_or(Dec4::from_raw(80_000));
    if hours > STRONG_HOURS {
        Some("long_day")
    } else if hours > norm {
        Some("overtime")
    } else {
        None
    }
}

/// Old `_fmt_hours`: "9h 00m".
pub fn fmt_hours(hours: Dec4) -> String {
    let raw = hours.raw().max(0) as i128;
    let minutes = ((raw * 60) + 5_000) / 10_000;
    format!("{}h {:02}m", minutes / 60, minutes % 60)
}

/// Old `_fmt_day`: "today" or "on Mon, 16 Nov".
pub fn fmt_day(day: Date, today: Date) -> String {
    if day == today {
        "today".to_owned()
    } else {
        format!("on {}", day.format("%a, %d %b").replace(" 0", " "))
    }
}

fn norm_of(r: &Reader, user_id: i64) -> Result<Option<Dec4>> {
    let value: Option<Option<Dec4>> = r
        .query_row(
            "SELECT standard_hours_per_day FROM users WHERE id = ?1",
            [user_id],
            |x| x.get(0),
        )
        .optional()?;
    Ok(value.flatten())
}

/// Old `note_for_day`: the note to show after an entry was saved on `day`, or `None`.
/// The text turns from one wording to the next on every note of the same level.
pub fn note_for_day(r: &Reader, user_id: i64, day: Date) -> Result<Option<OverworkNote>> {
    let enabled: bool = r.setting("overwork_notes").unwrap_or(true);
    if !enabled {
        return Ok(None);
    }
    let hours = day_hours(r, user_id, day)?;
    let norm = norm_of(r, user_id)?;
    let Some(level) = level_for(hours, norm) else {
        return Ok(None);
    };
    let Some(list) = texts(level) else {
        return Ok(None);
    };
    let index = {
        let mut guard = turns().lock().unwrap_or_else(|e| e.into_inner());
        let entry = guard.entry((user_id, level.to_owned())).or_insert(0);
        let chosen = *entry % list.len();
        *entry = entry.wrapping_add(1);
        chosen
    };
    let today = r.today_for(&twb_core::User {
        id: user_id,
        username: String::new(),
        full_name: None,
        email: None,
        role: "user".to_owned(),
        is_admin: false,
        is_super_admin: false,
        roles: Vec::new(),
        permissions: Default::default(),
        hidden_modules_by_role: Vec::new(),
        client_id: None,
        client_portal_enabled: false,
        portal_only: false,
        timezone: None,
        week_start_day: 1,
        language: None,
        theme: None,
    })?;
    // The old program used the local date of the office or the person; use the person's zone.
    let today = {
        let zone: Option<String> = r
            .query_row("SELECT timezone FROM users WHERE id = ?1", [user_id], |x| {
                x.get(0)
            })
            .optional()?
            .flatten();
        match zone.as_deref().map(str::trim).filter(|z| !z.is_empty()) {
            Some(name) => twb_core::time::zone(name)
                .map(|tz| r.now().date_in(tz))
                .unwrap_or(today),
            None => today,
        }
    };
    let text = list[index]
        .replace("%(hours)s", &fmt_hours(hours))
        .replace("%(day)s", &fmt_day(day, today));
    Ok(Some(OverworkNote {
        level: level.to_owned(),
        hours: hours.round_to(2)?,
        text,
    }))
}

#[derive(Debug, Deserialize)]
pub struct NoteQuery {
    day: Option<String>,
}

pub async fn api_note(
    c: Ctx,
    Query(q): Query<NoteQuery>,
) -> Result<Json<twb_core::serde_json::Value>> {
    let user = c.user()?;
    let id = user.id;
    let note = c
        .read(move |r| {
            let day = match q.day.as_deref().map(str::trim).filter(|d| !d.is_empty()) {
                Some(text) => Date::parse(text)?,
                None => r.today_for(&user)?,
            };
            note_for_day(r, id, day)
        })
        .await?;
    Ok(Json(serde_json::json!({"note": note})))
}


/// The hook of the time area: the note to return after hours were saved.
pub fn save_note(tx: &TwbTx, user_id: i64, day: Date) -> Result<Option<serde_json::Value>> {
    match note_for_day(tx, user_id, day)? {
        Some(note) => Ok(Some(serde_json::to_value(note)?)),
        None => Ok(None),
    }
}
