//! Reading and writing `quotes`, `quote_items`, `quote_templates`, `quote_versions`,
//! `quote_attachments`, `quote_images` and `quote_pdf_templates`: the tables of this area.

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use ts_rs::TS;
use twb_core::rusqlite::{OptionalExtension, Row, params};
use twb_core::{
    Audience, Change, Date, Dec4, Error, Filter, Instant, ListQuery, ListSpec, Page, Reader,
    Result, Tx, User, currency_decimals, list,
};

use crate::rules::{self, Status};

/// One line of a quote (old QuoteItem.to_dict).
#[derive(Debug, Clone, Serialize, TS)]
pub struct QuoteItem {
    pub id: i64,
    pub quote_id: i64,
    pub line_kind: String,
    pub display_name: Option<String>,
    pub category: Option<String>,
    pub line_date: Option<Date>,
    pub sku: Option<String>,
    pub description: String,
    pub quantity: Dec4,
    pub unit_price: Dec4,
    pub total_amount: Dec4,
    pub unit: Option<String>,
    pub stock_item_id: Option<i64>,
    pub warehouse_id: Option<i64>,
    pub is_stock_item: bool,
    pub position: i64,
    pub created_at: Instant,
}

const ITEM_COLUMNS: &str = "id, quote_id, line_kind, display_name, category, line_date, sku, description,
    quantity, unit_price, total_amount, unit, stock_item_id, warehouse_id, is_stock_item, position, created_at";

fn read_item(row: &Row) -> twb_core::rusqlite::Result<QuoteItem> {
    Ok(QuoteItem {
        id: row.get(0)?,
        quote_id: row.get(1)?,
        line_kind: row.get(2)?,
        display_name: row.get(3)?,
        category: row.get(4)?,
        line_date: row.get(5)?,
        sku: row.get(6)?,
        description: row.get(7)?,
        quantity: row.get(8)?,
        unit_price: row.get(9)?,
        total_amount: row.get(10)?,
        unit: row.get(11)?,
        stock_item_id: row.get(12)?,
        warehouse_id: row.get(13)?,
        is_stock_item: row.get(14)?,
        position: row.get(15)?,
        created_at: row.get(16)?,
    })
}

pub fn items_of(r: &Reader, quote_id: i64) -> Result<Vec<QuoteItem>> {
    let mut q = r.prepare(&format!(
        "SELECT {ITEM_COLUMNS} FROM quote_items WHERE quote_id = ?1 ORDER BY position, id"
    ))?;
    let rows = q.query_map([quote_id], read_item)?;
    Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
}

/// One quote as the API and the screens show it (old Quote.to_dict plus the approval fields).
#[derive(Debug, Clone, Serialize, TS)]
pub struct Quote {
    pub id: i64,
    pub quote_number: String,
    pub client_id: i64,
    pub client_name: String,
    pub client_email: Option<String>,
    pub title: String,
    pub description: Option<String>,
    pub status: Status,
    pub subtotal: Dec4,
    pub discount_type: Option<String>,
    pub discount_amount: Dec4,
    pub discount_value: Dec4,
    pub discount_reason: Option<String>,
    pub coupon_code: Option<String>,
    pub subtotal_after_discount: Dec4,
    pub tax_rate: Dec4,
    pub tax_amount: Dec4,
    pub total_amount: Dec4,
    pub currency_code: String,
    pub valid_until: Option<Date>,
    pub sent_at: Option<Instant>,
    pub accepted_at: Option<Instant>,
    pub rejected_at: Option<Instant>,
    pub project_id: Option<i64>,
    pub created_by: i64,
    pub creator_name: Option<String>,
    pub accepted_by: Option<i64>,
    pub created_at: Instant,
    pub updated_at: Instant,
    pub notes: Option<String>,
    pub terms: Option<String>,
    pub payment_terms: Option<String>,
    pub visible_to_client: bool,
    pub requires_approval: bool,
    pub approval_level: i64,
    pub approval_status: String,
    pub approved_by: Option<i64>,
    pub approver_name: Option<String>,
    pub approved_at: Option<Instant>,
    pub rejected_by: Option<i64>,
    pub rejecter_name: Option<String>,
    pub rejection_reason: Option<String>,
    pub signature_data: Option<String>,
    pub signed_at: Option<Instant>,
    pub signed_by_name: Option<String>,
    pub signed_by_email: Option<String>,
    pub signed_ip: Option<String>,
    pub is_signed: bool,
    pub template_id: Option<i64>,
    pub is_draft: bool,
    pub is_sent: bool,
    pub is_accepted: bool,
    pub is_rejected: bool,
    pub is_expired: bool,
    pub can_be_accepted: bool,
    pub can_be_sent: bool,
    pub has_project: bool,
    pub items: Vec<QuoteItem>,
}

struct RawQuote {
    id: i64,
    quote_number: String,
    client_id: i64,
    client_name: String,
    client_email: Option<String>,
    title: String,
    description: Option<String>,
    status: Status,
    subtotal: Dec4,
    tax_rate: Dec4,
    tax_amount: Dec4,
    total_amount: Dec4,
    currency_code: String,
    discount_type: Option<String>,
    discount_amount: Dec4,
    discount_reason: Option<String>,
    coupon_code: Option<String>,
    valid_until: Option<Date>,
    sent_at: Option<Instant>,
    accepted_at: Option<Instant>,
    rejected_at: Option<Instant>,
    approval_status: String,
    approved_by: Option<i64>,
    approved_at: Option<Instant>,
    rejection_reason: Option<String>,
    rejected_by: Option<i64>,
    requires_approval: bool,
    approval_level: i64,
    visible_to_client: bool,
    template_id: Option<i64>,
    project_id: Option<i64>,
    created_by: i64,
    accepted_by: Option<i64>,
    created_at: Instant,
    updated_at: Instant,
    notes: Option<String>,
    terms: Option<String>,
    payment_terms: Option<String>,
    signature_data: Option<String>,
    signed_at: Option<Instant>,
    signed_by_name: Option<String>,
    signed_by_email: Option<String>,
    signed_ip: Option<String>,
    creator_name: Option<String>,
    approver_name: Option<String>,
    rejecter_name: Option<String>,
}

const RAW_COLUMNS: &str = "q.id, q.quote_number, q.client_id, coalesce(c.name, ''), c.email,
    q.title, q.description, q.status, q.subtotal, q.tax_rate, q.tax_amount, q.total_amount, q.currency_code,
    q.discount_type, coalesce(q.discount_amount, 0), q.discount_reason, q.coupon_code,
    q.valid_until, q.sent_at, q.accepted_at, q.rejected_at,
    q.approval_status, q.approved_by, q.approved_at, q.rejection_reason, q.rejected_by,
    q.requires_approval, q.approval_level, q.visible_to_client, q.template_id, q.project_id,
    q.created_by, q.accepted_by, q.created_at, q.updated_at, q.notes, q.terms, q.payment_terms,
    q.signature_data, q.signed_at, q.signed_by_name, q.signed_by_email, q.signed_ip,
    u.username, ap.username, rj.username";

const RAW_FROM: &str = "quotes q
    LEFT JOIN clients c ON c.id = q.client_id
    LEFT JOIN users u ON u.id = q.created_by
    LEFT JOIN users ap ON ap.id = q.approved_by
    LEFT JOIN users rj ON rj.id = q.rejected_by";

fn read_raw(row: &Row) -> twb_core::rusqlite::Result<RawQuote> {
    Ok(RawQuote {
        id: row.get(0)?,
        quote_number: row.get(1)?,
        client_id: row.get(2)?,
        client_name: row.get(3)?,
        client_email: row.get(4)?,
        title: row.get(5)?,
        description: row.get(6)?,
        status: row.get(7)?,
        subtotal: row.get(8)?,
        tax_rate: row.get(9)?,
        tax_amount: row.get(10)?,
        total_amount: row.get(11)?,
        currency_code: row.get(12)?,
        discount_type: row.get(13)?,
        discount_amount: row.get(14)?,
        discount_reason: row.get(15)?,
        coupon_code: row.get(16)?,
        valid_until: row.get(17)?,
        sent_at: row.get(18)?,
        accepted_at: row.get(19)?,
        rejected_at: row.get(20)?,
        approval_status: row.get(21)?,
        approved_by: row.get(22)?,
        approved_at: row.get(23)?,
        rejection_reason: row.get(24)?,
        rejected_by: row.get(25)?,
        requires_approval: row.get(26)?,
        approval_level: row.get(27)?,
        visible_to_client: row.get(28)?,
        template_id: row.get(29)?,
        project_id: row.get(30)?,
        created_by: row.get(31)?,
        accepted_by: row.get(32)?,
        created_at: row.get(33)?,
        updated_at: row.get(34)?,
        notes: row.get(35)?,
        terms: row.get(36)?,
        payment_terms: row.get(37)?,
        signature_data: row.get(38)?,
        signed_at: row.get(39)?,
        signed_by_name: row.get(40)?,
        signed_by_email: row.get(41)?,
        signed_ip: row.get(42)?,
        creator_name: row.get(43)?,
        approver_name: row.get(44)?,
        rejecter_name: row.get(45)?,
    })
}

fn finish(r: &Reader, raw: RawQuote, today: Date) -> Result<Quote> {
    let discount_value = rules::discount_value(
        raw.discount_type.as_deref(),
        raw.discount_amount,
        raw.subtotal,
        &raw.currency_code,
    )?;
    let subtotal_after_discount = raw.subtotal.sub(discount_value)?;
    let is_expired = rules::is_expired(raw.valid_until, today);
    let can_be_accepted = rules::can_be_accepted(raw.status, raw.valid_until, today);
    let can_be_sent = rules::can_be_sent(raw.status, raw.requires_approval, &raw.approval_status);
    let items = items_of(r, raw.id)?;
    Ok(Quote {
        id: raw.id,
        quote_number: raw.quote_number,
        client_id: raw.client_id,
        client_name: raw.client_name,
        client_email: raw.client_email,
        title: raw.title,
        description: raw.description,
        status: raw.status,
        subtotal: raw.subtotal,
        discount_type: raw.discount_type,
        discount_amount: raw.discount_amount,
        discount_value,
        discount_reason: raw.discount_reason,
        coupon_code: raw.coupon_code,
        subtotal_after_discount,
        tax_rate: raw.tax_rate,
        tax_amount: raw.tax_amount,
        total_amount: raw.total_amount,
        currency_code: raw.currency_code,
        valid_until: raw.valid_until,
        sent_at: raw.sent_at,
        accepted_at: raw.accepted_at,
        rejected_at: raw.rejected_at,
        project_id: raw.project_id,
        created_by: raw.created_by,
        creator_name: raw.creator_name,
        accepted_by: raw.accepted_by,
        created_at: raw.created_at,
        updated_at: raw.updated_at,
        notes: raw.notes,
        terms: raw.terms,
        payment_terms: raw.payment_terms,
        visible_to_client: raw.visible_to_client,
        requires_approval: raw.requires_approval,
        approval_level: raw.approval_level,
        approval_status: raw.approval_status,
        approved_by: raw.approved_by,
        approver_name: raw.approver_name,
        approved_at: raw.approved_at,
        rejected_by: raw.rejected_by,
        rejecter_name: raw.rejecter_name,
        rejection_reason: raw.rejection_reason,
        signature_data: raw.signature_data,
        signed_at: raw.signed_at,
        signed_by_name: raw.signed_by_name,
        signed_by_email: raw.signed_by_email,
        signed_ip: raw.signed_ip,
        is_signed: raw.signed_at.is_some(),
        template_id: raw.template_id,
        is_draft: raw.status == Status::Draft,
        is_sent: raw.status == Status::Sent,
        is_accepted: raw.status == Status::Accepted,
        is_rejected: raw.status == Status::Rejected,
        is_expired,
        can_be_accepted,
        can_be_sent,
        has_project: raw.project_id.is_some(),
        items,
    })
}

pub fn find(r: &Reader, id: i64) -> Result<Option<Quote>> {
    let today = r.today()?;
    let raw = r
        .query_row(
            &format!("SELECT {RAW_COLUMNS} FROM {RAW_FROM} WHERE q.id = ?1"),
            [id],
            read_raw,
        )
        .optional()?;
    match raw {
        Some(raw) => Ok(Some(finish(r, raw, today)?)),
        None => Ok(None),
    }
}

pub fn get(r: &Reader, id: i64) -> Result<Quote> {
    find(r, id)?.ok_or_else(|| Error::not_found("Quote not found"))
}

/// Non-admins normally see only quotes they created. Users with `edit_quotes` may edit any
/// draft quote via URL; they must also see those quotes on list/detail views.
pub fn sees_all(user: &User) -> bool {
    user.is_admin || user.can("edit_quotes")
}

/// A quote that this person may see, else "not found".
pub fn visible(r: &Reader, user: &User, id: i64) -> Result<Quote> {
    let quote = get(r, id)?;
    if !sees_all(user) && quote.created_by != user.id {
        return Err(Error::not_found("Quote not found"));
    }
    Ok(quote)
}

/// The filters of the list screen and the API.
#[derive(Debug, Clone, Default, Deserialize, TS)]
pub struct ListFilter {
    pub status: Option<String>,
    pub client_id: Option<i64>,
    /// Old screen name for the search text.
    pub search: Option<String>,
    pub analytics: Option<String>,
}

const LIST_COLUMNS: &str = "q.id, q.quote_number, q.client_id, coalesce(c.name, ''), c.email,
    q.title, q.description, q.status, q.subtotal, q.tax_rate, q.tax_amount, q.total_amount, q.currency_code,
    q.discount_type, coalesce(q.discount_amount, 0), q.discount_reason, q.coupon_code,
    q.valid_until, q.sent_at, q.accepted_at, q.rejected_at,
    q.approval_status, q.approved_by, q.approved_at, q.rejection_reason, q.rejected_by,
    q.requires_approval, q.approval_level, q.visible_to_client, q.template_id, q.project_id,
    q.created_by, q.accepted_by, q.created_at, q.updated_at, q.notes, q.terms, q.payment_terms,
    q.signature_data, q.signed_at, q.signed_by_name, q.signed_by_email, q.signed_ip,
    u.username, ap.username, rj.username";

const LIST_FROM: &str = "quotes q
    LEFT JOIN clients c ON c.id = q.client_id
    LEFT JOIN users u ON u.id = q.created_by
    LEFT JOIN users ap ON ap.id = q.approved_by
    LEFT JOIN users rj ON rj.id = q.rejected_by";

/// One page of quotes, newest first unless `?sort=` says else.
pub fn page(
    r: &Reader,
    user: &User,
    filter: &ListFilter,
    query: &ListQuery,
) -> Result<Page<Quote>> {
    let spec = ListSpec {
        select: LIST_COLUMNS,
        from: LIST_FROM,
        sort: &[
            ("created_at", "q.created_at"),
            ("quote_number", "q.quote_number"),
            ("title", "q.title"),
            ("client_name", "c.name"),
            ("status", "q.status"),
            ("valid_until", "q.valid_until"),
        ],
        price_sort: &[
            ("total_amount", "q.total_amount"),
            ("subtotal", "q.subtotal"),
        ],
        cost_sort: &[],
        default_sort: "-created_at",
        search: &["q.title", "q.quote_number", "q.description", "c.name"],
    };
    let mut f = Filter::new();
    if !sees_all(user) {
        f.bind("q.created_by = ?", user.id);
    }
    if let Some(status) = filter
        .status
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty() && *s != "all")
    {
        // A bad status is a wrong input, as in the old screens.
        let wanted = Status::parse(status)?;
        f.bind("q.status = ?", wanted.as_str().to_owned());
    }
    if let Some(client_id) = filter.client_id {
        f.bind("q.client_id = ?", client_id);
    }
    let mut q = query.clone();
    if let Some(search) = filter
        .search
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        q.q = Some(search.to_owned());
    }
    let today = r.today()?;
    let raw_page: Page<RawQuote> = list(r, user, &spec, &q, f, read_raw)?;
    let mut items = Vec::with_capacity(raw_page.items.len());
    for raw in raw_page.items {
        items.push(finish(r, raw, today)?);
    }
    Ok(Page {
        items,
        total: raw_page.total,
        page: raw_page.page,
        per_page: raw_page.per_page,
    })
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct QuoteCounts {
    pub draft: i64,
    pub sent: i64,
    pub accepted: i64,
    pub rejected: i64,
    pub expired: i64,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct QuoteClientTotal {
    pub name: String,
    pub count: i64,
    /// Hidden without `see_prices`.
    pub total: Option<Dec4>,
}

/// The numbers of the old analytics panel. Price fields are `None` for a person without `see_prices`.
#[derive(Debug, Clone, Serialize, TS)]
pub struct QuoteAnalytics {
    pub total_quotes: i64,
    pub quotes_by_status: QuoteCounts,
    pub total_value: Option<Dec4>,
    pub accepted_value: Option<Dec4>,
    pub acceptance_rate: Dec4,
    pub avg_value: Option<Dec4>,
    pub recent_quotes: i64,
    pub quotes_by_client: Vec<QuoteClientTotal>,
}

pub fn analytics(r: &Reader, user: &User) -> Result<QuoteAnalytics> {
    let scope = if sees_all(user) {
        "1=1".to_owned()
    } else {
        format!("q.created_by = {}", user.id)
    };
    let count_status = |status: &str| -> Result<i64> {
        Ok(r.query_row(
            &format!("SELECT count(*) FROM quotes q WHERE {scope} AND q.status = ?1"),
            [status],
            |x| x.get(0),
        )?)
    };
    let statuses = QuoteCounts {
        draft: count_status("draft")?,
        sent: count_status("sent")?,
        accepted: count_status("accepted")?,
        rejected: count_status("rejected")?,
        expired: count_status("expired")?,
    };
    let total_quotes: i64 = r.query_row(
        &format!("SELECT count(*) FROM quotes q WHERE {scope}"),
        [],
        |x| x.get(0),
    )?;
    let sum = |extra: &str| -> Result<Dec4> {
        let text: Option<i64> = r.query_row(
            &format!("SELECT sum(q.total_amount) FROM quotes q WHERE {scope} {extra}"),
            [],
            |x| x.get(0),
        )?;
        Ok(Dec4::from_raw(text.unwrap_or(0)))
    };
    let total_value = sum("")?;
    let accepted_value = sum("AND q.status = 'accepted'")?;
    let acceptance_rate = if statuses.sent > 0 {
        Dec4::from_int(statuses.accepted)?.percent_of(Dec4::from_int(statuses.sent)?, 1)?
    } else {
        Dec4::ZERO
    };
    let avg_value = if total_quotes > 0 {
        total_value.div_to(Dec4::from_int(total_quotes)?, 4)?
    } else {
        Dec4::ZERO
    };
    let thirty_days_ago = r.now().add_seconds(-30 * 86400);
    let recent_quotes: i64 = r.query_row(
        &format!("SELECT count(*) FROM quotes q WHERE {scope} AND q.created_at >= ?1"),
        [thirty_days_ago],
        |x| x.get(0),
    )?;
    let mut q = r.prepare(&format!(
        "SELECT c.name, count(q.id), coalesce(sum(q.total_amount), 0)
         FROM quotes q JOIN clients c ON c.id = q.client_id
         WHERE {scope} GROUP BY c.id, c.name ORDER BY count(q.id) DESC, c.name LIMIT 10"
    ))?;
    let rows = q.query_map([], |x| {
        Ok((
            x.get::<_, String>(0)?,
            x.get::<_, i64>(1)?,
            x.get::<_, i64>(2)?,
        ))
    })?;
    let show_prices = user.see_prices();
    let mut quotes_by_client = Vec::new();
    for row in rows {
        let (name, count, total) = row?;
        quotes_by_client.push(QuoteClientTotal {
            name,
            count,
            total: show_prices.then(|| Dec4::from_raw(total)),
        });
    }
    Ok(QuoteAnalytics {
        total_quotes,
        quotes_by_status: statuses,
        total_value: show_prices.then_some(total_value),
        accepted_value: show_prices.then_some(accepted_value),
        acceptance_rate,
        avg_value: show_prices.then_some(avg_value),
        recent_quotes,
        quotes_by_client,
    })
}

/// One line to write. `id` keeps an old line of an edited quote.
#[derive(Debug, Clone, Default, Deserialize, TS)]
pub struct ItemInput {
    pub id: Option<i64>,
    pub description: Option<String>,
    pub quantity: Option<Dec4>,
    pub unit_price: Option<Dec4>,
    pub unit: Option<String>,
    pub line_kind: Option<String>,
    pub display_name: Option<String>,
    pub category: Option<String>,
    pub line_date: Option<Date>,
    pub sku: Option<String>,
    pub stock_item_id: Option<i64>,
    pub warehouse_id: Option<i64>,
    pub position: Option<i64>,
}

fn clean(text: Option<String>) -> Option<String> {
    text.map(|t| t.trim().to_owned()).filter(|t| !t.is_empty())
}

fn norm_opt(value: Option<String>) -> Option<String> {
    clean(value)
}

/// Normalise one line as QuoteItem.__init__ does.
fn normalise(input: &ItemInput) -> Option<ItemInput> {
    let kind = rules::line_kind(input.line_kind.as_deref());
    let display_name = if kind == "item" {
        None
    } else {
        norm_opt(input.display_name.clone())
    };
    let category = if kind == "item" {
        None
    } else {
        norm_opt(input.category.clone())
    };
    let line_date = if kind == "expense" {
        input.line_date
    } else {
        None
    };
    let sku = if kind == "good" {
        norm_opt(input.sku.clone())
    } else {
        None
    };
    let desc_raw = input
        .description
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned);
    let description = match (kind, desc_raw) {
        ("item", Some(d)) => d,
        ("item", None) => "-".to_owned(),
        (_, Some(d)) => d,
        (_, None) => display_name.clone().unwrap_or_else(|| "-".to_owned()),
    };
    let use_stock = kind == "item" && input.stock_item_id.is_some();
    let stock_item_id = use_stock.then_some(input.stock_item_id).flatten();
    let warehouse_id = use_stock.then_some(input.warehouse_id).flatten();
    if description == "-" && stock_item_id.is_none() && display_name.is_none() {
        // An empty line is left out, as the old form did.
        return None;
    }
    if kind != "item" && description == "-" && display_name.is_none() {
        return None;
    }
    Some(ItemInput {
        id: input.id,
        description: Some(description),
        quantity: Some(
            input
                .quantity
                .unwrap_or_else(|| Dec4::from_int(1).unwrap_or(Dec4::ZERO)),
        ),
        unit_price: input.unit_price,
        unit: norm_opt(input.unit.clone()),
        line_kind: Some(kind.to_owned()),
        display_name,
        category,
        line_date,
        sku,
        stock_item_id,
        warehouse_id,
        position: input.position,
    })
}

fn insert_item(
    tx: &Tx,
    quote_id: i64,
    input: &ItemInput,
    position: i64,
    decimals: u32,
    now: Instant,
) -> Result<()> {
    let kind = input.line_kind.as_deref().unwrap_or("item");
    let quantity = input
        .quantity
        .unwrap_or_else(|| Dec4::from_int(1).unwrap_or(Dec4::ZERO));
    let price = input.unit_price.unwrap_or(Dec4::ZERO);
    let total = quantity.mul_round(price, decimals)?;
    tx.execute(
        "INSERT INTO quote_items (quote_id, description, quantity, unit_price, total_amount, unit,
             line_kind, display_name, category, line_date, sku, stock_item_id, warehouse_id,
             is_stock_item, position, created_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16)",
        params![
            quote_id,
            input.description.as_deref().unwrap_or("-"),
            quantity,
            price,
            total,
            input.unit,
            kind,
            input.display_name,
            input.category,
            input.line_date,
            input.sku,
            input.stock_item_id,
            input.warehouse_id,
            input.stock_item_id.is_some(),
            position,
            now
        ],
    )?;
    Ok(())
}

fn update_item_row(
    tx: &Tx,
    quote_id: i64,
    item_id: i64,
    input: &ItemInput,
    position: i64,
    decimals: u32,
) -> Result<bool> {
    let kind = input.line_kind.as_deref().unwrap_or("item");
    let quantity = input
        .quantity
        .unwrap_or_else(|| Dec4::from_int(1).unwrap_or(Dec4::ZERO));
    let price = match input.unit_price {
        Some(price) => price,
        None => tx.query_row(
            "SELECT unit_price FROM quote_items WHERE id = ?1 AND quote_id = ?2",
            params![item_id, quote_id],
            |x| x.get::<_, Dec4>(0),
        )?,
    };
    let total = quantity.mul_round(price, decimals)?;
    let changed = tx.execute(
        "UPDATE quote_items SET description = ?1, quantity = ?2, unit_price = ?3, total_amount = ?4,
             unit = ?5, line_kind = ?6, display_name = ?7, category = ?8, line_date = ?9, sku = ?10,
             stock_item_id = ?11, warehouse_id = ?12, is_stock_item = ?13, position = ?14
         WHERE id = ?15 AND quote_id = ?16",
        params![
            input.description.as_deref().unwrap_or("-"),
            quantity,
            price,
            total,
            input.unit,
            kind,
            input.display_name,
            input.category,
            input.line_date,
            input.sku,
            input.stock_item_id,
            input.warehouse_id,
            input.stock_item_id.is_some(),
            position,
            item_id,
            quote_id
        ],
    )?;
    Ok(changed > 0)
}

/// Write the lines of a quote from an input list. Old ids that are absent are removed.
fn write_items(tx: &Tx, quote_id: i64, inputs: &[ItemInput], replace: bool) -> Result<()> {
    let currency: String = tx.query_row(
        "SELECT currency_code FROM quotes WHERE id = ?1",
        [quote_id],
        |x| x.get(0),
    )?;
    let decimals = currency_decimals(&currency);
    let now = tx.now();
    let old_ids: Vec<i64> = items_of(tx, quote_id)?.iter().map(|i| i.id).collect();
    let mut kept: Vec<i64> = Vec::new();
    let mut position = 0i64;
    for input in inputs {
        if let Some(item) = normalise(input) {
            let mut placed = false;
            if let Some(id) = item.id
                && old_ids.contains(&id)
                && update_item_row(tx, quote_id, id, &item, position, decimals)?
            {
                kept.push(id);
                placed = true;
            }
            if !placed {
                insert_item(tx, quote_id, &item, position, decimals, now)?;
                kept.push(tx.last_insert_rowid());
            }
            position += 1;
        }
    }
    if replace {
        for id in old_ids {
            if !kept.contains(&id) {
                tx.execute("DELETE FROM quote_items WHERE id = ?1", [id])?;
            }
        }
    }
    Ok(())
}

fn recalc(tx: &Tx, quote_id: i64) -> Result<()> {
    let (tax_rate, currency, discount_type, discount_amount): (Dec4, String, Option<String>, Dec4) =
        tx.query_row(
            "SELECT tax_rate, currency_code, discount_type, coalesce(discount_amount, 0) FROM quotes WHERE id = ?1",
            [quote_id],
            |x| Ok((x.get(0)?, x.get(1)?, x.get(2)?, x.get(3)?)),
        )?;
    let items_total: Dec4 = {
        let mut q = tx.prepare("SELECT total_amount FROM quote_items WHERE quote_id = ?1")?;
        let rows = q.query_map([quote_id], |x| x.get::<_, Dec4>(0))?;
        let mut sum = Dec4::ZERO;
        for row in rows {
            sum = sum.add(row?)?;
        }
        sum
    };
    let t = rules::totals(
        items_total,
        discount_type.as_deref(),
        discount_amount,
        tax_rate,
        &currency,
    )?;
    tx.execute(
        "UPDATE quotes SET subtotal = ?1, tax_amount = ?2, total_amount = ?3 WHERE id = ?4",
        params![t.subtotal, t.tax_amount, t.total_amount, quote_id],
    )?;
    Ok(())
}

/// Everything a new quote can have.
#[derive(Debug, Clone, Default, Deserialize, TS)]
pub struct NewQuote {
    pub client_id: Option<i64>,
    pub title: Option<String>,
    pub description: Option<String>,
    pub tax_rate: Option<Dec4>,
    pub currency_code: Option<String>,
    pub valid_until: Option<Date>,
    pub notes: Option<String>,
    pub terms: Option<String>,
    pub payment_terms: Option<String>,
    pub discount_type: Option<String>,
    pub discount_amount: Option<Dec4>,
    pub discount_reason: Option<String>,
    pub coupon_code: Option<String>,
    pub requires_approval: Option<bool>,
    pub approval_level: Option<i64>,
    pub visible_to_client: Option<bool>,
    pub template_id: Option<i64>,
    #[serde(default)]
    pub items: Vec<ItemInput>,
}

fn office_currency(r: &Reader) -> Result<String> {
    let text: String = r.setting("currency")?;
    Ok(if text.trim().is_empty() {
        "EUR".to_owned()
    } else {
        text.trim().to_ascii_uppercase()
    })
}

fn checked_currency(text: Option<String>, r: &Reader) -> Result<String> {
    let currency = match text.map(|t| t.trim().to_ascii_uppercase()) {
        Some(c) if !c.is_empty() => c,
        _ => office_currency(r)?,
    };
    if !twb_core::is_currency(&currency) {
        return Err(Error::field("currency_code", "Choose a currency code."));
    }
    Ok(currency)
}

fn checked_tax_rate(rate: Option<Dec4>) -> Result<Dec4> {
    let rate = rate.unwrap_or(Dec4::ZERO);
    if rate.is_negative() || rate > Dec4::from_int(100)? {
        return Err(Error::field("tax_rate", "Invalid tax rate"));
    }
    Ok(rate)
}

pub fn create(tx: &Tx, user: &User, new: NewQuote) -> Result<Quote> {
    let client_id = new
        .client_id
        .ok_or_else(|| Error::field("client_id", "Client is required"))?;
    let exists: Option<i64> = tx
        .query_row("SELECT id FROM clients WHERE id = ?1", [client_id], |x| {
            x.get(0)
        })
        .optional()?;
    if exists.is_none() {
        return Err(Error::field("client_id", "Selected client not found"));
    }
    let title = new
        .title
        .as_deref()
        .map(str::trim)
        .filter(|t| !t.is_empty())
        .map(str::to_owned)
        .ok_or_else(|| Error::field("title", "Quote title is required"))?;
    let tax_rate = checked_tax_rate(new.tax_rate)?;
    let currency = checked_currency(new.currency_code, tx)?;
    let (discount_type, discount_amount) =
        rules::check_discount(new.discount_type.as_deref(), new.discount_amount)?;
    let approval_level = new.approval_level.unwrap_or(1).max(1);
    let coupon = clean(new.coupon_code.map(|c| c.to_ascii_uppercase()));
    let description = clean(new.description);
    let notes = clean(new.notes);
    let terms = clean(new.terms);
    let payment_terms = clean(new.payment_terms);
    let discount_reason = clean(new.discount_reason);
    if let Some(template_id) = new.template_id {
        let found: Option<i64> = tx
            .query_row(
                "SELECT id FROM quote_pdf_templates WHERE id = ?1",
                [template_id],
                |x| x.get(0),
            )
            .optional()?;
        if found.is_none() {
            return Err(Error::field("template_id", "Template not found"));
        }
    }
    let quote_number = rules::next_quote_number(tx)?;
    let now = tx.now();
    tx.execute(
        "INSERT INTO quotes (quote_number, client_id, title, description, status, tax_rate, currency_code,
             discount_type, discount_amount, discount_reason, coupon_code, valid_until, approval_status,
             requires_approval, approval_level, visible_to_client, template_id, created_by, created_at,
             updated_at, notes, terms, payment_terms)
         VALUES (?1, ?2, ?3, ?4, 'draft', ?5, ?6, ?7, ?8, ?9, ?10, ?11, 'not_required', ?12, ?13, ?14, ?15, ?16, ?17, ?17, ?18, ?19, ?20)",
        params![
            quote_number,
            client_id,
            title,
            description,
            tax_rate,
            currency,
            discount_type,
            discount_amount.unwrap_or(Dec4::ZERO),
            discount_reason,
            coupon,
            new.valid_until,
            new.requires_approval.unwrap_or(false),
            approval_level,
            new.visible_to_client.unwrap_or(false),
            new.template_id,
            user.id,
            now,
            notes,
            terms,
            payment_terms
        ],
    )?;
    let id = tx.last_insert_rowid();
    write_items(tx, id, &new.items, false)?;
    recalc(tx, id)?;
    let quote = get(tx, id)?;
    tx.log(Change::created("quote", id, &quote.quote_number).after(&summary(&quote)))?;
    tx.event_for(
        "quote.created",
        json!({"id": id, "created_by": quote.created_by, "client_id": quote.client_id}),
        &quote_audience(&quote),
    )?;
    Ok(quote)
}

fn quote_audience(quote: &Quote) -> Audience {
    Audience::new().user(quote.created_by).or_can("edit_quotes")
}

/// A small snapshot for the activity log (no large texts).
fn summary(quote: &Quote) -> Value {
    json!({
        "id": quote.id,
        "quote_number": quote.quote_number,
        "client_id": quote.client_id,
        "title": quote.title,
        "status": quote.status,
        "subtotal": quote.subtotal,
        "discount_type": quote.discount_type,
        "discount_amount": quote.discount_amount,
        "tax_rate": quote.tax_rate,
        "tax_amount": quote.tax_amount,
        "total_amount": quote.total_amount,
        "currency_code": quote.currency_code,
        "valid_until": quote.valid_until,
        "visible_to_client": quote.visible_to_client,
        "requires_approval": quote.requires_approval,
        "approval_status": quote.approval_status,
        "project_id": quote.project_id,
        "notes": quote.notes,
        "terms": quote.terms,
        "payment_terms": quote.payment_terms,
        "rows": quote.items.len(),
    })
}

fn nullable<'de, D, T>(d: D) -> std::result::Result<Option<Option<T>>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: serde::Deserialize<'de>,
{
    Option::<T>::deserialize(d).map(Some)
}

/// A field that is not sent stays; `null` removes it. Same shape as the goals area.
#[derive(Debug, Clone, Default, Deserialize, TS)]
pub struct QuoteChange {
    pub title: Option<String>,
    #[serde(default, deserialize_with = "nullable")]
    pub description: Option<Option<String>>,
    pub tax_rate: Option<Dec4>,
    pub currency_code: Option<String>,
    #[serde(default, deserialize_with = "nullable")]
    pub valid_until: Option<Option<Date>>,
    #[serde(default, deserialize_with = "nullable")]
    pub notes: Option<Option<String>>,
    #[serde(default, deserialize_with = "nullable")]
    pub terms: Option<Option<String>>,
    #[serde(default, deserialize_with = "nullable")]
    pub payment_terms: Option<Option<String>>,
    #[serde(default, deserialize_with = "nullable")]
    pub discount_type: Option<Option<String>>,
    #[serde(default, deserialize_with = "nullable")]
    pub discount_amount: Option<Option<Dec4>>,
    #[serde(default, deserialize_with = "nullable")]
    pub discount_reason: Option<Option<String>>,
    #[serde(default, deserialize_with = "nullable")]
    pub coupon_code: Option<Option<String>>,
    pub visible_to_client: Option<bool>,
    pub requires_approval: Option<bool>,
    pub approval_level: Option<i64>,
    /// Present: the lines of the quote become these.
    pub items: Option<Vec<ItemInput>>,
}

fn merge_text(change: Option<Option<String>>, old: Option<String>) -> Option<String> {
    match change {
        None => old,
        Some(v) => clean(v),
    }
}

pub fn update(
    tx: &Tx,
    user: &User,
    id: i64,
    change: &QuoteChange,
    draft_only: bool,
) -> Result<Quote> {
    let old = visible(tx, user, id)?;
    if draft_only && old.status != Status::Draft {
        return Err(Error::conflict("Only draft quotes can be edited"));
    }
    let title = match change.title.as_deref() {
        Some(t) if t.trim().is_empty() => {
            return Err(Error::field("title", "Quote title is required"));
        }
        Some(t) => t.trim().to_owned(),
        None => old.title.clone(),
    };
    let tax_rate = checked_tax_rate(change.tax_rate.or(Some(old.tax_rate)))?;
    let currency = match change.currency_code.as_deref() {
        Some(c) => checked_currency(Some(c.to_owned()), tx)?,
        None => old.currency_code.clone(),
    };
    let description = merge_text(change.description.clone(), old.description.clone());
    let valid_until = match change.valid_until {
        None => old.valid_until,
        Some(v) => v,
    };
    let notes = merge_text(change.notes.clone(), old.notes.clone());
    let terms = merge_text(change.terms.clone(), old.terms.clone());
    let payment_terms = merge_text(change.payment_terms.clone(), old.payment_terms.clone());
    let discount_reason = merge_text(change.discount_reason.clone(), old.discount_reason.clone());
    let coupon_code = match &change.coupon_code {
        None => old.coupon_code.clone(),
        Some(v) => clean(v.clone().map(|c| c.to_ascii_uppercase())),
    };
    // Discount: a type from outside must be percentage or fixed (else no discount).
    let kind_text: Option<String> = match &change.discount_type {
        None => old.discount_type.clone(),
        Some(v) => v.clone(),
    };
    let kind_text = kind_text
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty());
    let amount_val: Option<Dec4> = match change.discount_amount {
        None => Some(old.discount_amount),
        Some(None) if !user.see_prices() => Some(old.discount_amount),
        Some(v) => v,
    };
    let (discount_type, discount_amount) = rules::check_discount(kind_text.as_deref(), amount_val)?;
    let requires_approval = change.requires_approval.unwrap_or(old.requires_approval);
    let approval_level = change.approval_level.unwrap_or(old.approval_level).max(1);
    let visible_to_client = change.visible_to_client.unwrap_or(old.visible_to_client);
    tx.execute(
        "UPDATE quotes SET title = ?1, description = ?2, tax_rate = ?3, currency_code = ?4, valid_until = ?5,
             notes = ?6, terms = ?7, payment_terms = ?8, discount_type = ?9, discount_amount = ?10,
             discount_reason = ?11, coupon_code = ?12, requires_approval = ?13, approval_level = ?14,
             visible_to_client = ?15, updated_at = ?16 WHERE id = ?17",
        params![
            title,
            description,
            tax_rate,
            currency,
            valid_until,
            notes,
            terms,
            payment_terms,
            discount_type,
            discount_amount.unwrap_or(Dec4::ZERO),
            discount_reason,
            coupon_code,
            requires_approval,
            approval_level,
            visible_to_client,
            tx.now(),
            id
        ],
    )?;
    if let Some(items) = &change.items {
        write_items(tx, id, items, true)?;
    }
    recalc(tx, id)?;
    // Clear approval after material edits so the quote must be re-approved.
    invalidate_approval(tx, id, requires_approval)?;
    let quote = get(tx, id)?;
    tx.log(
        Change::updated("quote", id, &quote.quote_number)
            .before(&summary(&old))
            .after(&summary(&quote)),
    )?;
    tx.event_for(
        "quote.updated",
        json!({"id": id, "created_by": quote.created_by, "client_id": quote.client_id}),
        &quote_audience(&quote),
    )?;
    if visible_to_client && !old.visible_to_client {
        crate::email::notify_quote_available(tx, &quote)?;
    }
    Ok(quote)
}

/// Reset approval to pending after material edits, when it was approved or pending.
pub fn invalidate_approval(tx: &Tx, quote_id: i64, requires_approval: bool) -> Result<bool> {
    if !requires_approval {
        return Ok(false);
    }
    let status: String = tx.query_row(
        "SELECT approval_status FROM quotes WHERE id = ?1",
        [quote_id],
        |x| x.get(0),
    )?;
    if status != "approved" && status != "pending" {
        return Ok(false);
    }
    tx.execute(
        "UPDATE quotes SET approval_status = 'pending', approved_by = NULL, approved_at = NULL, updated_at = ?1 WHERE id = ?2",
        params![tx.now(), quote_id],
    )?;
    Ok(true)
}

/// Delete a quote and its lines. Old API: any status; the screen door checks draft/rejected before calling.
pub fn delete(tx: &Tx, user: &User, id: i64) -> Result<Quote> {
    let old = visible(tx, user, id)?;
    delete_rows(tx, &old, user.id)?;
    Ok(old)
}

fn delete_rows(tx: &Tx, quote: &Quote, _actor: i64) -> Result<()> {
    let _ = twb_stock::reservations::cancel_quote_reservations(tx, quote.id)?;
    let files: Vec<String> = {
        let mut q = tx.prepare(
            "SELECT file_path FROM quote_attachments WHERE quote_id = ?1
             UNION ALL SELECT file_path FROM quote_images WHERE quote_id = ?1",
        )?;
        let rows = q.query_map([quote.id], |x| x.get(0))?;
        rows.collect::<twb_core::rusqlite::Result<_>>()?
    };
    tx.execute("DELETE FROM quote_items WHERE quote_id = ?1", [quote.id])?;
    tx.execute("DELETE FROM quotes WHERE id = ?1", [quote.id])?;
    tx.log(Change::deleted("quote", quote.id, &quote.quote_number).before(&summary(quote)))?;
    tx.event_for(
        "quote.deleted",
        json!({"id": quote.id, "created_by": quote.created_by, "client_id": quote.client_id, "files": files}),
        &quote_audience(quote),
    )?;
    Ok(())
}

/// Copy a quote as a new draft. `approval_status` is not_required on the copy, as the old program.
pub fn duplicate(tx: &Tx, user: &User, original: &Quote) -> Result<Quote> {
    let quote_number = rules::next_quote_number(tx)?;
    let today = tx.today()?;
    let new_valid_until = if original.valid_until.is_some() {
        Some(today.add_days(30))
    } else {
        None
    };
    let now = tx.now();
    tx.execute(
        "INSERT INTO quotes (quote_number, client_id, title, description, status, tax_rate, currency_code,
             discount_type, discount_amount, discount_reason, coupon_code, valid_until, approval_status,
             requires_approval, approval_level, visible_to_client, template_id, created_by, created_at,
             updated_at, notes, terms, payment_terms)
         VALUES (?1, ?2, ?3, ?4, 'draft', ?5, ?6, ?7, ?8, ?9, ?10, ?11, 'not_required', 0, ?12, ?13, ?14, ?15, ?16, ?16, ?17, ?18, ?19)",
        params![
            quote_number,
            original.client_id,
            original.title,
            original.description,
            original.tax_rate,
            original.currency_code,
            original.discount_type,
            original.discount_amount,
            original.discount_reason,
            original.coupon_code,
            new_valid_until,
            original.approval_level,
            original.visible_to_client,
            original.template_id,
            user.id,
            now,
            original.notes,
            original.terms,
            original.payment_terms
        ],
    )?;
    let id = tx.last_insert_rowid();
    let inputs: Vec<ItemInput> = original
        .items
        .iter()
        .map(|i| ItemInput {
            id: None,
            description: Some(i.description.clone()),
            quantity: Some(i.quantity),
            unit_price: Some(i.unit_price),
            unit: i.unit.clone(),
            line_kind: Some(i.line_kind.clone()),
            display_name: i.display_name.clone(),
            category: i.category.clone(),
            line_date: i.line_date,
            sku: i.sku.clone(),
            stock_item_id: i.stock_item_id,
            warehouse_id: i.warehouse_id,
            position: Some(i.position),
        })
        .collect();
    write_items(tx, id, &inputs, false)?;
    recalc(tx, id)?;
    let quote = get(tx, id)?;
    tx.log(
        Change::created("quote", id, &quote.quote_number)
            .describe(format!("Duplicated from {}", original.quote_number))
            .after(&summary(&quote)),
    )?;
    tx.event_for(
        "quote.created",
        json!({"id": id, "created_by": quote.created_by, "client_id": quote.client_id}),
        &quote_audience(&quote),
    )?;
    tx.event_for(
        "quote.duplicated",
        json!({"id": id, "original_quote_id": original.id, "created_by": quote.created_by}),
        &quote_audience(&quote),
    )?;
    Ok(quote)
}

fn log_status_change(tx: &Tx, old: &Quote, new: &Quote, description: &str) -> Result<()> {
    tx.log(
        Change::updated("quote", new.id, &new.quote_number)
            .describe(description)
            .before(&summary(old))
            .after(&summary(new)),
    )
}

fn send_with(
    tx: &Tx,
    user: &User,
    id: i64,
    notify: bool,
    reserve: bool,
) -> Result<(Quote, Vec<String>)> {
    let old = visible(tx, user, id)?;
    if old.status != Status::Draft {
        return Err(Error::conflict("Only draft quotes can be sent"));
    }
    if old.requires_approval && old.approval_status != "approved" {
        return Err(Error::conflict(
            "Quote must be approved before it can be sent",
        ));
    }
    let now = tx.now();
    tx.execute(
        "UPDATE quotes SET status = 'sent', sent_at = ?1, updated_at = ?1 WHERE id = ?2",
        params![now, id],
    )?;
    let warnings = if reserve {
        twb_stock::reservations::reserve_quote_on_send(tx, id, user.id)?
    } else {
        Vec::new()
    };
    let quote = get(tx, id)?;
    log_status_change(tx, &old, &quote, "sent")?;
    tx.event_for(
        "quote.sent",
        json!({"id": id, "created_by": quote.created_by, "client_id": quote.client_id}),
        &quote_audience(&quote),
    )?;
    if notify {
        crate::email::quote_sent(tx, &quote)?;
    }
    Ok((quote, warnings))
}

/// Mark a draft as sent. Approval must be given when it is required.
pub fn send(tx: &Tx, user: &User, id: i64) -> Result<(Quote, Vec<String>)> {
    send_with(tx, user, id, true, true)
}

/// Bulk "mark as sent": the old bulk action only changed the status.
pub fn mark_sent_quiet(tx: &Tx, user: &User, id: i64) -> Result<Quote> {
    let (quote, _) = send_with(tx, user, id, false, false)?;
    Ok(quote)
}

/// Accept a quote and make a project with its amount as the budget.
pub fn accept(tx: &Tx, user: &User, id: i64, project_name: Option<&str>) -> Result<(Quote, i64)> {
    let old = visible(tx, user, id)?;
    if !old.can_be_accepted {
        return Err(Error::conflict(
            "Quote cannot be accepted in its current state",
        ));
    }
    let name = project_name
        .map(str::trim)
        .filter(|n| !n.is_empty())
        .unwrap_or(&old.title)
        .to_owned();
    let project = twb_projects::store::create(
        tx,
        user,
        twb_projects::store::NewProject {
            name,
            client_id: Some(old.client_id),
            quote_id: Some(old.id),
            description: old.description.clone(),
            billing_type: None,
            billable: Some(true),
            is_fixed_fee: None,
            hourly_rate: None,
            billing_ref: None,
            code: None,
            status: None,
            estimated_hours: None,
            budget_amount: Some(old.total_amount),
            budget_threshold_percent: None,
            color: None,
            custom_fields: None,
        },
    )?;
    let now = tx.now();
    tx.execute(
        "UPDATE quotes SET status = 'accepted', accepted_at = ?1, accepted_by = ?2, project_id = ?3, updated_at = ?1 WHERE id = ?4",
        params![now, user.id, project.id, id],
    )?;
    let warnings = twb_stock::reservations::reserve_quote_on_accept(tx, id, user.id)?;
    let _ = warnings;
    let quote = get(tx, id)?;
    log_status_change(tx, &old, &quote, "accepted")?;
    tx.event_for(
        "quote.accepted",
        json!({"id": id, "project_id": project.id, "created_by": quote.created_by, "client_id": quote.client_id}),
        &quote_audience(&quote),
    )?;
    crate::email::quote_accepted(tx, &quote)?;
    Ok((quote, project.id))
}

/// Staff rejects a quote: sent or draft become rejected.
pub fn reject(tx: &Tx, user: &User, id: i64) -> Result<Quote> {
    let old = visible(tx, user, id)?;
    if old.status != Status::Sent && old.status != Status::Draft {
        return Err(Error::conflict("This quote cannot be rejected"));
    }
    let now = tx.now();
    tx.execute(
        "UPDATE quotes SET status = 'rejected', rejected_at = ?1, updated_at = ?1 WHERE id = ?2",
        params![now, id],
    )?;
    twb_stock::reservations::cancel_quote_reservations(tx, id)?;
    let quote = get(tx, id)?;
    log_status_change(tx, &old, &quote, "rejected")?;
    tx.event_for(
        "quote.rejected",
        json!({"id": id, "created_by": quote.created_by, "client_id": quote.client_id}),
        &quote_audience(&quote),
    )?;
    Ok(quote)
}

/// Request approval: only when the quote requires it and it is not already approved.
pub fn request_approval(tx: &Tx, user: &User, id: i64) -> Result<Quote> {
    let old = visible(tx, user, id)?;
    if !old.requires_approval {
        return Err(Error::conflict("Quote does not require approval"));
    }
    if old.approval_status == "approved" {
        return Err(Error::conflict("Quote is already approved"));
    }
    let now = tx.now();
    tx.execute(
        "UPDATE quotes SET approval_status = 'pending', updated_at = ?1 WHERE id = ?2",
        params![now, id],
    )?;
    let quote = get(tx, id)?;
    log_status_change(tx, &old, &quote, "approval requested")?;
    tx.event_for(
        "quote.approval.requested",
        json!({"id": id, "created_by": quote.created_by}),
        &quote_audience(&quote),
    )?;
    crate::email::quote_approval_request(tx, &quote)?;
    Ok(quote)
}

/// Approve a quote that waits for approval. Notes go into the internal notes.
pub fn approve(tx: &Tx, user: &User, id: i64, notes: Option<&str>) -> Result<Quote> {
    let old = get(tx, id)?;
    if !old.requires_approval {
        return Err(Error::conflict("Quote does not require approval"));
    }
    if old.approval_status != "pending" {
        return Err(Error::conflict("Quote is not pending approval"));
    }
    let notes_text = notes.map(str::trim).filter(|n| !n.is_empty());
    let merged_notes = match notes_text {
        Some(n) => Some(format!(
            "{}\n\nApproval notes: {n}",
            old.notes.clone().unwrap_or_default()
        )),
        None => old.notes.clone(),
    };
    let now = tx.now();
    tx.execute(
        "UPDATE quotes SET approval_status = 'approved', approved_by = ?1, approved_at = ?2, notes = ?3, updated_at = ?2 WHERE id = ?4",
        params![user.id, now, merged_notes, id],
    )?;
    let quote = get(tx, id)?;
    log_status_change(tx, &old, &quote, "approved")?;
    tx.event_for(
        "quote.approved",
        json!({"id": id, "created_by": quote.created_by, "approved_by": user.id}),
        &quote_audience(&quote),
    )?;
    crate::email::quote_approved(tx, &quote)?;
    Ok(quote)
}

/// Reject approval with a reason.
pub fn reject_approval(tx: &Tx, user: &User, id: i64, reason: &str) -> Result<Quote> {
    let old = get(tx, id)?;
    if !old.requires_approval {
        return Err(Error::conflict("Quote does not require approval"));
    }
    if old.approval_status != "pending" {
        return Err(Error::conflict("Quote is not pending approval"));
    }
    let reason = reason.trim();
    if reason.is_empty() {
        return Err(Error::field("reason", "Rejection reason is required"));
    }
    let now = tx.now();
    tx.execute(
        "UPDATE quotes SET approval_status = 'rejected', rejected_by = ?1, rejected_at = ?2, rejection_reason = ?3, updated_at = ?2 WHERE id = ?4",
        params![user.id, now, reason, id],
    )?;
    let quote = get(tx, id)?;
    log_status_change(tx, &old, &quote, "approval rejected")?;
    tx.event_for(
        "quote.approval.rejected",
        json!({"id": id, "created_by": quote.created_by, "rejected_by": user.id}),
        &quote_audience(&quote),
    )?;
    crate::email::quote_approval_rejected(tx, &quote)?;
    Ok(quote)
}

/// Mark a sent quote as expired and cancel its stock reservations (Quote.expire).
pub fn expire(tx: &Tx, id: i64) -> Result<Quote> {
    let old = get(tx, id)?;
    if old.status != Status::Sent {
        return Ok(old);
    }
    tx.execute(
        "UPDATE quotes SET status = 'expired', updated_at = ?1 WHERE id = ?2",
        params![tx.now(), id],
    )?;
    twb_stock::reservations::cancel_quote_reservations(tx, id)?;
    let quote = get(tx, id)?;
    log_status_change(tx, &old, &quote, "expired")?;
    Ok(quote)
}

/// Store a client signature and accept the quote (Quote.apply_signature).
pub fn apply_signature(
    tx: &Tx,
    id: i64,
    signature_data: &str,
    signed_by_name: Option<&str>,
    signed_by_email: Option<&str>,
    signed_ip: Option<&str>,
) -> Result<Quote> {
    let old = get(tx, id)?;
    if old.status != Status::Draft && old.status != Status::Sent {
        return Err(Error::conflict(
            "Quote cannot be signed in its current state",
        ));
    }
    let now = tx.now();
    tx.execute(
        "UPDATE quotes SET signature_data = ?1, signed_at = ?2, signed_by_name = ?3, signed_by_email = ?4,
             signed_ip = ?5, status = 'accepted', accepted_at = ?2, updated_at = ?2 WHERE id = ?6",
        params![
            signature_data,
            now,
            clean(signed_by_name.map(str::to_owned)),
            clean(signed_by_email.map(str::to_owned)),
            signed_ip,
            id
        ],
    )?;
    let quote = get(tx, id)?;
    log_status_change(tx, &old, &quote, "signed and accepted")?;
    Ok(quote)
}

/// A quote as the client portal shows it: only when it belongs to the client and is visible.
pub fn visible_to_client(r: &Reader, client_id: i64, id: i64) -> Result<Quote> {
    let quote = get(r, id)?;
    if quote.client_id != client_id || !quote.visible_to_client {
        return Err(Error::not_found("Quote not found"));
    }
    Ok(quote)
}

/// One line of a quote as the client portal shows it.
#[derive(Debug, Clone, Serialize, TS)]
pub struct PortalQuoteItem {
    pub id: i64,
    pub line_kind: String,
    pub display_name: Option<String>,
    pub category: Option<String>,
    pub description: String,
    pub quantity: Dec4,
    pub unit_price: Dec4,
    pub total_amount: Dec4,
    pub unit: Option<String>,
    pub sku: Option<String>,
}

impl From<QuoteItem> for PortalQuoteItem {
    fn from(item: QuoteItem) -> Self {
        Self {
            id: item.id,
            line_kind: item.line_kind,
            display_name: item.display_name,
            category: item.category,
            description: item.description,
            quantity: item.quantity,
            unit_price: item.unit_price,
            total_amount: item.total_amount,
            unit: item.unit,
            sku: item.sku,
        }
    }
}

/// A quote as the client portal shows it: only the fields of the client's quote page, never
/// internal notes, approval or staff data.
#[derive(Debug, Clone, Serialize, TS)]
pub struct PortalQuote {
    pub id: i64,
    pub quote_number: String,
    pub client_name: String,
    pub client_email: Option<String>,
    pub title: String,
    pub description: Option<String>,
    pub status: Status,
    pub subtotal: Dec4,
    pub discount_type: Option<String>,
    pub discount_amount: Dec4,
    pub discount_value: Dec4,
    pub subtotal_after_discount: Dec4,
    pub tax_rate: Dec4,
    pub tax_amount: Dec4,
    pub total_amount: Dec4,
    pub currency_code: String,
    pub valid_until: Option<Date>,
    pub created_at: Instant,
    pub payment_terms: Option<String>,
    pub terms: Option<String>,
    pub signature_data: Option<String>,
    pub signed_at: Option<Instant>,
    pub signed_by_name: Option<String>,
    pub signed_by_email: Option<String>,
    pub is_signed: bool,
    pub is_expired: bool,
    pub items: Vec<PortalQuoteItem>,
}

/// Turns a quote into the small client portal reply.
pub fn portal_view(r: &Reader, quote: &Quote) -> Result<PortalQuote> {
    let items = items_of(r, quote.id)?
        .into_iter()
        .map(PortalQuoteItem::from)
        .collect();
    Ok(PortalQuote {
        id: quote.id,
        quote_number: quote.quote_number.clone(),
        client_name: quote.client_name.clone(),
        client_email: quote.client_email.clone(),
        title: quote.title.clone(),
        description: quote.description.clone(),
        status: quote.status,
        subtotal: quote.subtotal,
        discount_type: quote.discount_type.clone(),
        discount_amount: quote.discount_amount,
        discount_value: quote.discount_value,
        subtotal_after_discount: quote.subtotal_after_discount,
        tax_rate: quote.tax_rate,
        tax_amount: quote.tax_amount,
        total_amount: quote.total_amount,
        currency_code: quote.currency_code.clone(),
        valid_until: quote.valid_until,
        created_at: quote.created_at,
        payment_terms: quote.payment_terms.clone(),
        terms: quote.terms.clone(),
        signature_data: quote.signature_data.clone(),
        signed_at: quote.signed_at,
        signed_by_name: quote.signed_by_name.clone(),
        signed_by_email: quote.signed_by_email.clone(),
        is_signed: quote.is_signed,
        is_expired: quote.is_expired,
        items,
    })
}

/// Quotes of one client that are visible in the portal.
pub fn of_client(r: &Reader, client_id: i64) -> Result<Vec<Quote>> {
    let mut q = r.prepare(&format!(
        "SELECT {RAW_COLUMNS} FROM {RAW_FROM} WHERE q.client_id = ?1 AND q.visible_to_client = 1 ORDER BY q.created_at DESC, q.id DESC"
    ))?;
    let rows = q.query_map([client_id], read_raw)?;
    let today = r.today()?;
    let mut out = Vec::new();
    for row in rows {
        out.push(finish(r, row?, today)?);
    }
    Ok(out)
}

/// Portal accepts: draft or sent become accepted (client acceptance has no user).
pub fn client_accept(tx: &Tx, quote: &Quote) -> Result<Quote> {
    if quote.status != Status::Draft && quote.status != Status::Sent {
        return Err(Error::conflict("This quote cannot be accepted."));
    }
    let now = tx.now();
    tx.execute(
        "UPDATE quotes SET status = 'accepted', accepted_at = ?1, accepted_by = NULL, updated_at = ?1 WHERE id = ?2",
        params![now, quote.id],
    )?;
    let new = get(tx, quote.id)?;
    log_status_change(tx, quote, &new, "accepted by client")?;
    tx.event_for(
        "quote.accepted",
        json!({"id": new.id, "created_by": new.created_by, "client_id": new.client_id}),
        &quote_audience(&new),
    )?;
    Ok(new)
}

/// Portal rejects with an optional reason.
pub fn client_reject(tx: &Tx, quote: &Quote, reason: Option<&str>) -> Result<Quote> {
    if quote.status != Status::Draft && quote.status != Status::Sent {
        return Err(Error::conflict("This quote cannot be rejected."));
    }
    let now = tx.now();
    tx.execute(
        "UPDATE quotes SET status = 'rejected', rejected_at = ?1, rejection_reason = ?2, updated_at = ?1 WHERE id = ?3",
        params![now, clean(reason.map(str::to_owned)), quote.id],
    )?;
    twb_stock::reservations::cancel_quote_reservations(tx, quote.id)?;
    let new = get(tx, quote.id)?;
    log_status_change(tx, quote, &new, "rejected by client")?;
    tx.event_for(
        "quote.rejected",
        json!({"id": new.id, "created_by": new.created_by, "client_id": new.client_id}),
        &quote_audience(&new),
    )?;
    Ok(new)
}

// ---------------------------------------------------------------------------
// Quote templates (reusable presets)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
pub struct QuoteTemplateItem {
    pub description: String,
    pub quantity: Dec4,
    pub unit_price: Dec4,
    pub unit: Option<String>,
}

/// One preset for new quotes (old QuoteTemplate.to_dict).
#[derive(Debug, Clone, Serialize, TS)]
pub struct QuoteTemplate {
    pub id: i64,
    pub name: String,
    pub description: Option<String>,
    pub default_tax_rate: Dec4,
    pub default_currency_code: String,
    pub default_payment_terms: Option<String>,
    pub default_terms: Option<String>,
    pub default_valid_until_days: i64,
    pub default_requires_approval: bool,
    pub default_approval_level: i64,
    pub default_items: Vec<QuoteTemplateItem>,
    #[ts(type = "Record<string, unknown>")]
    pub template_data: Value,
    pub is_public: bool,
    pub usage_count: i64,
    pub created_by: i64,
    pub creator: Option<String>,
    pub created_at: Instant,
    pub updated_at: Instant,
}

const TEMPLATE_COLUMNS: &str = "t.id, t.name, t.description, coalesce(t.default_tax_rate, 0),
    coalesce(t.default_currency_code, 'EUR'), t.default_payment_terms, t.default_terms,
    coalesce(t.default_valid_until_days, 30), t.default_requires_approval, coalesce(t.default_approval_level, 1),
    t.default_items, t.template_data, t.is_public, t.usage_count, t.created_by, u.username, t.created_at, t.updated_at";

const TEMPLATE_FROM: &str = "quote_templates t LEFT JOIN users u ON u.id = t.created_by";

fn parse_items_json(text: Option<String>) -> Vec<QuoteTemplateItem> {
    let Some(text) = text else {
        return Vec::new();
    };
    let Ok(value) = serde_json::from_str::<Value>(&text) else {
        return Vec::new();
    };
    let Some(list) = value.as_array() else {
        return Vec::new();
    };
    list.iter()
        .map(|v| {
            let dec = |key: &str, default: &str| {
                v.get(key)
                    .and_then(|x| match x {
                        Value::String(s) => Dec4::parse(s).ok(),
                        other => Dec4::parse(&other.to_string()).ok(),
                    })
                    .unwrap_or_else(|| Dec4::parse(default).unwrap_or(Dec4::ZERO))
            };
            QuoteTemplateItem {
                description: v
                    .get("description")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_owned(),
                quantity: dec("quantity", "1"),
                unit_price: dec("unit_price", "0"),
                unit: v
                    .get("unit")
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_owned),
            }
        })
        .collect()
}

fn parse_data_json(text: Option<String>) -> Value {
    text.and_then(|t| serde_json::from_str::<Value>(&t).ok())
        .filter(|v| v.is_object())
        .unwrap_or_else(|| json!({}))
}

fn read_template(row: &Row) -> twb_core::rusqlite::Result<QuoteTemplate> {
    let items_text: Option<String> = row.get(10)?;
    let data_text: Option<String> = row.get(11)?;
    Ok(QuoteTemplate {
        id: row.get(0)?,
        name: row.get(1)?,
        description: row.get(2)?,
        default_tax_rate: row.get(3)?,
        default_currency_code: row.get(4)?,
        default_payment_terms: row.get(5)?,
        default_terms: row.get(6)?,
        default_valid_until_days: row.get(7)?,
        default_requires_approval: row.get(8)?,
        default_approval_level: row.get(9)?,
        default_items: parse_items_json(items_text),
        template_data: parse_data_json(data_text),
        is_public: row.get(12)?,
        usage_count: row.get(13)?,
        created_by: row.get(14)?,
        creator: row.get(15)?,
        created_at: row.get(16)?,
        updated_at: row.get(17)?,
    })
}

pub fn template_get(r: &Reader, id: i64) -> Result<QuoteTemplate> {
    r.query_row(
        &format!("SELECT {TEMPLATE_COLUMNS} FROM {TEMPLATE_FROM} WHERE t.id = ?1"),
        [id],
        read_template,
    )
    .optional()?
    .ok_or_else(|| Error::not_found("Quote template not found"))
}

/// Templates available to a user: own and public, most used first then by name (get_user_templates).
pub fn templates_for_user(
    r: &Reader,
    user: &User,
    include_public: bool,
) -> Result<Vec<QuoteTemplate>> {
    let mut q = r.prepare(&format!(
        "SELECT {TEMPLATE_COLUMNS} FROM {TEMPLATE_FROM}
         WHERE t.created_by = ?1 OR (t.is_public = 1 AND ?2 = 1)
         ORDER BY t.usage_count DESC, t.name ASC"
    ))?;
    let rows = q.query_map(params![user.id, include_public], read_template)?;
    Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
}

pub fn public_templates(r: &Reader) -> Result<Vec<QuoteTemplate>> {
    let mut q = r.prepare(&format!(
        "SELECT {TEMPLATE_COLUMNS} FROM {TEMPLATE_FROM} WHERE t.is_public = 1
         ORDER BY t.usage_count DESC, t.name ASC"
    ))?;
    let rows = q.query_map([], read_template)?;
    Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
}

pub fn popular_templates(r: &Reader, limit: i64) -> Result<Vec<QuoteTemplate>> {
    let mut q = r.prepare(&format!(
        "SELECT {TEMPLATE_COLUMNS} FROM {TEMPLATE_FROM} ORDER BY t.usage_count DESC, t.name ASC LIMIT ?1"
    ))?;
    let rows = q.query_map([limit.max(1)], read_template)?;
    Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
}

pub fn template_create(tx: &Tx, user: &User, input: TemplateInput) -> Result<QuoteTemplate> {
    let name = input
        .name
        .as_deref()
        .map(str::trim)
        .filter(|n| !n.is_empty())
        .map(str::to_owned)
        .ok_or_else(|| Error::field("name", "Template name is required"))?;
    let tax_rate = checked_tax_rate(input.default_tax_rate)?;
    let currency = checked_currency(input.default_currency_code, tx)?;
    let default_items = input.default_items.unwrap_or_default();
    let items_json = if default_items.is_empty() {
        None
    } else {
        Some(serde_json::to_string(&default_items)?)
    };
    let data_json = input
        .template_data
        .filter(|v| !v.is_null() && *v != json!({}))
        .map(|v| v.to_string());
    let now = tx.now();
    tx.execute(
        "INSERT INTO quote_templates (name, description, template_data, default_tax_rate, default_currency_code,
             default_payment_terms, default_terms, default_valid_until_days, default_requires_approval,
             default_approval_level, default_items, created_by, is_public, usage_count, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, 0, ?14, ?14)",
        params![
            name,
            clean(input.description),
            data_json,
            tax_rate,
            currency,
            clean(input.default_payment_terms),
            clean(input.default_terms),
            rules::valid_until_days(input.default_valid_until_days),
            input.default_requires_approval.unwrap_or(false),
            input.default_approval_level.unwrap_or(1).max(1),
            items_json,
            user.id,
            input.is_public.unwrap_or(false),
            now
        ],
    )?;
    let id = tx.last_insert_rowid();
    let template = template_get(tx, id)?;
    tx.log(Change::created("quote_template", id, &template.name).after(&template))?;
    tx.event_for(
        "quote.template.created",
        json!({"id": id, "created_by": user.id}),
        &Audience::new().user(user.id).or_can("create_quotes"),
    )?;
    Ok(template)
}

#[derive(Debug, Clone, Default, Deserialize, TS)]
pub struct TemplateInput {
    pub name: Option<String>,
    pub description: Option<String>,
    pub default_tax_rate: Option<Dec4>,
    pub default_currency_code: Option<String>,
    pub default_payment_terms: Option<String>,
    pub default_terms: Option<String>,
    pub default_valid_until_days: Option<i64>,
    pub default_requires_approval: Option<bool>,
    pub default_approval_level: Option<i64>,
    #[serde(default)]
    pub default_items: Option<Vec<QuoteTemplateItem>>,
    #[ts(type = "Record<string, unknown> | null")]
    pub template_data: Option<Value>,
    pub is_public: Option<bool>,
}

pub fn template_update(
    tx: &Tx,
    user: &User,
    id: i64,
    input: TemplateInput,
) -> Result<QuoteTemplate> {
    let old = template_get(tx, id)?;
    if !user.is_admin && old.created_by != user.id {
        return Err(Error::not_found("Quote template not found"));
    }
    let name = match input.name.as_deref() {
        Some(n) if n.trim().is_empty() => {
            return Err(Error::field("name", "Template name is required"));
        }
        Some(n) => n.trim().to_owned(),
        None => old.name.clone(),
    };
    let tax_rate = checked_tax_rate(input.default_tax_rate.or(Some(old.default_tax_rate)))?;
    let currency = match input.default_currency_code.as_deref() {
        Some(c) => checked_currency(Some(c.to_owned()), tx)?,
        None => old.default_currency_code.clone(),
    };
    let items_json = match &input.default_items {
        Some(items) if items.is_empty() => None,
        Some(items) => Some(serde_json::to_string(items)?),
        None if old.default_items.is_empty() => None,
        None => Some(serde_json::to_string(&old.default_items)?),
    };
    let data_json = match input.template_data {
        Some(v) if v.is_null() || v == json!({}) => None,
        Some(v) => Some(v.to_string()),
        None => Some(old.template_data.to_string()),
    };
    tx.execute(
        "UPDATE quote_templates SET name = ?1, description = ?2, template_data = ?3, default_tax_rate = ?4,
             default_currency_code = ?5, default_payment_terms = ?6, default_terms = ?7,
             default_valid_until_days = ?8, default_requires_approval = ?9, default_approval_level = ?10,
             default_items = ?11, is_public = ?12, updated_at = ?13 WHERE id = ?14",
        params![
            name,
            input.description.clone().or(old.description.clone()),
            data_json,
            tax_rate,
            currency,
            input
                .default_payment_terms
                .clone()
                .or(old.default_payment_terms.clone()),
            input.default_terms.clone().or(old.default_terms.clone()),
            input
                .default_valid_until_days
                .unwrap_or(old.default_valid_until_days),
            input
                .default_requires_approval
                .unwrap_or(old.default_requires_approval),
            input
                .default_approval_level
                .unwrap_or(old.default_approval_level)
                .max(1),
            items_json,
            input.is_public.unwrap_or(old.is_public),
            tx.now(),
            id
        ],
    )?;
    let template = template_get(tx, id)?;
    tx.log(
        Change::updated("quote_template", id, &template.name)
            .before(&old)
            .after(&template),
    )?;
    Ok(template)
}

pub fn template_delete(tx: &Tx, user: &User, id: i64) -> Result<()> {
    let old = template_get(tx, id)?;
    if !user.is_admin && old.created_by != user.id {
        return Err(Error::not_found("Quote template not found"));
    }
    tx.execute("DELETE FROM quote_templates WHERE id = ?1", [id])?;
    tx.log(Change::deleted("quote_template", id, &old.name).before(&old))?;
    Ok(())
}

/// Count one more use of a template (QuoteTemplate.increment_usage).
pub fn template_increment_usage(tx: &Tx, id: i64) -> Result<()> {
    tx.execute(
        "UPDATE quote_templates SET usage_count = usage_count + 1, updated_at = ?1 WHERE id = ?2",
        params![tx.now(), id],
    )?;
    Ok(())
}

/// Apply a template to a quote: defaults for empty fields, and its items (QuoteTemplate.apply_to_quote).
pub fn template_apply(
    tx: &Tx,
    template: &QuoteTemplate,
    quote_id: i64,
    with_items: bool,
) -> Result<()> {
    let old = get(tx, quote_id)?;
    let tax_rate = if template.default_tax_rate.is_zero() {
        old.tax_rate
    } else {
        template.default_tax_rate
    };
    let currency = if template.default_currency_code.trim().is_empty() {
        old.currency_code.clone()
    } else {
        template.default_currency_code.clone()
    };
    let payment_terms = template
        .default_payment_terms
        .clone()
        .or(old.payment_terms.clone());
    let terms = template.default_terms.clone().or(old.terms.clone());
    tx.execute(
        "UPDATE quotes SET tax_rate = ?1, currency_code = ?2, payment_terms = ?3, terms = ?4,
             requires_approval = ?5, approval_level = ?6, updated_at = ?7 WHERE id = ?8",
        params![
            tax_rate,
            currency,
            payment_terms,
            terms,
            template.default_requires_approval,
            template.default_approval_level.max(1),
            tx.now(),
            quote_id
        ],
    )?;
    if with_items && !template.default_items.is_empty() {
        let now = tx.now();
        let decimals = currency_decimals(&currency);
        let next_position: i64 = tx.query_row(
            "SELECT coalesce(max(position), -1) + 1 FROM quote_items WHERE quote_id = ?1",
            [quote_id],
            |x| x.get(0),
        )?;
        for (i, item) in template.default_items.iter().enumerate() {
            let input = normalise(&ItemInput {
                description: Some(item.description.clone()),
                quantity: Some(item.quantity),
                unit_price: Some(item.unit_price),
                unit: item.unit.clone(),
                line_kind: Some("item".to_owned()),
                ..ItemInput::default()
            });
            if let Some(input) = input {
                insert_item(
                    tx,
                    quote_id,
                    &input,
                    next_position + i as i64,
                    decimals,
                    now,
                )?;
            }
        }
        recalc(tx, quote_id)?;
    }
    Ok(())
}

/// Make a new template from a quote (save-from-quote route).
pub fn template_from_quote(
    tx: &Tx,
    user: &User,
    quote: &Quote,
    name: Option<String>,
    description: Option<String>,
    is_public: bool,
) -> Result<QuoteTemplate> {
    let name = name
        .as_deref()
        .map(str::trim)
        .filter(|n| !n.is_empty())
        .map(str::to_owned)
        .ok_or_else(|| Error::field("name", "Template name is required"))?;
    let items: Vec<QuoteTemplateItem> = quote
        .items
        .iter()
        .map(|i| QuoteTemplateItem {
            description: i.description.clone(),
            quantity: i.quantity,
            unit_price: i.unit_price,
            unit: i.unit.clone(),
        })
        .collect();
    let template = template_create(
        tx,
        user,
        TemplateInput {
            name: Some(name),
            description,
            default_tax_rate: Some(quote.tax_rate),
            default_currency_code: Some(quote.currency_code.clone()),
            default_payment_terms: quote.payment_terms.clone(),
            default_terms: quote.terms.clone(),
            default_valid_until_days: Some(30),
            default_requires_approval: Some(quote.requires_approval),
            default_approval_level: Some(quote.approval_level.max(1)),
            default_items: Some(items),
            template_data: None,
            is_public: Some(is_public),
        },
    )?;
    tx.event_for(
        "quote.template.saved_from_quote",
        json!({"id": template.id, "quote_id": quote.id, "created_by": user.id}),
        &Audience::new().user(user.id).or_can("create_quotes"),
    )?;
    Ok(template)
}

// ---------------------------------------------------------------------------
// Quote versions
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, TS)]
pub struct QuoteVersion {
    pub id: i64,
    pub quote_id: i64,
    pub version_number: i64,
    #[ts(type = "Record<string, unknown>")]
    pub quote_data: Value,
    pub changed_by: i64,
    pub changer: Option<String>,
    pub changed_at: Instant,
    pub change_summary: Option<String>,
    pub fields_changed: Vec<String>,
}

fn read_version(row: &Row) -> twb_core::rusqlite::Result<QuoteVersion> {
    let text: String = row.get(3)?;
    let data = serde_json::from_str(&text).unwrap_or_else(|_| json!({}));
    let fields: Option<String> = row.get(7)?;
    Ok(QuoteVersion {
        id: row.get(0)?,
        quote_id: row.get(1)?,
        version_number: row.get(2)?,
        quote_data: data,
        changed_by: row.get(4)?,
        changer: row.get(5)?,
        changed_at: row.get(6)?,
        change_summary: row.get(8)?,
        fields_changed: fields
            .map(|f| {
                f.split(',')
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_owned)
                    .collect()
            })
            .unwrap_or_default(),
    })
}

const VERSION_SELECT: &str =
    "SELECT v.id, v.quote_id, v.version_number, v.quote_data, v.changed_by,
    u.username, v.changed_at, v.fields_changed, v.change_summary
    FROM quote_versions v LEFT JOIN users u ON u.id = v.changed_by";

/// Snapshot of the quote at this version (QuoteVersion.create_version).
pub fn create_version(
    tx: &Tx,
    quote: &Quote,
    changed_by: i64,
    change_summary: Option<&str>,
    fields_changed: Option<&[&str]>,
) -> Result<QuoteVersion> {
    let last: Option<i64> = tx.query_row(
        "SELECT max(version_number) FROM quote_versions WHERE quote_id = ?1",
        [quote.id],
        |x| x.get(0),
    )?;
    let version_number = last.unwrap_or(0) + 1;
    let data = json!({
        "title": quote.title,
        "description": quote.description,
        "status": quote.status,
        "subtotal": quote.subtotal,
        "tax_rate": quote.tax_rate,
        "tax_amount": quote.tax_amount,
        "total_amount": quote.total_amount,
        "currency_code": quote.currency_code,
        "discount_type": quote.discount_type,
        "discount_amount": if quote.discount_amount.is_zero() { None } else { Some(quote.discount_amount) },
        "discount_reason": quote.discount_reason,
        "coupon_code": quote.coupon_code,
        "payment_terms": quote.payment_terms,
        "valid_until": quote.valid_until,
        "notes": quote.notes,
        "terms": quote.terms,
        "visible_to_client": quote.visible_to_client,
        "requires_approval": quote.requires_approval,
        "approval_status": quote.approval_status,
        "items": quote.items.iter().map(|i| json!({
            "description": i.description,
            "quantity": i.quantity,
            "unit_price": i.unit_price,
            "unit": i.unit,
        })).collect::<Vec<_>>(),
    });
    let fields = fields_changed.map(|f| f.join(","));
    tx.execute(
        "INSERT INTO quote_versions (quote_id, version_number, quote_data, changed_by, changed_at, change_summary, fields_changed)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        params![
            quote.id,
            version_number,
            data.to_string(),
            changed_by,
            tx.now(),
            clean(change_summary.map(str::to_owned)),
            clean(fields)
        ],
    )?;
    let id = tx.last_insert_rowid();
    Ok(tx.query_row(
        &format!("{VERSION_SELECT} WHERE v.id = ?1"),
        [id],
        read_version,
    )?)
}

pub fn versions_of(r: &Reader, quote_id: i64) -> Result<Vec<QuoteVersion>> {
    let mut q = r.prepare(&format!(
        "{VERSION_SELECT} WHERE v.quote_id = ?1 ORDER BY v.version_number DESC"
    ))?;
    let rows = q.query_map([quote_id], read_version)?;
    Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
}

pub fn latest_version(r: &Reader, quote_id: i64) -> Result<Option<QuoteVersion>> {
    Ok(r.query_row(
        &format!("{VERSION_SELECT} WHERE v.quote_id = ?1 ORDER BY v.version_number DESC LIMIT 1"),
        [quote_id],
        read_version,
    )
    .optional()?)
}

// ---------------------------------------------------------------------------
// Attachments
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, TS)]
pub struct QuoteAttachment {
    pub id: i64,
    pub quote_id: i64,
    pub filename: String,
    pub original_filename: String,
    pub file_size: i64,
    pub file_size_display: String,
    pub mime_type: Option<String>,
    pub description: Option<String>,
    pub is_visible_to_client: bool,
    pub uploaded_by: i64,
    pub uploader: Option<String>,
    pub uploaded_at: Instant,
    pub file_extension: String,
    pub is_image: bool,
    pub is_pdf: bool,
    pub is_document: bool,
    pub download_url: String,
}

const ATTACHMENT_SELECT: &str = "SELECT a.id, a.quote_id, a.filename, a.original_filename, a.file_size,
    a.mime_type, a.description, a.is_visible_to_client, a.uploaded_by, u.username, a.uploaded_at, a.file_path
    FROM quote_attachments a LEFT JOIN users u ON u.id = a.uploaded_by";

fn read_attachment(row: &Row) -> twb_core::rusqlite::Result<QuoteAttachment> {
    let original: String = row.get(3)?;
    let size: i64 = row.get(4)?;
    let ext = file_extension(&original);
    let id: i64 = row.get(0)?;
    Ok(QuoteAttachment {
        id,
        quote_id: row.get(1)?,
        filename: row.get(2)?,
        original_filename: original,
        file_size: size,
        file_size_display: file_size_display(size),
        mime_type: row.get(5)?,
        description: row.get(6)?,
        is_visible_to_client: row.get(7)?,
        uploaded_by: row.get(8)?,
        uploader: row.get(9)?,
        uploaded_at: row.get(10)?,
        file_extension: ext.clone(),
        is_image: is_image_ext(&ext),
        is_pdf: ext == ".pdf",
        is_document: is_document_ext(&ext),
        download_url: format!("/api/v1/quotes/attachments/{id}/download"),
    })
}

/// The lowercase ending of a file name with its dot (same rule as the notes area).
pub fn file_extension(name: &str) -> String {
    let base = name.rsplit(['/', '\\']).next().unwrap_or(name);
    match base.rfind('.') {
        Some(i) if i > 0 && base[..i].chars().any(|c| c != '.') => base[i..].to_ascii_lowercase(),
        _ => String::new(),
    }
}

fn is_image_ext(ext: &str) -> bool {
    matches!(ext, ".jpg" | ".jpeg" | ".png" | ".gif" | ".webp" | ".svg")
}

fn is_document_ext(ext: &str) -> bool {
    matches!(ext, ".doc" | ".docx" | ".txt" | ".rtf")
}

fn py_round2(value: f64) -> String {
    let rounded = (value * 100.0).round() / 100.0;
    let mut text = format!("{rounded:.2}");
    while text.ends_with('0') && !text.ends_with(".0") {
        text.pop();
    }
    if let Some((whole, frac)) = text.split_once('.')
        && frac.is_empty()
    {
        text = format!("{whole}.0");
    }
    text
}

pub fn file_size_display(bytes: i64) -> String {
    if bytes < 1024 {
        format!("{bytes} B")
    } else if bytes < 1024 * 1024 {
        format!("{} KB", py_round2(bytes as f64 / 1024.0))
    } else {
        format!("{} MB", py_round2(bytes as f64 / (1024.0 * 1024.0)))
    }
}

pub fn attachments_of(r: &Reader, quote_id: i64) -> Result<Vec<QuoteAttachment>> {
    let mut q = r.prepare(&format!(
        "{ATTACHMENT_SELECT} WHERE a.quote_id = ?1 ORDER BY a.uploaded_at DESC, a.id DESC"
    ))?;
    let rows = q.query_map([quote_id], read_attachment)?;
    Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
}

pub fn attachment_get(r: &Reader, id: i64) -> Result<(QuoteAttachment, String)> {
    let path: Option<(QuoteAttachment, String)> = r
        .query_row(
            &format!("{ATTACHMENT_SELECT} WHERE a.id = ?1"),
            [id],
            |row| {
                let path: String = row.get(11)?;
                Ok((read_attachment(row)?, path))
            },
        )
        .optional()?;
    path.ok_or_else(|| Error::not_found("Attachment not found"))
}

pub fn attachment_insert(
    tx: &Tx,
    quote_id: i64,
    stored: &twb_core::files::Stored,
    description: Option<String>,
    is_visible_to_client: bool,
    uploaded_by: i64,
) -> Result<QuoteAttachment> {
    tx.execute(
        "INSERT INTO quote_attachments (quote_id, filename, original_filename, file_path, file_size, mime_type,
             description, is_visible_to_client, uploaded_by, uploaded_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
        params![
            quote_id,
            stored.name,
            stored.name,
            stored.path,
            stored.size as i64,
            stored.mime,
            clean(description),
            is_visible_to_client,
            uploaded_by,
            tx.now()
        ],
    )?;
    let id = tx.last_insert_rowid();
    let (attachment, _) = attachment_get(tx, id)?;
    tx.log(
        Change::created("quote_attachment", id, &attachment.original_filename).after(&attachment),
    )?;
    tx.event_for(
        "quote.attachment.uploaded",
        json!({"id": quote_id, "attachment_id": id, "uploaded_by": uploaded_by}),
        &Audience::new().user(uploaded_by).or_can("edit_quotes"),
    )?;
    Ok(attachment)
}

pub fn attachment_delete(tx: &Tx, user: &User, id: i64) -> Result<(i64, String)> {
    let (attachment, path) = attachment_get(tx, id)?;
    let quote = get(tx, attachment.quote_id)?;
    if !sees_all(user) && quote.created_by != user.id {
        return Err(Error::not_found("Attachment not found"));
    }
    tx.execute("DELETE FROM quote_attachments WHERE id = ?1", [id])?;
    tx.log(
        Change::deleted("quote_attachment", id, &attachment.original_filename).before(&attachment),
    )?;
    tx.event_for(
        "quote.attachment.deleted",
        json!({"id": attachment.quote_id, "attachment_id": id}),
        &quote_audience(&quote),
    )?;
    Ok((attachment.quote_id, path))
}

// ---------------------------------------------------------------------------
// Decorative images
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, TS)]
pub struct QuoteImage {
    pub id: i64,
    pub quote_id: i64,
    pub filename: String,
    pub original_filename: String,
    pub file_size: i64,
    pub file_size_display: String,
    pub mime_type: Option<String>,
    pub position_x: Dec4,
    pub position_y: Dec4,
    pub width: Option<Dec4>,
    pub height: Option<Dec4>,
    pub opacity: Dec4,
    pub z_index: i64,
    pub uploaded_by: i64,
    pub uploader: Option<String>,
    pub uploaded_at: Instant,
    pub file_extension: String,
    pub is_image: bool,
    /// Server storage path; never part of a reply.
    #[serde(skip_serializing)]
    #[ts(skip)]
    pub file_path: String,
}

const IMAGE_SELECT: &str = "SELECT i.id, i.quote_id, i.filename, i.original_filename, i.file_size,
    i.mime_type, i.position_x, i.position_y, i.width, i.height, i.opacity, i.z_index, i.uploaded_by,
    u.username, i.uploaded_at, i.file_path
    FROM quote_images i LEFT JOIN users u ON u.id = i.uploaded_by";

fn read_image(row: &Row) -> twb_core::rusqlite::Result<QuoteImage> {
    let original: String = row.get(3)?;
    let size: i64 = row.get(4)?;
    let ext = file_extension(&original);
    Ok(QuoteImage {
        id: row.get(0)?,
        quote_id: row.get(1)?,
        filename: row.get(2)?,
        original_filename: original,
        file_size: size,
        file_size_display: file_size_display(size),
        mime_type: row.get(5)?,
        position_x: row.get(6)?,
        position_y: row.get(7)?,
        width: row.get(8)?,
        height: row.get(9)?,
        opacity: row.get(10)?,
        z_index: row.get(11)?,
        uploaded_by: row.get(12)?,
        uploader: row.get(13)?,
        uploaded_at: row.get(14)?,
        file_extension: ext.clone(),
        is_image: is_image_ext(&ext),
        file_path: row.get(15)?,
    })
}

pub fn images_of(r: &Reader, quote_id: i64) -> Result<Vec<QuoteImage>> {
    let mut q = r.prepare(&format!(
        "{IMAGE_SELECT} WHERE i.quote_id = ?1 ORDER BY i.z_index ASC, i.uploaded_at ASC, i.id ASC"
    ))?;
    let rows = q.query_map([quote_id], read_image)?;
    Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
}

pub fn image_get(r: &Reader, quote_id: i64, image_id: i64) -> Result<QuoteImage> {
    let found: Option<QuoteImage> = r
        .query_row(
            &format!("{IMAGE_SELECT} WHERE i.id = ?1 AND i.quote_id = ?2"),
            params![image_id, quote_id],
            read_image,
        )
        .optional()?;
    found.ok_or_else(|| Error::not_found("Image not found"))
}

#[derive(Debug, Clone, Default, Deserialize, TS)]
pub struct ImageUpload {
    pub position_x: Option<Dec4>,
    pub position_y: Option<Dec4>,
    pub width: Option<Dec4>,
    pub height: Option<Dec4>,
    pub opacity: Option<Dec4>,
    pub z_index: Option<i64>,
}

pub fn image_insert(
    tx: &Tx,
    quote_id: i64,
    stored: &twb_core::files::Stored,
    props: &ImageUpload,
    uploaded_by: i64,
) -> Result<QuoteImage> {
    tx.execute(
        "INSERT INTO quote_images (quote_id, filename, original_filename, file_path, file_size, mime_type,
             position_x, position_y, width, height, opacity, z_index, uploaded_by, uploaded_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14)",
        params![
            quote_id,
            stored.name,
            stored.name,
            stored.path,
            stored.size as i64,
            stored.mime,
            props.position_x.unwrap_or(Dec4::ZERO),
            props.position_y.unwrap_or(Dec4::ZERO),
            props.width,
            props.height,
            props.opacity.unwrap_or(Dec4::from_raw(10000)),
            props.z_index.unwrap_or(0),
            uploaded_by,
            tx.now()
        ],
    )?;
    let id = tx.last_insert_rowid();
    let image = image_get(tx, quote_id, id)?;
    tx.log(Change::created("quote_image", id, &image.original_filename).after(&image))?;
    tx.event_for(
        "quote.image.uploaded",
        json!({"id": quote_id, "image_id": id, "uploaded_by": uploaded_by}),
        &Audience::new().user(uploaded_by).or_can("edit_quotes"),
    )?;
    Ok(image)
}

pub fn image_update(
    tx: &Tx,
    quote_id: i64,
    image_id: i64,
    change: &ImageUpload,
) -> Result<QuoteImage> {
    let old = image_get(tx, quote_id, image_id)?;
    let position_x = change.position_x.unwrap_or(old.position_x);
    let position_y = change.position_y.unwrap_or(old.position_y);
    let width = match change.width {
        Some(w) => Some(w),
        None => old.width,
    };
    let height = match change.height {
        Some(h) => Some(h),
        None => old.height,
    };
    let opacity = change.opacity.unwrap_or(old.opacity);
    let z_index = change.z_index.unwrap_or(old.z_index);
    tx.execute(
        "UPDATE quote_images SET position_x = ?1, position_y = ?2, width = ?3, height = ?4, opacity = ?5, z_index = ?6
         WHERE id = ?7 AND quote_id = ?8",
        params![
            position_x,
            position_y,
            width,
            height,
            opacity,
            z_index,
            image_id,
            quote_id
        ],
    )?;
    let new = image_get(tx, quote_id, image_id)?;
    tx.log(
        Change::updated("quote_image", image_id, &new.original_filename)
            .before(&old)
            .after(&new),
    )?;
    Ok(new)
}

pub fn image_delete(tx: &Tx, user: &User, quote_id: i64, image_id: i64) -> Result<String> {
    let image = image_get(tx, quote_id, image_id)?;
    let quote = get(tx, quote_id)?;
    if !sees_all(user) && quote.created_by != user.id {
        return Err(Error::not_found("Image not found"));
    }
    tx.execute(
        "DELETE FROM quote_images WHERE id = ?1 AND quote_id = ?2",
        params![image_id, quote_id],
    )?;
    tx.log(Change::deleted("quote_image", image_id, &image.original_filename).before(&image))?;
    tx.event_for(
        "quote.image.deleted",
        json!({"id": quote_id, "image_id": image_id}),
        &quote_audience(&quote),
    )?;
    Ok(image.file_path)
}

// ---------------------------------------------------------------------------
// PDF templates (one row per page size)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, TS)]
pub struct QuotePdfTemplate {
    pub id: i64,
    pub page_size: String,
    pub template_html: Option<String>,
    pub template_css: Option<String>,
    pub design_json: Option<String>,
    /// Parsed JSON when it is valid, else the stored text.
    #[ts(type = "Record<string, unknown> | null")]
    pub template_json: Option<Value>,
    /// The JSON as text, for the editor.
    pub template_json_text: Option<String>,
    pub date_format: String,
    pub is_default: bool,
    pub created_at: Instant,
    pub updated_at: Instant,
}

const PDF_TEMPLATE_COLUMNS: &str = "id, page_size, template_html, template_css, design_json, template_json, date_format, is_default, created_at, updated_at";

fn read_pdf_template(row: &Row) -> twb_core::rusqlite::Result<QuotePdfTemplate> {
    let text: Option<String> = row.get(5)?;
    let parsed = text
        .as_deref()
        .and_then(|t| serde_json::from_str::<Value>(t).ok());
    Ok(QuotePdfTemplate {
        id: row.get(0)?,
        page_size: row.get(1)?,
        template_html: row.get(2)?,
        template_css: row.get(3)?,
        design_json: row.get(4)?,
        template_json: parsed,
        template_json_text: text,
        date_format: row.get(6)?,
        is_default: row.get(7)?,
        created_at: row.get(8)?,
        updated_at: row.get(9)?,
    })
}

pub fn pdf_template_find(r: &Reader, page_size: &str) -> Result<Option<QuotePdfTemplate>> {
    Ok(r.query_row(
        &format!("SELECT {PDF_TEMPLATE_COLUMNS} FROM quote_pdf_templates WHERE page_size = ?1"),
        [page_size],
        read_pdf_template,
    )
    .optional()?)
}

/// The template of a page size, making the default when it does not exist (QuotePDFTemplate.get_template).
pub fn pdf_template_get(tx: &Tx, page_size: &str) -> Result<QuotePdfTemplate> {
    let page_size = rules::page_size(page_size);
    if let Some(found) = pdf_template_find(tx, page_size)? {
        return Ok(found);
    }
    let default_json = rules::default_quote_template(page_size).to_string();
    let now = tx.now();
    tx.execute(
        "INSERT INTO quote_pdf_templates (page_size, template_json, date_format, is_default, created_at, updated_at)
         VALUES (?1, ?2, '%d.%m.%Y', ?3, ?4, ?4)",
        params![page_size, default_json, page_size == "A4", now],
    )?;
    pdf_template_find(tx, page_size)?
        .ok_or_else(|| Error::internal("quote pdf template was not made"))
}

pub fn pdf_templates_all(r: &Reader) -> Result<Vec<QuotePdfTemplate>> {
    let mut q = r.prepare(&format!(
        "SELECT {PDF_TEMPLATE_COLUMNS} FROM quote_pdf_templates ORDER BY page_size"
    ))?;
    let rows = q.query_map([], read_pdf_template)?;
    Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
}

/// The default template: the row marked default, else A4 (made when missing).
pub fn pdf_template_default(tx: &Tx) -> Result<QuotePdfTemplate> {
    if let Some(found) = tx
        .query_row(
            &format!("SELECT {PDF_TEMPLATE_COLUMNS} FROM quote_pdf_templates WHERE is_default = 1 LIMIT 1"),
            [],
            read_pdf_template,
        )
        .optional()?
    {
        return Ok(found);
    }
    let a4 = pdf_template_get(tx, "A4")?;
    tx.execute(
        "UPDATE quote_pdf_templates SET is_default = 1 WHERE id = ?1",
        [a4.id],
    )?;
    pdf_template_find(tx, "A4")?.ok_or_else(|| Error::internal("quote pdf template was not made"))
}

/// The template JSON as a value, parsing from the stored text (get_template_json).
pub fn pdf_template_json(template: &QuotePdfTemplate) -> Option<Value> {
    template.template_json.clone()
}

/// Make the template JSON valid: the stored one when it has a `page`, else the default
/// (ensure_template_json).
pub fn pdf_template_ensure_json(tx: &Tx, page_size: &str) -> Result<QuotePdfTemplate> {
    let page_size = rules::page_size(page_size);
    let template = pdf_template_get(tx, page_size)?;
    let valid = template
        .template_json
        .as_ref()
        .and_then(|v| v.get("page"))
        .is_some();
    if valid {
        return Ok(template);
    }
    let default_json = rules::default_quote_template(page_size).to_string();
    tx.execute(
        "UPDATE quote_pdf_templates SET template_json = ?1, updated_at = ?2 WHERE id = ?3",
        params![default_json, tx.now(), template.id],
    )?;
    pdf_template_find(tx, page_size)?
        .ok_or_else(|| Error::internal("quote pdf template was not made"))
}

/// A sent quote as another area's form offers it (old `Quote.query.filter_by(status="sent")`).
#[derive(Debug, Clone, Serialize, TS)]
pub struct QuoteChoice {
    pub id: i64,
    pub quote_number: String,
    pub title: String,
}

/// The sent quotes that this person may see (the rule of `visible`), newest first, for the CRM
/// deal form.
pub fn sent_choices(r: &Reader, user: &User) -> Result<Vec<QuoteChoice>> {
    let all = sees_all(user);
    let mut q = r.prepare(
        "SELECT id, quote_number, title FROM quotes
         WHERE status = 'sent' AND (?1 OR created_by = ?2)
         ORDER BY created_at DESC, id DESC",
    )?;
    let rows = q.query_map(params![all, user.id], |x| {
        Ok(QuoteChoice {
            id: x.get(0)?,
            quote_number: x.get(1)?,
            title: x.get(2)?,
        })
    })?;
    Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_ending_and_file_size_read_as_the_old_model() {
        assert_eq!(file_extension("Receipt.JPG"), ".jpg");
        assert_eq!(file_extension("noending"), "");
        assert_eq!(file_extension(".hidden"), "");
        assert_eq!(file_size_display(900), "900 B");
        assert_eq!(file_size_display(2048), "2.0 KB");
        assert_eq!(file_size_display(1024 * 1024), "1.0 MB");
        assert!(is_image_ext(".webp"));
        assert!(is_document_ext(".docx"));
    }
}
