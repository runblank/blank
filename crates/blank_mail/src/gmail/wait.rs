//! Waiting for Gmail to say that something in the mailbox changed.

use std::time::{Duration, Instant};

use async_imap::{
    extensions::idle::IdleResponse,
    imap_proto::{MailboxDatum, Response, Status},
};

use super::{Gmail, ImapSession, map_imap};
use crate::Error;

/// How long one IDLE hangs before it is renewed with a fresh look.
const IDLE_RENEW: Duration = Duration::from_secs(4 * 60);
/// How long a server without IDLE waits between ordinary looks.
const POLL_STEP: Duration = Duration::from_secs(30);

impl Gmail {
    pub(super) async fn wait_for_change(&self, at_most: Duration) -> Result<(), Error> {
        if at_most.is_zero() {
            return Ok(());
        }
        let deadline = Instant::now() + at_most;
        let mut session = self.connect_imap().await?;
        let _ = super::select_all(&mut session).await?;
        let capabilities = session.capabilities().await.map_err(map_imap)?;
        if !capabilities.has_str("IDLE") {
            return poll(&mut session, deadline).await;
        }
        loop {
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                let _ = session.logout().await;
                return Ok(());
            }
            let step = remaining.min(IDLE_RENEW);
            let mut handle = session.idle();
            handle.init().await.map_err(map_imap)?;
            let outcome = {
                let (waiting, _stop) = handle.wait_with_timeout(step);
                waiting.await.map_err(map_imap)?
            };
            session = handle.done().await.map_err(map_imap)?;
            let changed = match outcome {
                IdleResponse::NewData(_) => true,
                IdleResponse::Timeout | IdleResponse::ManualInterrupt => {
                    noop_changed(&mut session).await?
                }
            };
            if changed {
                let _ = session.logout().await;
                return Ok(());
            }
            if Instant::now() >= deadline {
                let _ = session.logout().await;
                return Ok(());
            }
        }
    }
}

async fn poll(session: &mut ImapSession, deadline: Instant) -> Result<(), Error> {
    loop {
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            break;
        }
        tokio::time::sleep(remaining.min(POLL_STEP)).await;
        if noop_changed(session).await? {
            break;
        }
    }
    let _ = session.logout().await;
    Ok(())
}

/// An ordinary look: sends NOOP and says whether the server mentioned a change.
async fn noop_changed(session: &mut ImapSession) -> Result<bool, Error> {
    let id = session.run_command("NOOP").await.map_err(map_imap)?;
    let mut changed = false;
    loop {
        let Some(resp) = session
            .read_response()
            .await
            .map_err(|_| Error::Unreachable)?
        else {
            return Err(Error::Unreachable);
        };
        match resp.parsed() {
            Response::MailboxData(MailboxDatum::Exists(_))
            | Response::Expunge(_)
            | Response::Fetch(..)
            | Response::Vanished { .. } => changed = true,
            Response::Done { tag, status, .. } if *tag == id => {
                if *status != Status::Ok {
                    return Err(Error::Other(
                        "the mailbox did not answer a look".to_string(),
                    ));
                }
                break;
            }
            _ => {}
        }
    }
    Ok(changed)
}
