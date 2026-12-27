//! Builds the bill data (`BillDoc`) that the PDF crate prints from the bill tables.

use twb_core::rusqlite::OptionalExtension;
use twb_core::{Date, Dec4, Instant, Reader, Result};
use twb_entities::store::{BuyerSnapshot, SellerSnapshot};
use twb_pdf::{
    AmountLine, BillDoc, BillLine, BillStatus, ImageData, Party, PaymentQr, ProjectInfo, TaxLine,
};
use twb_taxes::math::{self, Discount, Line as TaxLineInput, Rates};

/// The bill row that design reads. `bills` owns `invoices`; design only reads it.
struct InvoiceRow {
    id: i64,
    invoice_number: String,
    printed_number: Option<String>,
    status: String,
    issue_date: Date,
    due_date: Date,
    client_id: i64,
    client_name: String,
    client_email: Option<String>,
    client_address: Option<String>,
    project_id: Option<i64>,
    payment_account_id: Option<i64>,
    payment_details_text: Option<String>,
    vat_category: Option<String>,
    seller_snapshot: Option<String>,
    buyer_snapshot: Option<String>,
    currency_code: String,
    subtotal: Dec4,
    tax_rate: Dec4,
    tax_amount: Dec4,
    tax2_rate: Option<Dec4>,
    tax2_compound: bool,
    tax2_amount: Dec4,
    total_amount: Dec4,
    discount_percent: Dec4,
    discount_amount: Dec4,
    amount_paid: Dec4,
    late_fee_amount: Dec4,
    notes: Option<String>,
    terms: Option<String>,
    attach_receipts: bool,
    attach_bills: bool,
    payment_date: Option<Date>,
    payment_method: Option<String>,
    payment_reference: Option<String>,
    payment_notes: Option<String>,
    payment_status: String,
    created_at: Instant,
    updated_at: Instant,
}

impl InvoiceRow {
    fn decimals(&self) -> u32 {
        twb_core::currency_decimals(&self.currency_code)
    }

    fn display_number(&self) -> String {
        match self.printed_number.as_deref() {
            Some(p) if !p.trim().is_empty() => p.to_owned(),
            _ => self.invoice_number.clone(),
        }
    }
}

fn load_invoice(r: &Reader, id: i64) -> Result<InvoiceRow> {
    Ok(r.query_row(
        "SELECT id, invoice_number, printed_number, status, issue_date, due_date, client_id, client_name,
                client_email, client_address, project_id, payment_account_id, payment_details_text,
                vat_category, seller_snapshot, buyer_snapshot, currency_code, subtotal, tax_rate,
                tax_amount, tax2_rate, tax2_compound, tax2_amount, total_amount,
                coalesce(discount_percent, 0), coalesce(discount_amount, 0), coalesce(amount_paid, 0),
                coalesce(late_fee_amount, 0), notes, terms, attach_receipts, attach_bills,
                payment_date, payment_method, payment_reference, payment_notes,
                coalesce(payment_status, 'unpaid'), created_at, updated_at
         FROM invoices WHERE id = ?1",
        [id],
        |row| {
            Ok(InvoiceRow {
                id: row.get(0)?,
                invoice_number: row.get(1)?,
                printed_number: row.get(2)?,
                status: row.get(3)?,
                issue_date: row.get(4)?,
                due_date: row.get(5)?,
                client_id: row.get(6)?,
                client_name: row.get(7)?,
                client_email: row.get(8)?,
                client_address: row.get(9)?,
                project_id: row.get(10)?,
                payment_account_id: row.get(11)?,
                payment_details_text: row.get(12)?,
                vat_category: row.get(13)?,
                seller_snapshot: row.get(14)?,
                buyer_snapshot: row.get(15)?,
                currency_code: row.get(16)?,
                subtotal: row.get(17)?,
                tax_rate: row.get(18)?,
                tax_amount: row.get(19)?,
                tax2_rate: row.get(20)?,
                tax2_compound: row.get(21)?,
                tax2_amount: row.get(22)?,
                total_amount: row.get(23)?,
                discount_percent: row.get(24)?,
                discount_amount: row.get(25)?,
                amount_paid: row.get(26)?,
                late_fee_amount: row.get(27)?,
                notes: row.get(28)?,
                terms: row.get(29)?,
                attach_receipts: row.get(30)?,
                attach_bills: row.get(31)?,
                payment_date: row.get(32)?,
                payment_method: row.get(33)?,
                payment_reference: row.get(34)?,
                payment_notes: row.get(35)?,
                payment_status: row.get(36)?,
                created_at: row.get(37)?,
                updated_at: row.get(38)?,
            })
        },
    )?)
}

fn some(text: String) -> Option<String> {
    let t = text.trim().to_owned();
    (!t.is_empty()).then_some(t)
}

/// `2.00`, `1.3333`: two decimals, more only when the number has them.
fn quantity_text(q: Dec4) -> String {
    let two = q.round_to(2).ok();
    if two == Some(q) {
        q.format(2).unwrap_or_else(|_| q.to_string())
    } else {
        q.to_string()
    }
}

fn money(value: Dec4, decimals: u32) -> String {
    value.format(decimals).unwrap_or_else(|_| value.to_string())
}

pub fn document_date_pattern(format: &str) -> &'static str {
    match format {
        "MM/DD/YYYY" => "%m/%d/%Y",
        "DD/MM/YYYY" => "%d/%m/%Y",
        "DD.MM.YYYY" => "%d.%m.%Y",
        "YYYY-MM-DD" => "%Y-%m-%d",
        _ => "%Y-%m-%d",
    }
}

/// True when chrono can print a date with this strftime pattern without an error.
pub fn valid_date_format(pattern: &str) -> bool {
    use chrono::format::{Item, StrftimeItems};
    StrftimeItems::new(pattern).all(|item| !matches!(item, Item::Error))
}

/// The date text a design prints: the template's strftime format, else the office format.
/// The factory default `%d.%m.%Y` counts as unset, as the old program did.
pub fn date_pattern(r: &Reader, template_format: Option<&str>) -> Result<String> {
    if let Some(fmt) = template_format
        .map(str::trim)
        .filter(|f| !f.is_empty() && *f != "%d.%m.%Y")
        && valid_date_format(fmt)
    {
        return Ok(fmt.to_owned());
    }
    let office: String = r.setting("date_format")?;
    Ok(document_date_pattern(&office).to_owned())
}

/// A date printed with a safe pattern: a stored pattern that chrono rejects falls back.
fn formatted(date: Date, pattern: &str) -> String {
    let safe = if valid_date_format(pattern) {
        pattern
    } else {
        "%Y-%m-%d"
    };
    date.format(safe)
}

fn seller(r: &Reader, inv: &InvoiceRow) -> Result<(Party, Option<String>)> {
    if let Some(snapshot) = inv
        .seller_snapshot
        .as_deref()
        .and_then(|t| serde_json::from_str::<SellerSnapshot>(t).ok())
    {
        let party = Party {
            name: snapshot.legal_name,
            address: snapshot.address,
            vat_number: some(snapshot.vat_number),
            registration_number: some(snapshot.registration_number),
            email: some(snapshot.email),
            phone: some(snapshot.phone),
            website: some(snapshot.website),
            country: some(snapshot.country),
            ..Party::default()
        };
        return Ok((party, some(snapshot.logo_filename)));
    }
    let text = |key: &str| r.setting::<String>(key);
    let tax_id = some(text("company_tax_id")?);
    let party = Party {
        name: text("company_name")?,
        address: text("company_address")?,
        tax_id: tax_id.clone(),
        vat_number: tax_id.clone(),
        registration_number: tax_id,
        email: some(text("company_email")?),
        phone: some(text("company_phone")?),
        website: some(text("company_website")?),
        bank_details: some(text("company_bank_info")?),
        country: some(text("company_country")?),
        ..Party::default()
    };
    Ok((party, some(text("company_logo_filename")?)))
}

/// The client's own fields the buyer block uses next to the bill's snapshot: phone,
/// contact person and the custom field `bank_details`.
fn client_extra(
    r: &Reader,
    client_id: i64,
) -> Result<(Option<String>, Option<String>, Option<String>)> {
    let row = r
        .query_row(
            "SELECT phone, contact_person, custom_fields FROM clients WHERE id = ?1",
            [client_id],
            |row| {
                Ok((
                    row.get::<_, Option<String>>(0)?,
                    row.get::<_, Option<String>>(1)?,
                    row.get::<_, Option<String>>(2)?,
                ))
            },
        )
        .optional()?;
    let Some((phone, contact, custom)) = row else {
        return Ok((None, None, None));
    };
    let bank = custom
        .as_deref()
        .and_then(|text| serde_json::from_str::<serde_json::Value>(text).ok())
        .and_then(|value| {
            value
                .get("bank_details")
                .and_then(|v| v.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_owned)
        });
    Ok((
        some(phone.unwrap_or_default()),
        some(contact.unwrap_or_default()),
        bank,
    ))
}

fn buyer(r: &Reader, inv: &InvoiceRow) -> Result<Party> {
    let (phone, contact_person, bank_details) = client_extra(r, inv.client_id)?;
    if let Some(snapshot) = inv
        .buyer_snapshot
        .as_deref()
        .and_then(|t| serde_json::from_str::<BuyerSnapshot>(t).ok())
    {
        return Ok(Party {
            name: snapshot.legal_name,
            address: snapshot.address,
            vat_number: some(snapshot.vat_number),
            registration_number: some(snapshot.registration_number),
            country: some(snapshot.country),
            email: some(snapshot.email),
            phone,
            contact_person,
            bank_details,
            ..Party::default()
        });
    }
    let client = r
        .query_row(
            "SELECT name, address, email, vat_id, codice_fiscale, country, phone
             FROM clients WHERE id = ?1",
            [inv.client_id],
            |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, Option<String>>(1)?,
                    row.get::<_, Option<String>>(2)?,
                    row.get::<_, Option<String>>(3)?,
                    row.get::<_, Option<String>>(4)?,
                    row.get::<_, Option<String>>(5)?,
                    row.get::<_, Option<String>>(6)?,
                ))
            },
        )
        .optional()?;
    let (name, address, email, vat, cf, country, client_phone) = client.unwrap_or_default();
    Ok(Party {
        name: if inv.client_name.trim().is_empty() {
            name
        } else {
            inv.client_name.clone()
        },
        address: inv.client_address.clone().or(address).unwrap_or_default(),
        email: inv.client_email.clone().or(email),
        vat_number: vat.or(cf),
        country,
        phone: inv_phone(phone, client_phone),
        contact_person,
        bank_details,
        ..Party::default()
    })
}

fn inv_phone(from_extra: Option<String>, from_client: Option<String>) -> Option<String> {
    some(from_extra.unwrap_or_default()).or_else(|| some(from_client.unwrap_or_default()))
}

fn payment_details(r: &Reader, inv: &InvoiceRow, seller: &Party) -> Result<Option<String>> {
    if let Some(text) = inv
        .payment_details_text
        .as_deref()
        .map(str::trim)
        .filter(|t| !t.is_empty())
    {
        return Ok(Some(text.to_owned()));
    }
    if let Some(account_id) = inv.payment_account_id
        && let Some((iban, details)) = r
            .query_row(
                "SELECT iban, details_text FROM payment_accounts WHERE id = ?1",
                [account_id],
                |row| Ok((row.get::<_, String>(0)?, row.get::<_, Option<String>>(1)?)),
            )
            .optional()?
    {
        let text = details.unwrap_or_default().replace("{IBAN}", &iban);
        if !text.trim().is_empty() {
            return Ok(Some(text));
        }
    }
    Ok(seller.bank_details.clone())
}

struct ItemRow {
    description: String,
    quantity: Dec4,
    unit_price: Dec4,
    total_amount: Dec4,
    tax_rate: Option<Dec4>,
    tax2_applies: bool,
    vat_category: Option<String>,
    discount_percent: Dec4,
    discount_amount: Dec4,
    kind: String,
}

fn load_items(r: &Reader, invoice_id: i64) -> Result<Vec<ItemRow>> {
    let mut q = r.prepare(
        "SELECT description, quantity, unit_price, total_amount, tax_rate, tax2_applies,
                vat_category, coalesce(discount_percent, 0), coalesce(discount_amount, 0), kind
         FROM invoice_items WHERE invoice_id = ?1 ORDER BY position, id",
    )?;
    let rows = q.query_map([invoice_id], |row| {
        Ok(ItemRow {
            description: row.get(0)?,
            quantity: row.get(1)?,
            unit_price: row.get(2)?,
            total_amount: row.get(3)?,
            tax_rate: row.get(4)?,
            tax2_applies: row.get(5)?,
            vat_category: row.get(6)?,
            discount_percent: row.get(7)?,
            discount_amount: row.get(8)?,
            kind: row.get(9)?,
        })
    })?;
    Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
}

struct OtherRow {
    description: String,
    quantity: Dec4,
    unit_price: Dec4,
    amount: Dec4,
    kind: &'static str,
    title: Option<String>,
    date: Option<String>,
    category: Option<String>,
}

fn load_others(r: &Reader, inv: &InvoiceRow) -> Result<Vec<OtherRow>> {
    let decimals = inv.decimals();
    let mut out = Vec::new();
    let mut goods = twb_prices::goods::list(r, None, Some(inv.id), false)?;
    goods.sort_by_key(|g| g.id);
    for g in goods {
        let description = match g.description.as_deref().filter(|t| !t.trim().is_empty()) {
            Some(text) => format!("{}\n{text}", g.name),
            None => g.name.clone(),
        };
        out.push(OtherRow {
            description,
            quantity: g.quantity,
            unit_price: g.unit_price,
            amount: g.total_amount.round_to(decimals)?,
            kind: "goods",
            title: Some(g.name.clone()),
            date: None,
            category: Some(g.category.clone()),
        });
    }
    let mut q =
        r.prepare("SELECT id FROM expenses WHERE invoice_id = ?1 ORDER BY expense_date, id")?;
    let ids: Vec<i64> = q
        .query_map([inv.id], |x| x.get(0))?
        .collect::<twb_core::rusqlite::Result<_>>()?;
    for id in ids {
        let e = twb_expenses::store::get(r, id)?;
        let row = twb_expenses::invoice::items_row(&e)?;
        let amount = e.total_amount.round_to(decimals)?;
        out.push(OtherRow {
            description: row.description,
            quantity: row.quantity,
            unit_price: amount,
            amount,
            kind: "expense",
            title: Some(e.title.clone()),
            date: Some(e.expense_date.to_string()),
            category: Some(e.category.clone()),
        });
    }
    Ok(out)
}

fn line_amount(item: &ItemRow, decimals: u32) -> Result<Dec4> {
    let gross = i128::from(item.quantity.raw())
        .checked_mul(i128::from(item.unit_price.raw()))
        .ok_or_else(|| twb_core::Error::invalid("This number is too large."))?;
    let discount = i128::from(item.discount_amount.raw());
    let exact = if discount != 0 {
        gross
            .checked_sub(discount * 10_000)
            .and_then(|v| v.checked_mul(1_000_000))
    } else {
        gross.checked_mul(1_000_000 - i128::from(item.discount_percent.raw()))
    }
    .ok_or_else(|| twb_core::Error::invalid("This number is too large."))?;
    math::round_ratio(exact, 10_000 * 1_000_000, decimals)
}

fn credited(r: &Reader, invoice_id: i64) -> Result<Dec4> {
    let mut q = r.prepare(
        "SELECT coalesce(total_amount, amount, 0) FROM credit_notes WHERE invoice_id = ?1",
    )?;
    let values: Vec<Dec4> = q
        .query_map([invoice_id], |x| x.get(0))?
        .collect::<twb_core::rusqlite::Result<_>>()?;
    Dec4::sum(values)
}

/// What design needs of one bill: the document data, the logo file name and whether the
/// receipts and supplier bills are attached.
pub struct Collected {
    pub doc: BillDoc,
    pub logo: Option<String>,
    pub attachments: Vec<(String, Option<String>)>,
    pub pictures: Vec<DecorPicture>,
}

/// A decorative picture on the bill page (old `invoice_images`).
pub struct DecorPicture {
    pub file_path: String,
    pub original_filename: String,
    pub position_x: Dec4,
    pub position_y: Dec4,
    pub width: Option<Dec4>,
    pub height: Option<Dec4>,
    pub opacity: Dec4,
}

fn attachments(r: &Reader, inv: &InvoiceRow) -> Result<Vec<(String, Option<String>)>> {
    let mut out = Vec::new();
    for (wanted, sql) in [
        (
            inv.attach_receipts,
            "SELECT title, receipt_path FROM expenses WHERE invoice_id = ?1 ORDER BY expense_date, id",
        ),
        (
            inv.attach_bills,
            "SELECT description, receipt_path FROM project_costs WHERE invoice_id = ?1
             ORDER BY cost_date, id",
        ),
    ] {
        if !wanted {
            continue;
        }
        let mut q = r.prepare(sql)?;
        for row in q.query_map([inv.id], |x| Ok((x.get(0)?, x.get(1)?)))? {
            out.push(row?);
        }
    }
    Ok(out)
}

fn status_of(text: &str) -> Option<BillStatus> {
    match text {
        "draft" => Some(BillStatus::Draft),
        "sent" => Some(BillStatus::Sent),
        "paid" => Some(BillStatus::Paid),
        "overdue" => Some(BillStatus::Overdue),
        "cancelled" => Some(BillStatus::Cancelled),
        "written_off" => Some(BillStatus::WrittenOff),
        _ => None,
    }
}

/// Collects the bill for printing. `date_format` is the strftime pattern for issue, due and
/// expense dates. `as_sent` takes the client's details of today for a draft about to be sent.
pub fn collect(r: &Reader, id: i64, date_format: &str, as_sent: bool) -> Result<Collected> {
    let mut inv = load_invoice(r, id)?;
    if as_sent && inv.status == "draft" {
        let live = r
            .query_row(
                "SELECT name, email, address FROM clients WHERE id = ?1",
                [inv.client_id],
                |x| {
                    Ok((
                        x.get::<_, String>(0)?,
                        x.get::<_, Option<String>>(1)?,
                        x.get::<_, Option<String>>(2)?,
                    ))
                },
            )
            .optional()?;
        if let Some((name, email, address)) = live {
            inv.client_name = name;
            inv.client_email = email;
            inv.client_address = address;
        }
    }
    let decimals = inv.decimals();
    let money = |v: Dec4| money(v, decimals);
    let rate = |v: Dec4| twb_core::rate_text(v, decimals);
    let (from, logo) = seller(r, &inv)?;
    let mut doc = BillDoc::invoice(inv.display_number(), from.clone(), buyer(r, &inv)?);
    doc.issue_date = formatted(inv.issue_date, date_format);
    doc.due_date = Some(formatted(inv.due_date, date_format));
    doc.currency = inv.currency_code.clone();
    doc.status = if as_sent && inv.status == "draft" {
        None
    } else {
        status_of(&inv.status)
    };
    doc.raw_number = Some(inv.invoice_number.clone());
    doc.issue_date_iso = Some(inv.issue_date.to_string());
    doc.due_date_iso = Some(inv.due_date.to_string());
    doc.payment_date_iso = inv.payment_date.map(|d| d.to_string());
    doc.payment_date = inv
        .payment_date
        .map(|d| formatted(d, date_format))
        .filter(|t| !t.is_empty());
    doc.payment_method = inv.payment_method.clone().filter(|s| !s.trim().is_empty());
    doc.payment_status = Some(inv.payment_status.clone());
    doc.payment_reference = inv
        .payment_reference
        .clone()
        .filter(|s| !s.trim().is_empty());
    doc.payment_notes = inv.payment_notes.clone().filter(|s| !s.trim().is_empty());
    let office_zone = r.office_zone()?;
    doc.created_at = Some(formatted(inv.created_at.date_in(office_zone), date_format));
    doc.updated_at = Some(formatted(inv.updated_at.date_in(office_zone), date_format));
    let today = r.today()?;
    doc.today_iso = Some(today.to_string());
    doc.today = Some(formatted(today, date_format));
    if let Some(project) = inv.project_id {
        doc.project_id = Some(project);
        doc.project = r
            .query_row(
                "SELECT name, code, description, billing_ref FROM projects WHERE id = ?1",
                [project],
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

    let items = load_items(r, id)?;
    let others = load_others(r, &inv)?;
    let mut tax_input = Vec::with_capacity(items.len() + others.len());
    for item in &items {
        doc.lines.push(BillLine {
            description: item.description.clone(),
            quantity: Some(quantity_text(item.quantity)),
            unit_price: Some(rate(item.unit_price)),
            amount: money(item.total_amount),
            kind: item.kind.clone(),
            ..BillLine::default()
        });
        tax_input.push(TaxLineInput {
            net: line_amount(item, decimals)?,
            rate: item.tax_rate,
            tax2_applies: item.tax2_applies,
            category: item.vat_category.clone(),
        });
    }
    for other in &others {
        doc.lines.push(BillLine {
            description: other.description.clone(),
            quantity: Some(quantity_text(other.quantity)),
            unit_price: Some(rate(other.unit_price)),
            amount: money(other.amount),
            kind: other.kind.to_owned(),
            title: other.title.clone(),
            date: other.date.clone(),
            category: other.category.clone(),
            ..BillLine::default()
        });
        tax_input.push(TaxLineInput::new(other.amount));
    }

    let totals = math::totals(
        &tax_input,
        &Rates {
            rate: inv.tax_rate,
            tax2_rate: inv.tax2_rate,
            compound: inv.tax2_compound,
            category: inv.vat_category.clone(),
        },
        Discount {
            percent: inv.discount_percent,
            amount: inv.discount_amount,
        },
        decimals,
    )?;
    doc.subtotal = Some(money(inv.subtotal));
    if !totals.discount.is_zero() {
        doc.discount = Some(AmountLine {
            label: None,
            amount: money(totals.discount),
        });
    }
    let tax = inv.tax_amount.add(inv.tax2_amount)?;
    doc.tax_total = Some(money(tax));
    for row in math::printed_rows(&totals.tax_lines, inv.tax_rate)? {
        if row.amount.is_zero() && row.rate.is_zero() {
            continue;
        }
        let second = row.kind == math::Kind::Second;
        let mut taxable = Dec4::ZERO;
        for line in &totals.tax_lines {
            if line.kind == row.kind && line.rate == row.rate {
                taxable = taxable.add(line.taxable)?;
            }
        }
        doc.taxes.push(TaxLine {
            label: second.then(|| doc.labels.second_tax.clone()),
            rate: Some(twb_taxes::words::rate_text(row.rate)),
            amount: money(row.amount),
            taxable: Some(money(taxable)),
            compound: row.compound,
            kind: Some(if second { "second" } else { "first" }.to_owned()),
        });
    }
    doc.total = money(inv.total_amount);
    if !inv.late_fee_amount.is_zero() {
        doc.payments.push(AmountLine {
            label: Some("Late fee".into()),
            amount: money(inv.late_fee_amount),
        });
    }
    let raw_open = inv
        .total_amount
        .add(inv.late_fee_amount)?
        .sub(inv.amount_paid)?
        .sub(credited(r, inv.id)?)?;
    let closed = matches!(inv.status.as_str(), "cancelled" | "written_off");
    let open = if closed || raw_open.is_negative() {
        Dec4::ZERO
    } else {
        raw_open
    };
    let overpaid = if closed || !raw_open.is_negative() {
        Dec4::ZERO
    } else {
        raw_open.neg().unwrap_or(Dec4::ZERO)
    };
    doc.outstanding = Some(money(open));
    if !overpaid.is_zero() {
        doc.payments.push(AmountLine {
            label: Some("Paid more than the bill:".into()),
            amount: money(overpaid),
        });
    }
    if !inv.amount_paid.is_zero() {
        doc.amount_paid = Some(AmountLine {
            label: None,
            amount: money(inv.amount_paid),
        });
        doc.balance_due = Some(AmountLine {
            label: None,
            amount: money(open),
        });
    }
    let details = payment_details(r, &inv, &from)?;
    doc.payment_details = details.clone();
    if let Some(text) = details.as_deref()
        && let Some(qr) = epc_qr(&from, text, &money(inv.total_amount), &doc.number)
    {
        doc.payment_qr = Some(qr);
    }
    doc.notes = inv.notes.clone().filter(|n| !n.trim().is_empty());
    doc.terms = inv
        .terms
        .clone()
        .filter(|t| !t.trim().is_empty())
        .or_else(|| {
            r.setting::<String>("invoice_terms")
                .ok()
                .map(|t| t.trim().to_owned())
                .filter(|t| !t.is_empty())
        });
    Ok(Collected {
        doc,
        logo,
        attachments: attachments(r, &inv)?,
        pictures: pictures(r, &inv)?,
    })
}

fn pictures(r: &Reader, inv: &InvoiceRow) -> Result<Vec<DecorPicture>> {
    let mut q = r.prepare(
        "SELECT file_path, original_filename, position_x, position_y, width, height, opacity
         FROM invoice_images WHERE invoice_id = ?1 ORDER BY z_index ASC, uploaded_at ASC, id ASC",
    )?;
    let rows = q.query_map([inv.id], |row| {
        Ok(DecorPicture {
            file_path: row.get(0)?,
            original_filename: row.get(1)?,
            position_x: row.get(2)?,
            position_y: row.get(3)?,
            width: row.get(4)?,
            height: row.get(5)?,
            opacity: row.get(6)?,
        })
    })?;
    Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
}

/// EPC QR from "IBAN: ..." and "BIC: ..." lines in the payment details.
fn epc_qr(seller: &Party, details: &str, amount: &str, remittance: &str) -> Option<PaymentQr> {
    let mut iban = String::new();
    let mut bic = String::new();
    for line in details.lines() {
        let lower = line.to_ascii_lowercase();
        if let Some(pos) = lower.find("iban") {
            let rest = line[pos + 4..].trim_start_matches([':', ' ', '\t']);
            iban = rest.split_whitespace().collect::<Vec<_>>().join("");
        } else if let Some(pos) = lower.find("bic") {
            let rest = line[pos + 3..].trim_start_matches([':', ' ', '\t']);
            bic = rest.split_whitespace().next().unwrap_or("").to_owned();
        }
    }
    if iban.is_empty() {
        return None;
    }
    let clean_amount: String = amount
        .chars()
        .filter(|c| c.is_ascii_digit() || *c == '.' || *c == '-')
        .collect();
    Some(PaymentQr::Epc {
        name: seller.name.clone(),
        iban,
        bic,
        amount: clean_amount,
        remittance: remittance.to_owned(),
    })
}

/// A sample bill for previews when the program has no bills yet (old `sample_invoice`):
/// 24 hourly lines, a 20 % tax and no saved rows.
pub fn sample(date_format: &str, today: Date) -> (BillDoc, Option<String>) {
    let lines: [(&str, Dec4, Dec4); 3] = [
        (
            "Development\n\nFor period 01.12.2026-31.12.2026",
            Dec4::from_int(96).unwrap_or(Dec4::ZERO),
            Dec4::from_int(70).unwrap_or(Dec4::ZERO),
        ),
        (
            "Code review",
            Dec4::parse("24.5").unwrap_or(Dec4::ZERO),
            Dec4::from_int(45).unwrap_or(Dec4::ZERO),
        ),
        (
            "Project management",
            Dec4::from_int(8).unwrap_or(Dec4::ZERO),
            Dec4::from_int(60).unwrap_or(Dec4::ZERO),
        ),
    ];
    let mut doc = BillDoc::invoice(
        "SAMPLE-0001",
        Party {
            name: "Sample Seller Ltd".into(),
            address: "2 Example Road\nLondon EC1A 1AA".into(),
            tax_id: Some("GB123456789".into()),
            email: Some("billing@seller.example".into()),
            phone: Some("+44 20 555 0100".into()),
            website: Some("seller.example".into()),
            bank_details: Some("IBAN: GB29 NWBK 6016 1331 9268 19\nBIC: NWBKGB2L".into()),
            ..Party::default()
        },
        Party {
            name: "Sample Client Ltd".into(),
            address: "1 Example Street\nLondon EC1A 1AA".into(),
            email: Some("accounts@client.example".into()),
            vat_number: Some("GB987654321".into()),
            ..Party::default()
        },
    );
    doc.raw_number = Some("SAMPLE-0001".into());
    doc.issue_date = formatted(today, date_format);
    doc.issue_date_iso = Some(today.to_string());
    doc.due_date = Some(formatted(today.add_days(30), date_format));
    doc.due_date_iso = Some(today.add_days(30).to_string());
    doc.today = Some(formatted(today, date_format));
    doc.today_iso = Some(today.to_string());
    doc.currency = "EUR".into();
    doc.status = Some(BillStatus::Draft);
    let mut subtotal = Dec4::ZERO;
    for _ in 0..8 {
        for (description, qty, rate) in &lines {
            let amount = qty.mul_round(*rate, 2).unwrap_or(Dec4::ZERO);
            subtotal = subtotal.add(amount).unwrap_or(subtotal);
            doc.lines.push(BillLine {
                description: (*description).to_owned(),
                quantity: Some(quantity_text(*qty)),
                unit_price: Some(twb_core::rate_text(*rate, 2)),
                amount: money(amount, 2),
                kind: "time".into(),
                ..BillLine::default()
            });
        }
    }
    let tax = subtotal
        .percent(Dec4::from_int(20).unwrap_or(Dec4::ZERO), 2)
        .unwrap_or(Dec4::ZERO);
    let total = subtotal.add(tax).unwrap_or(subtotal);
    doc.subtotal = Some(money(subtotal, 2));
    doc.tax_total = Some(money(tax, 2));
    doc.taxes.push(TaxLine {
        label: None,
        rate: Some("20".into()),
        amount: money(tax, 2),
        compound: false,
        taxable: Some(money(subtotal, 2)),
        kind: Some("first".into()),
    });
    doc.total = money(total, 2);
    doc.outstanding = Some(money(total, 2));
    doc.notes = Some("Services under the agreement of 1 January 2026".into());
    doc.terms = Some("Payment within 30 days.".into());
    doc.payment_details = Some("IBAN: GB29 NWBK 6016 1331 9268 19\nBIC: NWBKGB2L".into());
    doc.payment_qr = Some(PaymentQr::Epc {
        name: "Sample Seller Ltd".into(),
        iban: "GB29NWBK60161331926819".into(),
        bic: "NWBKGB2L".into(),
        amount: money(total, 2).replace(' ', ""),
        remittance: "SAMPLE-0001".into(),
    });
    (doc, None)
}

fn image(name: &str, bytes: Vec<u8>) -> Option<ImageData> {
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

/// Reads the logo file of the bill from the files folder.
pub async fn load_logo(app: &twb_core::App, name: &Option<String>) -> Option<ImageData> {
    let name = name.as_deref()?.trim();
    if name.is_empty() {
        return None;
    }
    let mut bytes = app.files().read(name).await;
    if bytes.is_err() {
        bytes = app.files().read(&format!("logos/{name}")).await;
    }
    bytes.ok().and_then(|b| image(name, b))
}
