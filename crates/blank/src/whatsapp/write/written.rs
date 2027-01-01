//! What somebody is writing in the window of one kind of message.

use blank_whatsapp::{
    Add, AddLocation, AskedFor, Card, Contact, Content, Header, ListOption, ListSection, Location,
    Refusal, SendMessage,
    rules::{
        message::check,
        place::{NOT_A_PLACE, Place, read_place},
    },
};

use crate::whatsapp::Say;

/// How long a call button works, in minutes, with the words for it.
pub const CALL_BUTTON_WORKS: [(u32, &str); 4] = [
    (60, "1 hour"),
    (24 * 60, "1 day"),
    (7 * 24 * 60, "7 days"),
    (30 * 24 * 60, "30 days"),
];

/// The message as it stands now. Its fields are known by the names the rules use, such as
/// `buttons.0` or `sections.1.options.0.name`, and the place on the map as `place`.
pub struct Written {
    pub content: Content,
    /// A link to the map, or two numbers, as it was typed.
    place: String,
}

impl Written {
    /// An empty message of this kind.
    pub fn new(what: Say) -> Self {
        let text = String::new();
        let ask = |what| Content::AskFor {
            text: String::new(),
            what,
        };
        let content = match what {
            Say::Buttons => Content::Buttons {
                header: Header::None,
                text,
                footer: String::new(),
                buttons: vec![String::new()],
            },
            Say::List => Content::List {
                header: String::new(),
                text,
                footer: String::new(),
                button: "Choose".to_string(),
                sections: vec![empty_section()],
            },
            Say::Link => Content::Link {
                header: Header::None,
                text,
                footer: String::new(),
                label: String::new(),
                address: String::new(),
            },
            Say::CallButton => Content::CallButton {
                text,
                label: "Call now".to_string(),
                minutes: Some(7 * 24 * 60),
            },
            Say::Cards => Content::Cards {
                text,
                cards: vec![Card::default(); 2],
            },
            Say::Location => Content::Location(Location::default()),
            Say::Contact => Content::Contact(Contact::default()),
            Say::AskLocation => ask(AskedFor::Location),
            Say::AskAddress => ask(AskedFor::Address),
            Say::AskNumber => ask(AskedFor::PhoneNumber),
        };
        Self {
            content,
            place: String::new(),
        }
    }

    /// The words of one field.
    pub fn words(&mut self, at: &str) -> Option<&mut String> {
        let mut path = at.split('.');
        let (field, mut inner) = (path.next()?, path);
        match (&mut self.content, field) {
            (Content::Location(_), "place") => Some(&mut self.place),
            (Content::Location(place), "name") => Some(&mut place.name),
            (Content::Location(place), "address") => Some(&mut place.address),
            (Content::Contact(contact), "name") => Some(&mut contact.name),
            (Content::Contact(contact), "phone") => Some(&mut contact.phone),
            (Content::Contact(contact), "email") => Some(&mut contact.email),
            (Content::Contact(contact), "company") => Some(&mut contact.company),
            (
                Content::Buttons { text, .. }
                | Content::List { text, .. }
                | Content::Link { text, .. }
                | Content::CallButton { text, .. }
                | Content::Cards { text, .. }
                | Content::AskFor { text, .. },
                "text",
            ) => Some(text),
            (Content::List { header, .. }, "header") => Some(header),
            (Content::Buttons { header, .. } | Content::Link { header, .. }, "header") => {
                match header {
                    Header::Text { text } => Some(text),
                    _ => None,
                }
            }
            (
                Content::Buttons { footer, .. }
                | Content::List { footer, .. }
                | Content::Link { footer, .. },
                "footer",
            ) => Some(footer),
            (Content::List { button, .. }, "button") => Some(button),
            (Content::Link { label, .. } | Content::CallButton { label, .. }, "label") => {
                Some(label)
            }
            (Content::Link { address, .. }, "address") => Some(address),
            (Content::Buttons { buttons, .. }, "buttons") => buttons.get_mut(next(&mut inner)?),
            (Content::List { sections, .. }, "sections") => {
                let section = sections.get_mut(next(&mut inner)?)?;
                if inner.next()? == "title" {
                    return Some(&mut section.title);
                }
                let option = section.options.get_mut(next(&mut inner)?)?;
                match inner.next()? {
                    "name" => Some(&mut option.name),
                    _ => Some(&mut option.note),
                }
            }
            (Content::Cards { cards, .. }, "cards") => {
                let card = cards.get_mut(next(&mut inner)?)?;
                match inner.next()? {
                    "text" => Some(&mut card.text),
                    "label" => Some(&mut card.label),
                    "address" => Some(&mut card.address),
                    _ => card.answers.get_mut(next(&mut inner)?),
                }
            }
            _ => None,
        }
    }

    /// Everything that is wrong with it.
    pub fn mistakes(&self) -> Vec<Refusal> {
        if !matches!(self.content, Content::Location(_)) {
            return check(&self.content);
        }
        match read_place(&self.place) {
            Some(_) => Vec::new(),
            None if self.place.trim().is_empty() => vec![Refusal::empty("place", NOT_A_PLACE)],
            None => vec![Refusal::at("place", NOT_A_PLACE)],
        }
    }

    /// The message as it goes out.
    pub fn finished(&self) -> Content {
        let mut content = self.content.clone();
        match &mut content {
            Content::Location(place) => {
                if let Some(Place::Point(latitude, longitude)) = read_place(&self.place) {
                    (place.latitude, place.longitude) = (latitude, longitude);
                }
            }
            Content::Cards { cards, .. } => {
                for card in cards.iter_mut().filter(|card| !card.answers.is_empty()) {
                    card.label.clear();
                    card.address.clear();
                }
            }
            _ => {}
        }
        content
    }

    /// What `send_message` takes of it. Who it goes to is for the caller to say.
    pub fn outgoing(&self) -> SendMessage {
        let content = self.finished();
        let link = read_place(&self.place);
        match (content, link) {
            (Content::Location(place), Some(Place::Link(link))) => SendMessage {
                add: Some(Add {
                    location: Some(AddLocation {
                        name: place.name,
                        address: place.address,
                        link: Some(link),
                    }),
                    ..Add::default()
                }),
                ..SendMessage::default()
            },
            (content, _) => SendMessage {
                content: Some(Box::new(content)),
                ..SendMessage::default()
            },
        }
    }
}

/// A section of a list with one empty option.
pub fn empty_section() -> ListSection {
    ListSection {
        title: String::new(),
        options: vec![ListOption::default()],
    }
}

fn next<'a>(path: &mut impl Iterator<Item = &'a str>) -> Option<usize> {
    path.next()?.parse().ok()
}
