//! Every door that gives a file has an answer to "what about prices and costs?" (fix18). It is
//! marked (`Need::file_money`), or filtered by `core::table`, or it is on one of the short lists
//! below with its reason. A new door that gives a file and has no answer makes this test fail.
//!
//! The doors come from the registry. Which of them give a file is read from the source of the
//! handler and of the functions of its crate that it calls (broad marks: a false hit costs one
//! line in a list, a missed door would be a leak).

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use twb_core::serde_json::Value;

/// The handler leaves hidden prices and costs out of the file itself. Its source asks the right.
const CHECKS_ITSELF: &[(&str, &str)] = &[
    (
        "GET /api/v1/clients/export.csv",
        "the price columns are filled only with `see_prices`",
    ),
    (
        "GET /api/v1/exports/projects-report",
        "a `core::table` workbook with price and cost marks",
    ),
    (
        "GET /api/v1/exports/unpaid-hours",
        "the amount columns only with `see_prices`",
    ),
    (
        "GET /api/v1/exports/payroll",
        "rate and amount only with `see_prices`",
    ),
    (
        "GET /api/v1/mileage/export/pdf",
        "money columns only where the person may see them",
    ),
    (
        "GET /api/v1/per-diems/export/pdf",
        "money columns only where the person may see them",
    ),
    (
        "GET /api/v1/reports/project.pdf",
        "money columns and totals only with the right",
    ),
    (
        "GET /api/v1/reports/unpaid-hours.pdf",
        "money columns and totals only with the right",
    ),
    (
        "GET /api/v1/reports/time.pdf",
        "money columns and totals only with the right",
    ),
    (
        "GET /api/v1/reports/uninvoiced.pdf",
        "money columns and totals only with the right",
    ),
    (
        "GET /api/v1/reports/receivables.pdf",
        "money columns and totals only with the right",
    ),
    (
        "GET /api/v1/reports/profit.pdf",
        "money columns and totals only with the right",
    ),
];

/// No price and no cost is inside.
const NO_MONEY: &[(&str, &str)] = &[
    ("GET /public/bill.css", "a style sheet"),
    (
        "GET /public/bill.js",
        "the script of the private bill page, no bill data",
    ),
    ("GET /api/calendar/export", "calendar events and times"),
    ("GET /api/v1/reports/summary.pdf", "hours only"),
    ("GET /api/v1/reports/user.pdf", "hours only"),
    ("GET /api/v1/reports/task.pdf", "hours only"),
    ("GET /api/v1/reports/time-entries.pdf", "hours only"),
    ("GET /api/v1/reports/estimates-vs-actuals.pdf", "hours only"),
    ("GET /api/v1/exports/users-report", "hours only"),
    ("GET /api/v1/exports/tasks-report", "hours only"),
    ("GET /api/v1/exports/summary.pdf", "hours only"),
    (
        "GET /api/v1/time-entries/export/pdf",
        "hours and notes only",
    ),
    (
        "GET /api/v1/time-off/requests/{id}/pdf",
        "a time off request",
    ),
    (
        "GET /api/v1/imports/templates/time-entries",
        "an empty example with made-up rows",
    ),
    (
        "GET /api/v1/imports/templates/clients",
        "an empty example with made-up rows",
    ),
    (
        "GET /api/v1/invoice-pdf-templates/{page_size}/export",
        "a layout, no bill data",
    ),
    (
        "GET /api/v1/invoice-look-templates/{id}/download",
        "a layout, no bill data",
    ),
    (
        "GET /api/v1/invoice-look-templates/builtin/{name}/download",
        "a layout, no bill data",
    ),
    (
        "GET /api/v1/invoice-look-templates/html-assets/{*path}",
        "fonts and pictures of the built-in layouts",
    ),
    (
        "GET /api/v1/quote-pdf-layout/export-json/{page_size}",
        "a layout, no quote data",
    ),
    ("GET /api/v1/i18n/set-language", "a redirect"),
    ("POST /api/v1/i18n/set-language", "a redirect"),
    ("GET /metrics", "counts for monitoring"),
    ("GET /login/oidc", "a redirect to the sign-in service"),
    ("GET /auth/saml/login", "a redirect to the sign-in service"),
    (
        "GET /auth/saml/metadata",
        "sign-in settings for the sign-in service",
    ),
];

/// A file that a person uploaded: the program puts no price into it.
const UPLOADED: &[(&str, &str)] = &[
    (
        "GET /api/v1/invoices/{id}/images/{image}/base64",
        "an uploaded file",
    ),
    (
        "GET /api/v1/quotes/{id}/images/{image_id}/base64",
        "an uploaded file",
    ),
    (
        "GET /chat/channels/{channel_id}/attachments/{attachment_id}",
        "an uploaded file",
    ),
    (
        "GET /chat/channels/{channel_id}/attachments/{attachment_id}/preview",
        "an uploaded file",
    ),
    (
        "GET /chat/channels/{channel_id}/messages/{message_id}/attachments/download",
        "an uploaded file",
    ),
    (
        "GET /api/v1/clients/attachments/{attachment_id}/download",
        "an uploaded file",
    ),
    (
        "GET /api/v1/projects/attachments/{attachment_id}/download",
        "an uploaded file",
    ),
    (
        "GET /api/v1/comments/attachments/{id}/download",
        "an uploaded file",
    ),
    ("GET /api/v1/expenses/{id}/receipt", "an uploaded file"),
    ("GET /uploads/editor/{name}", "an uploaded file"),
    (
        "GET /uploads/portal_customization/{filename}",
        "an uploaded file",
    ),
    ("GET /api/v1/legal-entities/{id}/logo", "an uploaded file"),
    ("GET /uploads/logos/{filename}", "an uploaded file"),
    ("GET /api/v1/avatars/{filename}", "an uploaded file"),
];

/// The file is for the client it belongs to: a client of the portal, or the holder of the private
/// link of a bill. A client sees the prices of the own papers.
const FOR_THE_CLIENT: &[(&str, &str)] = &[
    ("GET /public/bills/{token}", "the page of the private link"),
    (
        "GET /api/v1/public/bills/{token}/pdf",
        "the bill of the private link",
    ),
    (
        "GET /api/v1/client-portal/invoices/{id}/pdf",
        "the client's own bill",
    ),
    (
        "GET /api/v1/client-portal/documents/{id}/download",
        "a document given to this client",
    ),
    (
        "GET /api/v1/client-portal/reports",
        "the client's own report",
    ),
];

/// The door answers no file: the program sends one somewhere else, or reads one from outside.
const ANSWERS_NO_FILE: &[(&str, &str)] = &[
    (
        "POST /api/v1/invoices/{id}/send-email",
        "mails the bill to the client",
    ),
    (
        "POST /api/v1/invoices/{id}/resend-email/{mail}",
        "mails the bill to the client",
    ),
    (
        "POST /api/v1/quotes/{id}/send-email",
        "mails the quote to the client",
    ),
    (
        "POST /api/v1/invoices/{id}/send-peppol",
        "sends the bill over Peppol",
    ),
    (
        "POST /api/v1/peppol/setup-wizard/send-test",
        "sends a made-up test document",
    ),
    (
        "POST /api/v1/inventory/purchase-orders/{id}/email",
        "mails the order to the supplier",
    ),
    (
        "POST /api/v1/invoices/{id}/costs/{cost}/bill",
        "takes an upload",
    ),
    (
        "POST /api/v1/invoices/{id}/expenses/{expense}/receipt",
        "takes an upload",
    ),
    (
        "POST /api/v1/public/bills/{token}/pay",
        "sends the payer to the gateway; a browser error page carries no bill data",
    ),
    (
        "POST /api/v1/calendar-integrations/{id}/test",
        "reads an outside calendar",
    ),
    (
        "POST /api/v1/calendar-integrations/{id}/sync",
        "reads an outside calendar",
    ),
    (
        "POST /api/v1/harvest-move-in/fetch",
        "reads files from Harvest",
    ),
    (
        "POST /api/v1/harvest-move-in/check",
        "reads files from Harvest",
    ),
    (
        "POST /api/v1/harvest-move-in/load",
        "reads files from Harvest",
    ),
    (
        "POST /api/v1/harvest-move-in/retry-files",
        "reads files from Harvest",
    ),
    (
        "POST /api/integrations/slack/events",
        "a short text to Slack",
    ),
    (
        "POST /mcp",
        "the AI helper asks the same doors with the rights of the key owner",
    ),
];

const FILE_MARKS: [&str; 14] = [
    "CONTENT_DISPOSITION",
    "content-disposition",
    "CONTENT_TYPE",
    "Body::from",
    "files::download(",
    ".download(",
    ".download_shows(",
    "download_file(",
    ".xlsx(",
    "\"application/pdf",
    "\"application/zip",
    "\"application/xml",
    "\"application/octet-stream",
    "\"text/c",
];

/// Marks of a file that the handler made by hand (not from a `core::table`).
const HAND_MADE: [&str; 3] = [
    "CONTENT_DISPOSITION",
    "files::download(",
    "files().download(",
];

struct Crate {
    /// All source, for the route declarations.
    all: String,
    /// Function name to the bodies with that name.
    functions: BTreeMap<String, Vec<String>>,
}

fn rust_files(folder: &Path, out: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(folder).expect("source folder") {
        let path = entry.expect("entry").path();
        if path.is_dir() {
            rust_files(&path, out);
        } else if path.extension().is_some_and(|e| e == "rs") {
            out.push(path);
        }
    }
}

/// The position after a string that starts at `at`.
fn after_string(s: &[u8], at: usize) -> usize {
    let mut i = at + 1;
    while i < s.len() && s[i] != b'"' {
        i += if s[i] == b'\\' { 2 } else { 1 };
    }
    i + 1
}

/// The end of the block that opens at or after `from`, skipping strings, characters and comments.
fn block_end(s: &[u8], from: usize) -> usize {
    let (mut i, mut depth) = (from, 0usize);
    while i < s.len() {
        match s[i] {
            b'"' => {
                i = after_string(s, i);
                continue;
            }
            b'\'' if s.get(i + 1) == Some(&b'\\') => i += 3,
            b'\'' if s.get(i + 2) == Some(&b'\'') => i += 2,
            b'/' if s.get(i + 1) == Some(&b'/') => {
                while i < s.len() && s[i] != b'\n' {
                    i += 1;
                }
            }
            b'{' => depth += 1,
            b'}' => {
                depth -= 1;
                if depth == 0 {
                    return i + 1;
                }
            }
            _ => {}
        }
        i += 1;
    }
    s.len()
}

fn is_name(c: u8) -> bool {
    c.is_ascii_alphanumeric() || c == b'_'
}

fn read_crate(area: &str) -> Crate {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let folder = if area == "core" {
        root.join("core")
    } else {
        root.join("areas").join(area)
    };
    let mut files = Vec::new();
    rust_files(&folder.join("src"), &mut files);
    let mut all = String::new();
    let mut functions: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for file in files {
        let text = std::fs::read_to_string(&file).expect("source");
        let code = text.split("#[cfg(test)]").next().unwrap_or("");
        all.push_str(code);
        let bytes = code.as_bytes();
        for (at, _) in code.match_indices("fn ") {
            let name: String = code[at + 3..]
                .chars()
                .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
                .collect();
            let Some(open) = code[at..].find('{') else {
                continue;
            };
            if name.is_empty() {
                continue;
            }
            let end = block_end(bytes, at + open);
            functions
                .entry(name)
                .or_default()
                .push(code[at..end].to_owned());
        }
    }
    Crate { all, functions }
}

/// The handler of a route: the last argument of `.get("path", need, handler)`.
fn handler(source: &str, method: &str, path: &str) -> Option<String> {
    let bytes = source.as_bytes();
    let quoted = format!("\"{path}\"");
    let call = format!("{}(", method.to_ascii_lowercase());
    for (at, _) in source.match_indices(&quoted) {
        if !source[..at].trim_end().ends_with(&call) {
            continue;
        }
        let (mut i, mut depth, mut last) = (at + quoted.len(), 0i32, at);
        while i < bytes.len() {
            match bytes[i] {
                b'"' => {
                    i = after_string(bytes, i);
                    continue;
                }
                b'(' | b'[' | b'{' => depth += 1,
                b')' | b']' | b'}' if depth == 0 => break,
                b')' | b']' | b'}' => depth -= 1,
                b',' if depth == 0 && !source[i + 1..].trim_start().starts_with(')') => {
                    last = i + 1
                }
                _ => {}
            }
            i += 1;
        }
        let text = source[last..i].trim().trim_end_matches(',');
        let text = text.split("::<").next().unwrap_or(text);
        return text.rsplit("::").next().map(str::to_owned);
    }
    None
}

/// The source of the handler and of every function of its crate that it calls by name.
fn reached(area: &Crate, handler: &str) -> String {
    let (mut seen, mut todo) = (BTreeSet::new(), vec![handler.to_owned()]);
    let mut out = String::new();
    while let Some(name) = todo.pop() {
        if name == "download" && name != handler || !seen.insert(name.clone()) {
            continue;
        }
        for body in area.functions.get(&name).into_iter().flatten() {
            out.push_str(body);
            let bytes = body.as_bytes();
            for (at, _) in body.match_indices('(') {
                let mut start = at;
                while start > 0 && is_name(bytes[start - 1]) {
                    start -= 1;
                }
                if start < at && (start == 0 || bytes[start - 1] != b'.') {
                    todo.push(body[start..at].to_owned());
                }
            }
        }
    }
    out
}

/// A `core::table` download: it takes the person and leaves hidden columns out.
fn from_table(text: &str) -> bool {
    let table = [".download(", ".download_shows(", ".xlsx("]
        .iter()
        .any(|call| {
            text.match_indices(call).any(|(at, _)| {
                let argument = text[at + call.len()..].trim_start();
                ["user", "&user", "&download_user", "c.user()", "&c.user()"]
                    .iter()
                    .any(|u| argument.starts_with(u))
            })
        });
    table && !HAND_MADE.iter().any(|m| text.contains(m))
}

#[test]
fn every_door_that_gives_a_file_answers_the_price_rule() {
    let described = twb_core::describe::describe(twb_server::areas()).expect("describe");
    let lists = [
        ("checks itself", CHECKS_ITSELF),
        ("no money inside", NO_MONEY),
        ("uploaded", UPLOADED),
        ("for the client", FOR_THE_CLIENT),
        ("answers no file", ANSWERS_NO_FILE),
    ];
    let mut listed: BTreeMap<&str, (&str, &str)> = BTreeMap::new();
    for (kind, list) in lists {
        for (door, reason) in list {
            assert!(
                listed.insert(door, (kind, reason)).is_none(),
                "{door} is listed twice"
            );
        }
    }
    let mut crates: BTreeMap<String, Crate> = BTreeMap::new();
    let (mut open, mut table) = (Vec::new(), Vec::new());
    let mut used = BTreeSet::new();
    let mut files = 0;
    for route in described["routes"].as_array().expect("routes") {
        let text = |key: &str| route[key].as_str().unwrap_or_default().to_owned();
        let (area, method, path) = (text("area"), text("method"), text("path"));
        let door = format!("{method} {path}");
        let source = crates
            .entry(area.clone())
            .or_insert_with(|| read_crate(&area));
        let name = handler(&source.all, &method, &path)
            .unwrap_or_else(|| panic!("{door}: no handler found in the source of {area}"));
        let code = reached(source, &name);
        assert!(!code.is_empty(), "{door}: no source of {name}");
        let marked = route["file_money"] != Value::Null;
        if !marked && !FILE_MARKS.iter().any(|m| code.contains(m)) {
            continue;
        }
        files += 1;
        let entry = listed.get(door.as_str());
        if let Some((kind, _)) = entry {
            used.insert(door.clone());
            assert!(!marked, "{door} is marked and also listed");
            if *kind == "checks itself" {
                assert!(
                    [
                        "see_prices",
                        "see_costs",
                        "show_money",
                        "rates_ok",
                        ".price()"
                    ]
                    .iter()
                    .any(|w| code.contains(w)),
                    "{door}: its source asks no right"
                );
            }
            continue;
        }
        if marked {
            continue;
        }
        if from_table(&code) {
            table.push(door);
            continue;
        }
        open.push(door);
    }
    assert!(files > 100, "the scan found only {files} file doors");
    assert!(table.len() > 20, "{table:?}");
    let stale: Vec<&str> = listed
        .keys()
        .copied()
        .filter(|d| !used.contains(*d))
        .collect();
    assert!(stale.is_empty(), "listed but no file door: {stale:?}");
    assert!(
        open.is_empty(),
        "file doors without an answer to the price rule:\n{}",
        open.join("\n")
    );
}
