//! What makes people write: links with their QR codes, what a new chat with a number shows,
//! greetings for ads, and links where people sign up for offers.

use blank_db::{WhatsAppAccount, WhatsAppBy, WhatsAppLink, WhatsAppLinks, WhatsAppNumber};
use blank_whatsapp::Refusal;

use super::{
    functions::{By, Work, broke, not_allowed},
    meta::MetaError,
};
use crate::shared::unix_secs;

mod code;
pub(super) mod greetings;
mod link;
pub(super) mod new_chat;
mod signup;

pub(super) use greetings::save_ad_greeting;
pub(super) use link::{remove_link, save_link};
pub(super) use new_chat::set_new_chat;
pub(super) use signup::save_signup_link;

/// What stands under a name in one of the lists.
struct Found {
    /// The one that is changed, and nothing when a new one is made.
    row: Option<WhatsAppLink>,
    /// Another one has the name.
    taken: bool,
}

impl Found {
    /// A form says which one it changes. An agent changes the one that has the name.
    async fn look(
        work: &Work,
        of: WhatsAppLinks,
        name: &str,
        was: Option<&str>,
    ) -> Result<Found, Vec<Refusal>> {
        let by_agent = matches!(work.by, By::Agent { .. });
        let row = match was.or(by_agent.then_some(name)) {
            Some(changed) => named(work, WhatsAppBy::Person, of, changed).await?,
            None => None,
        };
        if let (Some(was), None) = (was, &row) {
            return Err(vec![Refusal::new(format!("There is no link {was}."))]);
        }
        let there = named(work, WhatsAppBy::Blank, of, name).await?;
        let same = |there: &WhatsAppLink| row.as_ref().is_some_and(|row| row.place == there.place);
        let taken = there.is_some_and(|there| !same(&there));
        Ok(Found { row, taken })
    }
}

async fn named(
    work: &Work,
    by: WhatsAppBy,
    of: WhatsAppLinks,
    name: &str,
) -> Result<Option<WhatsAppLink>, Vec<Refusal>> {
    let found = work.db.whatsapp_link_named(by, of, name);
    found.await.map_err(broke)
}

/// The number with this name, as the person sees it.
pub(super) async fn number(work: &Work, name: &str) -> Result<WhatsAppNumber, Vec<Refusal>> {
    let found = work.db.whatsapp_row(WhatsAppBy::Person, &[name]);
    found.await.map_err(broke)?.ok_or_else(|| {
        let why = format!("There is no number {name}.");
        vec![Refusal::at("number", why)]
    })
}

/// The account that the links belong to at Meta.
async fn account(work: &Work) -> Result<WhatsAppAccount, Vec<Refusal>> {
    let account = work.db.whatsapp_account(WhatsAppBy::Blank);
    let account = account.await.map_err(broke)?;
    account.ok_or_else(|| vec![MetaError::NoKey.refusal()])
}

/// Puts a link into the list that Meta has just made. When that fails, Meta forgets it, because
/// nobody would know of it.
async fn add(
    work: &Work,
    row: WhatsAppLink,
    forget: impl Future<Output = Result<(), MetaError>>,
) -> Result<WhatsAppLink, Vec<Refusal>> {
    let added = work.db.add_whatsapp_row(WhatsAppBy::Person, row);
    let added = added.await.map_err(broke);
    if added.is_err() && forget.await.is_err() {
        tracing::info!("a link that isn't in the list stays at Meta");
    }
    added
}

/// Changes a link here and then at Meta, and puts it back when Meta says no. It is written here
/// first, so that Postgres says no before anybody sees anything of it. `at_meta` begins only
/// then, and gives the link as it stands there.
async fn change(
    work: &Work,
    before: WhatsAppLink,
    after: &WhatsAppLink,
    at_meta: impl Future<Output = Result<WhatsAppLink, Vec<Refusal>>>,
) -> Result<WhatsAppLink, Vec<Refusal>> {
    if !put(work, WhatsAppBy::Person, after.clone()).await? {
        return Err(not_allowed());
    }
    let (row, came) = match at_meta.await {
        Ok(row) if row == *after => return Ok(row),
        Ok(row) => (row.clone(), Ok(row)),
        Err(no) => (before, Err(no)),
    };
    put(work, WhatsAppBy::Blank, row).await?;
    came
}

/// Puts a link over the one that is there, and leaves the people who were counted meanwhile.
async fn put(work: &Work, by: WhatsAppBy, row: WhatsAppLink) -> Result<bool, Vec<Refusal>> {
    let place = row.place.to_string();
    let over = move |kept: &mut WhatsAppLink| {
        *kept = WhatsAppLink {
            opened: kept.opened,
            signed_up: kept.signed_up,
            ..row
        };
    };
    let put = work.db.change_whatsapp_row(by, &[&place], over);
    Ok(put.await.map_err(broke)?.is_some())
}

fn now() -> i64 {
    unix_secs() as i64
}
