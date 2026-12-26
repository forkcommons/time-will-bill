//! Currencies and exchange rates (`currencies`, `exchange_rates`), conversion, and fetching a rate
//! from the public services the old program used.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};
use ts_rs::TS;
use twb_core::rusqlite::{OptionalExtension, params};
use twb_core::{App, Change, Date, Dec4, Dec8, Error, Reader, Result, Tx, currency_decimals, http};

/// The codes offered when nothing else is known.
pub const COMMON: [&str; 6] = ["USD", "EUR", "GBP", "CHF", "CAD", "AUD"];
/// The currencies the old program listed as supported.
pub const SUPPORTED: [&str; 16] = [
    "USD", "EUR", "GBP", "JPY", "AUD", "CAD", "CHF", "CNY", "SEK", "NOK", "DKK", "PLN", "BRL",
    "INR", "ZAR", "MXN",
];
const SOURCES: [&str; 2] = [
    "https://api.exchangerate.host",
    "https://allratestoday.com/api/compat/exchangerate-host",
];
const LAST_SOURCE: &str = "https://api.exchangerate-api.com/v4/latest";

#[derive(Debug, Clone, Serialize, TS)]
pub struct Currency {
    pub code: String,
    pub name: String,
    pub symbol: Option<String>,
    pub decimal_places: i64,
    pub is_active: bool,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct ExchangeRate {
    pub id: i64,
    pub base_code: String,
    pub quote_code: String,
    pub rate: Dec8,
    pub date: Date,
    pub source: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize, TS)]
pub struct CurrencyInput {
    #[serde(default)]
    #[ts(optional)]
    pub code: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub name: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub symbol: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub decimal_places: Option<i64>,
    #[serde(default)]
    #[ts(optional)]
    pub is_active: Option<bool>,
}

#[derive(Debug, Clone, Default, Deserialize, TS)]
pub struct RateInput {
    #[serde(default)]
    #[ts(optional)]
    pub base_code: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub quote_code: Option<String>,
    #[serde(default)]
    #[ts(optional, type = "string")]
    pub rate: Option<serde_json::Value>,
    #[serde(default)]
    #[ts(optional)]
    pub date: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub source: Option<String>,
}

pub fn code(text: &str, field: &str) -> Result<String> {
    let code = text.trim().to_ascii_uppercase();
    if code.len() == 3 && code.bytes().all(|b| b.is_ascii_uppercase()) {
        Ok(code)
    } else {
        Err(Error::field(
            field,
            "A currency has three letters, like EUR.",
        ))
    }
}

pub fn currencies(r: &Reader) -> Result<Vec<Currency>> {
    let mut q = r.prepare(
        "SELECT code, name, symbol, decimal_places, is_active FROM currencies ORDER BY code",
    )?;
    let rows = q.query_map([], |x| {
        Ok(Currency {
            code: x.get(0)?,
            name: x.get(1)?,
            symbol: x.get(2)?,
            decimal_places: x.get(3)?,
            is_active: x.get(4)?,
        })
    })?;
    Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
}

fn currency(r: &Reader, code: &str) -> Result<Currency> {
    currencies(r)?
        .into_iter()
        .find(|c| c.code == code)
        .ok_or_else(|| Error::not_found("Currency not found"))
}

/// The codes a form offers: active currencies, those on bills, the office's and `extra`; with fewer
/// than two, the common ones too. Sorted.
pub fn choices(r: &Reader, extra: &[&str]) -> Result<Vec<String>> {
    let mut codes = BTreeSet::from([crate::office_currency(r)?]);
    let mut q = r.prepare(
        "SELECT code FROM currencies WHERE is_active = 1
         UNION SELECT currency_code FROM invoices WHERE currency_code IS NOT NULL",
    )?;
    for found in q.query_map([], |x| x.get::<_, String>(0))? {
        codes.insert(found?);
    }
    codes.extend(extra.iter().map(|c| c.to_string()));
    if codes.len() < 2 {
        codes.extend(COMMON.iter().map(|c| c.to_string()));
    }
    Ok(codes
        .into_iter()
        .filter(|c| code(c, "code").is_ok_and(|n| n == *c))
        .collect())
}

fn places(value: i64) -> Result<i64> {
    if (0..=4).contains(&value) {
        Ok(value)
    } else {
        Err(Error::field(
            "decimal_places",
            "Enter a number from 0 to 4.",
        ))
    }
}

pub fn create_currency(tx: &Tx, input: &CurrencyInput) -> Result<Currency> {
    let name = input.name.as_deref().map(str::trim).unwrap_or_default();
    let raw = input.code.as_deref().unwrap_or_default();
    if raw.trim().is_empty() || name.is_empty() {
        let mut gone = Vec::new();
        if raw.trim().is_empty() {
            gone.push("code");
        }
        if name.is_empty() {
            gone.push("name");
        }
        return Err(Error::invalid(format!(
            "Missing required fields: {}",
            gone.join(", ")
        )));
    }
    let code = code(raw, "code")?;
    if currency(tx, &code).is_ok() {
        return Err(Error::field("code", "Currency already exists"));
    }
    let decimals = places(
        input
            .decimal_places
            .unwrap_or(i64::from(currency_decimals(&code))),
    )?;
    tx.execute(
        "INSERT INTO currencies (code, name, symbol, decimal_places, is_active, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?6)",
        params![code, name, input.symbol, decimals, input.is_active.unwrap_or(true), tx.now()],
    )?;
    let made = currency(tx, &code)?;
    tx.log(Change::created("currency", 0, &code).after(&made))?;
    Ok(made)
}

/// Changes the fields that are sent; the code stays.
pub fn update_currency(tx: &Tx, code: &str, input: &CurrencyInput) -> Result<Currency> {
    let code = code.to_ascii_uppercase();
    let old = currency(tx, &code)?;
    let name = match input.name.as_deref().map(str::trim) {
        Some("") => return Err(Error::field("name", "This field is required.")),
        Some(n) => n.to_owned(),
        None => old.name.clone(),
    };
    tx.execute(
        "UPDATE currencies SET name = ?1, symbol = ?2, decimal_places = ?3, is_active = ?4, updated_at = ?5 WHERE code = ?6",
        params![
            name,
            input.symbol.clone().or_else(|| old.symbol.clone()),
            places(input.decimal_places.unwrap_or(old.decimal_places))?,
            input.is_active.unwrap_or(old.is_active),
            tx.now(),
            code
        ],
    )?;
    let new = currency(tx, &code)?;
    tx.log(
        Change::updated("currency", 0, &code)
            .before(&old)
            .after(&new),
    )?;
    Ok(new)
}

const RATE_COLUMNS: &str = "id, base_code, quote_code, rate, date, source";

fn read_rate(x: &twb_core::rusqlite::Row) -> twb_core::rusqlite::Result<ExchangeRate> {
    Ok(ExchangeRate {
        id: x.get(0)?,
        base_code: x.get(1)?,
        quote_code: x.get(2)?,
        rate: x.get(3)?,
        date: x.get(4)?,
        source: x.get(5)?,
    })
}

/// The newest 200 rates that fit; a date that is not a date is left out.
pub fn rates(
    r: &Reader,
    base: Option<&str>,
    quote: Option<&str>,
    date: Option<&str>,
) -> Result<Vec<ExchangeRate>> {
    let upper = |v: Option<&str>| v.filter(|v| !v.is_empty()).map(str::to_ascii_uppercase);
    let day = date.and_then(|d| Date::parse(d).ok());
    let mut q = r.prepare(&format!(
        "SELECT {RATE_COLUMNS} FROM exchange_rates WHERE (?1 IS NULL OR base_code = ?1)
           AND (?2 IS NULL OR quote_code = ?2) AND (?3 IS NULL OR date = ?3) ORDER BY date DESC, id DESC LIMIT 200"
    ))?;
    let rows = q.query_map(params![upper(base), upper(quote), day], read_rate)?;
    Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
}

fn rate_row(r: &Reader, id: i64) -> Result<ExchangeRate> {
    r.query_row(
        &format!("SELECT {RATE_COLUMNS} FROM exchange_rates WHERE id = ?1"),
        [id],
        read_rate,
    )
    .optional()?
    .ok_or_else(|| Error::not_found("Exchange rate not found"))
}

fn rate_value(value: &serde_json::Value) -> Result<Dec8> {
    let bad = || Error::field("rate", "Invalid rate");
    let text = match value {
        serde_json::Value::String(s) => s.trim().to_owned(),
        serde_json::Value::Number(n) => n.to_string(),
        _ => return Err(bad()),
    };
    let rate = Dec8::parse(&text).map_err(|_| bad())?;
    if rate <= Dec8::ZERO {
        return Err(bad());
    }
    Ok(rate)
}

fn day(text: &str) -> Result<Date> {
    Date::parse(text.trim()).map_err(|_| Error::field("date", "Invalid date"))
}

fn exists(r: &Reader, base: &str, quote: &str, date: Date, except: Option<i64>) -> Result<bool> {
    Ok(r.query_row(
        "SELECT EXISTS (SELECT 1 FROM exchange_rates WHERE base_code = ?1 AND quote_code = ?2 AND date = ?3 AND id IS NOT ?4)",
        params![base, quote, date, except],
        |x| x.get(0),
    )?)
}

fn twice() -> Error {
    Error::conflict("There is already a rate for these currencies on this day.")
}

pub fn create_rate(tx: &Tx, input: &RateInput) -> Result<ExchangeRate> {
    let text = |v: &Option<String>| v.as_deref().map(str::trim).unwrap_or_default().to_owned();
    let (base, quote, date) = (
        text(&input.base_code),
        text(&input.quote_code),
        text(&input.date),
    );
    let rate = input
        .rate
        .as_ref()
        .filter(|v| !v.is_null() && v.as_str() != Some(""));
    let gone: Vec<&str> = [
        ("base_code", base.is_empty()),
        ("quote_code", quote.is_empty()),
        ("rate", rate.is_none()),
        ("date", date.is_empty()),
    ]
    .iter()
    .filter(|(_, missing)| *missing)
    .map(|(name, _)| *name)
    .collect();
    let Some(rate) = rate.filter(|_| gone.is_empty()) else {
        return Err(Error::invalid(format!(
            "Missing required fields: {}",
            gone.join(", ")
        )));
    };
    let rate = rate_value(rate)?;
    let date = day(&date)?;
    let (base, quote) = (base.to_ascii_uppercase(), quote.to_ascii_uppercase());
    if currency(tx, &base).is_err() || currency(tx, &quote).is_err() {
        return Err(Error::invalid(
            "Base and quote currencies must exist before creating an exchange rate",
        ));
    }
    if exists(tx, &base, &quote, date, None)? {
        return Err(twice());
    }
    tx.execute(
        "INSERT INTO exchange_rates (base_code, quote_code, rate, date, source, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?6)",
        params![base, quote, rate, date, input.source, tx.now()],
    )?;
    let made = rate_row(tx, tx.last_insert_rowid())?;
    tx.log(Change::created("exchange_rate", made.id, format!("{base}/{quote}")).after(&made))?;
    Ok(made)
}

/// Changes rate, day or source.
pub fn update_rate(tx: &Tx, id: i64, input: &RateInput) -> Result<ExchangeRate> {
    let old = rate_row(tx, id)?;
    let rate = input
        .rate
        .as_ref()
        .map(rate_value)
        .transpose()?
        .unwrap_or(old.rate);
    let date = input
        .date
        .as_deref()
        .filter(|d| !d.is_empty())
        .map(day)
        .transpose()?
        .unwrap_or(old.date);
    if exists(tx, &old.base_code, &old.quote_code, date, Some(id))? {
        return Err(twice());
    }
    tx.execute(
        "UPDATE exchange_rates SET rate = ?1, date = ?2, source = ?3, updated_at = ?4 WHERE id = ?5",
        params![rate, date, input.source.clone().or_else(|| old.source.clone()), tx.now(), id],
    )?;
    let new = rate_row(tx, id)?;
    tx.log(
        Change::updated(
            "exchange_rate",
            id,
            format!("{}/{}", new.base_code, new.quote_code),
        )
        .before(&old)
        .after(&new),
    )?;
    Ok(new)
}

fn stored(r: &Reader, base: &str, quote: &str, date: Date) -> Result<Option<Dec8>> {
    Ok(r.query_row(
        "SELECT rate FROM exchange_rates WHERE base_code = ?1 AND quote_code = ?2 AND date = ?3",
        params![base, quote, date],
        |x| x.get(0),
    )
    .optional()?)
}

/// `amount / rate`, rounded once, half away from zero.
fn divide(amount: Dec4, rate: Dec8, decimals: u32) -> Result<Dec4> {
    let step = 10i128.pow(4 - decimals.min(4));
    let n = i128::from(amount.raw()) * i128::from(Dec8::SCALE);
    let d = i128::from(rate.raw()) * step;
    if d == 0 {
        return Err(Error::field("rate", "Invalid rate"));
    }
    let half = if n < 0 { -(d / 2) } else { d / 2 };
    i64::try_from((n + half) / d * step)
        .map(Dec4::from_raw)
        .map_err(|_| Error::invalid("The number is too large."))
}

/// `amount` in the other money, with the stored rate of that day (or of the other direction),
/// rounded to the decimals of the target. `None`: no rate is stored for that day.
pub fn convert(r: &Reader, amount: Dec4, from: &str, to: &str, date: Date) -> Result<Option<Dec4>> {
    if from == to {
        return Ok(Some(amount));
    }
    let decimals = currency_decimals(to);
    if let Some(rate) = stored(r, from, to, date)? {
        return Ok(Some(amount.convert(rate, decimals)?));
    }
    Ok(match stored(r, to, from, date)? {
        Some(rate) => Some(divide(amount, rate, decimals)?),
        None => None,
    })
}

/// A bill's total in every other active currency, at today's rate (old
/// `CurrencyService.auto_convert_invoice`). A currency with no rate keeps the total, as the old
/// `convert` returned the amount it could not convert. Ordered by currency code.
pub fn auto_convert_invoice(
    r: &Reader,
    currency: &str,
    total: Dec4,
) -> Result<Vec<(String, Dec4)>> {
    let base = currency.trim().to_ascii_uppercase();
    let today = r.today()?;
    let mut q = r.prepare(
        "SELECT code FROM currencies WHERE is_active = 1 AND upper(code) <> ?1 ORDER BY code",
    )?;
    let codes: Vec<String> = q
        .query_map([&base], |x| x.get(0))?
        .collect::<twb_core::rusqlite::Result<_>>()?;
    let mut out = Vec::with_capacity(codes.len());
    for code in codes {
        let amount = convert(r, total, &base, &code, today)?.unwrap_or(total);
        out.push((code, amount));
    }
    Ok(out)
}

async fn ask(app: &App, url: String, quote: &str, needs_success: bool) -> Option<Dec8> {
    let reply = app.send(http::Request::get(url)).await.ok()?;
    if reply.status != 200 {
        return None;
    }
    let data: serde_json::Value = reply.json().ok()?;
    if needs_success && data.get("success").and_then(serde_json::Value::as_bool) != Some(true) {
        return None;
    }
    rate_value(data.get("rates")?.get(quote)?).ok()
}

/// Asks the services in turn for the rate of that day. `None` when none of them answers.
pub async fn fetch(app: &App, base: &str, quote: &str, date: Date) -> Result<Option<Dec8>> {
    let (base, quote) = (code(base, "base_code")?, code(quote, "quote_code")?);
    for source in SOURCES {
        let url = format!("{source}/{date}?base={base}&symbols={quote}");
        if let Some(rate) = ask(app, url, &quote, true).await {
            return Ok(Some(rate));
        }
    }
    // The last service only knows today's rates.
    Ok(ask(app, format!("{LAST_SOURCE}/{base}"), &quote, false).await)
}

/// Keeps a fetched rate; does nothing when a currency is unknown or the day already has one.
pub fn store(tx: &Tx, base: &str, quote: &str, date: Date, rate: Dec8) -> Result<bool> {
    let changed = tx.execute(
        "INSERT OR IGNORE INTO exchange_rates (base_code, quote_code, rate, date, source, created_at, updated_at)
         SELECT ?1, ?2, ?3, ?4, 'exchangerate.host', ?5, ?5
         WHERE EXISTS (SELECT 1 FROM currencies WHERE code = ?1) AND EXISTS (SELECT 1 FROM currencies WHERE code = ?2)",
        params![base, quote, rate, date, tx.now()],
    )?;
    Ok(changed > 0)
}

/// The rate of that day: stored (in either direction) or fetched and stored.
pub async fn rate_for(app: &App, base: &str, quote: &str, date: Date) -> Result<Option<Dec8>> {
    let (b, q) = (code(base, "base_code")?, code(quote, "quote_code")?);
    let (found, back) = {
        let (b, q) = (b.clone(), q.clone());
        app.read(move |r| Ok((stored(r, &b, &q, date)?, stored(r, &q, &b, date)?)))
            .await?
    };
    if let Some(rate) = found {
        return Ok(Some(rate));
    }
    if let Some(rate) = back {
        let one = i128::from(Dec8::SCALE);
        let d = i128::from(rate.raw());
        return Ok(i64::try_from((one * one + d / 2) / d)
            .ok()
            .map(Dec8::from_raw));
    }
    let Some(rate) = fetch(app, &b, &q, date).await? else {
        return Ok(None);
    };
    app.write(move |tx| store(tx, &b, &q, date, rate)).await?;
    Ok(Some(rate))
}

/// Fetches today's rate from `base` to every active currency. Returns how many were stored.
pub async fn update_all(app: &App, base: &str) -> Result<usize> {
    let base = code(base, "base_code")?;
    let (today, quotes) = app.read(|r| Ok((r.today()?, currencies(r)?))).await?;
    let mut updated = 0;
    for c in quotes.into_iter().filter(|c| c.is_active && c.code != base) {
        if let Some(rate) = fetch(app, &base, &c.code, today).await? {
            let (b, q) = (base.clone(), c.code.clone());
            if app.write(move |tx| store(tx, &b, &q, today, rate)).await? {
                updated += 1;
            }
        }
    }
    Ok(updated)
}
