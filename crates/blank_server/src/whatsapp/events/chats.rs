//! What happens in chats: messages from customers and from the phone of the business, how far
//! the business's own got, and the chats from before the number was connected.

use std::{path::Path, sync::Arc};

use blank_core::file_field::path_in;
use blank_db::{
    Database, WhatsAppBy, WhatsAppChat, WhatsAppMessage, WhatsAppNumber, WhatsAppReport,
    WhatsAppTaken,
};
use blank_protocol::whatsapp::Part;
use blank_whatsapp::{
    CallAnswer, Content,
    events::{Change, MessageCame, OffersSaid, OldChats, Said, Status},
};
use serde::Deserialize;
use serde_json::{Value, json};

use super::{Left, Why, number, reports};
use crate::{
    shared::Shared,
    whatsapp::{flows::answers, look, news},
};

/// How many things are taken in with one change of the database.
const TOGETHER: usize = 200;

/// The lists in a change, by Meta's names.
const MESSAGES: &str = "messages";
const ECHOES: &str = "message_echoes";
const STATUSES: &str = "statuses";
const PREFERENCES: &str = "user_preferences";

/// One thing in a change.
struct Thing<'a> {
    whole: &'a Value,
    /// The list it stands in, or the old chat it is from.
    of: Of<'a>,
    reports: Vec<WhatsAppReport>,
    /// Blank read all of it.
    read: bool,
}

#[derive(Clone, Copy)]
enum Of<'a> {
    List(&'static str),
    OldChat(&'a Value),
}

/// Takes in everything that happened in the chats of one number.
pub(super) async fn take(
    shared: &Arc<Shared>,
    db: &Database,
    change: &Change<'_>,
) -> anyhow::Result<Left> {
    let Some(id) = change.number() else {
        return Ok(vec![(change.whole.clone(), Why::Unread)]);
    };
    let Some(number) = number(db, id).await? else {
        return Ok(vec![(change.whole.clone(), Why::NotHere)]);
    };
    let value = change.value();
    let old = OldChats::all(value);
    let mut things = things(&number, value);
    things.extend(old.iter().flat_map(|piece| old_things(&number, piece)));
    let mut left = Vec::new();
    for some in things.chunks(TOGETHER) {
        for (thing, why) in together(shared, db, some).await {
            left.push((rest(change, thing), why));
        }
    }
    for piece in &old {
        progress(shared, db, (id, &number), piece).await?;
    }
    Ok(left)
}

/// What stands in the lists of a change, in the order in which it is taken in: what was said
/// before what happened to it.
fn things<'a>(number: &str, value: &'a Value) -> Vec<Thing<'a>> {
    let mut all = Vec::new();
    for list in [MESSAGES, ECHOES, STATUSES, PREFERENCES] {
        for whole in value[list].as_array().into_iter().flatten() {
            let read = match list {
                STATUSES => {
                    let status = Status::read(value, whole);
                    status.map(|status| (reports::of_status(number, status), true))
                }
                PREFERENCES => {
                    let said = OffersSaid::read(value, whole);
                    said.map(|said| (vec![reports::of_offers(number, said)], true))
                }
                _ => MessageCame::read(value, whole, list == MESSAGES).map(|came| {
                    let known = came.iter().all(is_known);
                    let came = came.into_iter();
                    let reports = came.map(|came| reports::of_message(number, came));
                    (reports.collect(), known)
                }),
            };
            all.push(Thing::new(whole, Of::List(list), read));
        }
    }
    all
}

/// The messages of one piece of the old chats.
fn old_things<'a>(number: &str, piece: &OldChats<'a>) -> Vec<Thing<'a>> {
    let messages = piece.messages().map(|old| {
        let read = old.read.map(|all| {
            let known = all.iter().all(|old| is_known(&old.came));
            let all = all.into_iter().map(|old| reports::of_old(number, old));
            (all.collect(), known)
        });
        Thing::new(old.whole, Of::OldChat(old.chat), read)
    });
    messages.collect()
}

fn is_known(came: &MessageCame) -> bool {
    !matches!(came.said, Said::Message { known: false, .. })
}

impl<'a> Thing<'a> {
    fn new(whole: &'a Value, of: Of<'a>, read: Option<(Vec<WhatsAppReport>, bool)>) -> Self {
        let (reports, read) = read.unwrap_or_default();
        Thing {
            whole,
            of,
            reports,
            read,
        }
    }
}

/// Takes in some things at once. When that fails, each is tried by itself, so that one that
/// can't be taken in doesn't hold up the others. Gives what is left, with why.
async fn together<'a, 'b>(
    shared: &Arc<Shared>,
    db: &Database,
    things: &'b [Thing<'a>],
) -> Vec<(&'b Thing<'a>, Why)> {
    let all = |things: &[Thing]| -> Vec<WhatsAppReport> {
        let reports = things.iter().flat_map(|thing| &thing.reports);
        reports.cloned().collect()
    };
    let mut left = Vec::new();
    let mut taken = match db.whatsapp_reported(all(things)).await {
        Ok(taken) => taken.into_iter(),
        Err(_) if things.len() > 1 => {
            for thing in things {
                left.extend(Box::pin(together(shared, db, std::slice::from_ref(thing))).await);
            }
            return left;
        }
        Err(error) => {
            let reason = error.root_cause().to_string();
            tracing::warn!(reason, "something Meta sent could not be taken in");
            return things.iter().map(|thing| (thing, Why::Failed)).collect();
        }
    };
    for thing in things {
        let mut why = (!thing.read).then_some(Why::Unread);
        for taken in taken.by_ref().take(thing.reports.len()) {
            why = why.max(follow(shared, db, taken).await);
        }
        left.extend(why.map(|why| (thing, why)));
    }
    left
}

/// Does what follows once something is taken in, and gives why it has to come again.
async fn follow(shared: &Arc<Shared>, db: &Database, taken: WhatsAppTaken) -> Option<Why> {
    let chats = [Part::Chats, Part::Messages];
    match taken {
        WhatsAppTaken::Unknown => return Some(Why::NotHere),
        WhatsAppTaken::Same => {}
        WhatsAppTaken::Changed(chat) => news::changed(shared, &chats, Some(&chat)),
        WhatsAppTaken::Voicemail => shared.whatsapp.files.notify_one(),
        WhatsAppTaken::Moved(message) => {
            news::changed(shared, &chats, Some(&message.chat));
            if message.campaign.is_some() {
                news::changed(shared, &[Part::Campaigns], None);
                shared.whatsapp.campaigns.wake();
            }
        }
        WhatsAppTaken::TakenBack(chat, file) => {
            news::changed(shared, &chats, Some(&chat));
            if let (Some(folder), Some(file)) = (shared.folder(), file) {
                forget_file(folder, &file);
            }
        }
        WhatsAppTaken::Came(message) => {
            shared.whatsapp.files.notify_one();
            // The windows look once it stands as it stays, such as in the words of a flow.
            let why = sets_off(shared, db, &message).await;
            news::changed(shared, &chats, Some(&message.chat));
            news::changed(shared, &[Part::Standing], None);
            if message.from_customer {
                // It can be the answer to a campaign.
                news::changed(shared, &[Part::Campaigns], None);
            }
            return why;
        }
        WhatsAppTaken::Again(message) => return sets_off(shared, db, &message).await,
    }
    None
}

/// What a message that came in sets off besides, by what it holds. Each part of WhatsApp that
/// has something to do with one has its line here. Meta can tell the same message twice, and
/// then this runs twice.
async fn sets_off(shared: &Arc<Shared>, db: &Database, message: &WhatsAppMessage) -> Option<Why> {
    let done = match message.kind.as_str() {
        "call_permission" if message.from_customer => may_call(db, message).await,
        "flow_answer" if message.from_customer => answers::came(shared, db, message).await,
        "text" if message.from_customer => db.whatsapp_through_link(&message.id).await,
        _ => Ok(()),
    };
    done.is_err().then_some(Why::Failed)
}

/// The customer said whether they may be called, and until when.
async fn may_call(db: &Database, message: &WhatsAppMessage) -> anyhow::Result<()> {
    let content = Value::Object(message.content.0.clone());
    let Ok(Content::CallPermission { answer, .. }) = Content::deserialize(content) else {
        return Ok(());
    };
    let until = match answer {
        CallAnswer::Always => Some(i64::MAX),
        CallAnswer::Until { at } => Some(at),
        CallAnswer::No => None,
        CallAnswer::Waiting => return Ok(()),
    };
    let at = message.at;
    db.change_whatsapp_row::<WhatsAppChat>(WhatsAppBy::Blank, &[&message.chat], move |chat| {
        if chat.asked_to_call_at.is_none_or(|asked| asked <= at) {
            chat.may_call_until = until;
        }
    })
    .await
    .map(drop)
}

/// Removes the file of a message that was taken back, with its own folder.
fn forget_file(workspace: &Path, file: &str) {
    let Some(path) = path_in(workspace, file) else {
        return;
    };
    let gone = std::fs::remove_file(&path);
    if gone.is_ok()
        && let Some(folder) = path.parent()
    {
        // It stays when something else lies in it.
        let _ = std::fs::remove_dir(folder);
    }
}

/// How much of the old chats is here. Once all of them are, or none come, the number has no
/// such figure any more, and a piece that comes late doesn't give it one again.
async fn progress(
    shared: &Arc<Shared>,
    db: &Database,
    (id, number): (&str, &str),
    piece: &OldChats<'_>,
) -> anyhow::Result<()> {
    if piece.declined || piece.percent >= 100 {
        return look::no_old_chats(shared, id).await;
    }
    let percent = i16::from(piece.percent);
    db.change_whatsapp_row::<WhatsAppNumber>(WhatsAppBy::Blank, &[number], move |number| {
        number.history_percent = number.history_percent.map(|known| known.max(percent));
    })
    .await?;
    news::changed(shared, &[Part::Standing, Part::Number], None);
    Ok(())
}

/// A change with only this thing in it.
fn rest(change: &Change<'_>, thing: &Thing<'_>) -> Value {
    let mut value = change.value().clone();
    if let Some(value) = value.as_object_mut() {
        for list in [MESSAGES, ECHOES, STATUSES, PREFERENCES, "history"] {
            value.remove(list);
        }
    }
    match thing.of {
        Of::List(list) => value[list] = json!([thing.whole]),
        Of::OldChat(chat) => {
            let chat = json!({
                "id": chat["id"],
                "context": chat["context"],
                "messages": [thing.whole],
            });
            value["history"] = json!([{ "threads": [chat] }]);
        }
    }
    json!({ "field": change.field, "value": value })
}
