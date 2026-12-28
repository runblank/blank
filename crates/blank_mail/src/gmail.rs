//! Gmail's provider: IMAP and SMTP with an app password.

use std::{
    collections::{BTreeMap, HashSet},
    fmt,
    sync::{Arc, Mutex as StdMutex},
    time::{Duration, Instant},
};

use async_imap::{
    Client, Session,
    imap_proto::{MailboxDatum, NameAttribute, Response, Status},
};
use tokio::{net::TcpStream, sync::Mutex};
use tokio_native_tls::{
    TlsConnector, TlsStream,
    native_tls::{Certificate, TlsConnector as NativeTlsConnector},
};

use crate::{Batch, BoxFuture, Error, Folder, Outgoing, Place, Provider, Sent};

use self::read::{Meta, fetch_emails, fetch_metadata, folder_of, map_read, unquote};
use self::state::{First, Known, State, VERSION};

const IMAP_HOST: &str = "imap.gmail.com";
const IMAP_PORT: u16 = 993;
const SMTP_HOST: &str = "smtp.gmail.com";
const SMTP_PORT: u16 = 465;

/// How many emails one batch carries.
const MAX_BATCH: usize = 200;
/// How many UIDs one fetch looks through while filling a batch.
const UID_WINDOW: u32 = 200;
/// How long a kept mail connection is used again without a fresh sign-in.
const CONNECTION_IDLE: Duration = Duration::from_secs(25 * 60);

mod manage;
mod parts;
mod read;
mod send;
mod state;
mod wait;

type ImapStream = TlsStream<TcpStream>;
type ImapSession = Session<ImapStream>;

/// The mailbox Gmail marks with `\All`, and what selecting it said.
struct Selected {
    uidvalidity: u32,
    uidnext: u32,
    highest_modseq: u64,
    exists: u32,
}

/// One open sign-in, kept so batches do not sign in again for every batch.
struct Connection {
    session: ImapSession,
    all_mail: String,
    last_used: Instant,
}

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
    connection: Arc<Mutex<Option<Connection>>>,
    /// Emails whose structure from Gmail could not be read, by UID. They are read whole.
    odd: Arc<StdMutex<HashSet<u32>>>,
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
            connection: Arc::new(Mutex::new(None)),
            odd: Arc::default(),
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
        async_imap::error::Error::No(info) if refused_for_now(&info) => Error::Unreachable,
        async_imap::error::Error::No(_) => Error::Refused,
        async_imap::error::Error::Io(_) | async_imap::error::Error::ConnectionLost => {
            Error::Unreachable
        }
        _ => Error::Other("the mail server refused the sign-in".to_string()),
    }
}

/// Whether Gmail turned the sign-in away for a while rather than for a bad password.
fn refused_for_now(info: &str) -> bool {
    let lower = info.to_ascii_lowercase();
    [
        "[unavailable]",
        "[inuse]",
        "[limit]",
        "too many simultaneous connections",
        "[overquota]",
        "bandwidth",
        "temporarily",
        "try again later",
        "rate limit",
        "throttl",
    ]
    .iter()
    .any(|marker| lower.contains(marker))
}

fn map_imap(err: async_imap::error::Error) -> Error {
    match err {
        async_imap::error::Error::Io(_) | async_imap::error::Error::ConnectionLost => {
            Error::Unreachable
        }
        _ => Error::Other("the mail server gave an unexpected answer".to_string()),
    }
}

async fn find_special(
    session: &mut ImapSession,
    pick: impl Fn(&NameAttribute<'_>) -> bool,
    fallback: &str,
) -> Result<String, Error> {
    let id = session
        .run_command("LIST \"\" \"*\"")
        .await
        .map_err(map_imap)?;
    let mut found = None;
    loop {
        let Some(resp) = session.read_response().await.map_err(map_read)? else {
            return Err(Error::Unreachable);
        };
        match resp.parsed() {
            Response::MailboxData(MailboxDatum::List(data)) => {
                if found.is_none() && data.name_attributes.iter().any(&pick) {
                    found = Some(unquote(&data.name));
                }
            }
            Response::Done { tag, status, .. } if *tag == id => {
                if *status != Status::Ok {
                    return Err(Error::Other(
                        "the mailbox list could not be read".to_string(),
                    ));
                }
                break;
            }
            _ => {}
        }
    }
    Ok(found.unwrap_or_else(|| fallback.to_string()))
}

async fn select_named(session: &mut ImapSession, name: &str) -> Result<Selected, Error> {
    let mailbox = session.select_condstore(name).await.map_err(map_imap)?;
    let uidvalidity = mailbox.uid_validity.ok_or(Error::Unreachable)?;
    Ok(Selected {
        uidvalidity,
        uidnext: mailbox.uid_next.unwrap_or(1),
        highest_modseq: mailbox.highest_modseq.unwrap_or(0),
        exists: mailbox.exists,
    })
}

async fn select_all(session: &mut ImapSession) -> Result<Selected, Error> {
    let name = find_special(
        session,
        |attr| matches!(attr, NameAttribute::All),
        "[Gmail]/All Mail",
    )
    .await?;
    select_named(session, &name).await
}

fn read_place(place: Option<&Place>) -> Result<Option<State>, Error> {
    let Some(Place(value)) = place else {
        return Ok(None);
    };
    if value.is_null() || value.as_object().is_some_and(|map| map.is_empty()) {
        return Ok(None);
    }
    let state: State = serde_json::from_value(value.clone()).map_err(|_| Error::PlaceTooOld)?;
    if state.version != VERSION {
        return Err(Error::PlaceTooOld);
    }
    Ok(Some(state))
}

async fn search_uids(session: &mut ImapSession, query: &str) -> Result<Vec<u32>, Error> {
    let id = session
        .run_command(format!("UID SEARCH {query}"))
        .await
        .map_err(map_imap)?;
    let mut uids = Vec::new();
    loop {
        let Some(resp) = session.read_response().await.map_err(map_read)? else {
            return Err(Error::Unreachable);
        };
        match resp.parsed() {
            Response::MailboxData(MailboxDatum::Search(found)) => {
                uids.extend(found.iter().copied());
            }
            Response::Done { tag, status, .. } if *tag == id => {
                if *status != Status::Ok {
                    return Err(Error::Other("the mailbox refused a search".to_string()));
                }
                break;
            }
            _ => {}
        }
    }
    uids.sort_unstable();
    uids.dedup();
    Ok(uids)
}

impl Gmail {
    async fn incremental(
        &self,
        session: &mut ImapSession,
        selected: &Selected,
        mut state: State,
    ) -> Result<Batch, Error> {
        let mut known = State::decode_known(&state.known).ok_or(Error::PlaceTooOld)?;
        let present_list = search_uids(session, "ALL").await?;
        let present: HashSet<u32> = present_list.iter().copied().collect();
        let mut gone = Vec::new();
        known.retain(|uid, entry| {
            if present.contains(uid) {
                true
            } else {
                gone.push(entry.msgid.to_string());
                false
            }
        });
        let mut emails = Vec::new();
        let old_uidnext = state.uidnext;
        let boundary = selected.uidnext;
        let new_uids: Vec<u32> = present_list
            .iter()
            .copied()
            .filter(|uid| *uid >= old_uidnext && *uid < boundary)
            .collect();
        let mut new_done = true;
        if !new_uids.is_empty() && boundary > old_uidnext {
            let set = format!("{}:{}", old_uidnext.max(1), boundary - 1);
            let mut by_uid: BTreeMap<u32, Meta> = fetch_metadata(session, &set, None)
                .await?
                .into_iter()
                .map(|meta| (meta.uid, meta))
                .collect();
            let mut to_emit: Vec<(Meta, Folder)> = Vec::new();
            for uid in new_uids {
                let Some(meta) = by_uid.remove(&uid) else {
                    continue;
                };
                let folder = folder_of(&meta);
                if let Some(entry) = known.get(&uid).copied() {
                    match folder {
                        None => {
                            known.remove(&uid);
                            gone.push(entry.msgid.to_string());
                            continue;
                        }
                        Some(folder) if entry.read == meta.is_read() && entry.folder == folder => {
                            continue;
                        }
                        Some(_) => {}
                    }
                }
                let Some(folder) = folder else {
                    continue;
                };
                if emails.len() + to_emit.len() >= MAX_BATCH {
                    new_done = false;
                    break;
                }
                to_emit.push((meta, folder));
            }
            if !to_emit.is_empty() {
                emails.extend(
                    fetch_emails(session, &to_emit, selected.uidvalidity, &self.odd).await?,
                );
                for (meta, folder) in &to_emit {
                    known.insert(
                        meta.uid,
                        Known {
                            msgid: meta.msgid,
                            read: meta.is_read(),
                            folder: *folder,
                        },
                    );
                }
            }
        }
        let mut changed_done = true;
        if state.modseq < selected.highest_modseq && old_uidnext > 1 {
            let set = format!("1:{}", old_uidnext - 1);
            let mut metas = fetch_metadata(session, &set, Some(state.modseq)).await?;
            metas.sort_by_key(|meta| (meta.modseq.unwrap_or(0), meta.uid));
            let mut to_emit: Vec<(Meta, Folder)> = Vec::new();
            for meta in metas {
                let folder = folder_of(&meta);
                let Some(entry) = known.get(&meta.uid).copied() else {
                    if let Some(folder) = folder {
                        if emails.len() + to_emit.len() >= MAX_BATCH {
                            changed_done = false;
                            break;
                        }
                        to_emit.push((meta, folder));
                    }
                    continue;
                };
                match folder {
                    None => {
                        known.remove(&meta.uid);
                        gone.push(entry.msgid.to_string());
                    }
                    Some(folder) if entry.read == meta.is_read() && entry.folder == folder => {}
                    Some(folder) => {
                        if emails.len() + to_emit.len() >= MAX_BATCH {
                            changed_done = false;
                            break;
                        }
                        to_emit.push((meta, folder));
                    }
                }
            }
            if !to_emit.is_empty() {
                emails.extend(
                    fetch_emails(session, &to_emit, selected.uidvalidity, &self.odd).await?,
                );
                for (meta, folder) in &to_emit {
                    known.insert(
                        meta.uid,
                        Known {
                            msgid: meta.msgid,
                            read: meta.is_read(),
                            folder: *folder,
                        },
                    );
                }
            }
        }
        if new_done {
            state.uidnext = boundary;
        }
        if changed_done {
            state.modseq = selected.highest_modseq;
        }
        let more = !new_done || !changed_done || present_list.iter().any(|&uid| uid >= boundary);
        state.known = State::encode_known(&known);
        state.total = Some(u64::from(selected.exists));
        let total = state.total;
        let place = Place(
            serde_json::to_value(&state)
                .map_err(|_| Error::Other("the mail place could not be kept".to_string()))?,
        );
        Ok(Batch {
            emails,
            gone,
            place,
            more,
            total,
        })
    }

    async fn changes_at(&self, place: Option<&Place>) -> Result<Batch, Error> {
        let stored = read_place(place)?;
        let mut guard = self.connection.lock().await;
        let stood = guard
            .as_ref()
            .is_some_and(|conn| conn.last_used.elapsed() >= CONNECTION_IDLE);
        if stood {
            *guard = None;
        }
        loop {
            let opened = guard.is_none();
            if opened {
                let mut session = self.connect_imap().await?;
                let all_mail = find_special(
                    &mut session,
                    |attr| matches!(attr, NameAttribute::All),
                    "[Gmail]/All Mail",
                )
                .await?;
                *guard = Some(Connection {
                    session,
                    all_mail,
                    last_used: Instant::now(),
                });
            }
            let odd = self.odd_emails();
            let result = {
                let Some(conn) = guard.as_mut() else {
                    return Err(Error::Other(
                        "the mail connection could not be kept".to_string(),
                    ));
                };
                self.changes_on(conn, stored.as_ref()).await
            };
            match result {
                Ok(batch) => {
                    if let Some(conn) = guard.as_mut() {
                        conn.last_used = Instant::now();
                    }
                    return Ok(batch);
                }
                // One more email is known to be odd, so the next try goes around it.
                Err(_) if self.odd_emails() > odd => *guard = None,
                Err(Error::Unreachable) => {
                    *guard = None;
                    if opened {
                        return Err(Error::Unreachable);
                    }
                }
                Err(err) => return Err(err),
            }
        }
    }

    fn odd_emails(&self) -> usize {
        self.odd.lock().expect("the odd emails").len()
    }

    async fn changes_on(
        &self,
        conn: &mut Connection,
        stored: Option<&State>,
    ) -> Result<Batch, Error> {
        let all_mail = conn.all_mail.clone();
        let session = &mut conn.session;
        let selected = select_named(session, &all_mail).await?;
        if let Some(state) = stored
            && state.uidvalidity != selected.uidvalidity
        {
            return Err(Error::PlaceTooOld);
        }
        if let Some(state) = stored
            && state.first.is_none()
            && state.uidnext == selected.uidnext
            && state.modseq == selected.highest_modseq
            && state.total == Some(u64::from(selected.exists))
        {
            let place = Place(
                serde_json::to_value(state)
                    .map_err(|_| Error::Other("the mail place could not be kept".to_string()))?,
            );
            return Ok(Batch {
                emails: Vec::new(),
                gone: Vec::new(),
                place,
                more: false,
                total: state.total,
            });
        }
        let mut state = match stored.cloned() {
            None => State {
                version: VERSION,
                uidvalidity: selected.uidvalidity,
                first: Some(First {
                    cursor: selected.uidnext.saturating_sub(1),
                    high: selected.uidnext.saturating_sub(1),
                    modseq: selected.highest_modseq,
                    total: Some(u64::from(selected.exists)),
                }),
                uidnext: 0,
                modseq: 0,
                known: String::new(),
                total: Some(u64::from(selected.exists)),
            },
            Some(state) if state.first.is_none() => {
                return self.incremental(session, &selected, state).await;
            }
            Some(state) => state,
        };
        let mut known = State::decode_known(&state.known).ok_or(Error::PlaceTooOld)?;
        let mut cursor = state.first.as_ref().map_or(0, |first| first.cursor);
        let mut metas: Vec<Meta> = Vec::new();
        // A big mailbox takes long, so emails that came in since the pass began go first.
        if let Some(first) = state.first.as_mut()
            && first.high.saturating_add(1) < selected.uidnext
        {
            let (low, high) = (first.high + 1, selected.uidnext - 1);
            metas = fetch_metadata(session, &format!("{low}:{high}"), None).await?;
            metas.retain(|meta| meta.uid >= low && meta.uid <= high);
            metas.sort_by_key(|meta| meta.uid);
            first.high = if metas.len() > MAX_BATCH {
                metas.truncate(MAX_BATCH);
                metas.last().map_or(high, |meta| meta.uid)
            } else {
                high
            };
        }
        let mut window = UID_WINDOW;
        while metas.len() < MAX_BATCH && cursor > 0 {
            let low = cursor.saturating_sub(window - 1).max(1);
            let set = if low == cursor {
                low.to_string()
            } else {
                format!("{low}:{cursor}")
            };
            let mut found = fetch_metadata(session, &set, None).await?;
            found.retain(|meta| meta.uid >= low && meta.uid <= cursor);
            found.sort_by_key(|meta| std::cmp::Reverse(meta.uid));
            let empty = found.is_empty();
            for meta in found {
                if metas.len() == MAX_BATCH {
                    break;
                }
                metas.push(meta);
            }
            if metas.len() == MAX_BATCH {
                cursor = metas.last().map_or(0, |meta| meta.uid.saturating_sub(1));
                break;
            }
            cursor = low.saturating_sub(1);
            window = if empty {
                (window * 2).min(4096)
            } else {
                UID_WINDOW
            };
        }
        let items: Vec<(Meta, Folder)> = metas
            .into_iter()
            .filter_map(|meta| folder_of(&meta).map(|folder| (meta, folder)))
            .collect();
        let emails = fetch_emails(session, &items, selected.uidvalidity, &self.odd).await?;
        for (meta, folder) in &items {
            known.insert(
                meta.uid,
                Known {
                    msgid: meta.msgid,
                    read: meta.is_read(),
                    folder: *folder,
                },
            );
        }
        let more = cursor > 0;
        if let Some(first) = state.first.as_mut() {
            first.cursor = cursor;
        }
        state.known = State::encode_known(&known);
        if !more && let Some(first) = state.first.take() {
            state.uidnext = first.high.saturating_add(1);
            state.modseq = first.modseq;
            state.total = first.total;
        }
        let total = state.total;
        let place = Place(
            serde_json::to_value(&state)
                .map_err(|_| Error::Other("the mail place could not be kept".to_string()))?,
        );
        Ok(Batch {
            emails,
            gone: Vec::new(),
            place,
            more,
            total,
        })
    }
}

impl Provider for Gmail {
    fn check(&self) -> BoxFuture<'_, Result<(), Error>> {
        Box::pin(async move {
            let mut session = self.connect_imap().await?;
            let _ = select_all(&mut session).await?;
            let _ = session.logout().await;
            Ok(())
        })
    }

    fn changes(&self, place: Option<&Place>) -> BoxFuture<'_, Result<Batch, Error>> {
        let place = place.cloned();
        Box::pin(async move { self.changes_at(place.as_ref()).await })
    }

    fn wait(&self, at_most: std::time::Duration) -> BoxFuture<'_, Result<(), Error>> {
        Box::pin(async move { self.wait_for_change(at_most).await })
    }

    fn send(&self, email: &Outgoing) -> BoxFuture<'_, Result<Sent, Error>> {
        let email = email.clone();
        Box::pin(async move { self.send_at(&email).await })
    }

    fn trash(&self, ids: &[String]) -> BoxFuture<'_, Result<(), Error>> {
        let ids = ids.to_vec();
        Box::pin(async move { self.trash_at(&ids).await })
    }

    fn mark_read(&self, ids: &[String], read: bool) -> BoxFuture<'_, Result<(), Error>> {
        let ids = ids.to_vec();
        Box::pin(async move { self.mark_read_at(&ids, read).await })
    }

    fn attachment(&self, fetch: &Place) -> BoxFuture<'_, Result<Vec<u8>, Error>> {
        let fetch = fetch.clone();
        Box::pin(async move { self.attachment_at(&fetch).await })
    }
}
