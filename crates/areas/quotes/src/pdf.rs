//! The PDF of a quote: the visual template JSON of its page size, rendered through `twb-pdf`,
//! with the built-in layout as a fallback.

use twb_core::rusqlite::OptionalExtension;
use twb_core::{App, Date, Dec4, Error, Reader, Result};
use twb_pdf::{
    AmountLine, BillDoc, BillKind, BillLine, ImageData, Look, Party, PlacedImage, ProjectInfo,
    TaxLine,
};

use crate::rules;
use crate::store::{self, Quote};

/// Width and height in millimetres of the old decorative image position unit.
fn mm(value: Dec4) -> f32 {
    value.raw() as f32 / 10000.0
}

/// `1,234.50 EUR`, as the old `format_money` in quote templates.
pub fn money_text(value: Dec4, currency: &str, with_currency: bool) -> String {
    let decimals = twb_core::currency_decimals(currency);
    let text = value.format(decimals).unwrap_or_else(|_| value.to_string());
    let (sign, rest) = match text.strip_prefix('-') {
        Some(r) => ("-", r),
        None => ("", text.as_str()),
    };
    let (whole, frac) = rest.split_once('.').unwrap_or((rest, ""));
    let mut grouped = String::new();
    for (i, c) in whole.chars().enumerate() {
        if i > 0 && (whole.len() - i) % 3 == 0 {
            grouped.push(',');
        }
        grouped.push(c);
    }
    let number = if frac.is_empty() {
        format!("{sign}{grouped}")
    } else {
        format!("{sign}{grouped}.{frac}")
    };
    if with_currency && !currency.is_empty() {
        format!("{number} {currency}")
    } else {
        number
    }
}

fn month_name(month: u32, short: bool) -> &'static str {
    const SHORT: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    const FULL: [&str; 12] = [
        "January",
        "February",
        "March",
        "April",
        "May",
        "June",
        "July",
        "August",
        "September",
        "October",
        "November",
        "December",
    ];
    let index = (month.saturating_sub(1) as usize).min(11);
    if short { SHORT[index] } else { FULL[index] }
}

/// A safe strftime-like date text. Unknown tokens stay as written.
pub fn format_date(date: Date, pattern: &str) -> String {
    let mut out = String::new();
    let mut chars = pattern.chars().peekable();
    while let Some(c) = chars.next() {
        if c != '%' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('d') => out.push_str(&format!("{:02}", date.day())),
            Some('m') => out.push_str(&format!("{:02}", date.month())),
            Some('Y') => out.push_str(&date.year().to_string()),
            Some('y') => out.push_str(&format!("{:02}", date.year().rem_euclid(100))),
            Some('b') => out.push_str(month_name(date.month(), true)),
            Some('B') => out.push_str(month_name(date.month(), false)),
            Some('%') => out.push('%'),
            Some(other) => {
                out.push('%');
                out.push(other);
            }
            None => out.push('%'),
        }
    }
    out
}

fn image_from(name: &str, bytes: Vec<u8>) -> Option<ImageData> {
    let lower = name.to_ascii_lowercase();
    if lower.ends_with(".png") {
        Some(ImageData::png(bytes))
    } else if lower.ends_with(".jpg") || lower.ends_with(".jpeg") {
        Some(ImageData::jpg(bytes))
    } else if lower.ends_with(".svg") {
        Some(ImageData::svg(bytes))
    } else {
        None
    }
}

fn some(text: String) -> Option<String> {
    Some(text).filter(|t| !t.trim().is_empty())
}

/// Everything the PDF needs that the database knows.
pub struct Collected {
    pub doc: BillDoc,
    pub quote_number: String,
    pub date_format: String,
}

fn seller(r: &Reader) -> Result<Party> {
    let text = |key: &str| r.setting::<String>(key);
    Ok(Party {
        name: text("company_name")?,
        address: text("company_address")?,
        tax_id: some(text("company_tax_id")?),
        email: some(text("company_email")?),
        phone: some(text("company_phone")?),
        website: some(text("company_website")?),
        bank_details: some(text("company_bank_info")?),
        ..Party::default()
    })
}

/// Build the bill document of a quote. `with_currency`: the old templates print the currency code
/// inside `format_money`; the built-in layout prints it by itself.
fn build_doc(r: &Reader, quote: &Quote, with_currency: bool) -> Result<BillDoc> {
    type ClientRow = (
        String,
        Option<String>,
        Option<String>,
        Option<String>,
        Option<String>,
        Option<String>,
    );
    let client: ClientRow = r
        .query_row(
            "SELECT name, email, address, street, postcode, city FROM clients WHERE id = ?1",
            [quote.client_id],
            |x| {
                Ok((
                    x.get(0)?,
                    x.get(1)?,
                    x.get(2)?,
                    x.get(3)?,
                    x.get(4)?,
                    x.get(5)?,
                ))
            },
        )
        .optional()?
        .unwrap_or_else(|| {
            (
                quote.client_name.clone(),
                quote.client_email.clone(),
                None,
                None,
                None,
                None,
            )
        });
    let (client_name, client_email, address, street, postcode, city) = client;
    let full_address = match address.filter(|a| !a.trim().is_empty()) {
        Some(a) => a,
        None => {
            let parts: Vec<String> = [street, postcode, city]
                .into_iter()
                .flatten()
                .filter(|p| !p.trim().is_empty())
                .collect();
            parts.join("\n")
        }
    };
    let buyer = Party {
        name: if client_name.is_empty() {
            quote.client_name.clone()
        } else {
            client_name
        },
        address: full_address,
        email: client_email.or_else(|| quote.client_email.clone()),
        ..Party::default()
    };
    let mut doc = BillDoc::invoice(quote.quote_number.clone(), seller(r)?, buyer);
    doc.kind = BillKind::Quote;
    doc.currency = quote.currency_code.clone();
    let tz = r.office_zone()?;
    let office_format: String = r.setting("date_format")?;
    let pattern = if office_format.trim().is_empty() {
        "%Y-%m-%d".to_owned()
    } else {
        office_format
    };
    let issue = quote.created_at.date_in(tz);
    // The date format of the chosen template wins when it is the usual strftime form.
    doc.issue_date = format_date(issue, &pattern);
    doc.due_date = quote.valid_until.map(|d| format_date(d, &pattern));
    // A quote has no paid/due stamp; show none.
    doc.status = None;
    if let Some(project_id) = quote.project_id {
        doc.project = r
            .query_row(
                "SELECT name, code, description, billing_ref FROM projects WHERE id = ?1",
                [project_id],
                |x| {
                    Ok(ProjectInfo {
                        name: x.get(0)?,
                        code: x.get(1)?,
                        description: x.get(2)?,
                        billing_ref: x.get(3)?,
                    })
                },
            )
            .optional()?;
    }
    let decimals = twb_core::currency_decimals(&quote.currency_code);
    let money = |v: Dec4| money_text(v, &quote.currency_code, with_currency);
    let rate = |v: Dec4| twb_core::rate_text(v, decimals);
    let quantity_text = |q: Dec4| {
        let two = q.round_to(2).ok();
        if two == Some(q) {
            q.format(2).unwrap_or_else(|_| q.to_string())
        } else {
            q.to_string()
        }
    };
    doc.lines = quote
        .items
        .iter()
        .map(|item| {
            let kind = match item.line_kind.as_str() {
                "expense" => "expense",
                "good" => "goods",
                _ => "manual",
            };
            BillLine {
                description: rules::format_item_description(
                    item.display_name.as_deref(),
                    Some(item.description.as_str()),
                    Some(item.line_kind.as_str()),
                    item.category.as_deref(),
                    item.sku.as_deref(),
                ),
                quantity: Some(quantity_text(item.quantity)),
                unit_price: Some(rate(item.unit_price)),
                amount: money(item.total_amount),
                kind: kind.to_owned(),
                note: item.unit.clone(),
                title: item.display_name.clone(),
                date: item.line_date.map(|d| d.to_string()),
                category: item.category.clone(),
            }
        })
        .collect();
    doc.subtotal = Some(money(quote.subtotal));
    if !quote.discount_value.is_zero() {
        doc.discount = Some(AmountLine {
            label: None,
            amount: money(quote.discount_value),
        });
    }
    doc.tax_total = Some(money(quote.tax_amount));
    if !quote.tax_rate.is_zero() || !quote.tax_amount.is_zero() {
        doc.taxes.push(TaxLine {
            label: None,
            rate: Some(rules::format_tax_rate(quote.tax_rate)),
            amount: money(quote.tax_amount),
            taxable: Some(money(quote.subtotal)),
            compound: false,
            kind: Some("first".into()),
        });
    }
    doc.total = money(quote.total_amount);
    doc.payment_details = some(r.setting::<String>("company_bank_info")?);
    doc.notes = quote.notes.clone();
    doc.terms = quote.terms.clone();
    let _ = decimals;
    Ok(doc)
}

fn collect(r: &Reader, quote: &Quote, with_currency: bool, date_format: &str) -> Result<Collected> {
    let doc = build_doc(r, quote, with_currency)?;
    Ok(Collected {
        doc,
        quote_number: quote.quote_number.clone(),
        date_format: date_format.to_owned(),
    })
}

async fn images_for(app: &App, quote_id: i64) -> Vec<PlacedImage> {
    let list = app
        .read(move |r| store::images_of(r, quote_id))
        .await
        .unwrap_or_default();
    let mut out = Vec::new();
    for image in list {
        let path = image.file_path.clone();
        let name = image.filename.clone();
        let original = image.original_filename.clone();
        let bytes = match futures_read(app, &path) {
            Some(bytes) => bytes,
            None => continue,
        };
        let Some(data) = image_from(&original, bytes) else {
            continue;
        };
        // The same picture answers to its stored path, its file name and its first name.
        for alias in [path.clone(), name, original] {
            out.push(PlacedImage {
                name: alias,
                image: data.clone(),
                x_mm: mm(image.position_x),
                y_mm: mm(image.position_y),
                width_mm: image.width.map(mm),
                height_mm: image.height.map(mm),
                opacity: mm(image.opacity).clamp(0.0, 1.0),
                on_every_page: false,
            });
        }
    }
    out
}

/// Read a stored file without an async runtime (the PDF render is async; this is a small helper).
fn futures_read(app: &App, path: &str) -> Option<Vec<u8>> {
    // The files are on this computer; a plain read through the files folder is enough.
    let full = app.files().path(path).ok()?;
    std::fs::read(full).ok()
}

async fn apply_logo(app: &App, doc: &mut BillDoc) {
    let name = match app
        .read(|r| r.setting::<String>("company_logo_filename"))
        .await
    {
        Ok(n) => n,
        Err(_) => return,
    };
    if name.trim().is_empty() {
        return;
    }
    let bytes = futures_read(app, &name).or_else(|| futures_read(app, &format!("logos/{name}")));
    if let Some(bytes) = bytes {
        doc.logo = image_from(&name, bytes);
    }
}

pub struct Rendered {
    pub bytes: Vec<u8>,
    pub number: String,
}

/// The template JSON and date format of a page size; the default is made when it is missing or invalid.
async fn template_of(app: &App, page_size: &str) -> Result<(String, String)> {
    let page_size = page_size.to_owned();
    app.write(move |tx| {
        let template = store::pdf_template_ensure_json(tx, &page_size)?;
        let date_format = if template.date_format.trim().is_empty() {
            "%d.%m.%Y".to_owned()
        } else {
            template.date_format.clone()
        };
        Ok((template.template_json_text.unwrap_or_default(), date_format))
    })
    .await
}

async fn render_with(
    app: &App,
    doc: &mut BillDoc,
    template: Option<&str>,
    page_size: &str,
) -> Result<Vec<u8>> {
    let size = twb_pdf::PageSize::from_name(page_size);
    if let Some(text) = template.filter(|t| !t.trim().is_empty())
        && let Ok(design) = twb_pdf::Design::from_json(text)
        && !design.elements.is_empty()
    {
        return twb_pdf::render_design(&design, doc)
            .map_err(|e| Error::internal(format!("PDF: {e}")));
    }
    let footer = app
        .read(|r| r.setting::<bool>("pdf_credit_line"))
        .await
        .unwrap_or(false);
    let look = Look {
        page_size: size,
        footer_text: footer.then(|| "Created with Time Will Bill".to_owned()),
        ..Look::default()
    };
    twb_pdf::render_bill(doc, &look).map_err(|e| Error::internal(format!("PDF: {e}")))
}

/// The PDF of a quote on a page size (`A4`, `Letter`, ...). Makes the default template for a new size.
pub async fn render(app: &App, quote_id: i64, page_size: &str) -> Result<Rendered> {
    let page_size = rules::page_size(page_size).to_owned();
    let quote = app.read(move |r| store::get(r, quote_id)).await?;
    let (template, date_format) = template_of(app, &page_size).await?;
    let with_currency = !template.trim().is_empty();
    let quote_for_doc = quote.clone();
    let format_for_doc = date_format.clone();
    let mut collected = app
        .read(move |r| collect(r, &quote_for_doc, with_currency, &format_for_doc))
        .await?;
    apply_logo(app, &mut collected.doc).await;
    collected.doc.pictures = images_for(app, quote_id).await;
    // The template's date format applies to the dates in the text.
    let tz = app.read(|r| r.office_zone()).await?;
    let issue = quote.created_at.date_in(tz);
    collected.doc.issue_date = format_date(issue, &date_format);
    collected.doc.due_date = quote.valid_until.map(|d| format_date(d, &date_format));
    let bytes = render_with(app, &mut collected.doc, Some(&template), &page_size).await?;
    Ok(Rendered {
        bytes,
        number: collected.quote_number,
    })
}

/// A preview of a template JSON with a quote (or the newest, or a sample).
pub async fn preview(
    app: &App,
    quote_id: Option<i64>,
    template_json: Option<&str>,
    page_size: &str,
) -> Result<Vec<u8>> {
    let page_size = rules::page_size(page_size).to_owned();
    let quote = app
        .read(move |r| {
            if let Some(id) = quote_id {
                return Ok(Some(store::get(r, id)?));
            }
            let newest: Option<i64> = r
                .query_row("SELECT id FROM quotes ORDER BY id DESC LIMIT 1", [], |x| {
                    x.get(0)
                })
                .optional()?;
            match newest {
                Some(id) => Ok(Some(store::get(r, id)?)),
                None => Ok(None),
            }
        })
        .await?;
    let (stored_template, date_format) = template_of(app, &page_size).await?;
    let mut doc = match &quote {
        Some(quote) => {
            let quote_for_doc = quote.clone();
            let format_for_doc = date_format.clone();
            let mut collected = app
                .read(move |r| collect(r, &quote_for_doc, true, &format_for_doc))
                .await?;
            apply_logo(app, &mut collected.doc).await;
            collected.doc.pictures = images_for(app, quote.id).await;
            let tz = app.read(|r| r.office_zone()).await?;
            let issue = quote.created_at.date_in(tz);
            collected.doc.issue_date = format_date(issue, &date_format);
            collected.doc.due_date = quote.valid_until.map(|d| format_date(d, &date_format));
            collected.doc
        }
        None => {
            // The old preview made a sample quote when the office has none.
            let seller = app.read(seller).await?;
            let buyer = Party {
                name: "Sample Client".into(),
                address: "123 Sample Street\nSample City, ST 12345".into(),
                email: Some("client@example.com".into()),
                ..Party::default()
            };
            let mut doc = BillDoc::invoice("Q-0001", seller, buyer);
            doc.kind = BillKind::Quote;
            doc.currency = app.read(|r| r.setting::<String>("currency")).await?;
            doc.issue_date = format_date(app.read(|r| r.today()).await?, &date_format);
            doc.due_date = Some(doc.issue_date.clone());
            doc.lines.push(BillLine {
                description: "Sample item".into(),
                quantity: Some("1.00".into()),
                unit_price: Some(money_text(Dec4::ZERO, &doc.currency, true)),
                amount: money_text(Dec4::ZERO, &doc.currency, true),
                kind: "manual".into(),
                ..BillLine::default()
            });
            doc.subtotal = Some(money_text(Dec4::ZERO, &doc.currency, true));
            doc.tax_total = Some(money_text(Dec4::ZERO, &doc.currency, true));
            doc.total = money_text(Dec4::ZERO, &doc.currency, true);
            doc.notes = Some("Sample quote description".into());
            doc
        }
    };
    let template = match template_json.filter(|t| !t.trim().is_empty()) {
        Some(t) => t.to_owned(),
        None => {
            if stored_template.trim().is_empty() {
                rules::default_quote_template(&page_size).to_string()
            } else {
                stored_template
            }
        }
    };
    render_with(app, &mut doc, Some(&template), &page_size).await
}

/// The paper an office uses for a currency.
pub fn default_page_size(currency: &str) -> &'static str {
    rules::paper_for(currency)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn money_text_has_thousands_and_the_currency_of_the_old_templates() {
        let value = Dec4::parse("1234.5").unwrap();
        assert_eq!(money_text(value, "EUR", true), "1,234.50 EUR");
        assert_eq!(money_text(value, "EUR", false), "1,234.50");
        assert_eq!(
            money_text(Dec4::parse("-150").unwrap(), "EUR", true),
            "-150.00 EUR"
        );
        assert_eq!(
            money_text(Dec4::parse("1200").unwrap(), "JPY", true),
            "1,200 JPY"
        );
    }

    #[test]
    fn dates_follow_the_template_pattern_safely() {
        let day = Date::parse("2026-03-04").unwrap();
        assert_eq!(format_date(day, "%d.%m.%Y"), "04.03.2026");
        assert_eq!(format_date(day, "%Y-%m-%d"), "2026-03-04");
        assert_eq!(format_date(day, "%b %d, %Y"), "Mar 04, 2026");
        assert_eq!(format_date(day, "%B"), "March");
        assert_eq!(format_date(day, "%q"), "%q");
    }
}
