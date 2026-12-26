//! Sanitized HTML for a chat message, as the old `app/services/team_chat_render.py`:
//! markdown, `@name` mention chips and `#task-12` links. Raw HTML is escaped, never run.

use pulldown_cmark::{Event, Options, Parser, Tag, TagEnd, html};

/// HTML text, with `&`, `<`, `>` and quotes made safe.
pub fn escape_html(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#039;"),
            _ => out.push(ch),
        }
    }
    out
}

fn mention_char(ch: char) -> bool {
    ch.is_alphanumeric() || matches!(ch, '_' | '.' | '-')
}

fn word_char(ch: char) -> bool {
    ch.is_alphanumeric() || ch == '_'
}

/// The old render: markdown, then `@name` and `#task-12` chips inside the text.
pub fn render_message_html(text: &str) -> String {
    if text.is_empty() {
        return String::new();
    }
    let mut options = Options::empty();
    options.insert(Options::ENABLE_STRIKETHROUGH);
    let parser = Parser::new_ext(text, options);
    let mut out = String::new();
    let mut link_emitted: Vec<bool> = Vec::new();
    for event in parser {
        match event {
            Event::Start(Tag::Link {
                link_type,
                dest_url,
                title,
                id,
            }) => {
                let email = matches!(link_type, pulldown_cmark::LinkType::Email);
                if email || safe_href(&dest_url) {
                    link_emitted.push(true);
                    html::push_html(
                        &mut out,
                        std::iter::once(Event::Start(Tag::Link {
                            link_type,
                            dest_url,
                            title,
                            id,
                        })),
                    );
                } else {
                    link_emitted.push(false);
                }
            }
            Event::End(TagEnd::Link) => {
                if link_emitted.pop().unwrap_or(false) {
                    html::push_html(&mut out, std::iter::once(Event::End(TagEnd::Link)));
                }
            }
            Event::Start(Tag::Image { .. }) => {
                link_emitted.push(false);
            }
            Event::End(TagEnd::Image) => {
                link_emitted.pop();
            }
            Event::Text(t) => {
                write_text(&mut out, &t);
            }
            Event::Html(t) | Event::InlineHtml(t) => {
                // Raw HTML never runs: it is shown as text, as the old bleach step kept only text.
                html::push_html(&mut out, std::iter::once(Event::Text(t)));
            }
            Event::SoftBreak => {
                out.push_str("<br>");
            }
            other => {
                html::push_html(&mut out, std::iter::once(other));
            }
        }
    }
    out
}

/// Only http, https, mailto and relative addresses are kept in a link.
fn safe_href(url: &str) -> bool {
    let trimmed = url.trim();
    if trimmed.is_empty() || trimmed.starts_with('/') || trimmed.starts_with('#') {
        return true;
    }
    let lower = trimmed.to_ascii_lowercase();
    if lower.starts_with("http://") || lower.starts_with("https://") || lower.starts_with("mailto:")
    {
        return true;
    }
    // A colon before any slash means a scheme.
    let before_slash = trimmed.split(['/', '?', '#']).next().unwrap_or("");
    !before_slash.contains(':')
}

/// Writes one piece of text, with mention and task tokens replaced by chips.
fn write_text(out: &mut String, text: &str) {
    let chars: Vec<char> = text.chars().collect();
    let mut plain = String::new();
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '#' && is_task_start(&chars, i) {
            let mut end = i + 6;
            while end < chars.len() && chars[end].is_ascii_digit() {
                end += 1;
            }
            let boundary = end >= chars.len() || !word_char(chars[end]);
            if end > i + 6 && boundary {
                if !plain.is_empty() {
                    push_text(out, &plain);
                    plain.clear();
                }
                let id: String = chars[i + 6..end].iter().collect();
                out.push_str(&format!(
                    "<a class=\"chat-task-ref\" href=\"/tasks/{id}\" data-task-id=\"{}\">#task-{}</a>",
                    escape_html(&id),
                    escape_html(&id)
                ));
                i = end;
                continue;
            }
        }
        if chars[i] == '@' {
            let mut end = i + 1;
            while end < chars.len() && mention_char(chars[end]) {
                end += 1;
            }
            if end > i + 1 {
                if !plain.is_empty() {
                    push_text(out, &plain);
                    plain.clear();
                }
                let handle: String = chars[i + 1..end].iter().collect();
                out.push_str(&format!(
                    "<span class=\"chat-mention\" data-username=\"{}\">@{}</span>",
                    escape_html(&handle),
                    escape_html(&handle)
                ));
                i = end;
                continue;
            }
        }
        plain.push(chars[i]);
        i += 1;
    }
    if !plain.is_empty() {
        push_text(out, &plain);
    }
}

fn is_task_start(chars: &[char], i: usize) -> bool {
    let want = ['#', 't', 'a', 's', 'k', '-'];
    if i + want.len() > chars.len() {
        return false;
    }
    for (offset, w) in want.iter().enumerate() {
        let ch = chars[i + offset];
        if !ch.eq_ignore_ascii_case(w) {
            return false;
        }
    }
    i + want.len() < chars.len() && chars[i + want.len()].is_ascii_digit()
}

fn push_text(out: &mut String, text: &str) {
    out.push_str(&escape_html(text));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mentions_and_task_numbers_become_chips_and_html_is_safe() {
        let html = render_message_html("hi @sam see #task-12 & <b>");
        assert!(html.contains("<span class=\"chat-mention\" data-username=\"sam\">@sam</span>"));
        assert!(html.contains(
            "<a class=\"chat-task-ref\" href=\"/tasks/12\" data-task-id=\"12\">#task-12</a>"
        ));
        assert!(html.contains("&amp; &lt;b&gt;"));
        assert!(!html.contains("<b>"));
    }

    #[test]
    fn markdown_works_and_scripts_do_not() {
        assert!(render_message_html("**bold**").contains("<strong>bold</strong>"));
        assert!(render_message_html("~~gone~~").contains("<del>gone</del>"));
        assert!(render_message_html("`x < y`").contains("<code>x &lt; y</code>"));
        let bad = render_message_html("[click](javascript:alert(1))");
        assert!(!bad.contains("javascript:"));
        assert!(bad.contains("click"));
        let ok = render_message_html("[docs](https://example.test/a?b=1)");
        assert!(ok.contains("href=\"https://example.test/a?b=1\""));
        assert!(render_message_html("one\ntwo").contains("one<br>two"));
    }
}
