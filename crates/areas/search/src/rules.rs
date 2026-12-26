//! The rules of the search area: the types of the global search and the small text helpers.

/// The search types, as the old `_parse_search_types` knew them.
pub const ALLOWED_TYPES: [&str; 4] = ["project", "task", "client", "entry"];
pub const SEARCH_LIMIT: i64 = 50;
pub const DEFAULT_LIMIT: i64 = 10;

/// The types to search. An empty list means all. Unknown names are ignored.
pub fn parse_types(raw: &str) -> Vec<&'static str> {
    let raw = raw.trim().to_lowercase();
    if raw.is_empty() {
        return ALLOWED_TYPES.to_vec();
    }
    let asked: Vec<&str> = raw
        .split(',')
        .map(str::trim)
        .filter(|t| !t.is_empty())
        .collect();
    ALLOWED_TYPES
        .into_iter()
        .filter(|t| asked.contains(t))
        .collect()
}

/// The limit the old doors applied: at most 50, at least 1.
pub fn clamp_limit(limit: i64) -> i64 {
    limit.clamp(1, SEARCH_LIMIT)
}

/// Old `Task.status.replace("_", " ").title()`.
pub fn title_case(text: &str) -> String {
    text.replace('_', " ")
        .split(' ')
        .map(|word| {
            let mut chars = word.chars();
            match chars.next() {
                Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
                None => String::new(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// "HH:MM:SS" of the seconds of an entry.
pub fn duration_formatted(seconds: i64) -> String {
    let seconds = seconds.max(0);
    format!(
        "{:02}:{:02}:{:02}",
        seconds / 3600,
        (seconds % 3600) / 60,
        seconds % 60
    )
}

/// A pattern for `LIKE` with the wildcards of the old program left as they were (`%q%`).
pub fn like_pattern(query: &str) -> String {
    format!("%{}%", query.trim())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_types_and_the_limit_follow_the_old_rules() {
        assert_eq!(parse_types(""), ALLOWED_TYPES.to_vec());
        assert_eq!(
            parse_types("project, entry, nope"),
            vec!["project", "entry"]
        );
        assert_eq!(parse_types("nope"), Vec::<&str>::new());
        assert_eq!(clamp_limit(0), 1);
        assert_eq!(clamp_limit(500), 50);
        assert_eq!(clamp_limit(10), 10);
        assert_eq!(title_case("in_progress"), "In Progress");
        assert_eq!(duration_formatted(5400), "01:30:00");
        assert_eq!(like_pattern(" plan "), "%plan%");
    }
}
