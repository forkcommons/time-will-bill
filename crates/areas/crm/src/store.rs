//! Reading and writing `leads`, `deals`, `lead_activities` and `deal_activities`, as the old program
//! (`app/models/lead.py`, `deal.py`, `lead_activity.py`, `deal_activity.py` and the routes of
//! `leads.py`, `deals.py`, `api_v1_leads.py`, `api_v1_deals.py`).

use serde::{Deserialize, Serialize};
use ts_rs::TS;
use twb_core::rusqlite::{OptionalExtension, Row, params};
use twb_core::serde_json::json;
use twb_core::{
    Audience, Change, Date, Dec4, Error, Filter, Instant, ListQuery, ListSpec, Page, Reader,
    Result, Tx, User, list,
};

use crate::rules;

/// Tags sent as one comma-separated text (the old forms and API) or as a list of words.
#[derive(Debug, Clone, Deserialize)]
#[serde(untagged)]
pub enum TagsInput {
    List(Vec<String>),
    Text(String),
}

impl TagsInput {
    fn to_text(&self) -> Option<String> {
        match self {
            TagsInput::List(list) => rules::tags_text(list),
            TagsInput::Text(text) => rules::clean(Some(text)),
        }
    }
}

fn sql_error(e: Error) -> twb_core::rusqlite::Error {
    twb_core::rusqlite::Error::ToSqlConversionFailure(Box::new(e))
}

fn office_currency(r: &Reader) -> Result<String> {
    let code: String = r.setting("currency")?;
    let code = code.trim().to_ascii_uppercase();
    Ok(if twb_core::is_currency(&code) {
        code
    } else {
        "EUR".to_owned()
    })
}

fn check_user(r: &Reader, id: i64) -> Result<()> {
    let found: Option<i64> = r
        .query_row("SELECT id FROM users WHERE id = ?1", [id], |x| x.get(0))
        .optional()?;
    if found.is_some() {
        Ok(())
    } else {
        Err(Error::field("owner_id", "This person does not exist."))
    }
}

// ==================== Leads ====================

#[derive(Debug, Clone, Serialize, TS)]
pub struct Lead {
    pub id: i64,
    pub first_name: String,
    pub last_name: String,
    pub full_name: String,
    pub display_name: String,
    pub company_name: Option<String>,
    pub email: Option<String>,
    pub phone: Option<String>,
    pub title: Option<String>,
    pub source: Option<String>,
    pub status: String,
    pub score: i64,
    pub estimated_value: Option<Dec4>,
    pub currency_code: String,
    pub converted_to_client_id: Option<i64>,
    pub converted_to_deal_id: Option<i64>,
    pub converted_at: Option<Instant>,
    pub converted_by: Option<i64>,
    pub notes: Option<String>,
    pub tags: Vec<String>,
    pub created_by: i64,
    pub owner_id: Option<i64>,
    pub owner_name: Option<String>,
    pub created_at: Instant,
    pub updated_at: Instant,
    pub is_converted: bool,
    pub is_lost: bool,
}

const LEAD_COLUMNS: &str = "l.id, l.first_name, l.last_name, l.company_name, l.email, l.phone, l.title, l.source,
    l.status, coalesce(l.score, 0), l.estimated_value, l.currency_code, l.converted_to_client_id,
    l.converted_to_deal_id, l.converted_at, l.converted_by, l.notes, l.tags, l.created_by, l.owner_id,
    l.created_at, l.updated_at, coalesce(nullif(trim(u.full_name), ''), u.username)";

fn lead_from_row(x: &Row) -> twb_core::rusqlite::Result<Lead> {
    let first: String = x.get(1)?;
    let last: String = x.get(2)?;
    let company: Option<String> = x.get(3)?;
    let status: String = x.get(8)?;
    let tags_text: Option<String> = x.get(17)?;
    let full_name = rules::full_name(&first, &last);
    let display_name = rules::display_name(&full_name, company.as_deref());
    Ok(Lead {
        id: x.get(0)?,
        first_name: first,
        last_name: last,
        full_name,
        display_name,
        company_name: company,
        email: x.get(4)?,
        phone: x.get(5)?,
        title: x.get(6)?,
        source: x.get(7)?,
        is_lost: rules::is_lost(&status),
        status,
        score: x.get(9)?,
        estimated_value: x.get(10)?,
        currency_code: x.get(11)?,
        converted_to_client_id: x.get(12)?,
        converted_to_deal_id: x.get(13)?,
        converted_at: x.get(14)?,
        converted_by: x.get(15)?,
        notes: x.get(16)?,
        tags: rules::tags_list(tags_text.as_deref()),
        created_by: x.get(18)?,
        owner_id: x.get(19)?,
        created_at: x.get(20)?,
        updated_at: x.get(21)?,
        owner_name: x.get(22)?,
        is_converted: false,
    })
}

fn finish_lead(mut lead: Lead) -> Lead {
    lead.is_converted = rules::is_converted(lead.converted_to_client_id, lead.converted_to_deal_id);
    lead
}

pub fn find_lead(r: &Reader, id: i64) -> Result<Option<Lead>> {
    let lead = r
        .query_row(
            &format!("SELECT {LEAD_COLUMNS} FROM leads l LEFT JOIN users u ON u.id = l.owner_id WHERE l.id = ?1"),
            [id],
            lead_from_row,
        )
        .optional()?;
    Ok(lead.map(finish_lead))
}

/// The lead when this person may see it: an admin, or the owner. Not visible is "not found".
pub fn visible_lead(r: &Reader, user: &User, id: i64) -> Result<Lead> {
    let lead = find_lead(r, id)?.ok_or_else(|| Error::not_found("Lead not found"))?;
    if !user.is_admin && lead.owner_id != Some(user.id) {
        return Err(Error::not_found("Lead not found"));
    }
    Ok(lead)
}

pub fn get_lead(r: &Reader, user: &User, id: i64) -> Result<Lead> {
    visible_lead(r, user, id)
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum LeadStatusFilter {
    /// Not converted and not lost (the old default).
    Active,
    All,
    One(LeadStatus),
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum LeadStatus {
    New,
    Contacted,
    Qualified,
    Converted,
    Lost,
}

impl LeadStatus {
    pub fn parse(text: &str) -> Result<LeadStatus> {
        Ok(match text.trim() {
            "new" => LeadStatus::New,
            "contacted" => LeadStatus::Contacted,
            "qualified" => LeadStatus::Qualified,
            "converted" => LeadStatus::Converted,
            "lost" => LeadStatus::Lost,
            other => {
                return Err(Error::field(
                    "status",
                    format!(
                        "There is no lead status {other}. Choose new, contacted, qualified, converted or lost."
                    ),
                ));
            }
        })
    }

    pub fn as_str(self) -> &'static str {
        match self {
            LeadStatus::New => "new",
            LeadStatus::Contacted => "contacted",
            LeadStatus::Qualified => "qualified",
            LeadStatus::Converted => "converted",
            LeadStatus::Lost => "lost",
        }
    }
}

pub struct LeadFilter {
    pub status: LeadStatusFilter,
    pub source: Option<String>,
    pub owner: Option<i64>,
}

pub fn lead_page(
    r: &Reader,
    user: &User,
    filter: &LeadFilter,
    query: &ListQuery,
) -> Result<Page<Lead>> {
    const SPEC: ListSpec = ListSpec {
        select: LEAD_COLUMNS,
        from: "leads l LEFT JOIN users u ON u.id = l.owner_id",
        sort: &[
            ("score", "l.score"),
            ("created_at", "l.created_at"),
            ("updated_at", "l.updated_at"),
            ("first_name", "l.first_name"),
            ("last_name", "l.last_name"),
            ("company_name", "l.company_name"),
            ("status", "l.status"),
            ("source", "l.source"),
            ("estimated_value", "l.estimated_value"),
        ],
        default_sort: "-score",
        search: &["l.first_name", "l.last_name", "l.company_name", "l.email"],
        ..ListSpec::DEFAULT
    };
    let mut clauses = Filter::new();
    if !user.is_admin {
        clauses.bind("l.owner_id = ?", user.id);
    } else if let Some(owner) = filter.owner {
        clauses.bind("l.owner_id = ?", owner);
    }
    match filter.status {
        LeadStatusFilter::Active => {
            clauses.and("l.status NOT IN ('converted', 'lost')");
        }
        LeadStatusFilter::All => {}
        LeadStatusFilter::One(status) => {
            clauses.bind("l.status = ?", status.as_str().to_owned());
        }
    }
    if let Some(source) = rules::clean(filter.source.as_deref()) {
        clauses.bind("l.source = ?", source);
    }
    list(r, user, &SPEC, query, clauses, lead_from_row).map(|page| Page {
        items: page.items.into_iter().map(finish_lead).collect(),
        total: page.total,
        page: page.page,
        per_page: page.per_page,
    })
}

pub struct NewLead {
    pub first_name: String,
    pub last_name: String,
    pub company_name: Option<String>,
    pub email: Option<String>,
    pub phone: Option<String>,
    pub title: Option<String>,
    pub source: Option<String>,
    pub status: Option<String>,
    pub score: Option<i64>,
    pub estimated_value: Option<Dec4>,
    pub currency_code: Option<String>,
    pub notes: Option<String>,
    pub tags: Option<TagsInput>,
    pub owner_id: Option<i64>,
}

fn audience_of_lead(lead: &Lead) -> Audience {
    Audience::new()
        .user(lead.owner_id.unwrap_or(lead.created_by))
        .or_can("manage_settings")
}

pub fn create_lead(tx: &Tx, user: &User, new: NewLead) -> Result<Lead> {
    let first = rules::required("first_name", "First name", Some(&new.first_name))?;
    let last = rules::required("last_name", "Last name", Some(&new.last_name))?;
    let status = match new
        .status
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        Some(s) => rules::check_status(s)?,
        None => "new".to_owned(),
    };
    let currency = match new
        .currency_code
        .as_deref()
        .map(str::trim)
        .filter(|c| !c.is_empty())
    {
        Some(code) => rules::check_currency(code)?,
        None => office_currency(tx)?,
    };
    let owner = rules::resolve_owner(user.is_admin, user.id, new.owner_id);
    check_user(tx, owner)?;
    let tags = new.tags.as_ref().and_then(TagsInput::to_text);
    let now = tx.now();
    tx.execute(
        "INSERT INTO leads (first_name, last_name, company_name, email, phone, title, source, status, score,
             estimated_value, currency_code, notes, tags, created_by, owner_id, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?16)",
        params![
            first,
            last,
            rules::clean(new.company_name.as_deref()),
            rules::clean(new.email.as_deref()),
            rules::clean(new.phone.as_deref()),
            rules::clean(new.title.as_deref()),
            rules::clean(new.source.as_deref()),
            status,
            new.score.unwrap_or(0),
            new.estimated_value,
            currency,
            rules::clean(new.notes.as_deref()),
            tags,
            user.id,
            owner,
            now,
        ],
    )?;
    let lead = find_lead(tx, tx.last_insert_rowid())?
        .ok_or_else(|| Error::internal("the lead vanished"))?;
    tx.log(Change::created("lead", lead.id, &lead.display_name).after(&lead))?;
    tx.event_for(
        "lead.created",
        json!({"id": lead.id, "owner_id": lead.owner_id, "user_id": user.id}),
        &audience_of_lead(&lead),
    )?;
    Ok(lead)
}

#[derive(Default)]
pub struct LeadEdit {
    pub first_name: Option<String>,
    pub last_name: Option<String>,
    pub company_name: Option<Option<String>>,
    pub email: Option<Option<String>>,
    pub phone: Option<Option<String>>,
    pub title: Option<Option<String>>,
    pub source: Option<Option<String>>,
    pub status: Option<String>,
    pub score: Option<i64>,
    pub estimated_value: Option<Option<Dec4>>,
    pub currency_code: Option<String>,
    pub notes: Option<Option<String>>,
    pub tags: Option<Option<TagsInput>>,
    pub owner_id: Option<Option<i64>>,
}

pub fn update_lead(tx: &Tx, user: &User, id: i64, edit: LeadEdit) -> Result<Lead> {
    let old = visible_lead(tx, user, id)?;
    let first = match edit.first_name.as_deref() {
        Some(v) => rules::required("first_name", "First name", Some(v))?,
        None => old.first_name.clone(),
    };
    let last = match edit.last_name.as_deref() {
        Some(v) => rules::required("last_name", "Last name", Some(v))?,
        None => old.last_name.clone(),
    };
    let company_name = match edit.company_name {
        Some(v) => rules::clean(v.as_deref()),
        None => old.company_name.clone(),
    };
    let email = match edit.email {
        Some(v) => rules::clean(v.as_deref()),
        None => old.email.clone(),
    };
    let phone = match edit.phone {
        Some(v) => rules::clean(v.as_deref()),
        None => old.phone.clone(),
    };
    let title = match edit.title {
        Some(v) => rules::clean(v.as_deref()),
        None => old.title.clone(),
    };
    let source = match edit.source {
        Some(v) => rules::clean(v.as_deref()),
        None => old.source.clone(),
    };
    let status = match edit.status.as_deref() {
        Some(s) => rules::check_status(s)?,
        None => old.status.clone(),
    };
    let score = edit.score.unwrap_or(old.score);
    let estimated_value = match edit.estimated_value {
        Some(v) => v,
        None => old.estimated_value,
    };
    let currency = match edit.currency_code.as_deref() {
        Some(code) => rules::check_currency(code)?,
        None => old.currency_code.clone(),
    };
    let notes = match edit.notes {
        Some(v) => rules::clean(v.as_deref()),
        None => old.notes.clone(),
    };
    let tags = match edit.tags {
        Some(v) => v.and_then(|t| t.to_text()),
        None => rules::tags_text(&old.tags),
    };
    let owner_id = match edit.owner_id {
        Some(Some(requested)) => {
            let chosen = rules::resolve_owner(user.is_admin, user.id, Some(requested));
            check_user(tx, chosen)?;
            Some(chosen)
        }
        Some(None) => None,
        None => old.owner_id,
    };
    let now = tx.now();
    tx.execute(
        "UPDATE leads SET first_name = ?1, last_name = ?2, company_name = ?3, email = ?4, phone = ?5, title = ?6,
             source = ?7, status = ?8, score = ?9, estimated_value = ?10, currency_code = ?11, notes = ?12,
             tags = ?13, owner_id = ?14, updated_at = ?15 WHERE id = ?16",
        params![
            first,
            last,
            company_name,
            email,
            phone,
            title,
            source,
            status,
            score,
            estimated_value,
            currency,
            notes,
            tags,
            owner_id,
            now,
            id,
        ],
    )?;
    let lead = find_lead(tx, id)?.ok_or_else(|| Error::internal("the lead vanished"))?;
    if score != old.score {
        let subject = format!("Score changed from {} to {}", old.score, score);
        let description = format!("{} → {}", old.score, score);
        tx.execute(
            "INSERT INTO lead_activities (lead_id, type, subject, description, activity_date, due_date, status, created_by, created_at)
             VALUES (?1, 'score_change', ?2, ?3, ?4, NULL, 'completed', ?5, ?4)",
            params![id, subject, description, now, user.id],
        )?;
        let activity_id = tx.last_insert_rowid();
        tx.log(Change::created("lead_activity", activity_id, &subject))?;
        tx.event_for(
            "lead_activity.created",
            json!({"id": activity_id, "lead_id": id, "user_id": user.id}),
            &audience_of_lead(&lead),
        )?;
    }
    tx.log(
        Change::updated("lead", id, &lead.display_name)
            .before(&old)
            .after(&lead),
    )?;
    tx.event_for(
        "lead.updated",
        json!({"id": id, "owner_id": lead.owner_id, "user_id": user.id}),
        &audience_of_lead(&lead),
    )?;
    Ok(lead)
}

pub fn delete_lead(tx: &Tx, user: &User, id: i64) -> Result<()> {
    let old = visible_lead(tx, user, id)?;
    // As the old model: a deal converted from this lead stays, without the lead.
    tx.execute("UPDATE deals SET lead_id = NULL WHERE lead_id = ?1", [id])?;
    tx.execute("DELETE FROM lead_activities WHERE lead_id = ?1", [id])?;
    tx.execute("DELETE FROM leads WHERE id = ?1", [id])?;
    tx.log(Change::deleted("lead", id, &old.display_name).before(&old))?;
    tx.event_for(
        "lead.deleted",
        json!({"id": id, "owner_id": old.owner_id, "user_id": user.id}),
        &audience_of_lead(&old),
    )
}

pub fn mark_lost(tx: &Tx, user: &User, id: i64) -> Result<Lead> {
    let old = visible_lead(tx, user, id)?;
    let now = tx.now();
    tx.execute(
        "UPDATE leads SET status = 'lost', updated_at = ?1 WHERE id = ?2",
        params![now, id],
    )?;
    let lead = find_lead(tx, id)?.ok_or_else(|| Error::internal("the lead vanished"))?;
    tx.log(
        Change::updated("lead", id, &lead.display_name)
            .before(&old)
            .after(&lead),
    )?;
    tx.event_for(
        "lead.updated",
        json!({"id": id, "owner_id": lead.owner_id, "user_id": user.id}),
        &audience_of_lead(&lead),
    )?;
    Ok(lead)
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct ConvertToClientInput {
    pub name: Option<String>,
}

pub struct ConvertedClient {
    pub lead: Lead,
    pub client_id: i64,
    pub client_name: String,
    pub client_email: Option<String>,
    pub contact: twb_clients::store::Contact,
}

pub fn convert_to_client(
    tx: &Tx,
    user: &User,
    id: i64,
    input: ConvertToClientInput,
) -> Result<ConvertedClient> {
    let lead = visible_lead(tx, user, id)?;
    if lead.is_converted {
        return Err(Error::invalid("Lead has already been converted"));
    }
    let name = rules::clean(input.name.as_deref())
        .or_else(|| lead.company_name.clone())
        .unwrap_or_else(|| lead.full_name.clone());
    let client = twb_clients::store::create(
        tx,
        user,
        twb_clients::store::NewClient {
            name,
            description: Some(format!("Converted from lead: {}", lead.display_name)),
            contact_person: Some(lead.full_name.clone()),
            email: lead.email.clone(),
            phone: lead.phone.clone(),
            address: None,
            street: None,
            postcode: None,
            city: None,
            country: None,
            vat_id: None,
            leitweg_id: None,
            sdi_codice_destinatario: None,
            pec_email: None,
            codice_fiscale: None,
            provincia: None,
            default_hourly_rate: None,
            billable: None,
            prepaid_hours_monthly: None,
            prepaid_reset_day: None,
            custom_fields: None,
        },
    )?;
    let contact = twb_clients::store::create_contact(
        tx,
        user,
        client.id,
        twb_clients::store::ContactFields {
            first_name: lead.first_name.clone(),
            last_name: lead.last_name.clone(),
            email: lead.email.clone(),
            phone: lead.phone.clone(),
            mobile: None,
            title: lead.title.clone(),
            department: None,
            role: None,
            is_primary: true,
            address: None,
            notes: None,
            tags: None,
        },
    )?;
    let now = tx.now();
    tx.execute(
        "UPDATE leads SET converted_to_client_id = ?1, status = 'converted', converted_at = ?2, converted_by = ?3,
             updated_at = ?2 WHERE id = ?4",
        params![client.id, now, user.id, id],
    )?;
    let new = find_lead(tx, id)?.ok_or_else(|| Error::internal("the lead vanished"))?;
    tx.log(
        Change::updated("lead", id, &new.display_name)
            .before(&lead)
            .after(&new),
    )?;
    tx.event_for(
        "lead.converted",
        json!({"id": id, "client_id": client.id, "user_id": user.id}),
        &audience_of_lead(&new),
    )?;
    Ok(ConvertedClient {
        lead: new,
        client_id: client.id,
        client_name: client.name,
        client_email: client.email,
        contact,
    })
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct ConvertToDealInput {
    pub name: Option<String>,
    pub client_id: Option<i64>,
    pub probability: Option<i64>,
    pub expected_close_date: Option<Date>,
    pub stage: Option<String>,
    pub description: Option<String>,
}

pub struct ConvertedDeal {
    pub lead: Lead,
    pub deal: Deal,
}

pub fn convert_to_deal(
    tx: &Tx,
    user: &User,
    id: i64,
    input: ConvertToDealInput,
) -> Result<ConvertedDeal> {
    let lead = visible_lead(tx, user, id)?;
    if lead.is_converted {
        return Err(Error::invalid("Lead has already been converted"));
    }
    let name = rules::clean(input.name.as_deref())
        .unwrap_or_else(|| format!("Deal: {}", lead.display_name));
    let deal = create_deal(
        tx,
        user,
        NewDeal {
            name,
            client_id: input.client_id,
            contact_id: None,
            lead_id: Some(id),
            description: input.description,
            stage: input.stage,
            value: lead.estimated_value,
            currency_code: Some(lead.currency_code.clone()),
            probability: input.probability,
            expected_close_date: input.expected_close_date,
            status: None,
            loss_reason: None,
            related_quote_id: None,
            related_project_id: None,
            notes: lead.notes.clone(),
            owner_id: Some(user.id),
        },
    )?;
    let now = tx.now();
    tx.execute(
        "UPDATE leads SET converted_to_deal_id = ?1, status = 'converted', converted_at = ?2, converted_by = ?3,
             updated_at = ?2 WHERE id = ?4",
        params![deal.id, now, user.id, id],
    )?;
    let new = find_lead(tx, id)?.ok_or_else(|| Error::internal("the lead vanished"))?;
    tx.log(
        Change::updated("lead", id, &new.display_name)
            .before(&lead)
            .after(&new),
    )?;
    tx.event_for(
        "lead.converted",
        json!({"id": id, "deal_id": deal.id, "user_id": user.id}),
        &audience_of_lead(&new),
    )?;
    Ok(ConvertedDeal { lead: new, deal })
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct LeadSourceRow {
    pub source: String,
    pub count: i64,
    pub estimated_value_total: Dec4,
    pub average_score: Dec4,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct LeadSourceAnalytics {
    pub sources: Vec<LeadSourceRow>,
    pub total_leads: i64,
}

pub fn lead_source_analytics(r: &Reader, user: &User) -> Result<LeadSourceAnalytics> {
    let sql = if user.is_admin {
        "SELECT source, count(id), coalesce(sum(estimated_value), 0), coalesce(sum(coalesce(score, 0)), 0)
         FROM leads GROUP BY source"
    } else {
        "SELECT source, count(id), coalesce(sum(estimated_value), 0), coalesce(sum(coalesce(score, 0)), 0)
         FROM leads WHERE owner_id = ?1 GROUP BY source"
    };
    let mut rows = Vec::new();
    let read = |row: &Row| -> twb_core::rusqlite::Result<(Option<String>, i64, Dec4, i64)> {
        Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?))
    };
    if user.is_admin {
        let mut q = r.prepare(sql)?;
        for row in q.query_map([], |x| read(x))? {
            rows.push(row?);
        }
    } else {
        let mut q = r.prepare(sql)?;
        for row in q.query_map([user.id], |x| read(x))? {
            rows.push(row?);
        }
    }
    let mut sources = Vec::new();
    for (source, count, total, score_sum) in rows {
        let source = source
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| "unknown".to_owned());
        let average_score = if count <= 0 {
            Dec4::ZERO
        } else {
            Dec4::from_int(score_sum)?.div_to(Dec4::from_int(count)?, 2)?
        };
        sources.push(LeadSourceRow {
            source,
            count,
            estimated_value_total: total,
            average_score,
        });
    }
    sources.sort_by(|a, b| b.count.cmp(&a.count).then_with(|| a.source.cmp(&b.source)));
    Ok(LeadSourceAnalytics {
        total_leads: sources.iter().map(|s| s.count).sum(),
        sources,
    })
}

// ==================== Deals ====================

#[derive(Debug, Clone, Serialize, TS)]
pub struct Deal {
    pub id: i64,
    pub client_id: Option<i64>,
    pub contact_id: Option<i64>,
    pub lead_id: Option<i64>,
    pub name: String,
    pub description: Option<String>,
    pub stage: String,
    pub value: Option<Dec4>,
    pub currency_code: String,
    pub probability: Option<i64>,
    pub weighted_value: Dec4,
    pub expected_close_date: Option<Date>,
    pub actual_close_date: Option<Date>,
    pub status: String,
    pub loss_reason: Option<String>,
    pub related_quote_id: Option<i64>,
    pub related_project_id: Option<i64>,
    pub notes: Option<String>,
    pub created_by: i64,
    pub owner_id: Option<i64>,
    pub created_at: Instant,
    pub updated_at: Instant,
    pub closed_at: Option<Instant>,
    pub is_open: bool,
    pub is_won: bool,
    pub is_lost: bool,
    pub client_name: Option<String>,
    pub contact_name: Option<String>,
    pub lead_name: Option<String>,
    pub owner_name: Option<String>,
}

const DEAL_COLUMNS: &str = "d.id, d.client_id, d.contact_id, d.lead_id, d.name, d.description, d.stage, d.value,
    d.currency_code, d.probability, d.expected_close_date, d.actual_close_date, d.status, d.loss_reason,
    d.related_quote_id, d.related_project_id, d.notes, d.created_by, d.owner_id, d.created_at, d.updated_at,
    d.closed_at, c.name,
    (CASE WHEN ct.id IS NULL THEN NULL ELSE trim(ct.first_name || ' ' || ct.last_name) END),
    (CASE WHEN ld.id IS NULL THEN NULL ELSE trim(ld.first_name || ' ' || ld.last_name ||
        coalesce(' (' || ld.company_name || ')', '')) END),
    coalesce(nullif(trim(u.full_name), ''), u.username)";

const DEAL_FROM: &str = "deals d LEFT JOIN clients c ON c.id = d.client_id
    LEFT JOIN contacts ct ON ct.id = d.contact_id
    LEFT JOIN leads ld ON ld.id = d.lead_id
    LEFT JOIN users u ON u.id = d.owner_id";

fn deal_from_row(x: &Row) -> twb_core::rusqlite::Result<Deal> {
    let value: Option<Dec4> = x.get(7)?;
    let probability: Option<i64> = x.get(9)?;
    let status: String = x.get(12)?;
    let weighted = rules::weighted_value(value, probability).map_err(sql_error)?;
    Ok(Deal {
        id: x.get(0)?,
        client_id: x.get(1)?,
        contact_id: x.get(2)?,
        lead_id: x.get(3)?,
        name: x.get(4)?,
        description: x.get(5)?,
        stage: x.get(6)?,
        value,
        currency_code: x.get(8)?,
        probability,
        weighted_value: weighted,
        expected_close_date: x.get(10)?,
        actual_close_date: x.get(11)?,
        is_open: rules::is_open(&status),
        is_won: rules::is_won(&status),
        is_lost: rules::is_lost(&status),
        status,
        loss_reason: x.get(13)?,
        related_quote_id: x.get(14)?,
        related_project_id: x.get(15)?,
        notes: x.get(16)?,
        created_by: x.get(17)?,
        owner_id: x.get(18)?,
        created_at: x.get(19)?,
        updated_at: x.get(20)?,
        closed_at: x.get(21)?,
        client_name: x.get(22)?,
        contact_name: x.get(23)?,
        lead_name: x.get(24)?,
        owner_name: x.get(25)?,
    })
}

pub fn find_deal(r: &Reader, id: i64) -> Result<Option<Deal>> {
    Ok(r.query_row(
        &format!("SELECT {DEAL_COLUMNS} FROM {DEAL_FROM} WHERE d.id = ?1"),
        [id],
        deal_from_row,
    )
    .optional()?)
}

/// The deal when this person may see it: an admin, or the owner. Not visible is "not found".
/// Hide the names of a client, contact or lead that the reader may not see.
fn redact_deal_refs(r: &Reader, user: &User, deal: &mut Deal) -> Result<()> {
    if user.is_admin {
        return Ok(());
    }
    let scope = user.scope(r)?;
    if let Some(client_id) = deal.client_id
        && !scope.allows_client(client_id)
    {
        deal.client_name = None;
        deal.contact_name = None;
    } else if let Some(contact_id) = deal.contact_id {
        let contact_client: Option<Option<i64>> = r
            .query_row(
                "SELECT client_id FROM contacts WHERE id = ?1",
                [contact_id],
                |x| x.get(0),
            )
            .optional()?;
        if contact_client
            .flatten()
            .is_some_and(|c| !scope.allows_client(c))
        {
            deal.contact_name = None;
        }
    }
    if let Some(lead_id) = deal.lead_id {
        let owner: Option<Option<i64>> = r
            .query_row("SELECT owner_id FROM leads WHERE id = ?1", [lead_id], |x| {
                x.get(0)
            })
            .optional()?;
        if owner.flatten() != Some(user.id) {
            deal.lead_name = None;
        }
    }
    Ok(())
}

pub fn visible_deal(r: &Reader, user: &User, id: i64) -> Result<Deal> {
    let mut deal = find_deal(r, id)?.ok_or_else(|| Error::not_found("Deal not found"))?;
    if !user.is_admin && deal.owner_id != Some(user.id) {
        return Err(Error::not_found("Deal not found"));
    }
    redact_deal_refs(r, user, &mut deal)?;
    Ok(deal)
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum DealStatusFilter {
    Open,
    Won,
    Lost,
    All,
}

pub struct DealFilter {
    pub status: DealStatusFilter,
    pub stage: Option<String>,
    pub owner: Option<i64>,
}

pub fn deal_page(
    r: &Reader,
    user: &User,
    filter: &DealFilter,
    query: &ListQuery,
) -> Result<Page<Deal>> {
    let spec = ListSpec {
        select: DEAL_COLUMNS,
        from: DEAL_FROM,
        sort: &[
            ("name", "d.name"),
            ("stage", "d.stage"),
            ("status", "d.status"),
            ("expected_close_date", "d.expected_close_date"),
            ("actual_close_date", "d.actual_close_date"),
            ("created_at", "d.created_at"),
            ("updated_at", "d.updated_at"),
            ("value", "d.value"),
        ],
        default_sort: "expected_close_date",
        search: &["d.name", "d.description", "d.notes", "c.name"],
        ..ListSpec::DEFAULT
    };
    let mut clauses = Filter::new();
    if !user.is_admin {
        clauses.bind("d.owner_id = ?", user.id);
    } else if let Some(owner) = filter.owner {
        clauses.bind("d.owner_id = ?", owner);
    }
    match filter.status {
        DealStatusFilter::Open => clauses.and("d.status = 'open'"),
        DealStatusFilter::Won => clauses.and("d.status = 'won'"),
        DealStatusFilter::Lost => clauses.and("d.status = 'lost'"),
        DealStatusFilter::All => clauses.and("1=1"),
    };
    if let Some(stage) = rules::clean(filter.stage.as_deref()) {
        rules::check_stage(&stage)?;
        clauses.bind("d.stage = ?", stage);
    }
    let mut page = list(r, user, &spec, query, clauses, deal_from_row)?;
    for deal in &mut page.items {
        redact_deal_refs(r, user, deal)?;
    }
    Ok(page)
}

/// The old `pipeline_view`: open deals and the ones closed in the last 30 days.
pub fn pipeline_deals(r: &Reader, user: &User, owner: Option<i64>) -> Result<Vec<Deal>> {
    let now = r.now();
    let cutoff = now.add_seconds(-30 * 86_400);
    let cutoff_date = r.today()?.add_days(-30);
    let owner_id = if user.is_admin { owner } else { Some(user.id) };
    let sql = format!(
        "SELECT {DEAL_COLUMNS} FROM {DEAL_FROM}
         WHERE (d.status = 'open'
                OR (d.status IN ('won', 'lost')
                    AND (d.closed_at >= ?1 OR (d.closed_at IS NULL AND d.actual_close_date >= ?2))))
           AND (?3 IS NULL OR d.owner_id = ?3)
         ORDER BY d.id"
    );
    let mut q = r.prepare(&sql)?;
    let rows = q.query_map(params![cutoff, cutoff_date, owner_id], deal_from_row)?;
    let mut deals: Vec<Deal> = rows.collect::<twb_core::rusqlite::Result<_>>()?;
    for deal in &mut deals {
        redact_deal_refs(r, user, deal)?;
    }
    Ok(deals)
}

pub struct NewDeal {
    pub name: String,
    pub client_id: Option<i64>,
    pub contact_id: Option<i64>,
    pub lead_id: Option<i64>,
    pub description: Option<String>,
    pub stage: Option<String>,
    pub value: Option<Dec4>,
    pub currency_code: Option<String>,
    pub probability: Option<i64>,
    pub expected_close_date: Option<Date>,
    pub status: Option<String>,
    pub loss_reason: Option<String>,
    pub related_quote_id: Option<i64>,
    pub related_project_id: Option<i64>,
    pub notes: Option<String>,
    pub owner_id: Option<i64>,
}

fn audience_of_deal(deal: &Deal) -> Audience {
    Audience::new()
        .user(deal.owner_id.unwrap_or(deal.created_by))
        .or_can("manage_settings")
}

fn check_deal_refs(
    r: &Reader,
    user: &User,
    client_id: Option<i64>,
    contact_id: Option<i64>,
    lead_id: Option<i64>,
    quote_id: Option<i64>,
    project_id: Option<i64>,
) -> Result<()> {
    let scope = user.scope(r)?;
    if let Some(id) = client_id {
        let found: Option<i64> = r
            .query_row("SELECT id FROM clients WHERE id = ?1", [id], |x| x.get(0))
            .optional()?;
        if found.is_none() || !scope.allows_client(id) {
            return Err(Error::field("client_id", "This client does not exist."));
        }
    }
    if let Some(id) = contact_id {
        let found: Option<Option<i64>> = r
            .query_row("SELECT client_id FROM contacts WHERE id = ?1", [id], |x| {
                x.get(0)
            })
            .optional()?;
        let visible = match found {
            Some(Some(client)) => scope.allows_client(client),
            Some(None) => true,
            None => false,
        };
        if !visible {
            return Err(Error::field("contact_id", "This contact does not exist."));
        }
    }
    if let Some(id) = lead_id {
        let found: Option<Option<i64>> = r
            .query_row("SELECT owner_id FROM leads WHERE id = ?1", [id], |x| {
                x.get(0)
            })
            .optional()?;
        let visible = match found {
            Some(owner) => user.is_admin || owner == Some(user.id),
            None => false,
        };
        if !visible {
            return Err(Error::field("lead_id", "This lead does not exist."));
        }
    }
    if let Some(id) = quote_id {
        // The quotes visibility rule: admin or edit_quotes, else own quote.
        let found: Option<i64> = r
            .query_row("SELECT created_by FROM quotes WHERE id = ?1", [id], |x| {
                x.get(0)
            })
            .optional()?;
        let visible = match found {
            Some(created_by) => user.is_admin || user.can("edit_quotes") || created_by == user.id,
            None => false,
        };
        if !visible {
            return Err(Error::field(
                "related_quote_id",
                "This quote does not exist.",
            ));
        }
    }
    if let Some(id) = project_id {
        let found: Option<i64> = r
            .query_row("SELECT id FROM projects WHERE id = ?1", [id], |x| x.get(0))
            .optional()?;
        if found.is_none() || !scope.allows_project(id) {
            return Err(Error::field(
                "related_project_id",
                "This project does not exist.",
            ));
        }
    }
    Ok(())
}

pub fn create_deal(tx: &Tx, user: &User, new: NewDeal) -> Result<Deal> {
    let name = rules::required("name", "Deal name", Some(&new.name))?;
    let stage = match new
        .stage
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        Some(s) => rules::check_stage(s)?,
        None => "prospecting".to_owned(),
    };
    let status = match new
        .status
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        Some(s) => rules::check_deal_status(s)?,
        None => "open".to_owned(),
    };
    let currency = match new
        .currency_code
        .as_deref()
        .map(str::trim)
        .filter(|c| !c.is_empty())
    {
        Some(code) => rules::check_currency(code)?,
        None => office_currency(tx)?,
    };
    let probability = match new.probability {
        Some(p) => Some(rules::check_probability(p)?),
        None => Some(50),
    };
    let owner = rules::resolve_owner(user.is_admin, user.id, new.owner_id);
    check_user(tx, owner)?;
    check_deal_refs(
        tx,
        user,
        new.client_id,
        new.contact_id,
        new.lead_id,
        new.related_quote_id,
        new.related_project_id,
    )?;
    let now = tx.now();
    tx.execute(
        "INSERT INTO deals (client_id, contact_id, lead_id, name, description, stage, value, currency_code,
             probability, expected_close_date, status, loss_reason, related_quote_id, related_project_id,
             notes, created_by, owner_id, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?18)",
        params![
            new.client_id,
            new.contact_id,
            new.lead_id,
            name,
            rules::clean(new.description.as_deref()),
            stage,
            new.value,
            currency,
            probability,
            new.expected_close_date,
            status,
            rules::clean(new.loss_reason.as_deref()),
            new.related_quote_id,
            new.related_project_id,
            rules::clean(new.notes.as_deref()),
            user.id,
            owner,
            now,
        ],
    )?;
    let deal = find_deal(tx, tx.last_insert_rowid())?
        .ok_or_else(|| Error::internal("the deal vanished"))?;
    tx.log(Change::created("deal", deal.id, &deal.name).after(&deal))?;
    tx.event_for(
        "deal.created",
        json!({"id": deal.id, "owner_id": deal.owner_id, "user_id": user.id}),
        &audience_of_deal(&deal),
    )?;
    Ok(deal)
}

#[derive(Default)]
pub struct DealEdit {
    pub name: Option<String>,
    pub description: Option<Option<String>>,
    pub loss_reason: Option<Option<String>>,
    pub notes: Option<Option<String>>,
    pub currency_code: Option<String>,
    pub status: Option<String>,
    pub stage: Option<String>,
    pub client_id: Option<Option<i64>>,
    pub contact_id: Option<Option<i64>>,
    pub lead_id: Option<Option<i64>>,
    pub related_quote_id: Option<Option<i64>>,
    pub related_project_id: Option<Option<i64>>,
    pub owner_id: Option<Option<i64>>,
    pub probability: Option<Option<i64>>,
    pub value: Option<Option<Dec4>>,
    pub expected_close_date: Option<Option<Date>>,
    pub actual_close_date: Option<Option<Date>>,
}

fn insert_stage_activity(
    tx: &Tx,
    user: &User,
    deal_id: i64,
    old_stage: &str,
    new_stage: &str,
) -> Result<i64> {
    let subject = format!("Stage changed from {old_stage} to {new_stage}");
    let description = format!("{old_stage} → {new_stage}");
    let now = tx.now();
    tx.execute(
        "INSERT INTO deal_activities (deal_id, type, subject, description, activity_date, due_date, status, created_by, created_at)
         VALUES (?1, 'stage_change', ?2, ?3, ?4, NULL, 'completed', ?5, ?4)",
        params![deal_id, subject, description, now, user.id],
    )?;
    Ok(tx.last_insert_rowid())
}

/// The stage change shared by the update and the stage door: closes or reopens a deal and
/// writes the `stage_change` activity.
#[allow(clippy::too_many_arguments)]
fn apply_stage(
    old: &Deal,
    new_stage: &str,
    loss_reason: Option<&str>,
    old_stage: &str,
    today: Date,
    now: Instant,
    status: &mut String,
    closed_at: &mut Option<Instant>,
    actual_close_date: &mut Option<Date>,
    saved_loss_reason: &mut Option<String>,
) {
    if new_stage == old_stage {
        return;
    }
    if new_stage == "closed_won" {
        *status = "won".to_owned();
        *closed_at = Some(now);
        *actual_close_date = Some(today);
    } else if new_stage == "closed_lost" {
        *status = "lost".to_owned();
        *closed_at = Some(now);
        *actual_close_date = Some(today);
        if let Some(reason) = rules::clean(loss_reason) {
            *saved_loss_reason = Some(reason);
        }
    } else if old.status == "won" || old.status == "lost" {
        *status = "open".to_owned();
        *closed_at = None;
        *actual_close_date = None;
    }
}

pub fn update_deal(tx: &Tx, user: &User, id: i64, edit: DealEdit) -> Result<Deal> {
    let old = visible_deal(tx, user, id)?;
    let name = match edit.name.as_deref() {
        Some(v) => rules::required("name", "Deal name", Some(v))?,
        None => old.name.clone(),
    };
    let description = match edit.description {
        Some(v) => rules::clean(v.as_deref()),
        None => old.description.clone(),
    };
    let notes = match edit.notes {
        Some(v) => rules::clean(v.as_deref()),
        None => old.notes.clone(),
    };
    let currency = match edit.currency_code.as_deref() {
        Some(code) => rules::check_currency(code)?,
        None => old.currency_code.clone(),
    };
    let stage_changing = edit.stage.is_some();
    let new_stage = match edit.stage.as_deref() {
        Some(s) => Some(rules::check_stage(s)?),
        None => None,
    };
    let mut loss_reason = match edit.loss_reason {
        Some(v) => rules::clean(v.as_deref()),
        None => old.loss_reason.clone(),
    };
    let mut status = match edit.status.as_deref() {
        Some(s) if !stage_changing => rules::check_deal_status(s)?,
        _ => old.status.clone(),
    };
    let client_id = match edit.client_id {
        Some(v) => v,
        None => old.client_id,
    };
    let contact_id = match edit.contact_id {
        Some(v) => v,
        None => old.contact_id,
    };
    let lead_id = match edit.lead_id {
        Some(v) => v,
        None => old.lead_id,
    };
    let related_quote_id = match edit.related_quote_id {
        Some(v) => v,
        None => old.related_quote_id,
    };
    let related_project_id = match edit.related_project_id {
        Some(v) => v,
        None => old.related_project_id,
    };
    let owner_id = match edit.owner_id {
        Some(Some(requested)) => {
            let chosen = rules::resolve_owner(user.is_admin, user.id, Some(requested));
            check_user(tx, chosen)?;
            Some(chosen)
        }
        Some(None) => None,
        None => old.owner_id,
    };
    let probability = match edit.probability {
        Some(v) => match v {
            Some(p) => Some(rules::check_probability(p)?),
            None => None,
        },
        None => old.probability,
    };
    let value = match edit.value {
        Some(v) => v,
        None => old.value,
    };
    let expected_close_date = match edit.expected_close_date {
        Some(v) => v,
        None => old.expected_close_date,
    };
    let mut actual_close_date = match edit.actual_close_date {
        Some(v) if !stage_changing => v,
        _ => old.actual_close_date,
    };
    check_deal_refs(
        tx,
        user,
        client_id,
        contact_id,
        lead_id,
        related_quote_id,
        related_project_id,
    )?;
    let now = tx.now();
    let today = tx.today()?;
    let mut closed_at = old.closed_at;
    let mut stage = old.stage.clone();
    let stage_reason = loss_reason.clone();
    if let Some(next_stage) = new_stage.as_deref()
        && next_stage != old.stage
    {
        apply_stage(
            &old,
            next_stage,
            stage_reason.as_deref(),
            &old.stage,
            today,
            now,
            &mut status,
            &mut closed_at,
            &mut actual_close_date,
            &mut loss_reason,
        );
        stage = next_stage.to_owned();
    }
    tx.execute(
        "UPDATE deals SET client_id = ?1, contact_id = ?2, lead_id = ?3, name = ?4, description = ?5,
             stage = ?6, value = ?7, currency_code = ?8, probability = ?9, expected_close_date = ?10,
             actual_close_date = ?11, status = ?12, loss_reason = ?13, related_quote_id = ?14,
             related_project_id = ?15, notes = ?16, owner_id = ?17, closed_at = ?18, updated_at = ?19
         WHERE id = ?20",
        params![
            client_id,
            contact_id,
            lead_id,
            name,
            description,
            stage,
            value,
            currency,
            probability,
            expected_close_date,
            actual_close_date,
            status,
            loss_reason,
            related_quote_id,
            related_project_id,
            notes,
            owner_id,
            closed_at,
            now,
            id,
        ],
    )?;
    if let Some(next_stage) = new_stage.as_deref()
        && next_stage != old.stage
    {
        let activity_id = insert_stage_activity(tx, user, id, &old.stage, next_stage)?;
        tx.log(Change::created(
            "deal_activity",
            activity_id,
            format!("Stage changed from {} to {next_stage}", old.stage),
        ))?;
    }
    let deal = find_deal(tx, id)?.ok_or_else(|| Error::internal("the deal vanished"))?;
    tx.log(
        Change::updated("deal", id, &deal.name)
            .before(&old)
            .after(&deal),
    )?;
    if deal.stage != old.stage {
        tx.event_for(
            "deal.stage_changed",
            json!({"id": id, "stage": deal.stage, "owner_id": deal.owner_id, "user_id": user.id}),
            &audience_of_deal(&deal),
        )?;
    }
    tx.event_for(
        "deal.updated",
        json!({"id": id, "owner_id": deal.owner_id, "user_id": user.id}),
        &audience_of_deal(&deal),
    )?;
    Ok(deal)
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct StageInput {
    pub stage: Option<String>,
    pub loss_reason: Option<String>,
}

pub fn change_stage(tx: &Tx, user: &User, id: i64, input: StageInput) -> Result<Deal> {
    let old = visible_deal(tx, user, id)?;
    let requested = input
        .stage
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let Some(requested) = requested else {
        return Err(Error::field(
            "stage",
            format!(
                "stage must be one of: {}",
                rules::PIPELINE_STAGES.join(", ")
            ),
        ));
    };
    let new_stage = rules::check_stage(requested)?;
    if new_stage == old.stage {
        return Ok(old);
    }
    let now = tx.now();
    let today = tx.today()?;
    let mut status = old.status.clone();
    let mut closed_at = old.closed_at;
    let mut actual_close_date = old.actual_close_date;
    let mut loss_reason = old.loss_reason.clone();
    apply_stage(
        &old,
        &new_stage,
        input.loss_reason.as_deref(),
        &old.stage,
        today,
        now,
        &mut status,
        &mut closed_at,
        &mut actual_close_date,
        &mut loss_reason,
    );
    tx.execute(
        "UPDATE deals SET stage = ?1, status = ?2, closed_at = ?3, actual_close_date = ?4, loss_reason = ?5,
             updated_at = ?6 WHERE id = ?7",
        params![new_stage, status, closed_at, actual_close_date, loss_reason, now, id],
    )?;
    let activity_id = insert_stage_activity(tx, user, id, &old.stage, &new_stage)?;
    tx.log(Change::created(
        "deal_activity",
        activity_id,
        format!("Stage changed from {} to {new_stage}", old.stage),
    ))?;
    let deal = find_deal(tx, id)?.ok_or_else(|| Error::internal("the deal vanished"))?;
    tx.log(
        Change::updated("deal", id, &deal.name)
            .before(&old)
            .after(&deal),
    )?;
    tx.event_for(
        "deal.stage_changed",
        json!({"id": id, "stage": deal.stage, "owner_id": deal.owner_id, "user_id": user.id}),
        &audience_of_deal(&deal),
    )?;
    Ok(deal)
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct CloseWonInput {
    pub close_date: Option<Date>,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct CloseLostInput {
    pub loss_reason: Option<String>,
    pub close_date: Option<Date>,
}

/// The old `Deal.close_won`.
pub fn close_won(tx: &Tx, user: &User, id: i64, input: CloseWonInput) -> Result<Deal> {
    let old = visible_deal(tx, user, id)?;
    let now = tx.now();
    let close_date = input.close_date.unwrap_or(tx.today()?);
    tx.execute(
        "UPDATE deals SET status = 'won', stage = 'closed_won', actual_close_date = ?1, closed_at = ?2,
             updated_at = ?2 WHERE id = ?3",
        params![close_date, now, id],
    )?;
    let deal = find_deal(tx, id)?.ok_or_else(|| Error::internal("the deal vanished"))?;
    tx.log(
        Change::updated("deal", id, &deal.name)
            .before(&old)
            .after(&deal),
    )?;
    tx.event_for(
        "deal.stage_changed",
        json!({"id": id, "stage": deal.stage, "owner_id": deal.owner_id, "user_id": user.id}),
        &audience_of_deal(&deal),
    )?;
    tx.event_for(
        "deal.updated",
        json!({"id": id, "owner_id": deal.owner_id, "user_id": user.id}),
        &audience_of_deal(&deal),
    )?;
    Ok(deal)
}

/// The old `Deal.close_lost`.
pub fn close_lost(tx: &Tx, user: &User, id: i64, input: CloseLostInput) -> Result<Deal> {
    let old = visible_deal(tx, user, id)?;
    let now = tx.now();
    let close_date = input.close_date.unwrap_or(tx.today()?);
    let reason = rules::clean(input.loss_reason.as_deref()).or_else(|| old.loss_reason.clone());
    tx.execute(
        "UPDATE deals SET status = 'lost', stage = 'closed_lost', actual_close_date = ?1, closed_at = ?2,
             loss_reason = ?3, updated_at = ?2 WHERE id = ?4",
        params![close_date, now, reason, id],
    )?;
    let deal = find_deal(tx, id)?.ok_or_else(|| Error::internal("the deal vanished"))?;
    tx.log(
        Change::updated("deal", id, &deal.name)
            .before(&old)
            .after(&deal),
    )?;
    tx.event_for(
        "deal.stage_changed",
        json!({"id": id, "stage": deal.stage, "owner_id": deal.owner_id, "user_id": user.id}),
        &audience_of_deal(&deal),
    )?;
    tx.event_for(
        "deal.updated",
        json!({"id": id, "owner_id": deal.owner_id, "user_id": user.id}),
        &audience_of_deal(&deal),
    )?;
    Ok(deal)
}

pub fn delete_deal(tx: &Tx, user: &User, id: i64) -> Result<()> {
    let old = visible_deal(tx, user, id)?;
    tx.execute("DELETE FROM deal_activities WHERE deal_id = ?1", [id])?;
    tx.execute(
        "UPDATE leads SET converted_to_deal_id = NULL WHERE converted_to_deal_id = ?1",
        [id],
    )?;
    tx.execute("DELETE FROM deals WHERE id = ?1", [id])?;
    tx.log(Change::deleted("deal", id, &old.name).before(&old))?;
    tx.event_for(
        "deal.deleted",
        json!({"id": id, "owner_id": old.owner_id, "user_id": user.id}),
        &audience_of_deal(&old),
    )
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct StageForecast {
    pub count: i64,
    pub value: Dec4,
    pub weighted_value: Dec4,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct DealForecast {
    pub by_stage: std::collections::BTreeMap<String, StageForecast>,
    pub total_open_value: Dec4,
    pub total_weighted_value: Dec4,
    pub open_deal_count: i64,
}

/// The old `deals_forecast`: totals of the open deals of each open stage.
pub fn deal_forecast(r: &Reader, user: &User) -> Result<DealForecast> {
    let mut by_stage: std::collections::BTreeMap<String, StageForecast> = rules::PIPELINE_STAGES
        .iter()
        .filter(|s| !s.starts_with("closed_"))
        .map(|s| {
            (
                (*s).to_owned(),
                StageForecast {
                    count: 0,
                    value: Dec4::ZERO,
                    weighted_value: Dec4::ZERO,
                },
            )
        })
        .collect();
    let mut total_value = Dec4::ZERO;
    let mut total_weighted = Dec4::ZERO;
    let mut open_deal_count = 0i64;
    let owner = if user.is_admin { None } else { Some(user.id) };
    let mut q = r.prepare(&format!(
        "SELECT {DEAL_COLUMNS} FROM {DEAL_FROM} WHERE d.status = 'open' AND (?1 IS NULL OR d.owner_id = ?1) ORDER BY d.id"
    ))?;
    let deals: Vec<Deal> = q
        .query_map([owner], deal_from_row)?
        .collect::<twb_core::rusqlite::Result<_>>()?;
    for deal in deals {
        // Only the open stages count, so the totals are the sum of the stage rows.
        let Some(stage) = by_stage.get_mut(&deal.stage) else {
            continue;
        };
        open_deal_count += 1;
        let value = deal.value.unwrap_or(Dec4::ZERO);
        total_value = total_value.add(value)?;
        total_weighted = total_weighted.add(deal.weighted_value)?;
        stage.count += 1;
        stage.value = stage.value.add(value)?;
        stage.weighted_value = stage.weighted_value.add(deal.weighted_value)?;
    }
    Ok(DealForecast {
        by_stage,
        total_open_value: total_value,
        total_weighted_value: total_weighted,
        open_deal_count,
    })
}

/// The old `/api/deals/<id>/contacts`: the active contacts of the client of the deal.
pub fn deal_contacts(
    r: &Reader,
    user: &User,
    deal_id: i64,
) -> Result<Vec<twb_clients::store::Contact>> {
    let deal = visible_deal(r, user, deal_id)?;
    let scope = user.scope(r)?;
    match deal.client_id {
        Some(client_id) if scope.allows_client(client_id) => {
            twb_clients::store::active_contacts(r, Some(client_id))
        }
        _ => Ok(Vec::new()),
    }
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct QuoteChoice {
    pub id: i64,
    pub quote_number: String,
    pub title: String,
}

/// The sent quotes of the deal form that this person may see (the quotes visibility rule).
pub fn quote_choices(r: &Reader, user: &User) -> Result<Vec<QuoteChoice>> {
    let sql = if user.is_admin || user.can("edit_quotes") {
        "SELECT id, quote_number, title FROM quotes WHERE status = 'sent' ORDER BY created_at DESC, id DESC".to_owned()
    } else {
        "SELECT id, quote_number, title FROM quotes WHERE status = 'sent' AND created_by = ?1 ORDER BY created_at DESC, id DESC".to_owned()
    };
    let mut q = r.prepare(&sql)?;
    let read = |x: &Row| -> twb_core::rusqlite::Result<QuoteChoice> {
        Ok(QuoteChoice {
            id: x.get(0)?,
            quote_number: x.get(1)?,
            title: x.get(2)?,
        })
    };
    let rows = if user.is_admin || user.can("edit_quotes") {
        q.query_map([], read)?
            .collect::<twb_core::rusqlite::Result<Vec<_>>>()?
    } else {
        q.query_map([user.id], read)?
            .collect::<twb_core::rusqlite::Result<Vec<_>>>()?
    };
    Ok(rows)
}

// ==================== Activities ====================

#[derive(Debug, Clone, Serialize, TS)]
pub struct LeadActivity {
    pub id: i64,
    pub lead_id: i64,
    #[serde(rename = "type")]
    pub kind: String,
    pub subject: Option<String>,
    pub description: Option<String>,
    pub activity_date: Instant,
    pub due_date: Option<Instant>,
    pub status: Option<String>,
    pub created_by: i64,
    pub created_by_name: Option<String>,
    pub created_at: Instant,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct DealActivity {
    pub id: i64,
    pub deal_id: i64,
    #[serde(rename = "type")]
    pub kind: String,
    pub subject: Option<String>,
    pub description: Option<String>,
    pub activity_date: Instant,
    pub due_date: Option<Instant>,
    pub status: Option<String>,
    pub created_by: i64,
    pub created_by_name: Option<String>,
    pub created_at: Instant,
}

const ACTIVITY_COLUMNS: &str =
    "a.id, a.{parent}_id, a.type, a.subject, a.description, a.activity_date, a.due_date,
    a.status, a.created_by, a.created_at, coalesce(nullif(trim(u.full_name), ''), u.username)";

pub fn lead_activities(r: &Reader, lead_id: i64, limit: i64) -> Result<Vec<LeadActivity>> {
    let sql = format!(
        "SELECT {} FROM lead_activities a LEFT JOIN users u ON u.id = a.created_by
         WHERE a.lead_id = ?1 ORDER BY a.activity_date DESC, a.id DESC LIMIT ?2",
        ACTIVITY_COLUMNS.replace("{parent}", "lead")
    );
    let mut q = r.prepare(&sql)?;
    let rows = q.query_map(params![lead_id, limit], |x| {
        Ok(LeadActivity {
            id: x.get(0)?,
            lead_id: x.get(1)?,
            kind: x.get(2)?,
            subject: x.get(3)?,
            description: x.get(4)?,
            activity_date: x.get(5)?,
            due_date: x.get(6)?,
            status: x.get(7)?,
            created_by: x.get(8)?,
            created_at: x.get(9)?,
            created_by_name: x.get(10)?,
        })
    })?;
    Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
}

pub fn deal_activities(r: &Reader, deal_id: i64, limit: i64) -> Result<Vec<DealActivity>> {
    let sql = format!(
        "SELECT {} FROM deal_activities a LEFT JOIN users u ON u.id = a.created_by
         WHERE a.deal_id = ?1 ORDER BY a.activity_date DESC, a.id DESC LIMIT ?2",
        ACTIVITY_COLUMNS.replace("{parent}", "deal")
    );
    let mut q = r.prepare(&sql)?;
    let rows = q.query_map(params![deal_id, limit], |x| {
        Ok(DealActivity {
            id: x.get(0)?,
            deal_id: x.get(1)?,
            kind: x.get(2)?,
            subject: x.get(3)?,
            description: x.get(4)?,
            activity_date: x.get(5)?,
            due_date: x.get(6)?,
            status: x.get(7)?,
            created_by: x.get(8)?,
            created_at: x.get(9)?,
            created_by_name: x.get(10)?,
        })
    })?;
    Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct ActivityInput {
    #[serde(rename = "type")]
    pub kind: Option<String>,
    pub subject: Option<String>,
    pub description: Option<String>,
    pub activity_date: Option<String>,
    pub due_date: Option<String>,
    pub status: Option<String>,
}

fn parse_optional_instant(
    raw: Option<&str>,
    field: &'static str,
    tz: twb_core::Tz,
) -> Result<Option<Instant>> {
    match raw.map(str::trim).filter(|r| !r.is_empty()) {
        None => Ok(None),
        Some(text) => match twb_time::store::parse_instant(text, tz) {
            Ok(instant) => Ok(Some(instant)),
            Err(_) => Err(Error::field(
                field,
                "Enter a date and time, like 2026-03-04T14:30.",
            )),
        },
    }
}

fn trimmed_title(subject: Option<String>) -> Option<String> {
    subject
        .map(|s| s.trim().chars().take(200).collect::<String>())
        .filter(|s| !s.is_empty())
}

/// Writes the calendar reminder of a CRM activity with a due date (old `crm_calendar.py`).
fn sync_to_calendar(
    tx: &Tx,
    user_id: i64,
    title: String,
    due_date: Instant,
    description: Option<String>,
    client_id: Option<i64>,
) -> Result<()> {
    twb_calendar::store::create(
        tx,
        user_id,
        twb_calendar::store::NewEvent {
            title,
            description,
            start_time: due_date,
            end_time: due_date.add_seconds(30 * 60),
            all_day: false,
            location: None,
            event_type: "reminder".to_owned(),
            project_id: None,
            task_id: None,
            client_id,
            is_recurring: false,
            recurrence_rule: None,
            recurrence_end_date: None,
            reminder_minutes: None,
            color: Some("#2563EB".to_owned()),
            is_private: false,
        },
    )?;
    Ok(())
}

pub fn create_lead_activity(
    tx: &Tx,
    user: &User,
    lead_id: i64,
    input: ActivityInput,
) -> Result<LeadActivity> {
    let lead = visible_lead(tx, user, lead_id)?;
    let kind = match input
        .kind
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        Some(k) => rules::check_activity_type(k)?,
        None => "note".to_owned(),
    };
    let status = match input
        .status
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        Some(s) => rules::check_activity_status(s)?,
        None => "completed".to_owned(),
    };
    let tz = tx.zone_of(user)?;
    let now = tx.now();
    let activity_date =
        parse_optional_instant(input.activity_date.as_deref(), "activity_date", tz)?.unwrap_or(now);
    let due_date = parse_optional_instant(input.due_date.as_deref(), "due_date", tz)?;
    let subject = rules::clean(input.subject.as_deref());
    let description = rules::clean(input.description.as_deref());
    tx.execute(
        "INSERT INTO lead_activities (lead_id, type, subject, description, activity_date, due_date, status, created_by, created_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
        params![lead_id, kind, subject, description, activity_date, due_date, status, user.id, now],
    )?;
    let id = tx.last_insert_rowid();
    if let Some(due) = due_date {
        let title = trimmed_title(subject.clone())
            .unwrap_or_else(|| format!("Lead activity: {}", lead.display_name));
        sync_to_calendar(
            tx,
            user.id,
            title,
            due,
            description.clone(),
            lead.converted_to_client_id,
        )?;
    }
    let activity = lead_activity_by_id(tx, id)?;
    tx.log(
        Change::created(
            "lead_activity",
            id,
            activity.subject.clone().unwrap_or_else(|| kind.clone()),
        )
        .after(&activity),
    )?;
    tx.event_for(
        "lead_activity.created",
        json!({"id": id, "lead_id": lead_id, "user_id": user.id}),
        &audience_of_lead(&lead),
    )?;
    Ok(activity)
}

fn lead_activity_by_id(r: &Reader, id: i64) -> Result<LeadActivity> {
    let sql = format!(
        "SELECT {} FROM lead_activities a LEFT JOIN users u ON u.id = a.created_by WHERE a.id = ?1",
        ACTIVITY_COLUMNS.replace("{parent}", "lead")
    );
    Ok(r.query_row(&sql, [id], |x| {
        Ok(LeadActivity {
            id: x.get(0)?,
            lead_id: x.get(1)?,
            kind: x.get(2)?,
            subject: x.get(3)?,
            description: x.get(4)?,
            activity_date: x.get(5)?,
            due_date: x.get(6)?,
            status: x.get(7)?,
            created_by: x.get(8)?,
            created_at: x.get(9)?,
            created_by_name: x.get(10)?,
        })
    })?)
}

fn deal_activity_by_id(r: &Reader, id: i64) -> Result<DealActivity> {
    let sql = format!(
        "SELECT {} FROM deal_activities a LEFT JOIN users u ON u.id = a.created_by WHERE a.id = ?1",
        ACTIVITY_COLUMNS.replace("{parent}", "deal")
    );
    Ok(r.query_row(&sql, [id], |x| {
        Ok(DealActivity {
            id: x.get(0)?,
            deal_id: x.get(1)?,
            kind: x.get(2)?,
            subject: x.get(3)?,
            description: x.get(4)?,
            activity_date: x.get(5)?,
            due_date: x.get(6)?,
            status: x.get(7)?,
            created_by: x.get(8)?,
            created_at: x.get(9)?,
            created_by_name: x.get(10)?,
        })
    })?)
}

pub fn create_deal_activity(
    tx: &Tx,
    user: &User,
    deal_id: i64,
    input: ActivityInput,
) -> Result<DealActivity> {
    let deal = visible_deal(tx, user, deal_id)?;
    let kind = match input
        .kind
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        Some(k) => rules::check_activity_type(k)?,
        None => "note".to_owned(),
    };
    let status = match input
        .status
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        Some(s) => rules::check_activity_status(s)?,
        None => "completed".to_owned(),
    };
    let tz = tx.zone_of(user)?;
    let now = tx.now();
    let activity_date =
        parse_optional_instant(input.activity_date.as_deref(), "activity_date", tz)?.unwrap_or(now);
    let due_date = parse_optional_instant(input.due_date.as_deref(), "due_date", tz)?;
    let subject = rules::clean(input.subject.as_deref());
    let description = rules::clean(input.description.as_deref());
    tx.execute(
        "INSERT INTO deal_activities (deal_id, type, subject, description, activity_date, due_date, status, created_by, created_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
        params![deal_id, kind, subject, description, activity_date, due_date, status, user.id, now],
    )?;
    let id = tx.last_insert_rowid();
    if let Some(due) = due_date {
        let title = trimmed_title(subject.clone())
            .unwrap_or_else(|| format!("Deal activity: {}", deal.name));
        sync_to_calendar(tx, user.id, title, due, description.clone(), deal.client_id)?;
    }
    let activity = deal_activity_by_id(tx, id)?;
    tx.log(
        Change::created(
            "deal_activity",
            id,
            activity.subject.clone().unwrap_or_else(|| kind.clone()),
        )
        .after(&activity),
    )?;
    tx.event_for(
        "deal_activity.created",
        json!({"id": id, "deal_id": deal_id, "user_id": user.id}),
        &audience_of_deal(&deal),
    )?;
    Ok(activity)
}

// ==================== Email threads ====================

#[derive(Debug, Clone, Serialize, TS)]
pub struct EmailThread {
    pub id: i64,
    pub provider: String,
    pub external_thread_id: String,
    pub subject: Option<String>,
    pub snippet: Option<String>,
    pub participants: Vec<String>,
    pub client_id: Option<i64>,
    pub lead_id: Option<i64>,
    pub deal_id: Option<i64>,
    pub last_message_at: Option<Instant>,
    pub message_count: i64,
}

/// The synced threads of a lead or a deal, newest message first (old `threads_for_lead` and
/// `threads_for_deal`, limit 20).
pub fn threads_for(
    r: &Reader,
    column: &'static str,
    id: i64,
    limit: i64,
) -> Result<Vec<EmailThread>> {
    let sql = format!(
        "SELECT t.id, t.provider, t.external_thread_id, t.subject, t.snippet, t.participants, t.client_id,
                t.lead_id, t.deal_id, t.last_message_at,
                (SELECT count(*) FROM email_messages m WHERE m.thread_id = t.id)
         FROM email_threads t WHERE t.{column} = ?1
         ORDER BY t.last_message_at DESC LIMIT ?2"
    );
    let mut q = r.prepare(&sql)?;
    let rows = q.query_map(params![id, limit], |x| {
        let participants: Option<String> = x.get(5)?;
        let participants: Vec<String> = participants
            .as_deref()
            .and_then(|text| serde_json::from_str(text).ok())
            .unwrap_or_default();
        Ok(EmailThread {
            id: x.get(0)?,
            provider: x.get(1)?,
            external_thread_id: x.get(2)?,
            subject: x.get(3)?,
            snippet: x.get(4)?,
            participants,
            client_id: x.get(6)?,
            lead_id: x.get(7)?,
            deal_id: x.get(8)?,
            last_message_at: x.get(9)?,
            message_count: x.get(10)?,
        })
    })?;
    Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
}
