//! How the numbers of an account stand after Meta told something about it. Most of what Meta
//! tells only says that something changed, so Meta is asked how things stand now.

use std::sync::Arc;

use blank_db::{Database, WhatsAppAccount, WhatsAppBy, WhatsAppNumber};

use super::{
    look,
    meta::{Meta, MetaError},
};
use crate::shared::{Shared, unix_secs};

/// Why a number on a phone stopped working here, in the words of the screens.
pub(super) const PHONE_UNUSED: &str = "nobody opened WhatsApp Business on its phone for two weeks";

/// A lock Meta doesn't speak of any more is over when it is older than this.
const LOCK_SHOWS: i64 = 60 * 60;

/// When Meta told that numbers stopped working here, and what it said about why.
#[derive(Clone, Copy)]
pub(super) struct Left {
    at: i64,
    phone_unused: bool,
}

/// How a number stands that Meta still reaches Blank for.
fn stands(row: &mut WhatsAppNumber, account: &WhatsAppAccount, now: i64) {
    let stopped = account.stopped_until.filter(|until| *until > now);
    let (state, since) = match (account.locked_at, stopped) {
        (Some(at), _) => ("locked", at),
        (None, Some(_)) => ("stopped", now),
        (None, None) => ("working", now),
    };
    if row.state != state {
        row.state = state.to_string();
        row.state_at = since;
    }
    row.stopped_until = stopped;
    row.stopped_why = stopped.and(account.stopped_why.clone());
}

/// Asks Meta how the account and each of its numbers stand, and keeps it. Gives whether any
/// number isn't reached any more.
pub(super) async fn look_again(
    shared: &Arc<Shared>,
    db: &Database,
    account: &str,
    left: Option<Left>,
) -> anyhow::Result<bool> {
    let later = |_: MetaError| anyhow::anyhow!("Meta did not say how an account stands");
    let meta = match Meta::of(shared, account) {
        Ok(meta) => Some(meta),
        Err(MetaError::NoKey) => None,
        Err(error) => return Err(later(error)),
    };
    let at_meta = match &meta {
        Some(meta) => look::reached(look::account(meta, account).await).map_err(later)?,
        None => None,
    };
    if let Some(at_meta) = &at_meta {
        look::keep_account(db, at_meta).await?;
    }
    let by = WhatsAppBy::Blank;
    let now = unix_secs() as i64;
    let can_send = at_meta.as_ref().is_some_and(|at_meta| at_meta.can_send);
    let kept = db.change_whatsapp_row::<WhatsAppAccount>(by, &[account], move |row| {
        // The news that a lock is over can get lost.
        if can_send && row.locked_at.is_some_and(|at| at < now - LOCK_SHOWS) {
            row.locked_at = None;
        }
    });
    let Some(kept) = kept.await? else {
        return Ok(false);
    };
    let mut any_left = false;
    for number in db.whatsapp_numbers(by).await? {
        if number.account_id.as_deref() != Some(account) {
            continue;
        }
        let found = match (&meta, &at_meta, &number.meta_id) {
            (Some(meta), Some(_), Some(id)) => look::number(meta, id).await.map_err(later)?,
            _ => None,
        };
        let found = found.filter(|found| found.works);
        any_left |= found.is_none();
        let kept = kept.clone();
        let changed =
            db.change_whatsapp_row::<WhatsAppNumber>(by, &[&number.name], move |row| match found {
                Some(found) => {
                    look::fill(row, &found);
                    stands(row, &kept, now);
                }
                None => no_longer_reached(row, left, now),
            });
        changed.await?;
    }
    Ok(any_left)
}

/// Keeps that a number no longer works here, since when, and why when Meta told it.
fn no_longer_reached(row: &mut WhatsAppNumber, left: Option<Left>, now: i64) {
    if row.state != "disconnected" {
        row.state = "disconnected".to_string();
        row.state_at = left.map_or(now, |left| left.at.min(now));
        row.stopped_until = None;
        row.stopped_why = None;
        row.history_percent = None;
    }
    if row.on_phone && left.is_some_and(|left| left.phone_unused) {
        row.stopped_why = Some(PHONE_UNUSED.to_string());
    }
}
