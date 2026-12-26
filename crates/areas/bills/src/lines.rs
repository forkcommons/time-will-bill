//! What the time lines of a bill say: the line templates and their placeholders
//! (old `app/utils/invoice_time_entry_items.py`).

use twb_core::{Date, Dec4, Instant};

use crate::math::Layout;

pub const PLACEHOLDERS: [&str; 5] = ["date", "project", "task", "person", "note"];
pub const TEMPLATE_MAX: usize = 255;

pub fn default_template(layout: Layout) -> &'static str {
    match layout {
        Layout::Detailed => "{date} - {task} - {person}: {note}",
        Layout::Task => "{task}",
        Layout::Person => "{date} - {person}",
        Layout::TaskPerson => "{task} - {person}",
        Layout::Project => "{project} ({date})",
        Layout::None => "",
    }
}

fn newlines(value: &str) -> String {
    value.replace("\r\n", "\n").replace('\r', "\n")
}

/// A template as the database keeps it; `None` when empty.
pub fn normalize_template(value: Option<&str>) -> Option<String> {
    let text = newlines(value.unwrap_or(""));
    let text = text.trim();
    (!text.is_empty()).then(|| text.chars().take(TEMPLATE_MAX).collect())
}

/// What keeps a typed template from being used: an unknown placeholder. A template over 255
/// characters is taken and cut to 255 by [`normalize_template`], as the old program did.
pub fn template_problem(value: Option<&str>) -> Option<&'static str> {
    let text = newlines(value.unwrap_or(""));
    let text = text.trim();
    for part in text.split('{').skip(1) {
        let Some((name, _)) = part.split_once('}') else {
            continue;
        };
        let word = name
            .chars()
            .next()
            .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
            && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
        if word && !PLACEHOLDERS.contains(&name) {
            return Some("unknown_placeholder");
        }
    }
    None
}

/// What is said about entries too short for a line (old `short_entries_message`).
pub fn short_entries_message(count: usize) -> String {
    if count == 1 {
        "1 very short entry (under a minute) was left out: it stays unbilled".to_owned()
    } else {
        format!("{count} very short entries (under a minute) were left out: they stay unbilled")
    }
}

/// What the lines of a template read of one time entry.
#[derive(Debug, Clone, Default)]
pub struct EntryText {
    pub id: i64,
    pub date: Option<Date>,
    pub start: Option<Instant>,
    pub project: Option<String>,
    pub task: Option<String>,
    pub person: Option<String>,
    pub note: Option<String>,
}

fn unique<'a>(values: impl Iterator<Item = Option<&'a str>>) -> Vec<&'a str> {
    let mut out: Vec<&str> = Vec::new();
    for v in values.flatten() {
        let v = v.trim();
        if !v.is_empty() && !out.contains(&v) {
            out.push(v);
        }
    }
    out
}

/// The strftime pattern of the office's date format.
pub fn date_pattern(format: &str) -> &'static str {
    match format {
        "MM/DD/YYYY" => "%m/%d/%Y",
        "DD/MM/YYYY" => "%d/%m/%Y",
        "DD.MM.YYYY" => "%d.%m.%Y",
        _ => "%Y-%m-%d",
    }
}

/// The values of the placeholders, in the order of [`PLACEHOLDERS`].
fn values(entries: &[&EntryText], pattern: &str, project: Option<&str>) -> [String; 5] {
    let mut ordered = entries.to_vec();
    ordered.sort_by_key(|e| (e.start.is_none(), e.start, e.id));
    let dates: Vec<Date> = ordered.iter().filter_map(|e| e.date).collect();
    let when = match (dates.iter().min(), dates.iter().max()) {
        (Some(a), Some(b)) if a == b => a.format(pattern),
        (Some(a), Some(b)) => format!("{} – {}", a.format(pattern), b.format(pattern)),
        _ => String::new(),
    };
    let mut projects = unique(ordered.iter().map(|e| e.project.as_deref()));
    if projects.is_empty() {
        projects = unique([project].into_iter());
    }
    [
        when,
        projects.join(", "),
        unique(ordered.iter().map(|e| e.task.as_deref())).join(", "),
        unique(ordered.iter().map(|e| e.person.as_deref())).join(", "),
        unique(ordered.iter().map(|e| e.note.as_deref())).join("\n"),
    ]
}

/// The template cut into its literals and the names between them.
fn split(template: &str) -> (Vec<String>, Vec<usize>) {
    let mut literals = vec![String::new()];
    let mut names = Vec::new();
    let mut rest = template;
    'outer: while let Some(at) = rest.find('{') {
        for (i, name) in PLACEHOLDERS.iter().enumerate() {
            if let Some(after) = rest[at + 1..]
                .strip_prefix(name)
                .and_then(|t| t.strip_prefix('}'))
            {
                if let Some(last) = literals.last_mut() {
                    last.push_str(&rest[..at]);
                }
                names.push(i);
                literals.push(String::new());
                rest = after;
                continue 'outer;
            }
        }
        if let Some(last) = literals.last_mut() {
            last.push_str(&rest[..=at]);
        }
        rest = &rest[at + 1..];
    }
    if let Some(last) = literals.last_mut() {
        last.push_str(rest);
    }
    (literals, names)
}

/// Fills a template; an empty placeholder takes the separator in front of it along, and a bracket
/// left without its pair is dropped.
pub fn render(template: &str, values: &[String; 5]) -> String {
    let (literals, names) = split(template);
    if names.is_empty() {
        return template.trim().to_owned();
    }
    // (is a literal, text)
    let mut pieces: Vec<(bool, String)> = vec![(true, literals[0].clone())];
    let mut first = true;
    for (i, name) in names.iter().enumerate() {
        let value = values[*name].trim();
        if value.is_empty() {
            continue;
        }
        if !first {
            pieces.push((true, literals[i].clone()));
        }
        pieces.push((false, value.to_owned()));
        first = false;
    }
    if first {
        return String::new();
    }
    pieces.push((true, literals.last().cloned().unwrap_or_default()));

    let mut stack: Vec<(usize, usize, char)> = Vec::new();
    let mut unmatched: Vec<(usize, usize)> = Vec::new();
    for (p, (literal, text)) in pieces.iter().enumerate() {
        if !literal {
            continue;
        }
        for (c, ch) in text.chars().enumerate() {
            if ch == '(' || ch == '[' {
                stack.push((p, c, ch));
            } else if ch == ')' || ch == ']' {
                let open = if ch == ')' { '(' } else { '[' };
                if stack.last().is_some_and(|s| s.2 == open) {
                    stack.pop();
                } else {
                    unmatched.push((p, c));
                }
            }
        }
    }
    unmatched.extend(stack.iter().map(|s| (s.0, s.1)));

    let mut out = String::new();
    for (p, (literal, text)) in pieces.iter().enumerate() {
        if *literal {
            out.extend(
                text.chars()
                    .enumerate()
                    .filter(|(c, _)| !unmatched.contains(&(p, *c)))
                    .map(|(_, ch)| ch),
            );
        } else {
            out.push_str(text);
        }
    }
    // Runs of blanks become one.
    let mut tidy = String::with_capacity(out.len());
    let mut blank = false;
    for ch in out.chars() {
        let is_blank = ch == ' ' || ch == '\t';
        if !(is_blank && blank) {
            tidy.push(ch);
        }
        blank = is_blank;
    }
    tidy.trim().to_owned()
}

/// `– 40.00 EUR/h`, added to the lines of a group that was split by rate.
pub fn rate_suffix(rate: Dec4, currency: &str) -> String {
    let plain = rate.format(2).unwrap_or_else(|_| rate.to_string());
    let (whole, part) = plain.split_once('.').unwrap_or((plain.as_str(), "00"));
    let (sign, digits) = match whole.strip_prefix('-') {
        Some(d) => ("-", d),
        None => ("", whole),
    };
    let mut grouped = String::new();
    for (i, ch) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            grouped.push(',');
        }
        grouped.push(ch);
    }
    format!(" – {sign}{grouped}.{part} {currency}/h")
}

/// The description of a line that bills these entries; never empty.
pub fn describe(
    template: Option<&str>,
    layout: Layout,
    entries: &[&EntryText],
    pattern: &str,
    project: Option<&str>,
    suffix: &str,
) -> String {
    let values = values(entries, pattern, project);
    let mut text = render(
        template.unwrap_or_else(|| default_template(layout)),
        &values,
    );
    if text.is_empty() {
        text = [&values[1], &values[2]]
            .into_iter()
            .find(|v| !v.is_empty())
            .cloned()
            .unwrap_or_else(|| "Time entry".into());
    }
    text + suffix
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(date: &str, task: Option<&str>, note: Option<&str>) -> EntryText {
        EntryText {
            id: 1,
            date: Date::parse(date).ok(),
            person: Some("Ann".into()),
            task: task.map(String::from),
            note: note.map(String::from),
            ..Default::default()
        }
    }

    #[test]
    fn an_empty_placeholder_takes_its_separator_along() {
        let e = entry("2026-03-02", None, Some("call"));
        assert_eq!(
            describe(None, Layout::Detailed, &[&e], "%Y-%m-%d", None, ""),
            "2026-03-02 - Ann: call"
        );
        let e = entry("2026-03-02", None, None);
        assert_eq!(
            describe(None, Layout::Detailed, &[&e], "%d.%m.%Y", None, ""),
            "02.03.2026 - Ann"
        );
    }

    #[test]
    fn brackets_without_a_pair_go_and_days_make_a_period() {
        let none = EntryText::default();
        assert_eq!(
            describe(None, Layout::Project, &[&none], "%Y-%m-%d", Some("Web"), ""),
            "Web"
        );
        let (a, b) = (
            entry("2026-03-02", None, None),
            entry("2026-03-05", None, None),
        );
        assert_eq!(
            describe(
                None,
                Layout::Project,
                &[&b, &a],
                "%Y-%m-%d",
                Some("Web"),
                ""
            ),
            "Web (2026-03-02 – 2026-03-05)"
        );
        assert_eq!(
            describe(None, Layout::Task, &[&none], "%Y-%m-%d", None, ""),
            "Time entry"
        );
    }

    #[test]
    fn a_split_rate_is_written_behind_the_line() {
        assert_eq!(
            rate_suffix(Dec4::parse("1234.5").expect("number"), "EUR"),
            " – 1,234.50 EUR/h"
        );
        assert_eq!(
            template_problem(Some("{task} {nope}")),
            Some("unknown_placeholder")
        );
        assert_eq!(template_problem(Some("{task} {a b}")), None);
    }
}
