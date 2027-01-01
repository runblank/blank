//! Writing to somebody without a template although they haven't written for 24 hours. Meta
//! lets only large accounts do that, and only as long as what they write is no offer.

use std::sync::Arc;

use anyhow::Context;
use blank_db::{Database, WhatsAppAccount, WhatsAppBy, WhatsAppNumber, WhatsAppTemplate};
use blank_protocol::whatsapp::Part;
use blank_whatsapp::{Content, WithoutTemplate, refusals::ONE_DAY, rules::text::length};
use serde_json::{Map, Value};

use crate::{
    shared::{Shared, unix_secs},
    whatsapp::{meta::MetaNo, news, templates::copy},
};

/// Meta trusts accounts that can write to this many people a day.
const TRUSTED_FROM: i32 = 100_000;

/// The longest message Meta makes a template of.
const LONGEST: usize = 1_024;

/// Meta's numbers for a business that can't do it now: too many of its messages were offers.
const OVER: [i64; 2] = [131_064, 139_200];

/// Meta's number for something wrong in what it was asked, and its name for writing like this.
/// Together they say that the account can't do it at all.
const WRONG: i64 = 100;
const NAME: &str = "Direct Send";

/// Whether a number may do that now.
pub(in crate::whatsapp) fn allowed(
    account: Option<&WhatsAppAccount>,
    number: &WhatsAppNumber,
    now: i64,
) -> bool {
    let over = |until: Option<i64>| until.is_none_or(|until| until <= now);
    number.people_a_day.is_none_or(|most| most >= TRUSTED_FROM)
        && account.is_some_and(|account| {
            over(account.without_template_stopped_until) && over(account.templates_stopped_until)
        })
}

/// Whether Meta takes this message like that. Everything else needs a template.
pub(in crate::whatsapp) fn takes(content: &Content) -> bool {
    match content {
        Content::Text { text }
        | Content::Buttons { text, .. }
        | Content::Link { text, .. }
        | Content::CallButton { text, .. } => length(text) <= LONGEST,
        _ => false,
    }
}

/// Makes a message one that goes out without a template. Meta shows no picture of a page then.
pub(in crate::whatsapp) fn mark(body: &mut Map<String, Value>) {
    body.insert("category".into(), "utility".into());
    if let Some(text) = body.get_mut("text").and_then(Value::as_object_mut) {
        text.remove("preview_url");
    }
}

/// Whether Meta's no says that the business can't do that now.
pub(in crate::whatsapp) fn is_over(no: &MetaNo) -> bool {
    OVER.contains(&no.number) || no.number == WRONG && no.detail.contains(NAME)
}

/// Meta didn't take such a message, and its news of why may still be on the way.
pub(in crate::whatsapp) async fn over(shared: &Arc<Shared>, db: &Database, account: &str) {
    let now = unix_secs() as i64;
    let said = WithoutTemplate::Stopped {
        until: now + ONE_DAY,
    };
    if let Err(error) = heard(db, account, now, said).await {
        tracing::warn!(reason = %format!("{error:#}"), "the end of writing freely was not kept");
    }
    news::changed(shared, &[Part::Chats], None);
}

/// Takes in what Meta says about it.
pub(in crate::whatsapp) async fn heard(
    db: &Database,
    account: &str,
    at: i64,
    said: WithoutTemplate,
) -> anyhow::Result<()> {
    let change = move |row: &mut WhatsAppAccount| take_in(row, at, said);
    let changed = db.change_whatsapp_row(WhatsAppBy::Blank, &[account], change);
    changed.await.map(drop)
}

/// Meta read messages that were written without a template as offers. It names them by the
/// template it made of them. Gives whether Blank knows what is meant.
pub(in crate::whatsapp) async fn read_as_offer(
    shared: &Arc<Shared>,
    template: &str,
) -> anyhow::Result<bool> {
    let db = shared.database().context("the workspace is not open")?;
    let own = db.whatsapp_row_of_meta::<WhatsAppTemplate>(WhatsAppBy::Blank, template);
    if let Some(account) = own
        .await?
        .and(db.whatsapp_account(WhatsAppBy::Blank).await?)
    {
        copy::one(shared, &db, &account.id, template).await?;
        return Ok(true);
    }
    let chats = db.whatsapp_read_as_offer(template).await?;
    for chat in &chats {
        news::changed(shared, &[Part::Chats], Some(chat));
    }
    Ok(!chats.is_empty())
}

/// Meta's news can come late, twice or in the wrong order. What it told last counts.
fn take_in(row: &mut WhatsAppAccount, at: i64, said: WithoutTemplate) {
    if row.without_template_told_at.is_some_and(|told| told > at) {
        return;
    }
    row.without_template_told_at = Some(at);
    match said {
        WithoutTemplate::Warned => row.without_template_warned_at = Some(at),
        WithoutTemplate::Stopped { until } => row.without_template_stopped_until = Some(until),
        WithoutTemplate::Allowed => {
            row.without_template_warned_at = None;
            row.without_template_stopped_until = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_meta_told_last_counts() {
        let until = 9_000;
        let news = [
            (10, WithoutTemplate::Warned),
            (20, WithoutTemplate::Stopped { until }),
            (30, WithoutTemplate::Allowed),
            (40, WithoutTemplate::Warned),
        ];
        let hear = |order: &[usize]| {
            let mut row = WhatsAppAccount::default();
            for place in order {
                take_in(&mut row, news[*place].0, news[*place].1);
            }
            let stopped = row.without_template_stopped_until;
            (stopped, row.without_template_warned_at)
        };
        assert_eq!(hear(&[0, 1]), (Some(until), Some(10)));
        assert_eq!(hear(&[0, 1, 2]), (None, None));
        assert_eq!(hear(&[0, 2, 1, 1]), (None, None));
        assert_eq!(hear(&[0, 1, 2, 3]), (None, Some(40)));
        assert_eq!(hear(&[2, 0, 3, 1]), (None, Some(40)));
    }
}
