//! CRM e-mail sync: Gmail and Outlook threads are matched to clients, leads and deals and stored in
//! `email_threads` / `email_messages`.
//! Old code: `app/services/email_sync_service.py`, `app/integrations/gmail.py`,
//! `app/integrations/outlook_email.py` and the job `sync_email_threads`.

use std::collections::BTreeSet;

use regex::Regex;
use serde_json::{Value, json};
use twb_core::http;
use twb_core::rusqlite::{OptionalExtension, params};
use twb_core::{App, Dec4, Instant, Reader, Result, Tx};

use crate::providers;
use crate::providers::SyncResult;
use crate::store::{self, Credentials, Integration};

fn email_re() -> Regex {
    Regex::new(r"[A-Za-z0-9._%+\-]+@[A-Za-z0-9.\-]+\.[A-Za-z]{2,}").expect("static pattern")
}

/// The e-mail addresses inside a text, in small letters.
pub fn extract_emails(text: &str) -> Vec<String> {
    if text.is_empty() {
        return Vec::new();
    }
    email_re()
        .find_iter(text)
        .map(|m| m.as_str().to_ascii_lowercase())
        .collect()
}

fn address_of(raw: &str) -> String {
    let lower = raw.trim();
    if let Some(found) = extract_emails(lower).into_iter().next() {
        return found;
    }
    lower
        .trim_matches(['<', '>', ' ', '"'])
        .to_ascii_lowercase()
}

/// Returns `(client_id, lead_id, deal_id)` for the first matching address (old `match_crm`).
pub fn match_crm(
    r: &Reader,
    addresses: &[String],
) -> Result<(Option<i64>, Option<i64>, Option<i64>)> {
    let wanted: BTreeSet<String> = addresses
        .iter()
        .map(|a| a.trim().to_ascii_lowercase())
        .filter(|a| !a.is_empty())
        .collect();
    if wanted.is_empty() {
        return Ok((None, None, None));
    }
    // Open deals linked to a matching contact (most specific).
    {
        let mut q = r.prepare(
            "SELECT d.id, d.client_id, c.email FROM deals d JOIN contacts c ON c.id = d.contact_id
             WHERE d.status = 'open' AND c.email IS NOT NULL AND c.email <> '' ORDER BY d.id",
        )?;
        let rows = q.query_map([], |x| {
            Ok((
                x.get::<_, i64>(0)?,
                x.get::<_, i64>(1)?,
                x.get::<_, String>(2)?,
            ))
        })?;
        for row in rows {
            let (deal_id, client_id, email) = row?;
            if wanted.contains(&email.to_ascii_lowercase()) {
                return Ok((Some(client_id), None, Some(deal_id)));
            }
        }
    }
    // Contacts → client (and the single open deal of that client).
    {
        let mut q = r.prepare(
            "SELECT client_id, email FROM contacts WHERE email IS NOT NULL AND email <> '' ORDER BY id",
        )?;
        let rows = q.query_map([], |x| Ok((x.get::<_, i64>(0)?, x.get::<_, String>(1)?)))?;
        for row in rows {
            let (client_id, email) = row?;
            if wanted.contains(&email.to_ascii_lowercase()) {
                let deal_id = single_open_deal(r, client_id)?;
                return Ok((Some(client_id), None, deal_id));
            }
        }
    }
    // Clients.
    {
        let mut q = r.prepare(
            "SELECT id, email FROM clients WHERE email IS NOT NULL AND email <> '' ORDER BY id",
        )?;
        let rows = q.query_map([], |x| Ok((x.get::<_, i64>(0)?, x.get::<_, String>(1)?)))?;
        for row in rows {
            let (client_id, email) = row?;
            if wanted.contains(&email.to_ascii_lowercase()) {
                let deal_id = single_open_deal(r, client_id)?;
                return Ok((Some(client_id), None, deal_id));
            }
        }
    }
    // Leads.
    {
        let mut q = r.prepare(
            "SELECT id, converted_to_client_id, email FROM leads WHERE email IS NOT NULL AND email <> '' ORDER BY id",
        )?;
        let rows = q.query_map([], |x| {
            Ok((
                x.get::<_, i64>(0)?,
                x.get::<_, Option<i64>>(1)?,
                x.get::<_, String>(2)?,
            ))
        })?;
        for row in rows {
            let (lead_id, client_id, email) = row?;
            if wanted.contains(&email.to_ascii_lowercase()) {
                return Ok((client_id, Some(lead_id), None));
            }
        }
    }
    Ok((None, None, None))
}

fn single_open_deal(r: &Reader, client_id: i64) -> Result<Option<i64>> {
    let mut q =
        r.prepare("SELECT id FROM deals WHERE client_id = ?1 AND status = 'open' ORDER BY id")?;
    let rows = q.query_map([client_id], |x| x.get::<_, i64>(0))?;
    let ids: Vec<i64> = rows.collect::<std::result::Result<Vec<_>, _>>()?;
    Ok(if ids.len() == 1 { Some(ids[0]) } else { None })
}

#[derive(Debug, Clone, Default)]
pub struct MessageInput {
    pub id: String,
    pub from: String,
    pub to: Vec<String>,
    pub subject: Option<String>,
    pub snippet: Option<String>,
    pub body_text: Option<String>,
    pub sent_at: Option<Instant>,
}

#[derive(Debug, Clone, Default)]
pub struct ThreadInput {
    pub id: String,
    pub subject: Option<String>,
    pub snippet: Option<String>,
    pub participants: Vec<String>,
    pub messages: Vec<MessageInput>,
}

#[derive(Debug, Clone, Default)]
pub struct IngestCounts {
    pub created: i64,
    pub updated: i64,
    pub skipped: i64,
}

struct ThreadWork {
    provider: String,
    input: ThreadInput,
    participants: Vec<String>,
    client_id: Option<i64>,
    lead_id: Option<i64>,
    deal_id: Option<i64>,
}

fn ingest_one(tx: &Tx, work: ThreadWork) -> Result<(bool, i64, i64)> {
    let ThreadWork {
        provider,
        input,
        participants,
        client_id,
        lead_id,
        deal_id,
    } = work;
    let existing: Option<i64> = tx
        .query_row(
            "SELECT id FROM email_threads WHERE provider = ?1 AND external_thread_id = ?2 LIMIT 1",
            params![provider, input.id],
            |x| x.get(0),
        )
        .optional()?;
    let now = tx.now();
    let (thread_id, created) = match existing {
        Some(id) => {
            tx.execute(
                "UPDATE email_threads SET subject = coalesce(?2, subject), snippet = coalesce(?3, snippet),
                     participants = ?4, client_id = coalesce(?5, client_id), lead_id = coalesce(?6, lead_id),
                     deal_id = coalesce(?7, deal_id), updated_at = ?8 WHERE id = ?1",
                params![
                    id,
                    input.subject,
                    input.snippet,
                    json!(participants).to_string(),
                    client_id,
                    lead_id,
                    deal_id,
                    now
                ],
            )?;
            (id, false)
        }
        None => {
            tx.execute(
                "INSERT INTO email_threads (provider, external_thread_id, subject, snippet, participants,
                     client_id, lead_id, deal_id, last_message_at, created_at, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, NULL, ?9, ?9)",
                params![
                    provider,
                    input.id,
                    input.subject,
                    input.snippet,
                    json!(participants).to_string(),
                    client_id,
                    lead_id,
                    deal_id,
                    now
                ],
            )?;
            (tx.last_insert_rowid(), true)
        }
    };
    let mut skipped = 0i64;
    let mut last_at: Option<Instant> = None;
    for msg in &input.messages {
        if msg.id.is_empty() {
            skipped += 1;
            continue;
        }
        let already: Option<i64> = tx
            .query_row(
                "SELECT id FROM email_messages WHERE external_message_id = ?1 LIMIT 1",
                [&msg.id],
                |x| x.get(0),
            )
            .optional()?;
        if already.is_some() {
            skipped += 1;
            continue;
        }
        let from = address_of(&msg.from);
        let from = if from.is_empty() {
            None
        } else {
            Some(from.chars().take(320).collect::<String>())
        };
        let body = msg
            .body_text
            .clone()
            .or_else(|| msg.snippet.clone())
            .map(|b| b.chars().take(20000).collect::<String>());
        tx.execute(
            "INSERT INTO email_messages (thread_id, external_message_id, from_address, to_addresses, subject,
                 body_text, body_html, sent_at, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, NULL, ?7, ?8)",
            params![
                thread_id,
                msg.id,
                from,
                json!(msg.to).to_string(),
                msg.subject,
                body,
                msg.sent_at,
                now
            ],
        )?;
        if let Some(at) = msg.sent_at {
            last_at = Some(match last_at {
                Some(prev) if prev >= at => prev,
                _ => at,
            });
        }
    }
    if let Some(at) = last_at {
        tx.execute(
            "UPDATE email_threads SET last_message_at = ?2 WHERE id = ?1 AND (last_message_at IS NULL OR last_message_at < ?2)",
            params![thread_id, at],
        )?;
    } else {
        tx.execute(
            "UPDATE email_threads SET last_message_at = ?2 WHERE id = ?1 AND last_message_at IS NULL",
            params![thread_id, now],
        )?;
    }
    Ok((created, skipped, 0))
}

/// Matches and stores the threads of one provider (old `EmailSyncService.ingest_threads`).
pub async fn ingest_threads(
    app: &App,
    provider: &str,
    threads: Vec<ThreadInput>,
) -> Result<IngestCounts> {
    let mut counts = IngestCounts::default();
    for input in threads {
        if input.id.trim().is_empty() {
            counts.skipped += 1;
            continue;
        }
        // Collect addresses from participants and messages.
        let mut addresses: Vec<String> = Vec::new();
        for p in &input.participants {
            if p.contains('@') {
                addresses.extend(extract_emails(p));
                let lower = p.trim().to_ascii_lowercase();
                if !lower.is_empty() && !extract_emails(p).iter().any(|e| e == &lower) {
                    addresses.push(lower);
                }
            } else {
                addresses.extend(extract_emails(p));
            }
        }
        for msg in &input.messages {
            addresses.extend(extract_emails(&msg.from));
            for to in &msg.to {
                addresses.extend(extract_emails(to));
            }
        }
        let participants: Vec<String> = {
            let mut set = BTreeSet::new();
            for a in &addresses {
                set.insert(a.clone());
            }
            set.into_iter().collect()
        };
        let (client_id, lead_id, deal_id) = app
            .read({
                let participants = participants.clone();
                move |r| match_crm(r, &participants)
            })
            .await?;
        let provider_c = provider.to_owned();
        let work = ThreadWork {
            provider: provider_c,
            input,
            participants,
            client_id,
            lead_id,
            deal_id,
        };
        let outcome = app
            .write(move |tx| {
                let (created, skipped, _) = ingest_one(tx, work)?;
                Ok((created, skipped))
            })
            .await?;
        if outcome.0 {
            counts.created += 1;
        } else {
            counts.updated += 1;
        }
        counts.skipped += outcome.1;
    }
    Ok(counts)
}

/// Runs the sync of every active Gmail / Outlook e-mail integration (old `sync_all_connected`).
pub async fn sync_all_connected(app: &App) -> Result<Value> {
    let integrations = app
        .read(|r| {
            let mut q = r.prepare(
                "SELECT id FROM integrations WHERE provider IN ('gmail', 'outlook_email') AND is_active = 1 ORDER BY id",
            )?;
            let rows = q.query_map([], |x| x.get::<_, i64>(0))?;
            Ok(rows.collect::<std::result::Result<Vec<_>, _>>()?)
        })
        .await?;
    let mut results = Vec::new();
    for id in integrations {
        let integration = match app.read(move |r| store::find_opened(r, id)).await? {
            Some(i) => i,
            None => continue,
        };
        let provider = integration.provider.clone();
        let result = crate::sync::run(app, &integration, "incremental").await;
        results.push(json!({
            "integration_id": id,
            "provider": provider,
            "success": result.success,
            "message": result.message,
            "error": if result.success { Value::Null } else { Value::String(result.message.clone()) },
        }));
    }
    Ok(json!({"results": results}))
}

// ---------------------------------------------------------------------------- Gmail

fn gmail_message_from_raw(msg: &Value) -> MessageInput {
    let headers = msg
        .get("payload")
        .and_then(|p| p.get("headers"))
        .and_then(Value::as_array);
    let mut map = std::collections::HashMap::new();
    for h in headers.into_iter().flatten() {
        if let (Some(name), Some(value)) = (
            h.get("name").and_then(Value::as_str),
            h.get("value").and_then(Value::as_str),
        ) {
            map.insert(name.to_ascii_lowercase(), value.to_owned());
        }
    }
    let from = map.get("from").cloned().unwrap_or_default();
    let to: Vec<String> = map
        .get("to")
        .map(|t| {
            t.split(',')
                .map(|p| p.trim().to_owned())
                .filter(|p| !p.is_empty())
                .collect()
        })
        .unwrap_or_default();
    let sent_at = map.get("date").and_then(|raw| {
        chrono::DateTime::parse_from_rfc2822(raw)
            .ok()
            .map(|d| Instant::from_unix(d.timestamp()))
            .or_else(|| Instant::parse(raw).ok())
    });
    MessageInput {
        id: msg
            .get("id")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_owned(),
        from,
        to,
        subject: map.get("subject").cloned(),
        snippet: msg
            .get("snippet")
            .and_then(Value::as_str)
            .map(str::to_owned),
        body_text: None,
        sent_at,
    }
}

pub async fn gmail_sync(
    app: &App,
    integration: &Integration,
    creds: Option<&Credentials>,
) -> SyncResult {
    let token = match crate::providers::access_token(app, integration, creds).await {
        Ok(t) => t,
        Err(e) => return SyncResult::failed(e.message),
    };
    let req =
        http::Request::get("https://gmail.googleapis.com/gmail/v1/users/me/threads?maxResults=25")
            .header("authorization", format!("Bearer {token}"));
    let reply = match providers::send(app, req).await {
        Ok(r) => r,
        Err(e) => return SyncResult::failed(format!("Sync failed: {}", e.message)),
    };
    if !reply.ok() {
        return SyncResult::failed(format!("Gmail returned HTTP {}", reply.status));
    }
    let data: Value = reply.json().unwrap_or(Value::Null);
    let items = data
        .get("threads")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let mut threads = Vec::new();
    for item in items {
        let Some(thread_id) = item.get("id").and_then(Value::as_str) else {
            continue;
        };
        let url = format!(
            "https://gmail.googleapis.com/gmail/v1/users/me/threads/{thread_id}?format=metadata&metadataHeaders=From&metadataHeaders=To&metadataHeaders=Subject&metadataHeaders=Date"
        );
        let req = http::Request::get(url).header("authorization", format!("Bearer {token}"));
        let Ok(detail_reply) = providers::send(app, req).await else {
            continue;
        };
        if !detail_reply.ok() {
            continue;
        }
        let detail: Value = detail_reply.json().unwrap_or(Value::Null);
        let raw_messages = detail
            .get("messages")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        let mut messages = Vec::new();
        let mut participants: Vec<String> = Vec::new();
        let mut subject: Option<String> = None;
        let mut snippet: Option<String> = None;
        for raw in &raw_messages {
            let msg = gmail_message_from_raw(raw);
            if subject.is_none() && msg.subject.is_some() {
                subject = msg.subject.clone();
            } else if let Some(s) = &msg.subject
                && !s.is_empty()
            {
                subject = Some(s.clone());
            }
            if let Some(s) = &msg.snippet {
                snippet = Some(s.clone());
            }
            if !msg.from.is_empty() {
                participants.push(msg.from.clone());
            }
            for to in &msg.to {
                participants.push(to.clone());
            }
            messages.push(msg);
        }
        threads.push(ThreadInput {
            id: thread_id.to_owned(),
            subject,
            snippet,
            participants,
            messages,
        });
    }
    match ingest_threads(app, "gmail", threads).await {
        Ok(counts) => SyncResult {
            success: true,
            message: format!(
                "Synced {} threads ({} new, {} updated, {} skipped).",
                counts.created + counts.updated,
                counts.created,
                counts.updated,
                counts.skipped
            ),
            synced_count: counts.created + counts.updated,
            synced_items: Some(counts.created + counts.updated),
            imported: Some(counts.created),
            skipped: Some(counts.skipped),
            ..SyncResult::default()
        },
        Err(e) => SyncResult::failed(e.message),
    }
}

// ---------------------------------------------------------------------------- Outlook email

pub async fn outlook_sync(
    app: &App,
    integration: &Integration,
    creds: Option<&Credentials>,
) -> SyncResult {
    let token = match crate::providers::access_token(app, integration, creds).await {
        Ok(t) => t,
        Err(e) => return SyncResult::failed(e.message),
    };
    let query = [
        ("$top", "25"),
        ("$orderby", "receivedDateTime desc"),
        (
            "$select",
            "id,conversationId,subject,bodyPreview,from,toRecipients,receivedDateTime,body",
        ),
    ]
    .iter()
    .map(|(k, v)| {
        format!(
            "{}={}",
            crate::providers::url_encode(k),
            crate::providers::url_encode(v)
        )
    })
    .collect::<Vec<_>>()
    .join("&");
    let req = http::Request::get(format!(
        "https://graph.microsoft.com/v1.0/me/messages?{query}"
    ))
    .header("authorization", format!("Bearer {token}"));
    let reply = match providers::send(app, req).await {
        Ok(r) => r,
        Err(e) => return SyncResult::failed(format!("Sync failed: {}", e.message)),
    };
    if !reply.ok() {
        return SyncResult::failed(format!("Outlook returned HTTP {}", reply.status));
    }
    let data: Value = reply.json().unwrap_or(Value::Null);
    let messages = data
        .get("value")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let mut order: Vec<String> = Vec::new();
    let mut by_conv: std::collections::HashMap<String, ThreadInput> =
        std::collections::HashMap::new();
    let mut conv_participants: std::collections::HashMap<String, Vec<String>> =
        std::collections::HashMap::new();
    for msg in &messages {
        let id = msg
            .get("id")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_owned();
        let conv = msg
            .get("conversationId")
            .and_then(Value::as_str)
            .unwrap_or(&id)
            .to_owned();
        let from = msg
            .pointer("/from/emailAddress/address")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_owned();
        let to: Vec<String> = msg
            .get("toRecipients")
            .and_then(Value::as_array)
            .map(|list| {
                list.iter()
                    .filter_map(|r| r.pointer("/emailAddress/address").and_then(Value::as_str))
                    .map(str::to_owned)
                    .collect()
            })
            .unwrap_or_default();
        let body = msg.get("body").cloned().unwrap_or(Value::Null);
        let body_text = if body.get("contentType").and_then(Value::as_str) == Some("text") {
            body.get("content")
                .and_then(Value::as_str)
                .map(str::to_owned)
        } else {
            None
        };
        let sent_at = msg
            .get("receivedDateTime")
            .and_then(Value::as_str)
            .and_then(|t| Instant::parse(t).ok());
        let entry = MessageInput {
            id: id.clone(),
            from: from.clone(),
            to: to.clone(),
            subject: msg
                .get("subject")
                .and_then(Value::as_str)
                .map(str::to_owned),
            snippet: msg
                .get("bodyPreview")
                .and_then(Value::as_str)
                .map(str::to_owned),
            body_text,
            sent_at,
        };
        if !by_conv.contains_key(&conv) {
            order.push(conv.clone());
            by_conv.insert(
                conv.clone(),
                ThreadInput {
                    id: conv.clone(),
                    subject: entry.subject.clone(),
                    snippet: entry.snippet.clone(),
                    participants: Vec::new(),
                    messages: Vec::new(),
                },
            );
        }
        if let Some(thread) = by_conv.get_mut(&conv) {
            if !from.is_empty() && !thread.participants.contains(&from) {
                thread.participants.push(from.clone());
            }
            for t in &to {
                if !thread.participants.contains(t) {
                    thread.participants.push(t.clone());
                }
            }
            if let Some(s) = &entry.snippet {
                thread.snippet = Some(s.clone());
            }
            thread.messages.push(entry);
        }
        let list = conv_participants.entry(conv).or_default();
        if !from.is_empty() && !list.contains(&from) {
            list.push(from);
        }
        for t in to {
            if !list.contains(&t) {
                list.push(t);
            }
        }
    }
    let threads: Vec<ThreadInput> = order
        .into_iter()
        .filter_map(|c| by_conv.remove(&c))
        .collect();
    match ingest_threads(app, "outlook", threads).await {
        Ok(counts) => SyncResult {
            success: true,
            message: format!(
                "Synced {} threads ({} new, {} updated, {} skipped).",
                counts.created + counts.updated,
                counts.created,
                counts.updated,
                counts.skipped
            ),
            synced_count: counts.created + counts.updated,
            synced_items: Some(counts.created + counts.updated),
            imported: Some(counts.created),
            skipped: Some(counts.skipped),
            ..SyncResult::default()
        },
        Err(e) => SyncResult::failed(e.message),
    }
}

#[allow(dead_code)]
fn _unused(_: Dec4, _: &dyn Fn(&mut Tx)) {}
