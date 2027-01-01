//! The fields of a special kind of template as an agent writes them. They are read off the types
//! here, and an agent that gives only the kind is told what they are.

use blank_whatsapp::{
    Booking, ButtonKind, Carousel, CarouselCard, Category, CodeApp, CodeApps, CodeText, Field,
    LimitedOffer, PartButton, ProductCarousel, Refusal, Shape, Template, TemplateKind,
    rules::{files::Attached, message::card_not_finished},
};
use serde::{Deserialize, de::DeserializeOwned};
use serde_json::{Map, Value};

use super::{given::button, written::by_path};
use crate::whatsapp::library::call::wrong;

#[derive(Deserialize)]
struct Cards {
    cards: Vec<Card>,
}

#[derive(Deserialize)]
struct Card {
    /// The path of a picture or a video.
    file: String,
    #[serde(default)]
    text: String,
    buttons: Vec<PartButton>,
}

#[derive(Deserialize)]
struct Offer {
    offer: String,
    code: String,
    label: String,
    address: String,
    #[serde(default)]
    sample: String,
    #[serde(default = "yes")]
    shows_end: bool,
}

fn yes() -> bool {
    true
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Visit {
    join: String,
    change: String,
    notes: String,
}

/// What can be chosen for every login code, as Meta has it when nobody has chosen.
#[derive(Deserialize)]
struct Code {
    #[serde(default = "yes")]
    security: bool,
    #[serde(default = "usual_minutes")]
    expires_minutes: Option<u32>,
    #[serde(default = "usual_button")]
    button: String,
}

#[derive(Deserialize)]
struct CodeInApp {
    apps: Vec<App>,
    /// The app takes the code without a tap.
    #[serde(default)]
    zero_tap: bool,
    /// The business accepts Meta's terms for that.
    #[serde(default)]
    accepted: bool,
    #[serde(default = "autofill")]
    label: String,
    #[serde(default = "yes")]
    security: bool,
    #[serde(default = "usual_minutes")]
    expires_minutes: Option<u32>,
    #[serde(default = "usual_button")]
    button: String,
}

fn usual_minutes() -> Option<u32> {
    CodeText::default().expires_minutes
}

fn usual_button() -> String {
    CodeText::default().button
}

fn autofill() -> String {
    "Autofill".to_string()
}

#[derive(Deserialize)]
struct App {
    package: String,
    hash: String,
}

#[derive(Deserialize)]
struct Products {
    show: Show,
    #[serde(default)]
    label: String,
    #[serde(default)]
    address: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum Show {
    One,
    Several,
    Cards,
}

#[derive(Deserialize)]
struct Checkout {
    #[serde(default)]
    quick_replies: Vec<String>,
}

#[derive(Deserialize)]
struct Nothing {}

/// The kinds a category has, by the names an agent knows them by.
fn kinds(category: Category) -> &'static [&'static str] {
    match category {
        Category::Marketing => &[
            "carousel",
            "limited-time offer",
            "catalog",
            "products",
            "order details",
        ],
        Category::Utility => &["booking", "order details", "order status"],
        Category::Authentication => &["code in app"],
    }
}

/// Takes over the fields of a special kind, and says what is wrong with them.
pub(super) fn special_kind(template: &mut Template, mut given: Map<String, Value>) -> Vec<Refusal> {
    let (category, kind) = (template.category, given.remove("kind"));
    let kind = kind.as_ref().and_then(Value::as_str).unwrap_or_default();
    let plain_code = category == Category::Authentication && kind.is_empty();
    if !plain_code && !kinds(category).contains(&kind) {
        let others = [
            Category::Marketing,
            Category::Utility,
            Category::Authentication,
        ];
        let other = others.iter().find(|other| kinds(**other).contains(&kind));
        let why = format!("special.kind can be: {}.", kinds(category).join(", "));
        let why = Refusal::at("special", why);
        return vec![match other {
            Some(other) => why.next(format!("category {} for {kind}", other.name())),
            None => why,
        }];
    }
    let read = match kind {
        "" => read(given).map(
            |(
                Code {
                    security,
                    expires_minutes,
                    button,
                },
                more,
            )| {
                template.code = CodeText {
                    security,
                    expires_minutes,
                    button,
                };
                (TemplateKind::CopyCode, more)
            },
        ),
        "carousel" => read(given).and_then(|(cards, more)| Ok((carousel(cards)?, more))),
        "limited-time offer" => read(given).map(|(offer, more)| (limited_offer(offer), more)),
        "booking" => read(given).map(|(visit, more): (Visit, _)| {
            let booking = Booking {
                join: visit.join,
                change: visit.change,
                notes: visit.notes,
            };
            (TemplateKind::Booking(booking), more)
        }),
        "code in app" => read(given).map(|(code, more)| (app_code(template, code), more)),
        "catalog" => read(given).map(|(Nothing {}, more)| (TemplateKind::Catalog, more)),
        "products" => read(given).map(|(shown, more)| (products(shown), more)),
        "order status" => read(given).map(|(Nothing {}, more)| (TemplateKind::OrderStatus, more)),
        // In an offer it is a button that buys one product.
        _ if category == Category::Marketing => read(given).map(|(with, more): (Checkout, _)| {
            let quick_replies = with.quick_replies;
            (TemplateKind::CheckoutButton { quick_replies }, more)
        }),
        _ => read(given).map(|(Nothing {}, more)| (TemplateKind::OrderDetails, more)),
    };
    match read {
        Ok((kind, more)) => {
            template.kind = kind;
            more.into_iter().collect()
        }
        Err(why) => vec![why],
    }
}

/// Reads the fields of a kind. Without any the answer lists them, as a note when none is needed.
fn read<T: DeserializeOwned>(given: Map<String, Value>) -> Result<(T, Option<Refusal>), Refusal> {
    let shape = Shape::of::<T>(&[]);
    let takes = format!("special takes: {}.", named(shape.fields()));
    let only_kind = given.is_empty() && !shape.fields().is_empty();
    if only_kind && shape.fields().iter().any(|field| field.needed) {
        return Err(Refusal::at("special", takes));
    }
    let given = Value::Object(given);
    if let Some(why) = wrong(&given, &shape, "special") {
        return Err(Refusal::at("special", why).next(takes));
    }
    let read = serde_json::from_value(given);
    let read = read.map_err(|error| Refusal::at("special", format!("special: {error}")))?;
    Ok((
        read,
        only_kind.then(|| Refusal::at("special", takes).warning()),
    ))
}

/// The fields in one line, each with those that stand in it.
fn named(fields: &[Field]) -> String {
    let one = |field: &Field| {
        let mut said = field.name.to_string();
        match &field.shape {
            Shape::OneOf(words) => said += &format!(" ({})", words.join(" or ")),
            shape if !shape.fields().is_empty() => {
                said += &format!(" [{}]", named(shape.fields()));
            }
            _ => {}
        }
        if !field.needed {
            said += " (optional)";
        }
        said
    };
    let fields: Vec<String> = fields.iter().map(one).collect();
    fields.join(", ")
}

/// Every card has the buttons of the first.
fn carousel(Cards { cards }: Cards) -> Result<TemplateKind, Refusal> {
    let kinds = |card: &Card| -> Vec<ButtonKind> {
        card.buttons.iter().map(|button| button.kind).collect()
    };
    let first = cards.first().map(kinds).unwrap_or_default();
    let fits = [
        ButtonKind::Reply,
        ButtonKind::Website,
        ButtonKind::PhoneNumber,
    ];
    let fine = first.len() <= 2 && first.iter().all(|kind| fits.contains(kind));
    let other = cards.iter().position(|card| !fine || kinds(card) != first);
    if let Some(place) = other {
        return Err(Refusal::at("special", card_not_finished(place)));
    }
    let video = cards
        .first()
        .is_some_and(|card| Attached::of(&card.file) == Some(Attached::Video));
    let cards: Vec<CarouselCard> = cards
        .into_iter()
        .map(|card| {
            let mut made = CarouselCard {
                file: (!card.file.trim().is_empty()).then(|| by_path(card.file.trim())),
                text: card.text,
                ..CarouselCard::default()
            };
            for (side, button) in card.buttons.into_iter().enumerate() {
                made.labels[side] = button.text;
                made.values[side] = button.value.trim().to_string();
            }
            made
        })
        .collect();
    Ok(TemplateKind::Carousel(Carousel {
        video,
        has_text: cards.iter().any(|card| !card.text.trim().is_empty()),
        buttons: [first.first().copied(), first.get(1).copied()],
        cards,
    }))
}

/// A website button, whose address may end with a variable.
fn website(label: String, address: String, sample: &String) -> blank_whatsapp::TemplateButton {
    let given = PartButton {
        kind: ButtonKind::Website,
        text: label,
        value: address,
    };
    button(given, Some(sample))
}

fn limited_offer(offer: Offer) -> TemplateKind {
    let website = website(offer.label, offer.address, &offer.sample);
    TemplateKind::LimitedOffer(LimitedOffer {
        offer: offer.offer,
        shows_end: offer.shows_end,
        code: offer.code,
        label: website.text,
        address: website.value,
        dynamic: website.dynamic,
        sample: website.sample,
    })
}

fn products(products: Products) -> TemplateKind {
    match products.show {
        Show::One => TemplateKind::OneProduct,
        Show::Several => TemplateKind::SeveralProducts,
        Show::Cards => {
            let by_website = !products.address.trim().is_empty();
            let website = website(products.label, products.address, &String::new());
            TemplateKind::ProductCarousel(ProductCarousel {
                website: by_website,
                label: website.text,
                address: website.value,
                dynamic: website.dynamic,
            })
        }
    }
}

fn app_code(template: &mut Template, code: CodeInApp) -> TemplateKind {
    template.code = CodeText {
        security: code.security,
        expires_minutes: code.expires_minutes,
        button: code.button,
    };
    let apps = code.apps.into_iter().map(|app| CodeApp {
        package: app.package,
        hash: app.hash,
    });
    let apps = CodeApps {
        apps: apps.collect(),
        label: code.label,
        accepted: code.accepted,
    };
    match code.zero_tap {
        true => TemplateKind::ZeroTap(apps),
        false => TemplateKind::OneTap(apps),
    }
}
