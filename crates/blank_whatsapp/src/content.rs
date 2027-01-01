//! What can be read off any message, whatever its kind: its words and its files.

use crate::{Content, FileRef, Header, SentSpecial};

impl Content {
    /// The name of its kind, as it is kept beside the message.
    pub fn kind(&self) -> &'static str {
        match self {
            Content::Text { .. } => "text",
            Content::Photo { .. } => "photo",
            Content::Video { .. } => "video",
            Content::Document { .. } => "document",
            Content::Sticker { .. } => "sticker",
            Content::Voice { .. } => "voice",
            Content::Buttons { .. } => "buttons",
            Content::List { .. } => "list",
            Content::Link { .. } => "link",
            Content::CallButton { .. } => "call_button",
            Content::Cards { .. } => "cards",
            Content::Location(_) => "location",
            Content::Contact(_) => "contact",
            Content::AskFor { .. } => "ask_for",
            Content::Address { .. } => "address",
            Content::Flow { .. } => "flow",
            Content::Product { .. } => "product",
            Content::Products { .. } => "products",
            Content::ProductCards { .. } => "product_cards",
            Content::Catalog { .. } => "catalog",
            Content::Order(_) => "order",
            Content::Payment(_) => "payment",
            Content::OrderStatus(_) => "order_status",
            Content::Template(_) => "template",
            Content::Answer { .. } => "answer",
            Content::FlowAnswer(_) => "flow_answer",
            Content::CallPermission { .. } => "call_permission",
            Content::GroupLink { .. } => "group_link",
            Content::GroupNews(_) => "group_news",
            Content::System(_) => "system",
            Content::Deleted => "deleted",
            Content::Unsupported => "unsupported",
        }
    }

    /// Its words alone, to find it by. Empty when it has none.
    pub fn words(&self) -> &str {
        match self {
            Content::Text { text }
            | Content::Photo { text, .. }
            | Content::Video { text, .. }
            | Content::Document { text, .. }
            | Content::Buttons { text, .. }
            | Content::List { text, .. }
            | Content::Link { text, .. }
            | Content::CallButton { text, .. }
            | Content::Cards { text, .. }
            | Content::AskFor { text, .. }
            | Content::Flow { text, .. }
            | Content::Product { text, .. }
            | Content::Products { text, .. }
            | Content::ProductCards { text, .. }
            | Content::Catalog { text, .. }
            | Content::Answer { text, .. }
            | Content::CallPermission { text, .. }
            | Content::GroupLink { text, .. } => text,
            Content::Location(place) if place.name.is_empty() => &place.address,
            Content::Location(place) => &place.name,
            Content::Contact(contact) => &contact.name,
            Content::Order(order) => &order.text,
            Content::Payment(payment) => &payment.text,
            Content::OrderStatus(status) => &status.text,
            Content::Template(template) => &template.body,
            Content::Sticker { .. }
            | Content::Voice { .. }
            | Content::Address { .. }
            | Content::FlowAnswer(_)
            | Content::GroupNews(_)
            | Content::System(_)
            | Content::Deleted
            | Content::Unsupported => "",
        }
    }

    /// The files that go with it, in their order. Pictures of products belong to the catalog
    /// and aren't among them.
    pub fn files(&self) -> Vec<&FileRef> {
        match self {
            Content::Photo { file, .. }
            | Content::Video { file, .. }
            | Content::Document { file, .. }
            | Content::Sticker { file }
            | Content::Voice { file, .. } => vec![file],
            Content::Buttons { header, .. } | Content::Link { header, .. } => {
                header.file().into_iter().collect()
            }
            Content::Cards { cards, .. } => {
                cards.iter().filter_map(|card| card.file.as_ref()).collect()
            }
            Content::Template(template) => {
                let cards = match &template.special {
                    Some(SentSpecial::Carousel { cards }) => cards.as_slice(),
                    _ => &[],
                };
                let cards = cards.iter().filter_map(|card| card.file.as_ref());
                template.header.file().into_iter().chain(cards).collect()
            }
            _ => Vec::new(),
        }
    }

    /// The same files, to put others in their place. Those of a template stay as they are.
    pub fn files_mut(&mut self) -> Vec<&mut FileRef> {
        match self {
            Content::Photo { file, .. }
            | Content::Video { file, .. }
            | Content::Document { file, .. }
            | Content::Sticker { file }
            | Content::Voice { file, .. } => vec![file],
            Content::Buttons { header, .. } | Content::Link { header, .. } => match header {
                Header::Image { file }
                | Header::Video { file }
                | Header::Gif { file }
                | Header::Document { file } => file.iter_mut().collect(),
                _ => Vec::new(),
            },
            Content::Cards { cards, .. } => {
                let files = cards.iter_mut().filter_map(|card| card.file.as_mut());
                files.collect()
            }
            _ => Vec::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_kind_is_called_what_it_is_kept_as() {
        let text = |text: &str| text.to_string();
        for content in [
            Content::Text { text: text("Hi") },
            Content::CallButton {
                text: text("Call us"),
                label: text("Call"),
                minutes: None,
            },
            Content::Location(Default::default()),
            Content::Deleted,
        ] {
            let kept = serde_json::to_value(&content).unwrap();
            assert_eq!(kept["kind"], content.kind());
        }
    }
}
