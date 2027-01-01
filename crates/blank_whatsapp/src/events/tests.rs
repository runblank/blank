use serde_json::{Value, json};

use super::*;
use crate::{Content, Money};

fn value(messages: Value) -> Value {
    json!({
        "metadata": { "display_phone_number": "910000000000", "phone_number_id": "3001" },
        "contacts": [
            { "profile": { "name": "Ada" }, "wa_id": "15550001", "user_id": "US.1" },
            { "profile": { "username": "ben" }, "user_id": "US.2" },
        ],
        "messages": messages,
    })
}

/// The messages in one that a customer sent, with this inside.
fn came(inside: Value) -> Option<Vec<MessageCame>> {
    let mut message = json!({ "from": "15550001", "id": "wamid.1", "timestamp": "1750000000" });
    message.as_object_mut()?.extend(inside.as_object()?.clone());
    let value = value(json!([message]));
    MessageCame::read(&value, &value["messages"][0], true)
}

fn content(inside: Value) -> Option<(Content, Option<String>, bool)> {
    match came(inside)?.remove(0).said {
        Said::Message {
            content,
            file,
            known,
        } => Some((content, file, known)),
        _ => None,
    }
}

#[test]
fn an_event_is_split_into_its_changes() {
    let change = |field: &str| json!({ "field": field, "value": value(json!([])) });
    let event = json!({
        "entry": [
            { "id": "1", "changes": [change("messages"), change("history")] },
            { "id": "2", "changes": [change("calls")] },
        ],
    });
    let all = Change::all(&event).unwrap_or_default();
    let fields: Vec<&str> = all.iter().map(|change| change.field).collect();
    assert_eq!(fields, ["messages", "history", "calls"]);
    assert_eq!(all[2].entry["id"], "2");
    assert_eq!(all[0].number(), Some("3001"));
    assert!(Change::all(&json!("no event")).is_none());
}

#[test]
fn a_customer_can_hide_their_number() {
    let hidden = json!({
        "from_user_id": "US.2", "id": "wamid.2", "timestamp": 1_750_000_000,
        "type": "text", "text": { "body": "Hello" },
    });
    let value = value(json!([hidden, hidden]));
    let read = MessageCame::read(&value, &hidden, true).unwrap_or_default();
    assert!(read[0].who.phone.is_none());
    assert_eq!(read[0].who.username.as_deref(), Some("ben"));

    let known = came(json!({ "type": "text", "text": { "body": "Hello" } }));
    let who = known.unwrap_or_default().remove(0).who;
    assert_eq!(who.phone.as_deref(), Some("+15550001"));
    assert_eq!(who.id.as_deref(), Some("US.1"));
    assert_eq!(who.name.as_deref(), Some("Ada"));
}

#[test]
fn what_blank_does_not_know_is_kept_as_not_supported() {
    for (inside, understood) in [
        (json!({ "type": "hologram", "hologram": {} }), false),
        (json!({ "type": "text", "text": {} }), false),
        (json!({ "type": "unsupported" }), true),
        (json!({ "type": "media_placeholder" }), true),
    ] {
        assert!(content(inside) == Some((Content::Unsupported, None, understood)));
    }
    assert!(came(json!({ "type": "reaction", "reaction": {} })).is_none());
}

#[test]
fn files_and_contacts_keep_what_was_sent() {
    let photo = json!({ "type": "image", "image": { "id": "77", "mime_type": "image/jpeg" } });
    let Some((Content::Photo { file, .. }, id, true)) = content(photo) else {
        panic!("a photo");
    };
    assert_eq!(
        (file.name.as_str(), id.as_deref()),
        ("photo.jpg", Some("77"))
    );

    let person = |name: &str| json!({ "name": { "formatted_name": name }, "phones": [] });
    let two = json!({ "type": "contacts", "contacts": [person("Ada"), person("Ben")] });
    let ids: Vec<String> = came(two)
        .unwrap_or_default()
        .into_iter()
        .map(|c| c.id)
        .collect();
    assert_eq!(ids, ["wamid.1", "wamid.1#2"]);
}

#[test]
fn an_order_is_added_up() {
    let item = |code: &str, quantity: u32, price: f64| {
        json!({
            "product_retailer_id": code, "quantity": quantity,
            "item_price": price, "currency": "INR",
        })
    };
    let order = json!({
        "type": "order",
        "order": { "product_items": [item("a", 2, 199.5), item("b", 1, 1000.)] },
    });
    let Some((Content::Order(order), ..)) = content(order) else {
        panic!("an order");
    };
    assert_eq!(Some(order.total), Money::of(1399., "INR"));
}

#[test]
fn a_question_about_a_product_names_it() {
    let asked = json!({
        "type": "text", "text": { "body": "Is it still there?" },
        "context": { "referred_product": { "catalog_id": "1", "product_retailer_id": "a" } },
    });
    let Some((Content::Product { product, text, .. }, ..)) = content(asked) else {
        panic!("a product");
    };
    assert_eq!(
        (product.code, text),
        ("a".into(), "Is it still there?".into())
    );
}

#[test]
fn old_chats_know_who_wrote() {
    let message = |from: Value, status: &str| {
        json!({
            "from": from, "id": "wamid.3", "timestamp": "1740000000",
            "type": "text", "text": { "body": "Hello" },
            "history_context": { "status": status },
        })
    };
    let value = json!({
        "metadata": { "display_phone_number": "+91 00000 00000" },
        "history": [{
            "metadata": { "phase": 0, "chunk_order": 1, "progress": 55 },
            "threads": [{
                "id": "15550001",
                "messages": [
                    message(json!("910000000000"), "PLAYED"),
                    message(json!("15550001"), "READ"),
                    json!({ "id": "wamid.4" }),
                ],
            }],
        }],
    });
    let pieces = OldChats::all(&value);
    assert!(pieces[0].percent == 55 && !pieces[0].declined);
    let who = |old: Before| (old.came.from_customer, old.state);
    let read: Vec<Option<_>> = pieces[0]
        .messages()
        .map(|message| {
            message
                .read
                .map(|old| old.into_iter().map(who).collect::<Vec<_>>())
        })
        .collect();
    let (ours, theirs) = (vec![(false, Some("read"))], vec![(true, None)]);
    assert_eq!(read, [Some(ours), Some(theirs), None]);

    // The file of one comes by itself, and Meta doesn't say whose chat it is in.
    let file = json!({
        "from": "910000000000", "id": "wamid.5", "timestamp": "1740000000",
        "type": "audio", "audio": { "id": "55" },
    });
    let value = json!({
        "metadata": { "display_phone_number": "+91 00000 00000" },
        "messages": [file],
    });
    let came = MessageCame::read(&value, &value["messages"][0], true).unwrap_or_default();
    assert!(came.len() == 1 && !came[0].from_customer && came[0].who == Who::default());
}
