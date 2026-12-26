//! Tags: the distinct tags of a person's time entries, for autocomplete and filtering.

use twb_core::Reader;
use twb_core::Result;

/// Distinct tags from the last 500 updated entries of this person, sorted. `limit` defaults to 30,
/// at most 100, as old `GET /api/tags`.
pub fn recent(r: &Reader, user_id: i64, limit: Option<i64>) -> Result<Vec<String>> {
    let limit = limit.unwrap_or(30).clamp(0, 100) as usize;
    let mut q = r.prepare(
        "SELECT tags FROM time_entries WHERE user_id = ?1 AND tags IS NOT NULL AND tags != ''
         ORDER BY updated_at DESC LIMIT 500",
    )?;
    let texts = q
        .query_map([user_id], |row| row.get::<_, String>(0))?
        .collect::<twb_core::rusqlite::Result<Vec<_>>>()?;
    let mut found = std::collections::BTreeSet::new();
    'outer: for text in texts {
        for part in text.split(',') {
            let tag = part.trim();
            if tag.is_empty() {
                continue;
            }
            found.insert(tag.to_owned());
            if found.len() >= limit && limit > 0 {
                break 'outer;
            }
        }
    }
    if limit == 0 {
        return Ok(Vec::new());
    }
    Ok(found.into_iter().collect())
}
