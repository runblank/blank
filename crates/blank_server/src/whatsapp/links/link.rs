//! Links that open a chat or a call. Meta makes the ones that open a chat, so that their first
//! message can change while what is printed stays. The others carry the number itself.

use blank_db::{WhatsAppBy, WhatsAppLink, WhatsAppLinks, WhatsAppNumber};
use blank_protocol::whatsapp::Part;
use blank_whatsapp::{
    Done, LinkKind, LinkOpens, Refusal, RemoveLink, SaveLink, digits,
    refusals::{chats::calls_on_the_phone, none_named},
    rules::links::{MOST_LINKS, check_link, too_many_links},
};
use reqwest::Method;
use serde_json::json;

use super::{Found, add, change, code, greetings, named, now, number};
use crate::whatsapp::{
    functions::{Answer, Came, Step, Work, broke, not_allowed, nothing_stops},
    may,
    meta::MetaError,
    news,
    save_number::at_meta,
};

/// Meta's number for something that it can't do with what it was given.
const WRONG: i64 = 100;

pub(in crate::whatsapp) async fn save_link(
    work: &Work,
    with: SaveLink,
    step: Step,
) -> Answer<SaveLink> {
    let number = number(work, &with.number).await?;
    let with = SaveLink {
        name: with.name.trim().to_string(),
        first_message: match with.opens {
            LinkOpens::Chat => with.first_message.trim().to_string(),
            LinkOpens::Call => String::new(),
        },
        ..with
    };
    let kind = match with.opens {
        LinkOpens::Chat => "chat",
        LinkOpens::Call => "call",
    };
    let of = WhatsAppLinks::Open;
    let found = Found::look(work, of, &with.name, with.was.as_deref()).await?;
    // What is printed leads to the same number for good, and opens the same.
    let another =
        |row: &WhatsAppLink| row.kind != kind || row.number.as_ref() != Some(&number.name);
    let taken = found.taken || found.row.as_ref().is_some_and(another);
    let mut wrong = check_link(&with, taken);
    if found.row.is_none() {
        let chat = with.opens == LinkOpens::Chat;
        if !chat && number.on_phone {
            wrong.push(Refusal {
                at: Some("opens".to_string()),
                ..calls_on_the_phone().next("a link that opens a chat")
            });
        }
        let links = work.db.whatsapp_chat_links(&number.name);
        if chat && links.await.map_err(broke)? >= MOST_LINKS {
            wrong.push(too_many_links(&number.name));
        }
    }
    let warned = nothing_stops(wrong)?;
    if step == Step::Check {
        return Ok((Came::Would(json!(with)), warned));
    }

    let after = WhatsAppLink {
        kind: kind.to_string(),
        name: with.name,
        number: Some(number.name.clone()),
        text: with.first_message,
        is_on: true,
        edited_at: now(),
        ..found.row.clone().unwrap_or_default()
    };
    let row = match found.row {
        Some(before) => {
            let same = before.text == after.text;
            let told = async {
                match same {
                    true => Ok(after.clone()),
                    false => addressed(work, &number, after.clone()).await,
                }
            };
            change(work, before, &after, told).await?
        }
        None => {
            may::add(&work.db, after.clone()).await?;
            let row = addressed(work, &number, after).await?;
            let forget = forget(work, &number, &row);
            add(work, row.clone(), forget).await?
        }
    };
    let saved = code::keep(work, &row).await;
    news::changed(&work.shared, &[Part::Links, Part::Standing], None);
    Ok((Came::Done(saved), warned))
}

/// Gives a link its address. Meta makes one for a first message, or changes the message of the
/// one it has.
async fn addressed(
    work: &Work,
    number: &WhatsAppNumber,
    row: WhatsAppLink,
) -> Result<WhatsAppLink, Vec<Refusal>> {
    let phone = digits(&number.phone);
    let at = |address: String, code: Option<String>| WhatsAppLink {
        address: Some(address),
        meta_id: code,
        ..row.clone()
    };
    if row.kind == "call" {
        return Ok(at(format!("https://wa.me/call/{phone}"), None));
    }
    let mut with = json!({ "prefilled_message": row.text });
    if let Some(code) = &row.meta_id {
        with["code"] = code.as_str().into();
    }
    let told = async {
        let (meta, id) = at_meta(work, number)?;
        let path = format!("{id}/message_qrdls");
        let said = meta.ask(Method::POST, &path, &with).await?;
        let code = said["code"].as_str().ok_or(MetaError::NoAnswer)?;
        let address = match said["deep_link_url"].as_str() {
            Some(address) => address.to_string(),
            None => format!("https://wa.me/message/{code}"),
        };
        Ok(at(address, Some(code.to_string())))
    };
    match told.await {
        // Meta may want a first message. Without one, the number itself opens the same chat.
        Err(MetaError::No(no))
            if no.number == WRONG && row.text.is_empty() && row.meta_id.is_none() =>
        {
            Ok(at(format!("https://wa.me/{phone}"), None))
        }
        told => told.map_err(|no| vec![no.refusal()]),
    }
}

/// Meta forgets a link, so that it and its printed code stop working. One that Meta no longer
/// has is fine too.
async fn forget(work: &Work, number: &WhatsAppNumber, row: &WhatsAppLink) -> Result<(), MetaError> {
    let Some(code) = &row.meta_id else {
        return Ok(());
    };
    let (meta, id) = at_meta(work, number)?;
    let path = format!("{id}/message_qrdls/{code}");
    let Err(no) = meta.ask(Method::DELETE, &path, &json!({})).await else {
        return Ok(());
    };
    let left = meta.ask(Method::GET, &path, &json!({})).await;
    match left.as_ref().map(|said| said["data"].as_array()) {
        Ok(Some(left)) if left.is_empty() => Ok(()),
        _ => Err(no),
    }
}

pub(in crate::whatsapp) async fn remove_link(
    work: &Work,
    with: RemoveLink,
    step: Step,
) -> Answer<RemoveLink> {
    let (by, name) = (WhatsAppBy::Person, with.name.as_str());
    let (of, what) = match with.kind {
        LinkKind::Link => (WhatsAppLinks::Open, "link"),
        LinkKind::AdGreeting => (WhatsAppLinks::AdGreetings, "ad greeting"),
    };
    let Some(row) = named(work, by, of, name).await? else {
        let no = none_named("name", what);
        let signup = named(work, by, WhatsAppLinks::SignUp, name).await?;
        return Err(vec![match signup {
            Some(_) => no.next("turn a sign-up link off with save_signup_link"),
            None => no,
        }]);
    };
    let place = row.place.to_string();
    may::remove::<WhatsAppLink>(&work.db, vec![vec![place.clone()]]).await?;
    if with.kind == LinkKind::AdGreeting {
        greetings::remove(work, &row, step).await?;
    }
    if step == Step::Check {
        let mut would = json!(with);
        if with.kind == LinkKind::Link {
            would["opens"] = row.kind.into();
        }
        return Ok((Came::Would(would), Vec::new()));
    }
    if with.kind == LinkKind::Link
        && let Some(name) = &row.number
    {
        let number = number(work, name).await?;
        // Blank can no longer speak to Meta about a number that was disconnected.
        if number.state != "disconnected" {
            let gone = forget(work, &number, &row).await;
            gone.map_err(|no| vec![no.refusal()])?;
        }
    }
    let removed = work.db.remove_whatsapp_row::<WhatsAppLink>(by, &[&place]);
    if !removed.await.map_err(broke)? {
        return Err(not_allowed());
    }
    code::remove(work, &row);
    news::changed(&work.shared, &[Part::Links, Part::Standing], None);
    Ok((Came::Done(Done {}), Vec::new()))
}
