//! The three mails of this area, as the old `email/scheduled_report.html`,
//! `email/weekly_summary.html` and `email/unpaid_hours_report.html`.

use serde_json::{Map, Value};
use twb_core::{Date, Dec4};

fn esc(text: &str) -> String {
    twb_salesreports::rules::html_escape(text)
}

fn dec(value: &Dec4, decimals: u32) -> String {
    value.format(decimals).unwrap_or_else(|_| value.to_string())
}

fn title_words(key: &str) -> String {
    key.split(['_', ' '])
        .filter(|part| !part.is_empty())
        .map(|part| {
            let mut chars = part.chars();
            match chars.next() {
                Some(first) => {
                    first.to_uppercase().collect::<String>() + &chars.as_str().to_lowercase()
                }
                None => String::new(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// How the old scheduled report template prints one value of a row.
fn value_text(value: &Value) -> String {
    match value {
        Value::Null => String::new(),
        Value::String(s) => s.clone(),
        Value::Bool(b) => if *b { "True" } else { "False" }.to_owned(),
        Value::Number(n) => {
            if let Some(i) = n.as_i64() {
                i.to_string()
            } else if let Some(f) = n.as_f64() {
                if f.fract() == 0.0 {
                    format!("{}", f as i64)
                } else {
                    format!("{f:.2}")
                }
            } else {
                n.to_string()
            }
        }
        other => other.to_string(),
    }
}

fn number_text(value: &Value, decimals: u32) -> String {
    match value {
        Value::Number(n) => {
            if let Some(f) = n.as_f64() {
                let places = decimals as usize;
                format!("{f:.places$}")
            } else {
                n.to_string()
            }
        }
        Value::String(s) => s.clone(),
        other => other.to_string(),
    }
}

fn truthy(value: Option<&Value>) -> bool {
    match value {
        None | Some(Value::Null) | Some(Value::Bool(false)) => false,
        Some(Value::Number(n)) => n.as_f64().is_some_and(|f| f != 0.0),
        Some(Value::String(s)) => !s.is_empty(),
        Some(Value::Array(a)) => !a.is_empty(),
        Some(Value::Object(o)) => !o.is_empty(),
        Some(Value::Bool(true)) => true,
    }
}

/// The old `email/scheduled_report.html`: `(text_body, html_body)`. The subject is
/// `Scheduled Report: {text_title}`.
pub fn scheduled_report(
    report_name: &str,
    text_title: &str,
    summary: &Map<String, Value>,
    data: &[Map<String, Value>],
    generated_at: &str,
    custom_field: Option<(&str, &str)>,
) -> (String, String) {
    let text = format!("Scheduled Report: {text_title}\n\nGenerated at: {generated_at}");

    let mut summary_html = String::new();
    summary_html.push_str(&format!(
        "<p><strong>Total Entries:</strong> {}</p>",
        esc(&summary
            .get("total_entries")
            .map(value_text)
            .unwrap_or_else(|| "0".to_owned()))
    ));
    if let Some(hours) = summary.get("total_hours")
        && truthy(Some(hours))
    {
        summary_html.push_str(&format!(
            "<p><strong>Total Hours:</strong> {}</p>",
            esc(&number_text(hours, 2))
        ));
    }
    if let Some(amount) = summary.get("total_amount")
        && !amount.is_null()
    {
        summary_html.push_str(&format!(
            "<p><strong>Total Amount:</strong> {}</p>",
            esc(&number_text(amount, 2))
        ));
    }
    if let Some(count) = summary.get("invoice_count")
        && !count.is_null()
    {
        summary_html.push_str(&format!(
            "<p><strong>Invoice Count:</strong> {}</p>",
            esc(&value_text(count))
        ));
    }
    if truthy(summary.get("unpaid_only")) {
        summary_html.push_str("<p><strong>Unpaid Hours Only:</strong> Yes</p>");
    }

    let mut table_html = String::new();
    if let Some(first) = data.first() {
        table_html.push_str("<h2>Report Data</h2><table><thead><tr>");
        for key in first.keys() {
            table_html.push_str(&format!("<th>{}</th>", esc(&title_words(key))));
        }
        table_html.push_str("</tr></thead><tbody>");
        for row in data {
            table_html.push_str("<tr>");
            for key in first.keys() {
                let cell = row.get(key).map(value_text).unwrap_or_default();
                table_html.push_str(&format!("<td>{}</td>", esc(&cell)));
            }
            table_html.push_str("</tr>");
        }
        table_html.push_str("</tbody></table>");
    } else {
        table_html.push_str("<p>No data found for this report.</p>");
    }

    let filter_html = match custom_field {
        Some((name, value)) => format!("<p>Filter: {} = {}</p>", esc(name), esc(value)),
        None => String::new(),
    };

    let html = format!(
        "<!DOCTYPE html><html><head><meta charset=\"UTF-8\"><meta name=\"viewport\" content=\"width=device-width, initial-scale=1.0\">\
<title>{title}</title><style>\
body{{font-family:Arial,sans-serif;line-height:1.6;color:#333;max-width:800px;margin:0 auto;padding:20px}}\
.header{{background-color:#1B4D89;color:white;padding:20px;border-radius:5px 5px 0 0}}\
.content{{background-color:#f9fafb;padding:20px;border:1px solid #e5e7eb}}\
.summary{{background-color:white;padding:15px;margin:15px 0;border-radius:5px;border-left:4px solid #1B4D89}}\
table{{width:100%;border-collapse:collapse;margin:20px 0;background-color:white}}\
th,td{{padding:12px;text-align:left;border-bottom:1px solid #e5e7eb}}\
th{{background-color:#f3f4f6;font-weight:bold}}\
.footer{{margin-top:20px;padding:15px;background-color:#f3f4f6;border-radius:0 0 5px 5px;font-size:12px;color:#6b7280}}\
</style></head><body>\
<div class=\"header\"><h1>{title}</h1>{filter}</div>\
<div class=\"content\"><div class=\"summary\"><h2>Summary</h2>{summary}</div>{table}</div>\
<div class=\"footer\"><p>Generated at: {generated}</p><p>This is an automated report from Time Will Bill.</p></div>\
</body></html>",
        title = esc(report_name),
        filter = filter_html,
        summary = summary_html,
        table = table_html,
        generated = esc(generated_at),
    );
    (text, html)
}

/// The old `send_weekly_summary` and `email/weekly_summary.html`: `(subject, text, html)`.
pub fn weekly_summary(
    display_name: &str,
    start: Date,
    end: Date,
    hours_worked: Dec4,
    projects: &[(String, Dec4)],
    reports_url: Option<&str>,
) -> (String, String, String) {
    let subject = format!("Your Weekly Time Summary ({start} to {end})");
    let hours_1 = dec(&hours_worked, 1);
    let project_summary = projects
        .iter()
        .map(|(name, hours)| format!("- {name}: {} hours", dec(hours, 1)))
        .collect::<Vec<_>>()
        .join("\n");
    let reports_line = match reports_url {
        Some(url) => format!("\nView detailed reports: {url}\n"),
        None => "\n".to_owned(),
    };
    let text = format!(
        "Hello {display_name},\n\nHere's your time tracking summary for the week of {start} to {end}:\n\n\
Total Hours: {hours_1}\n\nHours by Project:\n{project_summary}\n\nKeep up the great work!\n\
{reports_line}---\nTime Will Bill - Time Tracking & Project Management"
    );

    let rows = projects
        .iter()
        .map(|(name, hours)| {
            format!(
                "<tr><td>{}</td><td style=\"text-align:right\"><strong>{}</strong></td></tr>",
                esc(name),
                dec(hours, 1)
            )
        })
        .collect::<String>();
    let button = match reports_url {
        Some(url) => format!(
            "<center><a href=\"{}\" style=\"display:inline-block;padding:12px 24px;background-color:#1B4D89;color:white;text-decoration:none;border-radius:5px;margin-top:15px\">View Detailed Reports</a></center>",
            esc(url)
        ),
        None => String::new(),
    };
    let html = format!(
        "<!DOCTYPE html><html><head><meta charset=\"UTF-8\"><style>\
body{{font-family:Arial,sans-serif;line-height:1.6;color:#333;max-width:600px;margin:0 auto;padding:20px}}\
.header{{background-color:#10b981;color:white;padding:20px;text-align:center;border-radius:5px}}\
.content{{background-color:#f9fafb;padding:20px;margin-top:20px;border-radius:5px}}\
.summary-box{{background-color:white;padding:20px;margin:15px 0;text-align:center;border-radius:5px;border:2px solid #10b981}}\
.summary-box h2{{margin:0;color:#10b981;font-size:36px}}\
.summary-box p{{margin:5px 0;color:#6b7280}}\
.projects-table{{width:100%;background-color:white;margin:15px 0;border-radius:5px;overflow:hidden}}\
.projects-table table{{width:100%;border-collapse:collapse}}\
.projects-table th{{background-color:#e0f2fe;padding:12px;text-align:left;font-weight:bold}}\
.projects-table td{{padding:12px;border-bottom:1px solid #e5e7eb}}\
.footer{{text-align:center;color:#6b7280;font-size:12px;margin-top:30px;padding-top:20px;border-top:1px solid #e5e7eb}}\
</style></head><body>\
<div class=\"header\"><h1>Your Weekly Summary</h1><p>{start} to {end}</p></div>\
<div class=\"content\"><p>Hello {name},</p>\
<p>Here's your time tracking summary for the past week:</p>\
<div class=\"summary-box\"><p>Total Hours Worked</p><h2>{hours}</h2><p>hours</p></div>\
<h3 style=\"margin-top:30px\">Hours by Project</h3>\
<div class=\"projects-table\"><table><thead><tr><th>Project</th><th style=\"text-align:right\">Hours</th></tr></thead>\
<tbody>{rows}</tbody></table></div>\
<p style=\"margin-top:20px\">Keep up the great work!</p>{button}</div>\
<div class=\"footer\"><p>Time Will Bill - Time Tracking & Project Management</p>\
<p>To manage your notification preferences, visit your user settings.</p></div>\
</body></html>",
        start = esc(&start.to_string()),
        end = esc(&end.to_string()),
        name = esc(display_name),
        hours = hours_1,
        rows = rows,
        button = button,
    );
    (subject, text, html)
}

/// The old monthly unpaid hours report (`email/unpaid_hours_report.html`):
/// `(subject, text, html)`.
pub fn unpaid_hours_report(
    initial: &str,
    start: Date,
    end: Date,
    report: &twb_salesreports::store::SalesmanSummary,
    reports_url: Option<&str>,
) -> (String, String, String) {
    let subject = format!("Monthly Unpaid Hours Report - {initial} ({start} to {end})");
    let total_hours = dec(&report.total_hours, 2);
    let mut text = format!(
        "Unpaid Hours Report for {initial}\n\nTotal Hours: {total_hours}\nTotal Entries: {}\n\nClients: {}\n\nProjects: {}\n\nPlease review these entries and create invoices as needed.\n",
        report.total_entries,
        report.clients.join(", "),
        report.projects.join(", "),
    );
    if let Some(url) = reports_url {
        text.push_str(&format!("\nView Reports in Time Will Bill: {url}\n"));
    }
    let rows = report
        .entries
        .iter()
        .map(|entry| {
            let notes: String = entry.notes.chars().take(50).collect();
            let more = if entry.notes.chars().count() > 50 { "..." } else { "" };
            format!(
                "<tr><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td style=\"text-align:right\"><span style=\"background-color:#f59e0b;color:white;padding:4px 8px;border-radius:4px;font-weight:bold\">{}</span></td><td>{}{}</td></tr>",
                esc(&entry.date),
                esc(&entry.client),
                esc(&entry.project),
                esc(&entry.user),
                dec(&entry.duration, 2),
                esc(&notes),
                more,
            )
        })
        .collect::<String>();
    let button = match reports_url {
        Some(url) => format!(
            "<center><a href=\"{}\" style=\"display:inline-block;padding:12px 24px;background-color:#1B4D89;color:white;text-decoration:none;border-radius:5px;margin-top:15px\">View Reports in Time Will Bill</a></center>",
            esc(url)
        ),
        None => String::new(),
    };
    let html = format!(
        "<!DOCTYPE html><html><head><meta charset=\"UTF-8\"><style>\
body{{font-family:Arial,sans-serif;line-height:1.6;color:#333;max-width:800px;margin:0 auto;padding:20px}}\
.header{{background-color:#f59e0b;color:white;padding:20px;text-align:center;border-radius:5px}}\
.content{{background-color:#f9fafb;padding:20px;margin-top:20px;border-radius:5px}}\
.summary-box{{background-color:white;padding:20px;margin:15px 0;text-align:center;border-radius:5px;border:2px solid #f59e0b}}\
.summary-box h2{{margin:0;color:#f59e0b;font-size:36px}}\
.summary-box p{{margin:5px 0;color:#6b7280}}\
.warning-box{{background-color:#fef3c7;border-left:4px solid #f59e0b;padding:15px;margin:15px 0;border-radius:5px}}\
.clients-section{{margin:20px 0}}\
.entries-table{{width:100%;border-collapse:collapse;margin-top:10px}}\
.entries-table th{{background-color:#e0f2fe;padding:10px;text-align:left;font-weight:bold;font-size:12px}}\
.entries-table td{{padding:8px;border-bottom:1px solid #e5e7eb;font-size:12px}}\
.footer{{text-align:center;color:#6b7280;font-size:12px;margin-top:30px;padding-top:20px;border-top:1px solid #e5e7eb}}\
</style></head><body>\
<div class=\"header\"><h1>Unpaid Hours Report</h1><p>Salesman: {initial}</p><p>{start} to {end}</p></div>\
<div class=\"content\"><p>Hello,</p>\
<p>This report contains all unpaid (unbilled) hours for clients assigned to you ({initial}).</p>\
<div class=\"summary-box\"><p>Total Unpaid Hours</p><h2>{hours}</h2><p>{entries} time entries</p></div>\
<div class=\"warning-box\"><strong>Action Required:</strong> These hours need to be reviewed and billed to clients.</div>\
<div class=\"clients-section\"><h3>Clients with Unpaid Hours:</h3><p><strong>{clients}</strong></p></div>\
<div class=\"clients-section\"><h3>Projects with Unpaid Hours:</h3><p><strong>{projects}</strong></p></div>\
{entries_html}\
<p style=\"margin-top:20px\">Please review these entries and create invoices as needed.</p>{button}</div>\
<div class=\"footer\"><p>Time Will Bill - Time Tracking & Project Management</p>\
<p>This is an automated report. For questions, please contact your administrator.</p></div>\
</body></html>",
        initial = esc(initial),
        start = esc(&start.to_string()),
        end = esc(&end.to_string()),
        hours = total_hours,
        entries = report.total_entries,
        clients = esc(&report.clients.join(", ")),
        projects = esc(&report.projects.join(", ")),
        entries_html = if report.entries.is_empty() {
            String::new()
        } else {
            format!(
                "<h3 style=\"margin-top:30px\">Time Entry Details</h3><table class=\"entries-table\"><thead><tr>\
<th>Date</th><th>Client</th><th>Project</th><th>User</th><th style=\"text-align:right\">Hours</th><th>Notes</th>\
</tr></thead><tbody>{rows}</tbody></table>"
            )
        },
        button = button,
    );
    (subject, text, html)
}
