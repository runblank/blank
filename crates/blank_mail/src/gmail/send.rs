//! Sending mail through Gmail's SMTP server and finding Gmail's copy.

use std::time::Duration;

use async_imap::imap_proto::{AttributeValue, Response, Status};
use lettre::{
    Message,
    message::{Attachment as MailAttachment, Mailbox, MultiPart, SinglePart, header::ContentType},
    transport::smtp::{
        authentication::{Credentials, DEFAULT_MECHANISMS},
        client::{AsyncSmtpConnection, Certificate, TlsParameters},
        commands::{Data, Mail, Rcpt},
        extension::{ClientId, Extension, MailBodyParameter, MailParameter},
    },
};

use super::{Gmail, ImapSession, map_imap};
use crate::{Error, Outgoing, Sent};

/// How long the copy Gmail keeps of a sent email is looked for.
const SENT_LOOKUP_TRIES: u32 = 30;
const SENT_LOOKUP_STEP: Duration = Duration::from_millis(500);

impl Gmail {
    pub(super) async fn send_at(&self, email: &Outgoing) -> Result<Sent, Error> {
        let message = self.build_message(email)?;
        let mut session = self.connect_imap().await?;
        let selected = super::select_all(&mut session).await?;
        self.hand_over(message).await?;
        let mut tries = 0;
        loop {
            match find_sent(&mut session, selected.uidnext, &email.message_id).await {
                Ok(Some(sent)) => {
                    let _ = session.logout().await;
                    return Ok(sent);
                }
                Ok(None) => {}
                Err(_) => {
                    let _ = session.logout().await;
                    return Err(Error::MaybeSent);
                }
            }
            tries += 1;
            if tries >= SENT_LOOKUP_TRIES {
                let _ = session.logout().await;
                return Err(Error::MaybeSent);
            }
            tokio::time::sleep(SENT_LOOKUP_STEP).await;
        }
    }
}

impl Gmail {
    pub(super) fn build_message(&self, email: &Outgoing) -> Result<Message, Error> {
        let mut builder = Message::builder()
            .from(mailbox(email.from_name.as_deref(), &self.address)?)
            .subject(email.subject.clone())
            .message_id(Some(email.message_id.clone()));
        for party in &email.to {
            builder = builder.to(mailbox(party.name.as_deref(), &party.address)?);
        }
        for party in &email.cc {
            builder = builder.cc(mailbox(party.name.as_deref(), &party.address)?);
        }
        for party in &email.bcc {
            builder = builder.bcc(mailbox(party.name.as_deref(), &party.address)?);
        }
        if let Some(id) = &email.in_reply_to {
            builder = builder.in_reply_to(id.clone());
        }
        if let Some(ids) = &email.references {
            builder = builder.references(ids.clone());
        }
        let text = SinglePart::builder()
            .header(ContentType::TEXT_PLAIN)
            .body(email.text.clone());
        if email.attachments.is_empty() {
            builder
                .singlepart(text)
                .map_err(|_| Error::Other("the email could not be put together".to_string()))
        } else {
            let mut parts = MultiPart::mixed().singlepart(text);
            for attachment in &email.attachments {
                let content_type = ContentType::parse("application/octet-stream")
                    .map_err(|_| Error::Other("the attachment type is not valid".to_string()))?;
                parts = parts.singlepart(
                    MailAttachment::new(attachment.name.clone())
                        .body(attachment.bytes.clone(), content_type),
                );
            }
            builder
                .multipart(parts)
                .map_err(|_| Error::Other("the email could not be put together".to_string()))
        }
    }

    fn smtp_tls(&self) -> Result<TlsParameters, Error> {
        let mut params = TlsParameters::builder(self.smtp_host.clone());
        if let Some(pem) = &self.root_certificate {
            let cert = Certificate::from_pem(pem)
                .map_err(|_| Error::Other("the mail certificate could not be read".to_string()))?;
            params = params.add_root_certificate(cert);
        }
        params
            .build()
            .map_err(|_| Error::Other("the secure mail connection could not be set up".to_string()))
    }

    async fn hand_over(&self, message: Message) -> Result<(), Error> {
        let mut conn = AsyncSmtpConnection::connect_tokio1(
            (self.smtp_host.as_str(), self.smtp_port),
            Some(Duration::from_secs(60)),
            &ClientId::default(),
            Some(self.smtp_tls()?),
            None,
        )
        .await
        .map_err(map_smtp_error)?;
        let credentials = Credentials::new(self.address.clone(), self.app_password.clone());
        conn.auth(DEFAULT_MECHANISMS, &credentials)
            .await
            .map_err(map_smtp_error)?;
        let envelope = message.envelope();
        let raw = message.formatted();
        let mut parameters = Vec::new();
        if !raw.is_ascii() {
            if !conn.server_info().supports_feature(Extension::EightBitMime) {
                return Err(Error::Other(
                    "the mail server cannot take this email".to_string(),
                ));
            }
            parameters.push(MailParameter::Body(MailBodyParameter::EightBitMime));
        }
        conn.command(Mail::new(envelope.from().cloned(), parameters))
            .await
            .map_err(map_smtp_error)?;
        for recipient in envelope.to() {
            conn.command(Rcpt::new(recipient.clone(), vec![]))
                .await
                .map_err(map_smtp_error)?;
        }
        let response = conn.command(Data).await.map_err(map_smtp_error)?;
        if !response.has_code(354) {
            return Err(Error::Other(
                "the mail server refused to send the email".to_string(),
            ));
        }
        let mut handed_over = false;
        let result = conn
            .message_iter(HandOver {
                bytes: Some(raw.as_slice()),
                handed: &mut handed_over,
            })
            .await;
        match result {
            Ok(_) => {
                let _ = conn.quit().await;
                Ok(())
            }
            Err(err) if handed_over && is_broken_or_timeout(&err) => Err(Error::MaybeSent),
            Err(err) => Err(map_smtp_error(err)),
        }
    }
}

struct HandOver<'a> {
    bytes: Option<&'a [u8]>,
    handed: &'a mut bool,
}

impl<'a> Iterator for HandOver<'a> {
    type Item = &'a [u8];

    fn next(&mut self) -> Option<&'a [u8]> {
        let next = self.bytes.take();
        if next.is_none() {
            *self.handed = true;
        }
        next
    }
}

fn is_broken_or_timeout(err: &lettre::transport::smtp::Error) -> bool {
    if err.is_timeout() {
        return true;
    }
    !(err.is_permanent() || err.is_transient() || err.is_client() || err.is_tls())
}

fn mailbox(name: Option<&str>, address: &str) -> Result<Mailbox, Error> {
    let address = address
        .parse()
        .map_err(|_| Error::Other("an email address is not valid".to_string()))?;
    Ok(Mailbox::new(name.map(str::to_string), address))
}

async fn find_sent(
    session: &mut ImapSession,
    baseline: u32,
    message_id: &str,
) -> Result<Option<Sent>, Error> {
    let set = if baseline == 0 {
        "1:*".to_string()
    } else {
        format!("{baseline}:*")
    };
    let id = session
        .run_command(format!(
            "UID FETCH {set} (UID X-GM-MSGID X-GM-THRID BODY.PEEK[HEADER.FIELDS (MESSAGE-ID)])"
        ))
        .await
        .map_err(map_imap)?;
    let mut found = None;
    loop {
        let Some(resp) = session
            .read_response()
            .await
            .map_err(|_| Error::Unreachable)?
        else {
            return Err(Error::Unreachable);
        };
        match resp.parsed() {
            Response::Fetch(_, attrs) => {
                let mut msgid = None;
                let mut thread = None;
                let mut header = None;
                for attr in attrs {
                    match attr {
                        AttributeValue::GmailMsgId(value) => msgid = Some(*value),
                        AttributeValue::GmailThrId(value) => thread = Some(*value),
                        AttributeValue::BodySection {
                            data: Some(data), ..
                        } => header = Some(data.as_ref()),
                        _ => {}
                    }
                }
                if let (Some(msgid), Some(thread), Some(header)) = (msgid, thread, header)
                    && message_id_matches(header, message_id)
                {
                    found = Some(Sent {
                        provider_id: msgid.to_string(),
                        provider_thread_id: thread.to_string(),
                    });
                }
            }
            Response::Done { tag, status, .. } if *tag == id => {
                if *status != Status::Ok {
                    return Err(Error::Other("the mailbox refused a fetch".to_string()));
                }
                break;
            }
            _ => {}
        }
    }
    Ok(found)
}

fn message_id_matches(header: &[u8], wanted: &str) -> bool {
    let text = String::from_utf8_lossy(header);
    for line in text.lines() {
        if let Some((name, value)) = line.split_once(':')
            && name.trim().eq_ignore_ascii_case("Message-ID")
        {
            return value.trim().eq_ignore_ascii_case(wanted.trim());
        }
    }
    false
}

pub(super) fn map_smtp_error(err: lettre::transport::smtp::Error) -> Error {
    if let Some(code) = err.status() {
        let code = code.to_string();
        if matches!(code.as_str(), "530" | "534" | "535" | "538") {
            return Error::Refused;
        }
    }
    if err.is_timeout() || err.is_transient() {
        return Error::Unreachable;
    }
    if err.is_tls() {
        return Error::Other("the secure connection to the mail server failed".to_string());
    }
    if err.is_permanent() || err.is_response() || err.is_client() {
        return Error::Other("the mail server refused to send the email".to_string());
    }
    Error::Unreachable
}
