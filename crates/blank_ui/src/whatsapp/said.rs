use blank_whatsapp::{AskedFor, ButtonKind, Content, Header, SentTemplate};
use gpui::{AnyElement, App};

use super::{
    Formatted,
    brush::Brush,
    bubble::{Bubble, button},
    cards::{card, cards},
    group::{group_link, join_sheet},
    list::{address_sheet, list_sheet},
    offer::{ChangedOffer, changed_offer, signed_up},
    order::{order_sheet, order_status, payment},
    permission::{permission, permission_sheet},
    place::{contact, place, place_words},
    shop::{
        catalog, catalog_sheet, one_product, product_cards, product_sheet, products, products_sheet,
    },
    template::{template, template_sheet},
};
use crate::icons;

/// One thing in the chat of a phone.
#[derive(Clone, Debug, PartialEq)]
pub enum Said {
    /// A message from the business.
    Message(Box<Content>),
    /// An offer that Meta has changed.
    Offer(Box<ChangedOffer>),
    /// The line that tells a person they signed up for offers.
    SignedUp,
}

impl From<SentTemplate> for Said {
    fn from(sent: SentTemplate) -> Self {
        Content::Template(Box::new(sent)).into()
    }
}

impl From<Content> for Said {
    fn from(content: Content) -> Self {
        Self::Message(Box::new(content))
    }
}

impl Said {
    /// What stands in the chat for it, from top to bottom.
    pub(super) fn draw(&self, brush: &Brush, cx: &mut App) -> Vec<AnyElement> {
        match self {
            Self::Message(content) => message(content, brush, cx),
            Self::Offer(offer) => vec![changed_offer(offer, brush)],
            Self::SignedUp => vec![signed_up(brush)],
        }
    }

    /// The invite behind the link of a group.
    pub(super) fn group_sheet(&self, about: &str, brush: &Brush) -> Option<AnyElement> {
        let Self::Message(content) = self else {
            return None;
        };
        match content.as_ref() {
            Content::GroupLink {
                group,
                photo,
                approved,
                ..
            } => Some(join_sheet(group, photo.as_ref(), about, *approved, brush)),
            _ => None,
        }
    }

    /// The sheet that opens from one of its buttons.
    pub(super) fn sheet(&self, card: usize, brush: &Brush) -> Option<AnyElement> {
        let Self::Message(content) = self else {
            return None;
        };
        Some(match content.as_ref() {
            Content::List {
                button, sections, ..
            } => list_sheet(button, sections, brush),
            Content::AskFor {
                what: AskedFor::Address,
                ..
            } => address_sheet(brush),
            Content::CallPermission { .. } => permission_sheet(brush),
            Content::Catalog { .. } => catalog_sheet(brush),
            Content::Product { product, .. } => product_sheet(product, brush),
            Content::Products {
                header, sections, ..
            } => products_sheet(header, sections, brush),
            Content::ProductCards { products, .. } => product_sheet(products.get(card)?, brush),
            Content::Payment(order) => order_sheet(order, brush),
            Content::Template(sent) => return template_sheet(sent, card, brush),
            _ => return None,
        })
    }
}

/// A message from the business.
fn message(content: &Content, brush: &Brush, cx: &mut App) -> Vec<AnyElement> {
    let zoom = brush.zoom;
    let bubble = Bubble::new(zoom);
    let bubble = match content {
        Content::Text { text } => bubble.text(&Formatted::new(text).with_links()),
        Content::Photo { file, text } => {
            under(bubble.wide().part(brush.top_picture(Some(file))), text)
        }
        Content::Video { text, .. } => {
            under(bubble.wide().part(brush.top_icon(icons::VIDEO)), text)
        }
        Content::Document { text, .. } => {
            under(bubble.wide().part(brush.top_icon(icons::FILE_TEXT)), text)
        }
        Content::Buttons {
            header,
            text,
            footer,
            buttons,
        } => {
            let bubble = top(bubble, header, brush)
                .text(&Formatted::new(text))
                .footer(footer);
            buttons.iter().fold(bubble, |bubble, words| {
                bubble.button(button(Some(icons::REPLY), words, zoom))
            })
        }
        Content::List {
            header,
            text,
            footer,
            button: words,
            ..
        } => bubble
            .title(header)
            .text(&Formatted::new(text))
            .footer(footer)
            .button(brush.opens(0, button(Some(icons::LIST), words, zoom))),
        Content::Link {
            header,
            text,
            footer,
            label,
            ..
        } => top(bubble, header, brush)
            .text(&Formatted::new(text))
            .footer(footer)
            .button(button(Some(icons::EXTERNAL_LINK), label, zoom)),
        Content::CallButton { text, label, .. } => bubble
            .text(&Formatted::new(text))
            .button(button(Some(icons::PHONE), label, zoom)),
        Content::Cards { text, cards: all } => {
            let all = all.iter().map(|one| {
                let buttons = if one.answers.is_empty() {
                    vec![(ButtonKind::Website, one.label.clone())]
                } else {
                    let replies = one.answers.iter().cloned();
                    replies.map(|words| (ButtonKind::Reply, words)).collect()
                };
                card(
                    brush,
                    one.file.as_ref(),
                    &or_blank(&one.text),
                    buttons.into_iter(),
                )
            });
            return vec![
                bubble.text(&Formatted::new(text)).draw(),
                cards(brush, all.collect(), cx),
            ];
        }
        Content::Location(location) => return vec![place(location, zoom)],
        Content::Contact(person) => return vec![contact(person, zoom)],
        Content::AskFor { text, what } => {
            let bubble = bubble.text(&Formatted::new(text));
            match what {
                AskedFor::Location => {
                    bubble.button(button(Some(icons::MAP_PIN), "Send location", zoom))
                }
                AskedFor::Address => {
                    bubble.button(brush.opens(0, button(None, "Provide address", zoom)))
                }
                AskedFor::PhoneNumber => bubble.button(button(
                    Some(icons::CONTACT_ROUND),
                    "Share Contact Info",
                    zoom,
                )),
            }
        }
        Content::Flow { text, label, .. } => bubble
            .text(&Formatted::new(text))
            .button(brush.flow_button(label)),
        Content::CallPermission { text, .. } => {
            let before =
                (!text.trim().is_empty()).then(|| bubble.text(&Formatted::new(text)).draw());
            return before.into_iter().chain([permission(brush, cx)]).collect();
        }
        Content::Product {
            product,
            text,
            footer,
        } => return vec![one_product(product, text, footer, brush)],
        Content::Products {
            header,
            text,
            footer,
            sections,
        } => {
            let opens = "Start Shopping";
            return vec![products(header, sections, text, footer, opens, brush)];
        }
        Content::ProductCards {
            text,
            products: all,
        } => return product_cards(all, None, text, brush, cx),
        Content::Catalog {
            text,
            footer,
            product,
            ..
        } => return vec![catalog(product.as_ref(), text, footer, brush)],
        Content::Payment(order) => {
            let (text, footer) = (&order.text, &order.footer);
            return vec![payment(order, &Header::None, text, footer, brush)];
        }
        Content::OrderStatus(status) => {
            return vec![order_status(status, &status.text, &status.footer, brush)];
        }
        Content::GroupLink {
            text,
            group,
            photo,
            approved,
            ..
        } => return vec![group_link(group, photo.as_ref(), text, *approved, brush)],
        Content::Template(sent) => return template(sent, brush, cx),
        _ => return Vec::new(),
    };
    vec![bubble.draw()]
}

/// The words under a picture or a file, when there are any.
fn under(bubble: Bubble, text: &str) -> Bubble {
    if text.is_empty() {
        bubble
    } else {
        bubble.text(&Formatted::new(text).with_links())
    }
}

/// The words, or an empty line in their place.
fn or_blank(words: &str) -> String {
    if words.is_empty() { "\u{a0}" } else { words }.to_owned()
}

/// What stands at the top of a message.
pub(super) fn top(bubble: Bubble, header: &Header, brush: &Brush) -> Bubble {
    let (drawing, place) = match header {
        Header::None => return bubble,
        Header::Text { text } if text.is_empty() => return bubble.title("Header"),
        Header::Text { text } => return bubble.title(text),
        Header::Image { file: Some(file) } => {
            return bubble.wide().part(brush.top_picture(Some(file)));
        }
        Header::Image { file: None } | Header::Gif { .. } => (icons::IMAGE, None),
        Header::Video { .. } => (icons::VIDEO, None),
        Header::Document { .. } => (icons::FILE_TEXT, None),
        Header::Location { place } => (icons::MAP_PIN, Some(place)),
    };
    let bubble = bubble.wide().part(brush.top_icon(drawing));
    match place {
        None => bubble,
        Some(Some(place)) => bubble.part(place_words(
            place.name.clone(),
            place.address.clone(),
            brush.zoom,
        )),
        Some(None) => bubble.part(place_words("{{Location name}}", "{{Address}}", brush.zoom)),
    }
}
