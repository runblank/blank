//! What a message holds, from Meta's shape into Blank's.

use serde_json::Value;

use super::{Said, form, text, written};
use crate::{Contact, Content, FileRef, Location, Money, Order, OrderItem, Product};

/// Reads what a message of this kind holds. A kind Blank doesn't know, or one that isn't as
/// Meta describes it, is shown as not supported.
pub(super) fn read(kind: &str, inside: &Value) -> Vec<Said> {
    let said = |content, file, known| Said::Message {
        content,
        file,
        known,
    };
    // Meta says so itself, or leaves the file out because it is too old.
    if matches!(kind, "unsupported" | "media_placeholder") {
        return vec![said(Content::Unsupported, None, true)];
    }
    if kind == "contacts" {
        let people: Option<Vec<Contact>> = inside
            .as_array()
            .and_then(|people| people.iter().map(contact).collect());
        if let Some(people) = people.filter(|people| !people.is_empty()) {
            let all = people.into_iter().map(Content::Contact);
            return all.map(|content| said(content, None, true)).collect();
        }
    }
    if let Some(said) = form::may_call(&inside["call_permission_reply"]) {
        return vec![said];
    }
    vec![match one(kind, inside) {
        Some((content, file)) => said(content, file, true),
        None => said(Content::Unsupported, None, false),
    }]
}

/// A message, and Meta's id of the file in it.
fn one(kind: &str, inside: &Value) -> Option<(Content, Option<String>)> {
    if let Some(file) = file(kind, inside) {
        let words = written(&inside["caption"]);
        let id = text(&inside["id"])?.to_string();
        let content = match kind {
            "image" => Content::Photo { file, text: words },
            "video" => Content::Video { file, text: words },
            "sticker" => Content::Sticker { file },
            "audio" if inside["voice"] == true || file.mime.starts_with("audio/ogg") => {
                Content::Voice { file, seconds: 0 }
            }
            _ => Content::Document { file, text: words },
        };
        return Some((content, Some(id)));
    }
    let content = match kind {
        "text" => Content::Text {
            text: text(&inside["body"])?.to_string(),
        },
        "location" => Content::Location(Location {
            name: written(&inside["name"]),
            address: written(&inside["address"]),
            latitude: inside["latitude"].as_f64()?,
            longitude: inside["longitude"].as_f64()?,
        }),
        "button" => tapped(&inside["text"], &Value::Null)?,
        "order" => Content::Order(order(inside)?),
        "interactive" => interactive(inside)?,
        _ => return None,
    };
    Some((content, None))
}

fn tapped(words: &Value, note: &Value) -> Option<Content> {
    Some(Content::Answer {
        text: text(words)?.to_string(),
        note: written(note),
        to: None,
    })
}

fn interactive(inside: &Value) -> Option<Content> {
    let kind = text(&inside["type"])?;
    let answer = &inside[kind];
    Some(match kind {
        "button_reply" | "list_reply" => tapped(&answer["title"], &answer["description"])?,
        "nfm_reply" => form::filled_in(answer)?,
        "product" => Content::Product {
            product: product(answer)?,
            text: String::new(),
            footer: String::new(),
        },
        _ => return None,
    })
}

/// The file of a message, without the place where it will lie. Missing when this kind of
/// message has none.
fn file(kind: &str, inside: &Value) -> Option<FileRef> {
    let name = match kind {
        "image" => "photo",
        "video" => "video",
        "audio" if inside["voice"] == true => "voice",
        "audio" => "audio",
        "sticker" => "sticker",
        "document" => "document",
        _ => return None,
    };
    let mime = written(&inside["mime_type"]);
    Some(FileRef {
        name: match text(&inside["filename"]) {
            Some(given) => given.to_string(),
            None => format!("{name}{}", ending(&mime)),
        },
        mime,
        ..FileRef::default()
    })
}

/// How the name of a file ends that came without one.
fn ending(mime: &str) -> &'static str {
    match mime.split(';').next().unwrap_or_default().trim() {
        "image/jpeg" => ".jpg",
        "image/png" => ".png",
        "image/webp" => ".webp",
        "video/mp4" => ".mp4",
        "video/3gpp" => ".3gp",
        "audio/ogg" => ".ogg",
        "audio/mpeg" => ".mp3",
        "audio/mp4" => ".m4a",
        "audio/aac" => ".aac",
        "audio/amr" => ".amr",
        "application/pdf" => ".pdf",
        _ => "",
    }
}

fn contact(person: &Value) -> Option<Contact> {
    let phone = &person["phones"][0];
    Some(Contact {
        name: text(&person["name"]["formatted_name"])?.to_string(),
        phone: text(&phone["phone"])
            .map(str::to_string)
            .or_else(|| text(&phone["wa_id"]).map(|digits| format!("+{digits}")))
            .unwrap_or_default(),
        email: written(&person["emails"][0]["email"]),
        company: written(&person["org"]["company"]),
    })
}

/// What was ordered. Meta gives no names of the products, so their codes stand there.
fn order(inside: &Value) -> Option<Order> {
    let items = inside["product_items"].as_array()?.iter().map(|item| {
        let code = text(&item["product_retailer_id"])?;
        let price = item["item_price"]
            .as_f64()
            .or_else(|| item["item_price"].as_str()?.parse().ok())?;
        let quantity = item["quantity"]
            .as_u64()
            .or_else(|| item["quantity"].as_str()?.parse().ok())?;
        Some(OrderItem {
            code: Some(code.to_string()),
            name: code.to_string(),
            quantity: u32::try_from(quantity).ok()?,
            price: Money::of(price, text(&item["currency"])?)?,
            picture: None,
        })
    });
    let items: Vec<OrderItem> = items.collect::<Option<_>>()?;
    let mut total = Money {
        amount: 0,
        currency: items.first()?.price.currency.clone(),
    };
    for item in &items {
        let sum = item.price.amount.checked_mul(i64::from(item.quantity))?;
        total.amount = total.amount.checked_add(sum)?;
    }
    Some(Order {
        text: written(&inside["text"]),
        items,
        total,
        saved_in: None,
        row: None,
        not_in: None,
    })
}

/// What somebody wrote about a product of the catalog, who wrote it while looking at that
/// product. Meta gives only its code, so the code stands as its name.
pub(super) fn about_product(context: &Value, words: &Value) -> Option<Said> {
    let code = text(&context["referred_product"]["product_retailer_id"])?;
    Some(Said::Message {
        content: Content::Product {
            product: Product {
                code: code.to_string(),
                name: code.to_string(),
                price: None,
                description: String::new(),
                picture: None,
            },
            text: text(words)?.to_string(),
            footer: String::new(),
        },
        file: None,
        known: true,
    })
}

/// A product somebody asks about. Meta gives its price in thousandths.
fn product(given: &Value) -> Option<Product> {
    let amount = [&given["sale_price_amount"], &given["price_amount"]];
    let amount = amount.iter().find_map(|amount| amount.as_f64());
    Some(Product {
        code: text(&given["retailer_id"])?.to_string(),
        name: text(&given["title"])?.to_string(),
        price: amount
            .and_then(|amount| Money::of(amount / 1000., given["currency_code"].as_str()?)),
        description: written(&given["description"]),
        picture: None,
    })
}
