//! Gmail's provider: IMAP and SMTP with an app password.

use std::fmt;

use async_imap::{Client, Session};
use tokio::net::TcpStream;
use tokio_native_tls::{
    TlsConnector, TlsStream,
    native_tls::{Certificate, TlsConnector as NativeTlsConnector},
};

use crate::{Batch, BoxFuture, Error, Outgoing, Place, Provider, Sent};

const IMAP_HOST: &str = "imap.gmail.com";
const IMAP_PORT: u16 = 993;
const SMTP_HOST: &str = "smtp.gmail.com";
const SMTP_PORT: u16 = 465;

type ImapStream = TlsStream<TcpStream>;
type ImapSession = Session<ImapStream>;

/// One person's Gmail mailbox, reached with their address and an app password.
#[derive(Clone)]
pub struct Gmail {
    address: String,
    app_password: String,
    imap_host: String,
    imap_port: u16,
    smtp_host: String,
    smtp_port: u16,
    root_certificate: Option<Vec<u8>>,
}

impl fmt::Debug for Gmail {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Gmail")
            .field("imap", &format!("{}:{}", self.imap_host, self.imap_port))
            .field("smtp", &format!("{}:{}", self.smtp_host, self.smtp_port))
            .finish_non_exhaustive()
    }
}

impl Gmail {
    /// A Gmail mailbox reached at Gmail's own IMAP and SMTP servers.
    pub fn new(address: impl AsRef<str>, app_password: impl AsRef<str>) -> Gmail {
        Self::with_servers(
            address,
            app_password,
            (IMAP_HOST, IMAP_PORT),
            (SMTP_HOST, SMTP_PORT),
            None,
        )
    }

    /// A mailbox whose IMAP and SMTP servers are somewhere else, optionally trusting one
    /// extra root certificate for their TLS. The app never calls this; it is for a stand-in.
    pub fn with_servers(
        address: impl AsRef<str>,
        app_password: impl AsRef<str>,
        imap: (&str, u16),
        smtp: (&str, u16),
        root_certificate: Option<&[u8]>,
    ) -> Gmail {
        let password = app_password
            .as_ref()
            .chars()
            .filter(|ch| !ch.is_whitespace())
            .collect();
        Gmail {
            address: address.as_ref().trim().to_string(),
            app_password: password,
            imap_host: imap.0.to_string(),
            imap_port: imap.1,
            smtp_host: smtp.0.to_string(),
            smtp_port: smtp.1,
            root_certificate: root_certificate.map(|bytes| bytes.to_vec()),
        }
    }

    fn tls_connector(&self) -> Result<NativeTlsConnector, Error> {
        let mut builder = NativeTlsConnector::builder();
        if let Some(pem) = &self.root_certificate {
            let cert = Certificate::from_pem(pem)
                .map_err(|_| Error::Other("the mail certificate could not be read".to_string()))?;
            builder.add_root_certificate(cert);
        }
        builder
            .build()
            .map_err(|_| Error::Other("the secure mail connection could not be set up".to_string()))
    }

    async fn connect_imap(&self) -> Result<ImapSession, Error> {
        let tcp = TcpStream::connect((self.imap_host.as_str(), self.imap_port))
            .await
            .map_err(|_| Error::Unreachable)?;
        let connector = TlsConnector::from(self.tls_connector()?);
        let tls = connector.connect(&self.imap_host, tcp).await.map_err(|_| {
            Error::Other("the secure connection to the mail server failed".to_string())
        })?;
        let mut client = Client::new(tls);
        let greeting = client
            .read_response()
            .await
            .map_err(|_| Error::Unreachable)?
            .ok_or(Error::Unreachable)?;
        if matches!(
            greeting.parsed(),
            async_imap::imap_proto::Response::Data {
                status: async_imap::imap_proto::Status::Bye,
                ..
            }
        ) {
            return Err(Error::Unreachable);
        }
        match client.login(&self.address, &self.app_password).await {
            Ok(session) => Ok(session),
            Err((err, _client)) => Err(map_login(err)),
        }
    }
}

fn map_login(err: async_imap::error::Error) -> Error {
    match err {
        async_imap::error::Error::No(_) => Error::Refused,
        async_imap::error::Error::Io(_) | async_imap::error::Error::ConnectionLost => {
            Error::Unreachable
        }
        _ => Error::Other("the mail server refused the sign-in".to_string()),
    }
}

impl Provider for Gmail {
    fn check(&self) -> BoxFuture<'_, Result<(), Error>> {
        Box::pin(async move {
            let mut session = self.connect_imap().await?;
            let _ = session.logout().await;
            Ok(())
        })
    }

    fn changes(&self, _place: Option<&Place>) -> BoxFuture<'_, Result<Batch, Error>> {
        Box::pin(async { Err(Error::Other("Gmail sync is not ready".to_string())) })
    }

    fn wait(&self, _at_most: std::time::Duration) -> BoxFuture<'_, Result<(), Error>> {
        Box::pin(async { Err(Error::Other("Gmail waiting is not ready".to_string())) })
    }

    fn send(&self, _email: &Outgoing) -> BoxFuture<'_, Result<Sent, Error>> {
        Box::pin(async { Err(Error::Other("Gmail sending is not ready".to_string())) })
    }

    fn trash(&self, _ids: &[String]) -> BoxFuture<'_, Result<(), Error>> {
        Box::pin(async { Err(Error::Other("Gmail deleting is not ready".to_string())) })
    }

    fn mark_read(&self, _ids: &[String], _read: bool) -> BoxFuture<'_, Result<(), Error>> {
        Box::pin(async { Err(Error::Other("Gmail marking is not ready".to_string())) })
    }

    fn attachment(&self, _fetch: &Place) -> BoxFuture<'_, Result<Vec<u8>, Error>> {
        Box::pin(async { Err(Error::Other("Gmail attachments are not ready".to_string())) })
    }
}
