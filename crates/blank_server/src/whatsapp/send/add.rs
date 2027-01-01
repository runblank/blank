//! What an agent gives for a message: its text, and the one thing that goes with it.

use blank_whatsapp::{
    Add, AddCard, Card, Contact, Content, FileRef, Header, Location, Product, ProductSection,
    Refusal, rules::files::Attached,
};

use crate::whatsapp::files::wont_work;

/// A message, and where an agent gave what a form has under another name.
pub(super) struct Added {
    pub(super) content: Content,
    places: Vec<(&'static str, String)>,
    /// The link that says where its place is.
    pub(super) map: Option<String>,
}

impl Added {
    fn new<const N: usize>(content: Content, places: [(&'static str, &str); N]) -> Added {
        let places = places.map(|(form, agent)| (form, format!("add.{agent}")));
        let places = places.into();
        Added {
            content,
            places,
            map: None,
        }
    }

    /// The same refusal, at the place an agent knows.
    pub(super) fn at(&self, mut wrong: Refusal) -> Refusal {
        let at = wrong.at.take().unwrap_or_default();
        let known = self.places.iter().find_map(|(form, agent)| {
            let rest = at.strip_prefix(form)?;
            (rest.is_empty() || rest.starts_with('.')).then(|| format!("{agent}{rest}"))
        });
        wrong.at = known.or((!at.is_empty()).then_some(at));
        wrong
    }
}

/// The messages it becomes: one, or one for each file. `business` stands above a list of
/// products, where Meta wants something.
pub(super) fn messages(
    text: String,
    add: Option<Add>,
    business: &str,
) -> Result<Vec<Added>, Vec<Refusal>> {
    let Add {
        files,
        sticker,
        voice,
        buttons,
        list,
        link,
        call_button,
        cards,
        location,
        contact,
        ask_for,
        flow,
        products,
    } = add.unwrap_or_default();
    let mut all = Vec::new();
    // Only what can't have words of its own leaves the text over.
    let mut alone = Vec::new();
    let words = || text.clone();
    if !files.is_empty() {
        all.push(with_files(&files, &text)?);
    }
    if let Some(path) = sticker {
        let content = Content::Sticker { file: file(&path) };
        alone.push(Added::new(content, [("file", "sticker")]));
    }
    if let Some(path) = voice {
        let content = Content::Voice {
            file: file(&path),
            seconds: 0,
        };
        alone.push(Added::new(content, [("file", "voice")]));
    }
    if !buttons.is_empty() {
        let content = Content::Buttons {
            header: Header::None,
            text: words(),
            footer: String::new(),
            buttons,
        };
        all.push(vec![Added::new(content, [("buttons", "buttons")])]);
    }
    if let Some(list) = list {
        let content = Content::List {
            header: String::new(),
            text: words(),
            footer: String::new(),
            button: list.button,
            sections: list.sections,
        };
        let places = [("button", "list.button"), ("sections", "list.sections")];
        all.push(vec![Added::new(content, places)]);
    }
    if let Some(link) = link {
        let content = Content::Link {
            header: Header::None,
            text: words(),
            footer: String::new(),
            label: link.label,
            address: link.address,
        };
        let places = [("label", "link.label"), ("address", "link.address")];
        all.push(vec![Added::new(content, places)]);
    }
    if let Some(label) = call_button {
        let content = Content::CallButton {
            text: words(),
            label,
            minutes: None,
        };
        all.push(vec![Added::new(content, [("label", "call_button")])]);
    }
    if !cards.is_empty() {
        let cards = cards.into_iter().map(card).collect();
        let content = Content::Cards {
            text: words(),
            cards,
        };
        all.push(vec![Added::new(content, [("cards", "cards")])]);
    }
    if let Some(place) = location {
        let content = Content::Location(Location {
            name: place.name,
            address: place.address,
            ..Location::default()
        });
        let mut added = Added::new(content, [("address", "location.address")]);
        added.map = place.link;
        alone.push(added);
    }
    if let Some(person) = contact {
        let content = Content::Contact(Contact {
            name: person.name,
            phone: person.phone,
            ..Contact::default()
        });
        let places = [("name", "contact.name"), ("phone", "contact.phone")];
        alone.push(Added::new(content, places));
    }
    if let Some(what) = ask_for {
        let content = Content::AskFor {
            text: words(),
            what,
        };
        all.push(vec![Added::new(content, [])]);
    }
    if let Some(flow) = flow {
        let content = Content::Flow {
            text: words(),
            label: String::new(),
            flow,
        };
        all.push(vec![Added::new(content, [("flow", "flow")])]);
    }
    if !products.is_empty() {
        let content = selling(words(), &products, business);
        let places = [("product", "products"), ("sections", "products")];
        all.push(vec![Added::new(content, places)]);
    }
    if all.len() + alone.len() > 1 {
        return Err(vec![Refusal::at("add", "add holds exactly one of these.")]);
    }
    if let Some(added) = alone.pop() {
        // It goes without words, so they go before it.
        let before = (!text.trim().is_empty()).then(|| Added::new(Content::Text { text }, []));
        return Ok(before.into_iter().chain([added]).collect());
    }
    Ok(match all.pop() {
        Some(added) => added,
        None => vec![Added::new(Content::Text { text }, [])],
    })
}

/// One message for each file, the words under the first one.
fn with_files(paths: &[String], text: &str) -> Result<Vec<Added>, Vec<Refusal>> {
    let (mut all, mut wrong) = (Vec::new(), Vec::new());
    for (place, path) in paths.iter().enumerate() {
        let (file, at) = (file(path), format!("files.{place}"));
        let text = if place == 0 {
            text.to_string()
        } else {
            String::new()
        };
        let content = match Attached::of(&file.name) {
            Some(Attached::Photo) => Content::Photo { file, text },
            Some(Attached::Video) => Content::Video { file, text },
            Some(_) => Content::Document { file, text },
            None => {
                wrong.push(wont_work(&format!("add.{at}"), &file.name));
                continue;
            }
        };
        all.push(Added::new(content, [("file", &at)]));
    }
    if wrong.is_empty() {
        Ok(all)
    } else {
        Err(wrong)
    }
}

/// A file as an agent names it, before anybody looked at it.
fn file(path: &str) -> FileRef {
    FileRef {
        name: path.rsplit(['/', '\\']).next().unwrap_or(path).to_string(),
        path: Some(path.to_string()),
        ..FileRef::default()
    }
}

fn card(card: AddCard) -> Card {
    Card {
        file: Some(file(&card.picture)),
        text: card.text,
        label: card.label,
        address: card.address,
        answers: card.answers,
    }
}

/// One code is one product, several are a list, and `all` is the whole catalog.
fn selling(text: String, codes: &[String], business: &str) -> Content {
    let product = |code: &String| Product {
        code: code.trim().to_string(),
        name: String::new(),
        price: None,
        description: String::new(),
        picture: None,
    };
    let footer = String::new();
    match codes {
        [all] if all.trim() == "all" => Content::Catalog {
            text,
            footer,
            product: None,
            products: 0,
        },
        [code] => Content::Product {
            product: product(code),
            text,
            footer,
        },
        _ => Content::Products {
            header: business.to_string(),
            text,
            footer,
            sections: vec![ProductSection {
                title: String::new(),
                products: codes.iter().map(product).collect(),
            }],
        },
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn kinds(text: &str, add: serde_json::Value) -> Vec<&'static str> {
        let add = serde_json::from_value(add).unwrap();
        let made = messages(text.to_string(), add, "Hillside");
        let made = made.unwrap_or_default();
        made.iter().map(|added| added.content.kind()).collect()
    }

    #[test]
    fn what_an_agent_adds_becomes_messages() {
        assert_eq!(kinds("Hi", json!(null)), ["text"]);
        assert_eq!(
            kinds("Hi", json!({ "files": ["/a/b.JPG", "/a/c.pdf"] })),
            ["photo", "document"]
        );
        assert_eq!(
            kinds("Hi", json!({ "sticker": "a.webp" })),
            ["text", "sticker"]
        );
        assert_eq!(kinds("", json!({ "voice": "a.wav" })), ["voice"]);
        assert_eq!(kinds("Hi", json!({ "products": ["all"] })), ["catalog"]);
        assert_eq!(kinds("Hi", json!({ "products": ["A", "B"] })), ["products"]);
        let two = json!({ "buttons": ["Yes"], "flow": "Visit" });
        assert!(kinds("Hi", two).is_empty());
    }

    #[test]
    fn a_mistake_is_named_where_the_agent_made_it() {
        let add = json!({ "files": ["/a.jpg", "/b.mp4"] });
        let add = serde_json::from_value(add).unwrap();
        let made = messages(String::new(), Some(add), "").unwrap_or_default();
        let at = |at: &str| made[1].at(Refusal::at(at, "no")).at;
        assert_eq!(at("file").as_deref(), Some("add.files.1"));
        assert_eq!(at("text").as_deref(), Some("text"));
    }
}
