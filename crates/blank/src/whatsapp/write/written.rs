//! What somebody is writing in the window of one kind of message.

use blank_whatsapp::{
    Add, AddLocation, AskedFor, Card, Contact, Content, FileRef, Header, ListOption, ListSection,
    Location, Product, ProductSection, Refusal, SendMessage,
    rules::{
        message::check,
        place::{NOT_A_PLACE, Place, read_place},
    },
};

use crate::whatsapp::{Say, Show};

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
            Say::Show(what) => showing(what),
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
                | Content::AskFor { text, .. }
                | Content::Catalog { text, .. }
                | Content::Product { text, .. }
                | Content::Products { text, .. }
                | Content::ProductCards { text, .. },
                "text",
            ) => Some(text),
            (Content::List { header, .. } | Content::Products { header, .. }, "header") => {
                Some(header)
            }
            (Content::Buttons { header, .. } | Content::Link { header, .. }, "header") => {
                match header {
                    Header::Text { text } => Some(text),
                    _ => None,
                }
            }
            (
                Content::Buttons { footer, .. }
                | Content::List { footer, .. }
                | Content::Link { footer, .. }
                | Content::Catalog { footer, .. }
                | Content::Product { footer, .. }
                | Content::Products { footer, .. },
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
            (Content::Products { sections, .. }, "sections") => {
                let section = sections.get_mut(next(&mut inner)?)?;
                (inner.next()? == "title").then_some(&mut section.title)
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

    /// The place of a file: `header`, or a card such as `cards.0`.
    pub fn file(&mut self, at: &str) -> Option<&mut Option<FileRef>> {
        let place = next(&mut at.split('.').skip(1)).unwrap_or(0);
        self.files().into_iter().nth(place)
    }

    /// Every place of a file, empty or not.
    pub fn files(&mut self) -> Vec<&mut Option<FileRef>> {
        match &mut self.content {
            Content::Cards { cards, .. } => cards.iter_mut().map(|card| &mut card.file).collect(),
            Content::Buttons { header, .. } | Content::Link { header, .. } => match header {
                Header::Image { file } | Header::Video { file } | Header::Document { file } => {
                    vec![file]
                }
                _ => Vec::new(),
            },
            _ => Vec::new(),
        }
    }

    /// How many options a list has.
    pub fn options(&self) -> usize {
        match &self.content {
            Content::List { sections, .. } => {
                sections.iter().map(|section| section.options.len()).sum()
            }
            _ => 0,
        }
    }

    /// Adds an empty button, option, section or card. `at` names what gets one more, such as
    /// `sections.0.options`. Gives the name of the first field of the new one.
    pub fn add(&mut self, at: &str) -> Option<String> {
        let mut path = at.split('.').skip(1);
        let (place, field) = match &mut self.content {
            Content::Buttons { buttons, .. } => {
                buttons.push(String::new());
                (buttons.len() - 1, "")
            }
            Content::List { sections, .. } => match next(&mut path) {
                Some(section) => {
                    let options = &mut sections.get_mut(section)?.options;
                    options.push(ListOption::default());
                    (options.len() - 1, ".name")
                }
                None => {
                    sections.push(empty_section());
                    (sections.len() - 1, ".title")
                }
            },
            Content::Products { sections, .. } => {
                sections.push(ProductSection::default());
                (sections.len() - 1, ".title")
            }
            Content::Cards { cards, .. } => {
                let answers = cards.first().map_or(0, |card| card.answers.len());
                cards.push(Card {
                    answers: vec![String::new(); answers],
                    ..Card::default()
                });
                (cards.len() - 1, ".text")
            }
            _ => return None,
        };
        Some(format!("{at}.{place}{field}"))
    }

    /// Takes away the button, option, section, card or product with this name. A section whose
    /// last option goes is taken away with it, unless it is the only one.
    pub fn remove(&mut self, at: &str) {
        let mut path = at.split('.').skip(1);
        let Some(place) = next(&mut path) else {
            return;
        };
        match &mut self.content {
            Content::Buttons { buttons, .. } if place < buttons.len() => {
                buttons.remove(place);
            }
            Content::Cards { cards, .. } if place < cards.len() => {
                cards.remove(place);
            }
            Content::List { sections, .. } if place < sections.len() => {
                let option = next(&mut path.skip(1));
                let section = &mut sections[place];
                if let Some(option) = option.filter(|option| *option < section.options.len()) {
                    section.options.remove(option);
                }
                let empty = section.options.is_empty() && sections.len() > 1;
                if option.is_none() || empty {
                    sections.remove(place);
                }
            }
            Content::ProductCards { products, .. } if place < products.len() => {
                products.remove(place);
            }
            Content::Products { sections, .. } if place < sections.len() => {
                let products = &mut sections[place].products;
                match next(&mut path.skip(1)) {
                    Some(product) if product < products.len() => {
                        products.remove(product);
                    }
                    Some(_) => {}
                    None => {
                        sections.remove(place);
                    }
                }
            }
            _ => {}
        }
    }

    /// The products of a message with several of them: all, or those of one section.
    pub fn products(&mut self, at: &str) -> Option<&mut Vec<Product>> {
        match &mut self.content {
            Content::ProductCards { products, .. } => Some(products),
            Content::Products { sections, .. } => {
                let section = next(&mut at.split('.').skip(1))?;
                Some(&mut sections.get_mut(section)?.products)
            }
            _ => None,
        }
    }

    /// Whether a product is missing that the message is about.
    pub fn lacks_product(&self) -> bool {
        match &self.content {
            Content::Product { product, .. } => product.code.is_empty(),
            Content::Products { sections, .. } => {
                sections.iter().any(|section| section.products.is_empty())
            }
            _ => false,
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

/// An empty message that shows something from the catalog.
fn showing(what: Show) -> Content {
    let (text, footer) = (String::new(), String::new());
    match what {
        Show::Catalog => Content::Catalog {
            text,
            footer,
            product: None,
            products: 0,
        },
        Show::OneProduct => Content::Product {
            product: Product {
                code: String::new(),
                name: String::new(),
                price: None,
                description: String::new(),
                picture: None,
            },
            text,
            footer,
        },
        Show::SeveralProducts => Content::Products {
            header: String::new(),
            text,
            footer,
            sections: vec![ProductSection::default()],
        },
        Show::ProductCards => Content::ProductCards {
            text,
            products: Vec::new(),
        },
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_section_goes_with_its_last_option() {
        let mut list = Written::new(Say::List);
        assert_eq!(list.add("sections").as_deref(), Some("sections.1.title"));
        let first = list.add("sections.1.options");
        assert_eq!(first.as_deref(), Some("sections.1.options.1.name"));
        *list.words("sections.1.options.1.name").unwrap() = "Repairs".to_string();

        list.remove("sections.1.options.0");
        assert_eq!(list.words("sections.1.options.0.name").unwrap(), "Repairs");
        list.remove("sections.0.options.0");
        assert_eq!(list.words("sections.0.options.0.name").unwrap(), "Repairs");
        assert!(list.words("sections.1.title").is_none());

        list.remove("sections.0.options.0");
        assert!(list.words("sections.0.title").is_some());
        assert_eq!(list.options(), 0);
    }
}
