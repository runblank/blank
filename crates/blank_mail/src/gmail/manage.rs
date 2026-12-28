//! Moving Gmail messages to its trash and marking them read.

use async_imap::imap_proto::NameAttribute;

use super::{Gmail, ImapSession, find_special, map_imap, search_uids, select_all};
use crate::Error;

impl Gmail {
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
