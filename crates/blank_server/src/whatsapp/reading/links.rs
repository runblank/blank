//! Links that open a chat or a call, greetings for ads, and links to sign up for offers.

use blank_db::{Database, WhatsAppLink, WhatsAppLinks};
use blank_protocol::{
    Failure,
    whatsapp::{AdGreeting, LinkLine, ListOf, Listed, Opens, SignupLink},
};
use serde_json::Value;

use super::{failed, find, listed, whole};

pub(in crate::whatsapp) async fn list(
    db: &Database,
    asked: ListOf,
) -> Result<Listed<LinkLine>, Failure> {
    let part = db.whatsapp_list::<WhatsAppLink>(WhatsAppLinks::Open, find(asked));
    Ok(listed(part.await.map_err(failed)?, |link| LinkLine {
        id: link.place.to_string(),
        name: link.name,
        number: link.number.unwrap_or_default(),
        opens: match link.kind.as_str() {
            "call" => Opens::Call,
            _ => Opens::Chat,
        },
        text: link.text,
        address: link.address.unwrap_or_default(),
        edited_at: link.edited_at,
    }))
}

/// A text among what only one kind of link has.
fn text(link: &WhatsAppLink, name: &str) -> Option<String> {
    let text = link.content.get(name)?.as_str()?;
    (!text.is_empty()).then(|| text.to_string())
}

pub(in crate::whatsapp) async fn ad_greetings(
    db: &Database,
    asked: ListOf,
) -> Result<Listed<AdGreeting>, Failure> {
    let part = db.whatsapp_list::<WhatsAppLink>(WhatsAppLinks::AdGreetings, find(asked));
    Ok(listed(part.await.map_err(failed)?, |link| {
        let questions = link.content.get("questions").and_then(Value::as_array);
        let questions = questions.into_iter().flatten();
        AdGreeting {
            questions: questions
                .filter_map(|asks| asks.as_str().map(str::to_string))
                .collect(),
            first_message: text(&link, "first_message").unwrap_or_default(),
            ad_running: link.content.get("ad_running") == Some(&Value::Bool(true)),
            id: link.place.to_string(),
            name: link.name,
            number: link.number,
            text: link.text,
            edited_at: link.edited_at,
        }
    }))
}

pub(in crate::whatsapp) async fn signup_links(
    db: &Database,
    asked: ListOf,
) -> Result<Listed<SignupLink>, Failure> {
    let part = db.whatsapp_list::<WhatsAppLink>(WhatsAppLinks::SignUp, find(asked));
    let part = part.await.map_err(failed)?;
    let lists = db.lists().await.map_err(failed)?;
    // A list that the person doesn't see is named as it was written down.
    let called = |kept: String| match lists.iter().find(|list| list.id == kept) {
        Some(list) => list.name.clone(),
        None => kept,
    };
    Ok(listed(part, |link| SignupLink {
        message: text(&link, "message").unwrap_or_default(),
        code: text(&link, "code"),
        save_in: text(&link, "save_in").map(called).unwrap_or_default(),
        privacy_policy: text(&link, "privacy_policy").unwrap_or_default(),
        website: text(&link, "website"),
        id: link.place.to_string(),
        name: link.name,
        number: link.number.unwrap_or_default(),
        sign_up_for: link.text,
        on: link.is_on,
        address: link.address.unwrap_or_default(),
        signed_up: whole(link.signed_up),
        edited_at: link.edited_at,
    }))
}
