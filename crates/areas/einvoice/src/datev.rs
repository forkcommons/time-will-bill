//! DATEV EXTF Buchungsstapel CSV generator.

use chrono::Datelike;
use twb_core::{Date, Dec4};

/// One bill as DATEV needs it.
#[derive(Debug, Clone)]
pub struct DatevInvoice {
    pub total_amount: Dec4,
    pub issue_date: Option<Date>,
    pub invoice_number: String,
    pub id: i64,
    pub client_name: Option<String>,
}

fn money(value: Dec4) -> String {
    let text = value.format(2).unwrap_or_else(|_| value.to_string());
    text.replace('.', ",")
}

fn safe(text: Option<&str>, max_len: usize) -> String {
    let Some(text) = text.filter(|t| !t.is_empty()) else {
        return String::new();
    };
    let cleaned = text
        .replace(';', ",")
        .replace(['\n', '\r'], " ")
        .trim()
        .to_owned();
    cleaned.chars().take(max_len).collect()
}

/// Build EXTF CSV content for DATEV Buchungsstapel. Each invoice becomes one booking line.
pub fn build_datev_buchungsstapel(
    invoices: &[DatevInvoice],
    consultant_number: &str,
    client_number: &str,
    account_revenue: &str,
    account_receivable: &str,
    fiscal_year_start: Option<Date>,
) -> String {
    let now_dt = chrono::Utc::now();
    let now = now_dt.date_naive();
    let fy_start = fiscal_year_start
        .unwrap_or_else(|| Date::new(now.year(), 1, 1).unwrap_or_else(|_| Date::from_chrono(now)));
    let header = format!(
        "\"EXTF\";700;21;\"Buchungsstapel\";7;{};{};4;\"{}\";\"{}\";\"\";\"\";\"Time Will Bill\";1;0\n",
        now_dt.format("%Y%m%d%H%M%S"),
        fy_start.format("%Y%m%d"),
        safe(Some(consultant_number), 7),
        safe(Some(client_number), 5),
    );
    let columns = "Umsatz (ohne Soll/Haben-Kz);Soll/Haben-Kennzeichen;WKZ Umsatz;Kurs;Basis-Umsatz;WKZ Basis-Umsatz;Konto;Gegenkonto (ohne BU-Schlüssel);BU-Schlüssel;Belegdatum;Belegfeld 1;Belegfeld 2;Skonto;Buchungstext;Postensperre;Diverse Adressnummer;Geschäftspartnerbank;Sachverhalt;Zinssperre;Beleglink\n";
    let mut out = String::new();
    out.push_str(&header);
    out.push_str(columns);
    for inv in invoices {
        let amount = inv.total_amount;
        let issue = inv.issue_date.unwrap_or_else(|| Date::from_chrono(now));
        let belegdatum = issue.format("%d%m");
        let belegfeld1 = safe(Some(&inv.invoice_number), 36);
        let belegfeld1 = if belegfeld1.is_empty() {
            safe(Some(&inv.id.to_string()), 36)
        } else {
            belegfeld1
        };
        let text = {
            let t = safe(inv.client_name.as_deref(), 60);
            if t.is_empty() { "Kunde".to_owned() } else { t }
        };
        out.push_str(&format!(
            "{};H;EUR;;;;{};{};;{};{};;;{};;;;;;\n",
            money(amount),
            safe(Some(account_revenue), 100),
            safe(Some(account_receivable), 100),
            belegdatum,
            belegfeld1,
            text
        ));
    }
    out
}
