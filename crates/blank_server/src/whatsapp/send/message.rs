//! Sends one message to one person or one group.

use blank_db::{WhatsAppBy, WhatsAppMessage};
use blank_whatsapp::{
    Content, Refusal, SendMessage, Sent, refusals::chats::calls_on_the_phone,
    rules::place::NOT_A_PLACE,
};
use serde_json::json;

use super::{
    add,
    draft::{Draft, point_of},
    put,
    stands::Stands,
    whom::Whom,
};
use crate::whatsapp::functions::{Answer, Came, Step, Work, broke, nothing_stops};

/// The longest text at the top of a message, which the name of the business stands in.
const LONGEST_HEADER: usize = 60;

/// Meta takes nothing else there.
pub(super) const IN_A_GROUP: &str = "In a group you can only send text, files and templates.";

pub(in crate::whatsapp) async fn send_message(
    work: &Work,
    with: SendMessage,
    step: Step,
) -> Answer<SendMessage> {
    let whom = Whom::find(work, &with.to, with.from.as_deref()).await?;
    let stands = Stands::now(work).await?;
    let mark = put::mark(
        &whom,
        &(&with.text, &with.add, &with.content, &with.reply_to),
    );
    let mut found = stands.in_the_way(&whom);
    found.extend(work.shared.whatsapp.sent.knows(work, mark));
    found.extend(wrong_answer(work, &whom, with.reply_to.as_deref()).await?);
    let business = stands.account.as_ref().map(|account| &*account.business);
    let drafts = match drafts(work, &with, business.unwrap_or(&whom.number.name)).await {
        Ok(drafts) => drafts,
        Err(wrong) => {
            found.extend(stands.only_a_template(&whom, &[]));
            found.extend(wrong);
            return Err(found);
        }
    };
    let contents = drafts.iter().map(|draft| &draft.content);
    found.extend(stands.only_a_template(&whom, &contents.clone().collect::<Vec<_>>()));
    found.extend(
        contents
            .clone()
            .filter_map(|content| doesnt_fit(&whom, content)),
    );
    let warned = nothing_stops(found)?;
    if step == Step::Check {
        let contents: Vec<&Content> = contents.collect();
        let would = json!({
            "to": whom.name(),
            "number": whom.number.name,
            "messages": contents,
        });
        return Ok((Came::Would(would), warned));
    }

    work.shared.whatsapp.sent.take(work, mark)?;
    let sent = send(work, &whom, drafts, with.reply_to).await;
    if sent.is_err() {
        work.shared.whatsapp.sent.forget(work, mark);
    }
    let (row, more) = put::stands(work, sent?).await?;
    let gives = Sent {
        message: row.id,
        state: row.state.unwrap_or_default(),
    };
    Ok((Came::Done(gives), warned.into_iter().chain(more).collect()))
}

/// The messages this becomes, looked at whole: everything wrong with any of them comes back.
async fn drafts(
    work: &Work,
    with: &SendMessage,
    business: &str,
) -> Result<Vec<Draft>, Vec<Refusal>> {
    if let Some(content) = &with.content {
        return Ok(vec![Draft::of(work, content.as_ref().clone()).await?]);
    }
    let business: String = business.chars().take(LONGEST_HEADER).collect();
    let (mut drafts, mut wrong) = (Vec::new(), Vec::new());
    for added in add::messages(with.text.clone(), with.add.clone(), &business)? {
        let mut content = added.content.clone();
        if let (Content::Location(place), Some(map)) = (&mut content, &added.map) {
            let Some(point) = point_of(map).await else {
                wrong.push(Refusal::at("add.location.link", NOT_A_PLACE));
                continue;
            };
            (place.latitude, place.longitude) = point;
        }
        match Draft::of(work, content).await {
            Ok(draft) => drafts.push(draft),
            Err(more) => wrong.extend(more.into_iter().map(|wrong| added.at(wrong))),
        }
    }
    if wrong.is_empty() {
        Ok(drafts)
    } else {
        Err(wrong)
    }
}

/// The message this answers has to be one of the same chat that Meta knows.
async fn wrong_answer(
    work: &Work,
    whom: &Whom,
    answers: Option<&str>,
) -> Result<Option<Refusal>, Vec<Refusal>> {
    let Some(id) = answers else {
        return Ok(None);
    };
    let row = work
        .db
        .whatsapp_row::<WhatsAppMessage>(WhatsAppBy::Person, &[id]);
    let row = row.await.map_err(broke)?;
    let known = row.is_some_and(|row| row.chat == whom.chat.id && row.meta_id.is_some());
    Ok((!known).then(|| no_message("reply_to")))
}

pub(super) fn no_message(at: &str) -> Refusal {
    Refusal::at(at, "There is no message with this id.")
}

/// What can't go to a group, or from a number whose calls ring on a phone.
fn doesnt_fit(whom: &Whom, content: &Content) -> Option<Refusal> {
    let everywhere = matches!(
        content,
        Content::Text { .. }
            | Content::Photo { .. }
            | Content::Video { .. }
            | Content::Document { .. }
            | Content::Sticker { .. }
            | Content::Voice { .. }
    );
    if whom.chat.is_group && !everywhere {
        return Some(Refusal::at("add", IN_A_GROUP));
    }
    let calls = matches!(content, Content::CallButton { .. });
    (calls && whom.number.on_phone).then(calls_on_the_phone)
}

/// Keeps the files, and then puts the messages into the chat. Gives the first one.
async fn send(
    work: &Work,
    whom: &Whom,
    drafts: Vec<Draft>,
    answers: Option<String>,
) -> Result<WhatsAppMessage, Vec<Refusal>> {
    let mut contents = Vec::new();
    for draft in drafts {
        contents.push(draft.keep_files(work).await?);
    }
    let rows = put::put(work, whom, contents, |row| row.answers = answers.clone()).await?;
    let first = rows.into_iter().next();
    first.ok_or_else(|| broke(anyhow::anyhow!("a message that was added")))
}
