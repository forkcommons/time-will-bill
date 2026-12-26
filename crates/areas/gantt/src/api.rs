//! The Gantt data door, shared by `/api/gantt/data` (old screen) and `/api/v1/gantt` (API key).

use serde::Deserialize;
use twb_core::time::zone;
use twb_core::{Ctx, Date, Error, Json, Query, Result};

use crate::store::{self, GanttData};

#[derive(Deserialize)]
pub struct Which {
    project_id: Option<i64>,
    start_date: Option<String>,
    end_date: Option<String>,
}

fn read_date(raw: Option<&str>, field: &'static str) -> Result<Option<Date>> {
    match raw.map(str::trim).filter(|s| !s.is_empty()) {
        None => Ok(None),
        Some(text) => Date::parse(text)
            .map(Some)
            .map_err(|_| Error::field(field, "Enter a date, like 2026-03-04.")),
    }
}

pub async fn gantt_data(c: Ctx, Query(q): Query<Which>) -> Result<Json<GanttData>> {
    let user = c.user()?;
    let start = read_date(q.start_date.as_deref(), "start_date")?;
    let end = read_date(q.end_date.as_deref(), "end_date")?;
    let data = c
        .read(move |r| {
            let utc = zone("UTC")?;
            let today = r.now().date_in(utc);
            let start = start.unwrap_or_else(|| today.add_days(-90));
            let end = end.unwrap_or_else(|| today.add_days(90));
            store::gantt_data(r, &user, q.project_id, start, end)
        })
        .await?;
    Ok(Json(data))
}
