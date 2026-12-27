//! Mail: `tx.mail(&Mail { .. })` puts it in a queue in the database; the job `core.mail` sends it by SMTP
//! with the mail settings of the office, and tries again when the server does not take it.

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use lettre::message::{Attachment as Part, Mailbox, MultiPart, SinglePart, header::ContentType};
use lettre::transport::smtp::authentication::Credentials;
use lettre::{AsyncSmtpTransport, AsyncTransport, Message, Tokio1Executor};
use serde::{Deserialize, Serialize};

use crate::app::App;
use crate::error::{Error, Result};
use crate::http;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Mail {
    pub to: Vec<String>,
    #[serde(default)]
    pub cc: Vec<String>,
    #[serde(default)]
    pub bcc: Vec<String>,
    pub reply_to: Option<String>,
    pub subject: String,
    pub text: String,
    pub html: Option<String>,
    #[serde(default)]
    pub attachments: Vec<Attachment>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Attachment {
    pub filename: String,
    pub mime: String,
    #[serde(with = "as_base64")]
    pub bytes: Vec<u8>,
}

mod as_base64 {
    use super::*;
    pub fn serialize<S: serde::Serializer>(b: &[u8], s: S) -> std::result::Result<S::Ok, S::Error> {
        s.serialize_str(&STANDARD.encode(b))
    }
    pub fn deserialize<'de, D: serde::Deserializer<'de>>(
        d: D,
    ) -> std::result::Result<Vec<u8>, D::Error> {
        STANDARD
            .decode(String::deserialize(d)?)
            .map_err(serde::de::Error::custom)
    }
}

fn address(text: &str) -> Result<Mailbox> {
    text.trim()
        .parse()
        .map_err(|_| Error::field("email", format!("This is not an e-mail address: {text}")))
}

impl Mail {
    pub fn to(
        address: impl Into<String>,
        subject: impl Into<String>,
        text: impl Into<String>,
    ) -> Mail {
        Mail {
            to: vec![address.into()],
            subject: subject.into(),
            text: text.into(),
            ..Mail::default()
        }
    }

    /// Wrong addresses are found when the mail is queued, not when it is sent.
    pub fn check(&self) -> Result<()> {
        if self.to.is_empty() {
            return Err(Error::field("email", "Enter at least one e-mail address."));
        }
        for a in self
            .to
            .iter()
            .chain(&self.cc)
            .chain(&self.bcc)
            .chain(&self.reply_to)
        {
            address(a)?;
        }
        Ok(())
    }

    fn message(&self, from: &str) -> Result<Message> {
        let mut b = Message::builder()
            .from(address(from)?)
            .subject(self.subject.clone());
        for a in &self.to {
            b = b.to(address(a)?);
        }
        for a in &self.cc {
            b = b.cc(address(a)?);
        }
        for a in &self.bcc {
            b = b.bcc(address(a)?);
        }
        if let Some(a) = &self.reply_to {
            b = b.reply_to(address(a)?);
        }
        let body = match &self.html {
            Some(html) => MultiPart::alternative_plain_html(self.text.clone(), html.clone()),
            None => MultiPart::mixed().singlepart(SinglePart::plain(self.text.clone())),
        };
        let mut whole = MultiPart::mixed().multipart(body);
        for a in &self.attachments {
            let kind = ContentType::parse(&a.mime)
                .map_err(|_| Error::invalid("Unknown file type of an attachment."))?;
            whole = whole.singlepart(Part::new(a.filename.clone()).body(a.bytes.clone(), kind));
        }
        b.multipart(whole).map_err(Error::internal)
    }
}

struct Server {
    host: String,
    port: u16,
    ssl: bool,
    starttls: bool,
    user: String,
    password: String,
    from: String,
    enabled: bool,
}

async fn server(app: &App) -> Result<Server> {
    app.read(|r| {
        Ok(Server {
            host: r.setting("mail_server")?,
            port: u16::try_from(r.setting::<i64>("mail_port")?).unwrap_or(587),
            ssl: r.setting("mail_use_ssl")?,
            starttls: r.setting("mail_use_tls")?,
            user: r.setting("mail_username")?,
            password: r.secret_setting("mail_password")?,
            from: r.setting("mail_default_sender")?,
            enabled: r.setting("mail_enabled")?,
        })
    })
    .await
}

async fn deliver(server: &Server, mail: &Mail) -> Result<()> {
    let failed = |e: lettre::transport::smtp::Error| {
        Error::new(
            axum::http::StatusCode::BAD_GATEWAY,
            "mail_failed",
            format!("The mail server did not take the mail: {e}"),
        )
    };
    let mut builder = if server.ssl {
        AsyncSmtpTransport::<Tokio1Executor>::relay(&server.host).map_err(failed)?
    } else if server.starttls {
        AsyncSmtpTransport::<Tokio1Executor>::starttls_relay(&server.host).map_err(failed)?
    } else {
        AsyncSmtpTransport::<Tokio1Executor>::builder_dangerous(&server.host)
    };
    builder = builder
        .port(server.port)
        .timeout(Some(std::time::Duration::from_secs(30)));
    if !server.user.is_empty() {
        builder = builder.credentials(Credentials::new(
            server.user.clone(),
            server.password.clone(),
        ));
    }
    builder
        .build()
        .send(mail.message(&server.from)?)
        .await
        .map_err(failed)?;
    Ok(())
}

/// Sends at once, for "send a test mail". Other mails go through `tx.mail`.
pub async fn send_now(app: &App, mail: &Mail) -> Result<()> {
    mail.check()?;
    if let Some(sink) = app.mail_sink() {
        sink.lock()
            .unwrap_or_else(|e| e.into_inner())
            .push(mail.clone());
        return Ok(());
    }
    let server = server(app).await?;
    http::check_outbound_host(
        &server.host,
        app.read(|r| r.setting("allow_private_addresses")).await?,
    )
    .await?;
    deliver(&server, mail).await
}

/// Sends what waits in the queue. Returns how many went out.
pub async fn send_queue(app: &App) -> Result<usize> {
    let server = server(app).await?;
    let sink = app.mail_sink();
    if sink.is_none() && !server.enabled {
        return Ok(0);
    }
    let now = app.now();
    let waiting: Vec<(i64, String, i64)> = app
        .read(move |r| {
            let mut q = r.prepare(
                "SELECT id, message, attempts FROM core_mail_queue WHERE status = 'pending' AND next_try_at <= ?1
                 ORDER BY id LIMIT 50",
            )?;
            let rows = q.query_map([now], |x| Ok((x.get(0)?, x.get(1)?, x.get(2)?)))?;
            Ok(rows.collect::<rusqlite::Result<_>>()?)
        })
        .await?;
    let mut sent = 0;
    for (id, message, attempts) in waiting {
        if app.stopping() {
            break;
        }
        let result = match serde_json::from_str::<Mail>(&message) {
            Ok(mail) => match &sink {
                Some(sink) => {
                    sink.lock().unwrap_or_else(|e| e.into_inner()).push(mail);
                    Ok(())
                }
                None => {
                    let allow_private = app.read(|r| r.setting("allow_private_addresses")).await?;
                    match http::check_outbound_host(&server.host, allow_private).await {
                        Ok(()) => deliver(&server, &mail).await,
                        Err(e) => Err(e),
                    }
                }
            },
            Err(e) => Err(Error::internal(e)),
        };
        let attempts = attempts + 1;
        let wait = (60i64 << attempts.min(6)).min(3600);
        let (status, error) = match &result {
            Ok(()) => ("sent", None),
            Err(e) if attempts >= 8 => ("failed", Some(e.message.clone())),
            Err(e) => ("pending", Some(e.message.clone())),
        };
        sent += result.is_ok() as usize;
        app.write(move |tx| {
            tx.execute(
                "UPDATE core_mail_queue SET status = ?1, attempts = ?2, next_try_at = ?3, last_error = ?4,
                     sent_at = CASE WHEN ?1 = 'sent' THEN ?5 END WHERE id = ?6",
                rusqlite::params![status, attempts, now.add_seconds(wait), error, now, id],
            )?;
            Ok(())
        })
        .await?;
    }
    Ok(sent)
}
