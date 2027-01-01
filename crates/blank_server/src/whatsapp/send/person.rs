//! Blocks and unblocks somebody, and keeps that they are still the same person after their
//! security code changed.

use blank_db::{Stored, WhatsAppBy, WhatsAppChat, WhatsAppMessage};
use blank_protocol::whatsapp::Part;
use blank_whatsapp::{
    ChangePerson, Content, Done, PersonAction, Refusal, SystemNews,
    refusals::chats::too_late_to_block,
};
use reqwest::Method;
use serde_json::{Value, json};

use super::{
    ask_number,
    stands::Stands,
    whom::{Whom, no_chat},
};
use crate::whatsapp::{
    account,
    functions::{Answer, By, Came, Step, Work, broke, not_allowed, nothing_stops},
    meta::MetaError,
    news,
};

/// Meta's number for somebody who didn't write in the last 24 hours.
const TOO_LATE: i64 = 131_047;

pub(in crate::whatsapp) async fn change_person(
    work: &Work,
    with: ChangePerson,
    step: Step,
) -> Answer<ChangePerson> {
    let whom = Whom::find(work, &with.chat, None).await;
    let whom = whom.map_err(|wrong| wrong.into_iter().map(at_chat).collect::<Vec<_>>())?;
    let stands = Stands::now(work).await?;
    let (chat, action) = (&whom.chat, with.action);
    if chat.is_group || chat.id.is_empty() {
        return Err(vec![no_chat("chat")]);
    }
    let needed = match action {
        PersonAction::Block => chat.blocked_at.is_none(),
        PersonAction::Unblock => chat.blocked_at.is_some(),
        PersonAction::SamePerson => chat.code_changed_at.is_some(),
    };
    let mut wrong = Vec::new();
    if action == PersonAction::Block && needed && !stands.open(chat) {
        wrong.push(too_late_to_block());
    }
    let number = &whom.number;
    if action != PersonAction::SamePerson {
        wrong.extend(account::disconnected(number, &stands.clock));
    }
    let warned = nothing_stops(wrong)?;
    if step == Step::Check {
        return Ok((Came::Would(json!(with)), warned));
    }
    if !needed {
        return Ok((Came::Done(Done {}), warned));
    }

    // It is written first, so that Postgres says no before Meta hears of it.
    let (before, now) = ((chat.blocked_at, chat.code_changed_at), stands.now);
    let change = move |chat: &mut WhatsAppChat| match action {
        PersonAction::Block => chat.blocked_at = Some(now),
        PersonAction::Unblock => chat.blocked_at = None,
        PersonAction::SamePerson => chat.code_changed_at = None,
    };
    let (by, key) = (WhatsAppBy::Person, [chat.id.as_str()]);
    let changed = work.db.change_whatsapp_row(by, &key, change).await;
    changed.map_err(broke)?.ok_or_else(not_allowed)?;
    if let Err(no) = tell_meta(work, &whom, action).await {
        let back = move |chat: &mut WhatsAppChat| {
            (chat.blocked_at, chat.code_changed_at) = before;
        };
        let back = work.db.change_whatsapp_row(WhatsAppBy::Blank, &key, back);
        back.await.map_err(broke)?;
        return Err(vec![match &no {
            MetaError::No(no) if no.number == TOO_LATE => too_late_to_block(),
            no => no.refusal(),
        }]);
    }
    write_down(work, &whom, action).await?;
    let parts = [Part::Messages, Part::Chats];
    news::changed(&work.shared, &parts, Some(&chat.id));
    Ok((Came::Done(Done {}), warned))
}

/// The field is called differently here than where somebody is written to.
fn at_chat(wrong: Refusal) -> Refusal {
    let at = wrong.at.as_ref().map(|_| "chat".to_string());
    Refusal { at, ..wrong }
}

/// Whom a number blocked is kept at Meta. Of the security code Meta hears nothing.
async fn tell_meta(work: &Work, whom: &Whom, action: PersonAction) -> Result<(), MetaError> {
    let method = match action {
        PersonAction::Block => Method::POST,
        PersonAction::Unblock => Method::DELETE,
        PersonAction::SamePerson => return Ok(()),
    };
    let who = match (&whom.chat.phone, &whom.chat.meta_id) {
        (Some(phone), _) => json!({ "user": phone }),
        (None, id) => json!({ "user_id": id }),
    };
    let said = json!({ "messaging_product": "whatsapp", "block_users": [who] });
    ask_number(&work.shared, &whom.number, method, "block_users", &said).await?;
    Ok(())
}

/// A line in the chat says what happened and when.
async fn write_down(work: &Work, whom: &Whom, action: PersonAction) -> Result<(), Vec<Refusal>> {
    let news = match action {
        PersonAction::Block => SystemNews::Blocked,
        PersonAction::Unblock => SystemNews::Unblocked,
        PersonAction::SamePerson => SystemNews::SamePerson,
    };
    let line = WhatsAppMessage {
        sent_by: work.name().await,
        login: Some(work.person.login().to_string()),
        by_agent: work.by != By::Hand,
        ..line(&whom.chat, news)
    };
    let added = work.db.add_whatsapp_row(WhatsAppBy::Blank, line).await;
    added.map(drop).map_err(broke)
}

/// A line of a chat that is no message.
pub(super) fn line(chat: &WhatsAppChat, news: SystemNews) -> WhatsAppMessage {
    news_line(&chat.id, &chat.number, &Content::System(news))
}

/// The same for anything that stands in a chat and that nobody wrote.
pub(super) fn news_line(chat: &str, number: &str, content: &Content) -> WhatsAppMessage {
    let holds = match serde_json::to_value(content) {
        Ok(Value::Object(holds)) => holds,
        _ => serde_json::Map::new(),
    };
    WhatsAppMessage {
        chat: chat.to_string(),
        number: number.to_string(),
        // Only what goes out to them has a state.
        from_customer: true,
        kind: content.kind().to_string(),
        content: Stored(holds),
        ..WhatsAppMessage::default()
    }
}
