//! Rules of the main dashboard layout (old `app/models/dashboard_layout.py`) and the client
//! portal dashboard widget layout (old `app/models/client_portal_dashboard_preference.py`).

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// Customizable widgets in their default top-to-bottom order (the timer is always shown first).
pub const DEFAULT_WIDGET_ORDER: [&str; 13] = [
    "workday",
    "today_progress",
    "quick_start",
    "recent_entries",
    "insights",
    "quick_log",
    "weekly_goal",
    "tasks_due_today",
    "upcoming_deadlines",
    "time_by_project",
    "top_projects",
    "recent_activity",
    "support",
];

/// Every widget id the main dashboard preferences accept: the old list, the id of the activity
/// widget of the new program, and the AI helper card.
pub const VALID_WIDGET_IDS: [&str; 15] = [
    "workday",
    "today_progress",
    "quick_start",
    "recent_entries",
    "insights",
    "quick_log",
    "weekly_goal",
    "tasks_due_today",
    "upcoming_deadlines",
    "time_by_project",
    "top_projects",
    "recent_activity",
    "support",
    "activity_feed",
    "ai.helper",
];

/// The human labels of the customize screen (old `WIDGET_LABEL_KEYS`).
pub const WIDGET_LABEL_KEYS: [(&str, &str); 13] = [
    ("workday", "Workday"),
    ("today_progress", "Today's progress"),
    ("quick_start", "Quick start"),
    ("recent_entries", "Recent entries"),
    ("insights", "Insights"),
    ("quick_log", "Log time"),
    ("weekly_goal", "Weekly goal"),
    ("tasks_due_today", "Tasks due today"),
    ("upcoming_deadlines", "Upcoming deadlines"),
    ("time_by_project", "Time by project"),
    ("top_projects", "Top projects"),
    ("recent_activity", "Recent activity"),
    ("support", "Support"),
];

/// The smallest cell of each widget in the 12-column grid (old `WIDGET_MIN_SIZE`).
pub const WIDGET_MIN_SIZE: [(&str, i64, i64); 13] = [
    ("workday", 4, 2),
    ("today_progress", 4, 3),
    ("quick_start", 3, 3),
    ("recent_entries", 6, 4),
    ("insights", 6, 5),
    ("quick_log", 4, 4),
    ("weekly_goal", 3, 3),
    ("tasks_due_today", 3, 3),
    ("upcoming_deadlines", 3, 3),
    ("time_by_project", 4, 4),
    ("top_projects", 4, 4),
    ("recent_activity", 4, 4),
    ("support", 3, 3),
];

/// The client portal widgets in their default order.
pub const CLIENT_PORTAL_DEFAULT_WIDGET_ORDER: [&str; 5] = [
    "stats",
    "pending_actions",
    "projects",
    "invoices",
    "time_entries",
];

/// One cell of the dashboard grid.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct GridItem {
    pub id: String,
    pub x: i64,
    pub y: i64,
    pub w: i64,
    pub h: i64,
}

const DEFAULT_GRID_CELLS: [(&str, i64, i64, i64, i64); 13] = [
    ("workday", 0, 0, 12, 2),
    ("today_progress", 0, 2, 8, 3),
    ("quick_start", 8, 2, 4, 3),
    ("recent_entries", 0, 5, 12, 5),
    ("insights", 0, 10, 12, 6),
    ("quick_log", 0, 16, 8, 5),
    ("weekly_goal", 8, 16, 4, 4),
    ("tasks_due_today", 8, 20, 4, 4),
    ("upcoming_deadlines", 8, 24, 4, 4),
    ("time_by_project", 0, 28, 8, 5),
    ("top_projects", 0, 33, 8, 5),
    ("recent_activity", 0, 38, 8, 5),
    ("support", 8, 38, 4, 4),
];

/// The default freeform placement; reading order (y, then x) matches `DEFAULT_WIDGET_ORDER`.
pub fn default_grid() -> Vec<GridItem> {
    DEFAULT_GRID_CELLS
        .iter()
        .map(|(id, x, y, w, h)| GridItem {
            id: (*id).to_owned(),
            x: *x,
            y: *y,
            w: *w,
            h: *h,
        })
        .collect()
}

fn min_size(widget_id: &str) -> (i64, i64) {
    WIDGET_MIN_SIZE
        .iter()
        .find(|(id, _, _)| *id == widget_id)
        .map(|(_, w, h)| (*w, *h))
        .unwrap_or((1, 1))
}

fn default_cell(widget_id: &str) -> Option<GridItem> {
    DEFAULT_GRID_CELLS
        .iter()
        .find(|(id, _, _, _, _)| *id == widget_id)
        .map(|(id, x, y, w, h)| GridItem {
            id: (*id).to_owned(),
            x: *x,
            y: *y,
            w: *w,
            h: *h,
        })
}

fn default_item_for(widget_id: &str) -> GridItem {
    if let Some(item) = default_cell(widget_id) {
        return item;
    }
    let (min_w, min_h) = WIDGET_MIN_SIZE
        .iter()
        .find(|(id, _, _)| *id == widget_id)
        .map(|(_, w, h)| (*w, *h))
        .unwrap_or((4, 3));
    GridItem {
        id: widget_id.to_owned(),
        x: 0,
        y: 0,
        w: min_w.max(4),
        h: min_h.max(3),
    }
}

/// A truthy flag given as a bool, a number or the old form text.
pub fn flag(value: Option<&serde_json::Value>) -> bool {
    match value {
        Some(serde_json::Value::Bool(b)) => *b,
        Some(serde_json::Value::Number(n)) => n.as_i64().unwrap_or(0) != 0,
        Some(serde_json::Value::String(s)) => {
            matches!(
                s.trim().to_ascii_lowercase().as_str(),
                "1" | "true" | "on" | "yes"
            )
        }
        _ => false,
    }
}

fn int_of(value: Option<&serde_json::Value>) -> Option<i64> {
    match value? {
        serde_json::Value::Number(n) => n.as_i64().or_else(|| n.as_f64().map(|f| f.trunc() as i64)),
        serde_json::Value::String(s) => s.trim().parse::<i64>().ok(),
        _ => None,
    }
}

fn valid_id(widget_id: &str) -> bool {
    VALID_WIDGET_IDS.contains(&widget_id)
}

/// Validate and clamp one grid cell as the old `normalize_grid_item` did.
pub fn normalize_grid_item(raw: &serde_json::Value) -> Option<GridItem> {
    let object = raw.as_object()?;
    let widget_id = object.get("id")?.as_str()?;
    if !valid_id(widget_id) {
        return None;
    }
    let mut x = int_of(object.get("x").or(Some(&serde_json::Value::from(0))))?;
    let mut y = int_of(object.get("y").or(Some(&serde_json::Value::from(0))))?;
    let mut w = int_of(object.get("w").or(Some(&serde_json::Value::from(1))))?;
    let mut h = int_of(object.get("h").or(Some(&serde_json::Value::from(1))))?;
    let (min_w, min_h) = min_size(widget_id);
    w = min_w.max(w.min(12));
    h = min_h.max(h);
    x = x.clamp(0, 11);
    if x + w > 12 {
        x = (12 - w).max(0);
    }
    y = y.max(0);
    Some(GridItem {
        id: widget_id.to_owned(),
        x,
        y,
        w,
        h,
    })
}

/// Clean a grid: only valid unique ids, or `None` when empty.
pub fn normalize_grid(raw: &serde_json::Value) -> Option<Vec<GridItem>> {
    let list = raw.as_array()?;
    if list.is_empty() {
        return None;
    }
    let mut cleaned = Vec::new();
    let mut seen = std::collections::BTreeSet::new();
    for value in list {
        if let Some(item) = normalize_grid_item(value)
            && seen.insert(item.id.clone())
        {
            cleaned.push(item);
        }
    }
    if cleaned.is_empty() {
        None
    } else {
        Some(cleaned)
    }
}

/// Reading order of a grid: by y, then x.
pub fn grid_to_order(grid: &[GridItem]) -> Vec<String> {
    let mut sorted: Vec<&GridItem> = grid.iter().collect();
    sorted.sort_by_key(|i| (i.y, i.x));
    sorted.into_iter().map(|i| i.id.clone()).collect()
}

/// Build a packed vertical grid from widget ids (the legacy ids/order preferences).
pub fn pack_grid_from_ids(widget_ids: &[String]) -> Vec<GridItem> {
    if widget_ids.is_empty() {
        return default_grid();
    }
    let mut items = Vec::new();
    let mut y = 0i64;
    for widget_id in widget_ids {
        if !valid_id(widget_id) {
            continue;
        }
        let mut item = default_item_for(widget_id);
        item.x = 0;
        item.y = y;
        if let Some(default) = default_cell(widget_id) {
            item.w = default.w;
            item.h = default.h;
        }
        y += item.h;
        items.push(item);
    }
    if items.is_empty() {
        default_grid()
    } else {
        items
    }
}

fn string_list(value: Option<&serde_json::Value>) -> Vec<String> {
    value
        .and_then(|v| v.as_array())
        .map(|list| {
            list.iter()
                .filter_map(|v| v.as_str().map(str::to_owned))
                .collect()
        })
        .unwrap_or_default()
}

/// The effective grid of the main dashboard (old `get_effective_grid`).
pub fn effective_grid(
    raw_grid: Option<&serde_json::Value>,
    raw_widget_ids: Option<&serde_json::Value>,
    raw_widget_order: Option<&serde_json::Value>,
) -> Vec<GridItem> {
    let default = default_grid();
    if let Some(grid) = raw_grid
        && let Some(normalized) = normalize_grid(grid)
    {
        return normalized;
    }
    let raw_ids = string_list(raw_widget_ids);
    if raw_ids.is_empty() {
        return default;
    }
    let ids: Vec<String> = raw_ids.into_iter().filter(|w| valid_id(w)).collect();
    if ids.is_empty() {
        return default;
    }
    let ids_set: std::collections::BTreeSet<&str> = ids.iter().map(String::as_str).collect();
    let raw_order_list = string_list(raw_widget_order);
    let has_order = !raw_order_list.is_empty();
    let order: Vec<String> = if has_order {
        let mut order: Vec<String> = raw_order_list
            .into_iter()
            .filter(|w| valid_id(w) && ids_set.contains(w.as_str()))
            .collect();
        for w in &ids {
            if !order.contains(w) {
                order.push(w.clone());
            }
        }
        order
    } else {
        let mut order: Vec<String> = DEFAULT_WIDGET_ORDER
            .iter()
            .filter(|w| ids_set.contains(**w))
            .map(|w| (*w).to_owned())
            .collect();
        for w in &ids {
            if !order.contains(w) {
                order.push(w.clone());
            }
        }
        order
    };
    let default_set: std::collections::BTreeSet<&str> =
        DEFAULT_WIDGET_ORDER.iter().copied().collect();
    let order_set: std::collections::BTreeSet<&str> = order.iter().map(String::as_str).collect();
    if order_set == default_set || !has_order {
        let filtered: Vec<GridItem> = DEFAULT_GRID_CELLS
            .iter()
            .filter(|(id, _, _, _, _)| ids_set.contains(id))
            .map(|(id, x, y, w, h)| GridItem {
                id: (*id).to_owned(),
                x: *x,
                y: *y,
                w: *w,
                h: *h,
            })
            .collect();
        if filtered.len() == ids_set.len() && !filtered.is_empty() {
            return filtered;
        }
    }
    pack_grid_from_ids(&order)
}

/// The effective layout: both lists are the reading order of the effective grid.
pub fn effective_layout(
    raw_grid: Option<&serde_json::Value>,
    raw_widget_ids: Option<&serde_json::Value>,
    raw_widget_order: Option<&serde_json::Value>,
) -> (Vec<String>, Vec<String>, Vec<GridItem>) {
    let grid = effective_grid(raw_grid, raw_widget_ids, raw_widget_order);
    let order = grid_to_order(&grid);
    (order.clone(), order, grid)
}

/// The label of a widget id for the customize screen.
pub fn widget_labels() -> BTreeMap<&'static str, &'static str> {
    WIDGET_LABEL_KEYS.iter().copied().collect()
}

/// The smallest size of each widget.
pub fn widget_min_sizes() -> BTreeMap<&'static str, (i64, i64)> {
    WIDGET_MIN_SIZE
        .iter()
        .map(|(id, w, h)| (*id, (*w, *h)))
        .collect()
}

/// Clean the legacy widget ids and order of a POST (old `dashboard_preferences_post`).
pub fn clean_legacy_preferences(
    widget_ids: &[String],
    widget_order: Option<&[String]>,
) -> twb_core::Result<(Vec<String>, Vec<String>)> {
    if widget_ids.is_empty() {
        return Err(twb_core::Error::invalid("Select at least one widget."));
    }
    if let Some(bad) = widget_ids.iter().find(|w| !valid_id(w)) {
        return Err(twb_core::Error::invalid(format!(
            "Invalid widget id: {bad}"
        )));
    }
    if let Some(order) = widget_order
        && let Some(bad) = order.iter().find(|w| !valid_id(w))
    {
        return Err(twb_core::Error::invalid(format!(
            "Invalid widget id: {bad}"
        )));
    }
    let mut seen = std::collections::BTreeSet::new();
    let mut cleaned_ids = Vec::new();
    for w in widget_ids {
        if seen.insert(w.clone()) {
            cleaned_ids.push(w.clone());
        }
    }
    let ids_set: std::collections::BTreeSet<&str> =
        cleaned_ids.iter().map(String::as_str).collect();
    let cleaned_order: Vec<String> = match widget_order {
        Some(order) => {
            let mut out = Vec::new();
            let mut seen_o = std::collections::BTreeSet::new();
            for w in order {
                if ids_set.contains(w.as_str()) && seen_o.insert(w.clone()) {
                    out.push(w.clone());
                }
            }
            for w in &cleaned_ids {
                if seen_o.insert(w.clone()) {
                    out.push(w.clone());
                }
            }
            out
        }
        None => {
            let mut out: Vec<String> = DEFAULT_WIDGET_ORDER
                .iter()
                .filter(|w| ids_set.contains(**w))
                .map(|w| (*w).to_owned())
                .collect();
            for w in &cleaned_ids {
                if !out.contains(w) {
                    out.push(w.clone());
                }
            }
            out
        }
    };
    Ok((cleaned_ids, cleaned_order))
}

/// Validate a client portal widget list or order (old `dashboard_preferences_post` of the portal).
pub fn valid_portal_widgets(widgets: &[String]) -> twb_core::Result<()> {
    let bad: Vec<&str> = widgets
        .iter()
        .filter(|w| !CLIENT_PORTAL_DEFAULT_WIDGET_ORDER.contains(&w.as_str()))
        .map(String::as_str)
        .collect();
    if !bad.is_empty() {
        return Err(twb_core::Error::invalid(format!(
            "Invalid widget id(s): {}",
            bad.join(", ")
        )));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn the_default_lists_match_the_old_program() {
        assert_eq!(DEFAULT_WIDGET_ORDER.len(), 13);
        assert_eq!(DEFAULT_WIDGET_ORDER[0], "workday");
        assert_eq!(DEFAULT_WIDGET_ORDER[12], "support");
        assert_eq!(widget_labels().len(), 13);
        assert_eq!(widget_labels()["quick_log"], "Log time");
        assert_eq!(widget_min_sizes()["recent_entries"], (6, 4));
        assert_eq!(
            CLIENT_PORTAL_DEFAULT_WIDGET_ORDER,
            [
                "stats",
                "pending_actions",
                "projects",
                "invoices",
                "time_entries"
            ]
        );
        assert_eq!(default_grid().len(), 13);
        // Reading order of the default grid matches DEFAULT_WIDGET_ORDER.
        assert_eq!(
            grid_to_order(&default_grid()),
            DEFAULT_WIDGET_ORDER.to_vec()
        );
    }

    #[test]
    fn a_grid_cell_is_clamped_to_the_twelve_columns() {
        let item =
            normalize_grid_item(&json!({"id": "workday", "x": 10, "y": -3, "w": 30, "h": 1}))
                .unwrap();
        assert_eq!(
            item,
            GridItem {
                id: "workday".into(),
                x: 0,
                y: 0,
                w: 12,
                h: 2
            }
        );
        let item =
            normalize_grid_item(&json!({"id": "quick_start", "x": 11, "y": 0, "w": 4, "h": 1}))
                .unwrap();
        assert_eq!(item.x, 8);
        assert_eq!(item.h, 3);
        assert!(
            normalize_grid_item(&json!({"id": "nonsense", "x": 0, "y": 0, "w": 4, "h": 3}))
                .is_none()
        );
        assert!(
            normalize_grid_item(&json!({"id": "workday", "x": "no", "y": 0, "w": 4, "h": 3}))
                .is_none()
        );
        assert!(normalize_grid(&json!([])).is_none());
        let grid = normalize_grid(&json!([
            {"id": "workday", "x": 0, "y": 0, "w": 12, "h": 2},
            {"id": "workday", "x": 0, "y": 2, "w": 12, "h": 2},
            {"id": "other", "x": 0, "y": 4, "w": 4, "h": 4}
        ]))
        .unwrap();
        assert_eq!(grid.len(), 1);
    }

    #[test]
    fn legacy_ids_pack_into_a_grid_and_read_back_in_order() {
        let ids = json!(["quick_log", "workday", "recent_entries"]);
        let (widget_ids, order, grid) = effective_layout(None, Some(&ids), None);
        assert_eq!(order, vec!["workday", "recent_entries", "quick_log"]);
        assert_eq!(widget_ids, order);
        // Without an order the default cells of the visible widgets are kept.
        assert_eq!(grid[0].id, "workday");
        assert_eq!(grid[1].id, "recent_entries");
        assert_eq!(grid[1].y, 5);
        assert_eq!(grid[2].id, "quick_log");
        assert_eq!(grid[2].y, 16);
        // A chosen order packs the widgets one under the other.
        let order_in = json!(["quick_log", "workday"]);
        let (_, _, packed) = effective_layout(
            None,
            Some(&json!(["workday", "quick_log"])),
            Some(&order_in),
        );
        assert_eq!(packed[0].id, "quick_log");
        assert_eq!(packed[0].y, 0);
        assert_eq!(packed[1].id, "workday");
        assert_eq!(packed[1].y, 5);

        // Without ids or grid: the default layout.
        let (_, order, grid) = effective_layout(None, None, None);
        assert_eq!(order, DEFAULT_WIDGET_ORDER.to_vec());
        assert_eq!(grid.len(), 13);

        // A saved grid wins over ids.
        let saved = json!([{"id": "insights", "x": 0, "y": 0, "w": 12, "h": 6}]);
        let (_, order, grid) = effective_layout(Some(&saved), Some(&ids), None);
        assert_eq!(order, vec!["insights"]);
        assert_eq!(grid.len(), 1);

        // A full set keeps the default cells (and reading order), as the old program did.
        let full: Vec<String> = DEFAULT_WIDGET_ORDER
            .iter()
            .map(|s| (*s).to_owned())
            .collect();
        let reversed: Vec<String> = full.iter().rev().cloned().collect();
        let (_, order, grid) = effective_layout(None, Some(&json!(full)), Some(&json!(reversed)));
        assert_eq!(order, DEFAULT_WIDGET_ORDER.to_vec());
        assert_eq!(grid.len(), 13);
        // A custom order of some widgets changes their reading order.
        let some = json!(["workday", "quick_log", "insights"]);
        let custom = json!(["insights", "quick_log", "workday"]);
        let (_, order, _) = effective_layout(None, Some(&some), Some(&custom));
        assert_eq!(order, vec!["insights", "quick_log", "workday"]);
    }

    #[test]
    fn a_wrong_widget_id_is_refused_and_duplicates_are_dropped() {
        let ids = vec![
            "workday".to_string(),
            "workday".to_string(),
            "quick_log".to_string(),
        ];
        let (cleaned, order) = clean_legacy_preferences(&ids, None).unwrap();
        assert_eq!(cleaned, vec!["workday", "quick_log"]);
        assert_eq!(order, vec!["workday", "quick_log"]);
        assert!(clean_legacy_preferences(&[], None).is_err());
        assert!(clean_legacy_preferences(&["nope".into()], None).is_err());
        let with_order = vec!["quick_log".to_string(), "workday".to_string()];
        let (_, order) = clean_legacy_preferences(&ids, Some(&with_order)).unwrap();
        assert_eq!(order, vec!["quick_log", "workday"]);
        assert!(valid_portal_widgets(&["stats".into(), "projects".into()]).is_ok());
        assert!(valid_portal_widgets(&["stats".into(), "nope".into()]).is_err());
    }
}
