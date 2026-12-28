//! Moving Gmail messages to its trash and marking them read.

use async_imap::imap_proto::NameAttribute;

use super::parts::decode_part;
use super::read::{fetch_section, fetch_whole};
use super::{Gmail, ImapSession, find_special, map_imap, search_uids, select_all};
use crate::{Error, Place, raw_attachment};

#[derive(serde::Deserialize)]
struct AttachmentPlace {
    uidvalidity: u32,
    uid: u32,
    msgid: u64,
    #[serde(default)]
    section: String,
    #[serde(default)]
    encoding: String,
    /// Which attachment of the whole email this is, for an email with no part numbers.
    whole: Option<usize>,
}

impl Gmail {
    pub(super) async fn attachment_at(&self, fetch: &Place) -> Result<Vec<u8>, Error> {
        let place: AttachmentPlace =
            serde_json::from_value(fetch.0.clone()).map_err(|_| Error::PlaceTooOld)?;
        if place.whole.is_none()
            && (place.section.is_empty()
                || !place
                    .section
                    .chars()
                    .all(|ch| ch.is_ascii_digit() || ch == '.'))
        {
            return Err(Error::PlaceTooOld);
        }
        let mut session = self.connect_imap().await?;
        let selected = select_all(&mut session).await?;
        let uid = if selected.uidvalidity == place.uidvalidity && place.uid != 0 {
            place.uid
        } else {
            uid_of_msgid(&mut session, &place.msgid.to_string())
                .await?
                .ok_or_else(|| {
                    Error::Other("the attachment is no longer in the mailbox".to_string())
                })?
        };
        let mut fetched = match place.whole {
            Some(_) => fetch_whole(&mut session, &[uid]).await?,
            None => fetch_section(&mut session, &[uid], &place.section).await?,
        };
        let _ = session.logout().await;
        let raw = fetched
            .remove(&uid)
            .ok_or_else(|| Error::Other("the attachment could not be read".to_string()))?;
        match place.whole {
            Some(index) => raw_attachment(&raw, index)
                .ok_or_else(|| Error::Other("the attachment could not be read".to_string())),
            None => Ok(decode_part(&raw, &place.encoding)),
        }
    }

    pub(super) async fn trash_at(&self, ids: &[String]) -> Result<(), Error> {
        let mut session = self.connect_imap().await?;
        let _ = select_all(&mut session).await?;
        let uids = uids_for(&mut session, ids).await?;
        if !uids.is_empty() {
            let trash = find_special(
                &mut session,
                |attr| matches!(attr, NameAttribute::Trash),
                "[Gmail]/Trash",
            )
            .await?;
            session
                .uid_mv(join_uids(&uids), &trash)
                .await
                .map_err(map_imap)?;
        }
        let _ = session.logout().await;
        Ok(())
    }

    pub(super) async fn mark_read_at(&self, ids: &[String], read: bool) -> Result<(), Error> {
        let mut session = self.connect_imap().await?;
        let _ = select_all(&mut session).await?;
        let uids = uids_for(&mut session, ids).await?;
        if !uids.is_empty() {
            let operation = if read {
                "+FLAGS.SILENT"
            } else {
                "-FLAGS.SILENT"
            };
            session
                .run_command_and_check_ok(format!(
                    "UID STORE {} {operation} (\\Seen)",
                    join_uids(&uids)
                ))
                .await
                .map_err(map_imap)?;
        }
        let _ = session.logout().await;
        Ok(())
    }
}

async fn uid_of_msgid(session: &mut ImapSession, msgid: &str) -> Result<Option<u32>, Error> {
    let found = search_uids(session, &format!("X-GM-MSGID {msgid}")).await?;
    Ok(found.first().copied())
}

async fn uids_for(session: &mut ImapSession, ids: &[String]) -> Result<Vec<u32>, Error> {
    let mut uids = Vec::new();
    for id in ids {
        if id.is_empty() || !id.chars().all(|ch| ch.is_ascii_digit()) {
            continue;
        }
        if let Some(uid) = uid_of_msgid(session, id).await? {
            uids.push(uid);
        }
    }
    uids.sort_unstable();
    uids.dedup();
    Ok(uids)
}

fn join_uids(uids: &[u32]) -> String {
    uids.iter()
        .map(u32::to_string)
        .collect::<Vec<_>>()
        .join(",")
}
