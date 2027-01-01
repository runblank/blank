//! A message on one line, for the list of chats and for an answer to it.

use blank_ui::whatsapp::Formatted;
use blank_whatsapp::Content;
use gpui::SharedString;

use super::sold::products;
use crate::whatsapp::parts::written_phone;

/// What stands in place of a message Blank has no way to show.
pub const CANT_SHOW: &str = "Blank can't show this kind of message. Open it on your phone.";

/// The words of a message on one line, or what it is when it has none.
pub fn in_short(content: &Content) -> SharedString {
    let (text, or) = match content {
        Content::Text { text }
        | Content::Buttons { text, .. }
        | Content::List { text, .. }
        | Content::Link { text, .. }
        | Content::CallButton { text, .. }
        | Content::Cards { text, .. }
        | Content::AskFor { text, .. }
        | Content::Flow { text, .. }
        | Content::Products { text, .. }
        | Content::ProductCards { text, .. }
        | Content::Catalog { text, .. }
        | Content::CallPermission { text, .. }
        | Content::GroupLink { text, .. }
        | Content::Answer { text, .. } => (text.as_str(), ""),
        Content::Photo { text, .. } => (text.as_str(), "Photo"),
        Content::Video { text, .. } => (text.as_str(), "Video"),
        Content::Document { file, text } => (text.as_str(), file.name.as_str()),
        Content::Product { product, text, .. } => (text.as_str(), product.name.as_str()),
        Content::Order(order) => {
            return format!("Order, {}", products(order.items.len())).into();
        }
        Content::Payment(payment) => {
            return format!("Order {}, {}", payment.order, payment.total).into();
        }
        Content::OrderStatus(status) => (status.text.as_str(), ""),
        Content::Template(sent) => (sent.body.as_str(), sent.name.as_str()),
        Content::Contact(person) if person.name.is_empty() => {
            return written_phone(&person.phone).into();
        }
        Content::Contact(person) => (person.name.as_str(), ""),
        Content::FlowAnswer(filled) => (filled.flow.as_str(), ""),
        Content::Location(spot) => (
            "",
            if spot.name.is_empty() {
                "Location"
            } else {
                &spot.name
            },
        ),
        Content::Address { .. } => ("", "Address"),
        Content::Sticker { .. } => ("", "Sticker"),
        Content::Voice { .. } => ("", "Voice message"),
        Content::Deleted => ("They deleted this message.", ""),
        Content::Unsupported => (CANT_SHOW, ""),
        Content::GroupNews(_) | Content::System(_) => ("", ""),
    };
    let plain = Formatted::new(text);
    let words: Vec<&str> = plain.text().split_whitespace().collect();
    if words.is_empty() {
        or.to_string().into()
    } else {
        words.join(" ").into()
    }
}
