//! The office-wide number of a bill (`invoice_prefix`, `invoice_number_pattern`,
//! `invoice_start_number`). Numbers of legal entities and their series are `twb_entities::numbering`.
//! The number is taken inside the one write transaction that stores the bill, and the database runs
//! one write at a time: no two bills get one number.

use twb_core::{Date, Reader, Result};

/// The pattern with date and prefix filled in, `{SEQ}` left, and the width of the counter.
fn materialize(pattern: &str, prefix: &str, today: Date) -> (String, String, usize) {
    let pattern = pattern.trim();
    let pattern = if pattern.is_empty() { "{SEQ}" } else { pattern };
    let filled = pattern
        .replace("{PREFIX}", prefix.trim())
        .replace("{YYYY}", &today.format("%Y"))
        .replace("{YY}", &today.format("%y"))
        .replace("{MM}", &today.format("%m"))
        .replace("{DD}", &today.format("%d"));
    let width = filled.matches("{SEQ}").count().max(3);
    match filled.split_once("{SEQ}") {
        Some((head, tail)) => (head.to_owned(), tail.replace("{SEQ}", ""), width),
        None => (filled, String::new(), width),
    }
}

/// The counter of `number` when it has the shape head + digits + tail.
fn seq_of(number: &str, head: &str, tail: &str) -> Option<u64> {
    let middle = number.strip_prefix(head)?.strip_suffix(tail)?;
    if middle.is_empty() || !middle.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    middle.parse().ok()
}

/// The next number: one above the highest of the same shape, at least the start number.
pub fn next_from(
    existing: &[String],
    pattern: &str,
    prefix: &str,
    start: i64,
    today: Date,
) -> String {
    let (head, tail, width) = materialize(pattern, prefix, today);
    let start = u64::try_from(start).unwrap_or(1).max(1);
    let next = existing
        .iter()
        .filter_map(|n| seq_of(n, &head, &tail))
        .max()
        .map_or(start, |max| max.saturating_add(1).max(start));
    format!("{head}{next:0width$}{tail}")
}

pub fn next(r: &Reader) -> Result<String> {
    let prefix: String = r.setting("invoice_prefix")?;
    let pattern: String = r.setting("invoice_number_pattern")?;
    let start: i64 = r.setting("invoice_start_number")?;
    let today = r.today()?;
    let (head, ..) = materialize(&pattern, &prefix, today);
    let mut q = r.prepare(
        "SELECT invoice_number FROM invoices WHERE substr(invoice_number, 1, length(?1)) = ?1",
    )?;
    let existing: Vec<String> = q
        .query_map([&head], |x| x.get(0))?
        .collect::<twb_core::rusqlite::Result<_>>()?;
    Ok(next_from(&existing, &pattern, &prefix, start, today))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn day() -> Date {
        Date::parse("2026-03-04").expect("date")
    }

    #[test]
    fn the_counter_starts_at_the_start_number_and_has_three_digits_or_more() {
        assert_eq!(
            next_from(&[], "{PREFIX}-{YYYY}{MM}{DD}-{SEQ}", "INV", 1, day()),
            "INV-20260304-001"
        );
        assert_eq!(next_from(&[], "{SEQ}", "INV", 1000, day()), "1000");
        assert_eq!(
            next_from(&[], "{PREFIX}{SEQ}{SEQ}{SEQ}{SEQ}", "R", 5, day()),
            "R0005"
        );
    }

    #[test]
    fn the_next_number_is_one_above_the_highest_of_the_same_shape() {
        let have = ["A-2026-009", "A-2026-100", "A-2025-500", "A-2026-x", "B-1"].map(String::from);
        assert_eq!(
            next_from(&have, "{PREFIX}-{YYYY}-{SEQ}", "A", 1, day()),
            "A-2026-101"
        );
        assert_eq!(
            next_from(&have, "{PREFIX}-{YYYY}-{SEQ}", "A", 500, day()),
            "A-2026-500"
        );
    }
}
