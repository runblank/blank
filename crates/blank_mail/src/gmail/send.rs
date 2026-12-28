//! Sending mail through Gmail's SMTP server and finding Gmail's copy.

use std::time::Duration;

use lettre::{
    AsyncSmtpTransport, Message, Tokio1Executor,
    message::{Attachment as MailAttachment, Mailbox, MultiPart, SinglePart, header::ContentType},
    transport::smtp::{
        authentication::Credentials,
        client::{Certificate, Tls, TlsParameters},
    },
};

use super::Gmail;
use crate::{Error, Outgoing};

impl Gmail {
    pub(super) fn build_message(&self, email: &Outgoing) -> Result<Message, Error> {
        let mut builder = Message::builder()
            .from(mailbox(None, &self.address)?)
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

    pub(super) fn smtp_transport(&self) -> Result<AsyncSmtpTransport<Tokio1Executor>, Error> {
        let mut params = TlsParameters::builder(self.smtp_host.clone());
        if let Some(pem) = &self.root_certificate {
            let cert = Certificate::from_pem(pem)
                .map_err(|_| Error::Other("the mail certificate could not be read".to_string()))?;
            params = params.add_root_certificate(cert);
        }
        let tls = params.build().map_err(|_| {
            Error::Other("the secure mail connection could not be set up".to_string())
        })?;
        let credentials = Credentials::new(self.address.clone(), self.app_password.clone());
        Ok(
            AsyncSmtpTransport::<Tokio1Executor>::builder_dangerous(self.smtp_host.clone())
                .port(self.smtp_port)
                .credentials(credentials)
                .tls(Tls::Wrapper(tls))
                .timeout(Some(Duration::from_secs(60)))
                .build(),
        )
    }
}

fn mailbox(name: Option<&str>, address: &str) -> Result<Mailbox, Error> {
    let address = address
        .parse()
        .map_err(|_| Error::Other("an email address is not valid".to_string()))?;
    Ok(Mailbox::new(name.map(str::to_string), address))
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
