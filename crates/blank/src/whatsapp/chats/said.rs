//! What stands inside a bubble: one message of any kind, as Blank's own chat shows it.

use std::rc::Rc;

use blank_protocol::whatsapp::WebPage;
use blank_theme::ActiveTheme;
use blank_ui::{
    icons,
    whatsapp::{Formatted, join_group},
};
use blank_whatsapp::{
    AskedFor, CallAnswer, Contact, Content, FileRef, FlowAnswers, Header, ListSection, OrderItem,
    OrderStatus, SavedRow, SentSpecial,
};
use gpui::{
    AnyElement, App, ClickEvent, FontWeight, ImageSource, InteractiveText, SharedString, Window,
    div, prelude::*, px,
};

use super::{
    Shop,
    filled::{address, filled_in},
    in_short::CANT_SHOW,
    map::place,
    page_card::page_card,
    permission::{asks_to_call, permission},
    pieces::{PICTURE_WIDTH, button_line, contact, file, footer, link_line, picture, quote, video},
    sold,
    voice::{Voice, what_was_said},
};
use crate::whatsapp::{
    parts::{amount::file_size, written_phone},
    payments::order_card::{OrderHere, order_card},
};

/// How many of the cards with products stand in a message.
const SLIDES: usize = 3;

/// What somebody asked for with a press inside a message.
#[derive(Clone, Debug, PartialEq)]
pub enum Pressed {
    /// Open this file.
    Open(FileRef),
    /// Write to this contact.
    WriteTo(Contact),
    /// Play this voice message, or stop it while it plays.
    Play(FileRef),
    /// Show what was said in this voice message, or hide it again.
    Tell,
    /// Ask for the payment of this order.
    AskForPayment,
    /// Show the row that an order became.
    OpenOrder(SavedRow),
    /// Show the row that these answers became.
    OpenRow(FlowAnswers),
    /// Call the person whose call nobody took.
    CallBack,
}

/// What happens then.
pub type OnPressed = Rc<dyn Fn(Pressed, &mut Window, &mut App)>;

/// The message that is answered: who wrote it and its words on one line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Quoted {
    pub who: SharedString,
    pub words: SharedString,
    /// It was a list, so the answer is the name of one of its options.
    pub list: bool,
}

/// What a message needs from the chat around it to draw itself.
pub struct Around<'a> {
    /// The business sent it.
    pub mine: bool,
    pub quoted: Option<Quoted>,
    /// The share of a voice message that has been heard, while it plays.
    pub played: Option<f32>,
    /// What was said in a voice message, and whether it shows.
    pub transcript: Option<(SharedString, bool)>,
    /// What the chat knows of the catalog.
    pub shop: &'a Shop,
    /// How the question whether the business may call was answered.
    pub call_answer: Option<CallAnswer>,
    /// The order the message asks to be paid, as it stands now.
    pub order: Option<OrderHere>,
    /// The web page behind its first link.
    pub page: Option<&'a WebPage>,
    /// Why something of the message is missing, though it went out.
    pub note: Option<SharedString>,
    /// The picture of a file, once it is here.
    pub picture: &'a dyn Fn(&FileRef) -> Option<ImageSource>,
    pub pressed: OnPressed,
}

/// Draws what `content` holds, one piece below the other. Lines that nobody wrote, such as a
/// block, are not in a bubble and give nothing here.
pub fn said(content: &Content, around: &Around, window: &Window, cx: &App) -> Vec<AnyElement> {
    let mut pieces: Vec<AnyElement> = Vec::new();
    // What somebody filled in has its own labels, so it needs no words above it.
    let labelled = matches!(content, Content::Address { .. } | Content::FlowAnswer(_));
    if let Some(quoted) = around.quoted.as_ref().filter(|_| !labelled) {
        pieces.push(quote(quoted.who.clone(), quoted.words.clone(), cx).into_any_element());
    }
    match content {
        Content::Text { text } => {
            pieces.push(words(text, cx));
            pieces.extend(around.page.map(|page| page_card(page, around, cx)));
        }
        Content::Photo { file, text } => {
            pieces.push(photo(file, around, cx));
            pieces.extend(written(text, cx));
        }
        Content::Video { file, text } => {
            pieces.push(opens(video(), "video", file, around));
            pieces.extend(written(text, cx));
        }
        Content::Document { file, text } => {
            pieces.push(document(file, around, cx));
            pieces.extend(written(text, cx));
        }
        Content::Sticker { file } => pieces.push(
            div()
                .size(px(112.0))
                .children((around.picture)(file).map(|source| {
                    gpui::img(source)
                        .size_full()
                        .object_fit(gpui::ObjectFit::Contain)
                }))
                .into_any_element(),
        ),
        Content::Voice { file, seconds } => {
            let (file, pressed) = (file.clone(), around.pressed.clone());
            let play = Voice::new(u64::from(*seconds), move |_, window, cx| {
                pressed(Pressed::Play(file.clone()), window, cx);
            });
            pieces.push(play.played(around.played).into_any_element());
            if let Some((words, shows)) = &around.transcript {
                let pressed = around.pressed.clone();
                let press = move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
                    pressed(Pressed::Tell, window, cx);
                };
                let words = div().mt(px(4.0)).max_w_full().child(words.clone());
                let words = shows.then(|| words.into_any_element());
                let words = words.into_iter().collect();
                let words = what_was_said(words, press, cx).mt(px(2.0));
                pieces.push(words.into_any_element());
            }
        }
        Content::Location(spot) => {
            pieces.push(place(&spot.name, &spot.address, cx).into_any_element());
        }
        Content::Buttons {
            header,
            text,
            footer: small,
            buttons,
        } => {
            top(&mut pieces, header, around, cx);
            pieces.push(words(text, cx));
            pieces.extend(small_words(small, cx));
            pieces.extend(buttons.iter().enumerate().map(|(index, label)| {
                button_line(icons::REPLY, label.clone().into(), index == 0, cx).into_any_element()
            }));
        }
        Content::List {
            header,
            text,
            footer: small,
            button,
            sections,
        } => {
            pieces.extend(heading(header));
            pieces.push(words(text, cx));
            pieces.extend(small_words(small, cx));
            let label = match options(sections) {
                1 => format!("{button}, 1 option"),
                options => format!("{button}, {options} options"),
            };
            pieces.push(one_button(icons::LIST, label, cx));
        }
        Content::Link {
            header,
            text,
            footer: small,
            label,
            ..
        } => {
            top(&mut pieces, header, around, cx);
            pieces.push(words(text, cx));
            pieces.extend(small_words(small, cx));
            pieces.push(one_button(icons::EXTERNAL_LINK, label.clone(), cx));
        }
        Content::CallButton { text, label, .. } => {
            pieces.push(words(text, cx));
            pieces.push(one_button(icons::PHONE, label.clone(), cx));
        }
        Content::Cards { text, cards } => {
            pieces.push(words(text, cx));
            let cards = cards.iter();
            let cards = cards.map(|card| (card.file.as_ref(), card.text.as_str()));
            pieces.push(slides(cards, around, cx));
        }
        Content::Contact(person) => pieces.extend(somebody(person, around, cx)),
        Content::AskFor { text, what } => {
            pieces.push(words(text, cx));
            let (icon, label) = match what {
                AskedFor::Location => (icons::MAP_PIN, "Send location"),
                AskedFor::Address => (icons::HOUSE, "Provide address"),
                AskedFor::PhoneNumber => (icons::CONTACT_ROUND, "Share Contact Info"),
            };
            pieces.push(one_button(icon, label.to_string(), cx));
        }
        Content::Address { lines } => pieces.push(address(lines, window, cx)),
        Content::Flow { text, label, .. } => {
            pieces.push(words(text, cx));
            pieces.push(one_button(icons::FILE_TEXT, label.clone(), cx));
        }
        Content::FlowAnswer(filled) => pieces.extend(filled_in(filled, around, window, cx)),
        Content::Payment(payment) => {
            pieces.push(order_card(payment, around, cx));
            pieces.push(words(&payment.text, cx));
            pieces.extend(small_words(&payment.footer, cx));
        }
        Content::OrderStatus(status) => {
            pieces.push(order_step(status, cx));
            pieces.push(words(&status.text, cx));
            pieces.extend(small_words(&status.footer, cx));
        }
        Content::Template(sent) => {
            match &sent.special {
                Some(SentSpecial::Payment(payment)) => {
                    pieces.push(order_card(payment, around, cx));
                }
                Some(SentSpecial::OrderStatus(status)) => pieces.push(order_step(status, cx)),
                _ => {}
            }
            pieces.push(words(&sent.body, cx));
            pieces.extend(small_words(&sent.footer, cx));
            if asks_to_call(content) {
                let (business, answer) = (&around.shop.business, around.call_answer);
                pieces.push(permission(business, answer, true, cx).into_any_element());
            }
        }
        Content::GroupLink {
            group,
            text,
            approved,
            ..
        } => {
            pieces.extend(heading(group));
            pieces.push(words(text, cx));
            pieces.push(one_button(icons::USERS, join_group(*approved).into(), cx));
        }
        Content::CallPermission { text, .. } => {
            pieces.extend(written(text, cx));
            let (business, answer) = (&around.shop.business, around.call_answer);
            let under = !text.is_empty();
            pieces.push(permission(business, answer, under, cx).into_any_element());
        }
        Content::Answer { text, note, .. } => {
            let choice = around.quoted.as_ref().is_some_and(|quoted| quoted.list);
            if choice || !note.is_empty() {
                pieces.extend(heading(text));
                pieces.extend(written(note, cx));
            } else {
                pieces.push(words(text, cx));
            }
        }
        Content::Product {
            product,
            text,
            footer: small,
        } => {
            if around.mine {
                pieces.push(sold::product(product, around, cx).into_any_element());
            } else {
                pieces.push(sold::asked_about(product, around, cx));
            }
            pieces.extend(written(text, cx));
            pieces.extend(small_words(small, cx));
            if around.mine {
                pieces.push(one_button(icons::PACKAGE, "View".to_string(), cx));
            }
        }
        Content::Products {
            header,
            text,
            footer: small,
            sections,
        } => {
            let products = || sections.iter().flat_map(|section| &section.products);
            let file = products().next().and_then(|first| first.picture.as_ref());
            let many = sold::products(products().count()).into();
            let top = sold::box_with(file, header.clone().into(), many, around, cx);
            pieces.push(top.into_any_element());
            pieces.push(words(text, cx));
            pieces.extend(small_words(small, cx));
            pieces.push(one_button(
                icons::LAYOUT_LIST,
                "Start Shopping".to_string(),
                cx,
            ));
        }
        Content::ProductCards { text, products } => {
            pieces.push(words(text, cx));
            let first = products.iter().take(SLIDES);
            let first = first.map(|it| (it.picture.as_ref(), it.name.as_str()));
            pieces.push(slides(first, around, cx));
            let more = products.len().saturating_sub(SLIDES);
            pieces.extend((more > 0).then(|| words(&format!("and {more} more"), cx)));
        }
        Content::Catalog {
            text,
            footer: small,
            product,
            products,
        } => {
            let file = product
                .as_ref()
                .and_then(|product| product.picture.as_ref());
            let title = format!("{}'s catalog", around.shop.business).into();
            let many = sold::products(*products as usize).into();
            pieces.push(sold::box_with(file, title, many, around, cx).into_any_element());
            pieces.push(words(text, cx));
            pieces.extend(small_words(small, cx));
            pieces.push(one_button(icons::STORE, "View catalog".to_string(), cx));
        }
        Content::Order(order) => {
            pieces.push(sold::order(order, around, cx));
            pieces.extend(written(&order.text, cx));
            pieces.extend(sold::order_buttons(order, around, cx));
            let not_in = order.not_in.as_ref();
            let not_in = not_in.map(|list| format!("Blank couldn't add this order to {list}."));
            pieces.extend(not_in.map(|words| sold::left_out(words.into(), cx)));
        }
        Content::Deleted => pieces.push(instead("They deleted this message.", cx)),
        Content::Unsupported => pieces.push(instead(CANT_SHOW, cx)),
        _ => {}
    }
    pieces.extend(around.note.clone().map(|note| sold::left_out(note, cx)));
    pieces
}

impl Around<'_> {
    /// The picture of something in an order, or the one it has in the catalog now.
    pub fn product_picture<'a>(&'a self, item: &'a OrderItem) -> Option<&'a FileRef> {
        let now = item.code.as_ref();
        let now = now.and_then(|code| self.shop.products.get(code));
        let now = now.and_then(|now| now.picture.as_ref());
        item.picture.as_ref().or(now)
    }
}

/// How far an order is, at the top of a message about it.
fn order_step(status: &OrderStatus, cx: &App) -> AnyElement {
    let order = format!("Order {}", status.order).into();
    quote(order, status.state.name().into(), cx).into_any_element()
}

/// What somebody wrote, as WhatsApp shows it, with links that open.
fn words(text: &str, cx: &App) -> AnyElement {
    let written = Formatted::new(text).with_links();
    let styled = || written.styled(FontWeight::SEMIBOLD, cx.theme().colors.wait);
    // Takes the width of the words on one line, so that words over several lines fill the
    // bubble to its widest and not only to their longest line.
    let width = div().h_0().overflow_hidden().whitespace_nowrap();
    let links = written.link_ranges();
    let addresses: Vec<String> = links
        .iter()
        .filter_map(|link| written.text().get(link.clone()))
        .map(str::to_string)
        .collect();
    let said = InteractiveText::new("words", styled()).on_click(links, move |index, _, cx| {
        if let Some(address) = addresses.get(index) {
            cx.open_url(address);
        }
    });
    div()
        .child(width.child(styled()))
        .child(said)
        .into_any_element()
}

/// What somebody wrote under a picture, when they wrote something.
fn written(text: &str, cx: &App) -> Option<AnyElement> {
    (!text.trim().is_empty()).then(|| words(text, cx))
}

/// Blank's own words where a message can't be shown.
fn instead(text: &'static str, cx: &App) -> AnyElement {
    div()
        .text_color(cx.theme().colors.soft)
        .child(text)
        .into_any_element()
}

fn small_words(text: &str, cx: &App) -> Option<AnyElement> {
    (!text.trim().is_empty()).then(|| footer(text.to_string().into(), cx).into_any_element())
}

/// A line that is a little bolder than the text under it.
pub(super) fn heading(text: &str) -> Option<AnyElement> {
    (!text.trim().is_empty()).then(|| {
        div()
            .font_weight(FontWeight(550.0))
            .child(SharedString::from(text.to_string()))
            .into_any_element()
    })
}

fn one_button(icon: &'static [u8], label: String, cx: &App) -> AnyElement {
    button_line(icon, label.into(), true, cx).into_any_element()
}

fn options(sections: &[ListSection]) -> usize {
    sections.iter().map(|section| section.options.len()).sum()
}

/// What stands at the top of a message.
fn top(pieces: &mut Vec<AnyElement>, header: &Header, around: &Around, cx: &App) {
    match header {
        Header::Text { text } => pieces.extend(heading(text)),
        Header::Image { file: Some(file) } => pieces.push(photo(file, around, cx)),
        Header::Video { file: Some(file) } | Header::Gif { file: Some(file) } => {
            pieces.push(opens(video(), "video", file, around));
        }
        Header::Document { file: Some(file) } => pieces.push(document(file, around, cx)),
        _ => {}
    }
}

/// A piece that opens its file when it is pressed.
fn opens(piece: gpui::Div, id: &'static str, file: &FileRef, around: &Around) -> AnyElement {
    let (file, pressed) = (file.clone(), around.pressed.clone());
    piece
        .id(id)
        .cursor_pointer()
        .on_click(move |_, window, cx| pressed(Pressed::Open(file.clone()), window, cx))
        .into_any_element()
}

fn photo(file: &FileRef, around: &Around, cx: &App) -> AnyElement {
    let drawn = picture((around.picture)(file), PICTURE_WIDTH, 148.0, cx);
    opens(drawn, "photo", file, around)
}

fn document(given: &FileRef, around: &Around, cx: &App) -> AnyElement {
    let size = file_size(given.size).into();
    let drawn = file(given.name.clone().into(), size, around.mine, cx);
    opens(drawn, "document", given, around)
}

/// A contact. Somebody the customer sent can be written to.
fn somebody(person: &Contact, around: &Around, cx: &App) -> Vec<AnyElement> {
    let (name, phone) = (
        person.name.clone().into(),
        written_phone(&person.phone).into(),
    );
    let mut pieces = vec![contact(name, phone, around.mine, cx).into_any_element()];
    if !around.mine {
        let (person, pressed) = (person.clone(), around.pressed.clone());
        pieces.push(
            link_line("write-to-them", "Write to them", cx)
                .on_click(move |_, window, cx| {
                    pressed(Pressed::WriteTo(person.clone()), window, cx);
                })
                .into_any_element(),
        );
    }
    pieces
}

/// Cards side by side, each a small picture with its text.
fn slides<'a>(
    cards: impl Iterator<Item = (Option<&'a FileRef>, &'a str)>,
    around: &Around,
    cx: &App,
) -> AnyElement {
    let soft = cx.theme().colors.soft;
    div()
        .flex()
        .gap(px(8.0))
        .mt(px(7.0))
        .mb(px(3.0))
        .children(cards.map(|(file, text)| {
            let source = file.and_then(|file| (around.picture)(file));
            div()
                .flex_none()
                .w(px(124.0))
                .child(picture(source, 124.0, 84.0, cx).mb(px(3.0)))
                .when(!text.is_empty(), |this| {
                    this.child(
                        div()
                            .text_size(px(12.0))
                            .line_height(px(16.0))
                            .text_color(soft)
                            .child(SharedString::from(text.to_string())),
                    )
                })
        }))
        .into_any_element()
}
