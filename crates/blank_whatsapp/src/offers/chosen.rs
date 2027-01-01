//! A campaign where Meta chooses the people: a template of its own that Meta fills in by itself,
//! and the list of everybody it may go to.

use std::collections::BTreeMap;

use serde_json::{Map, Value, json};

use crate::{
    ButtonKind, Header, Template, TemplateIds, TemplateKind, ValueFrom, VariableKind, digits,
    filled::on_one_line,
    rules::{
        text::{replace_brackets, written},
        values::slots,
    },
    templates::SEE_PRODUCT,
};

/// What Meta calls a name, a code, the end of a link and everything else, and how many of each
/// it takes.
const NAME: &str = "fn_plain";
const CODE: (&str, usize) = ("coupon_code", 3);
const LINK_END: (&str, usize) = ("url_suffix", 3);
const OTHER: (&str, usize) = ("custom_param", 5);

/// The template of one campaign. What is the same for everybody stands in it already, and the
/// rest has Meta's own names.
pub struct ChosenTemplate {
    template: Template,
    /// Meta's name for each value that comes from a column, by the name `rules::values` has.
    names: BTreeMap<String, String>,
}

impl ChosenTemplate {
    /// What each person of the list is told with.
    pub const ABOUT: [&'static str; 3] = ["PHONE_PLAIN", "FN_PLAIN", "MESSAGE_CUSTOM_ATTRIBUTES"];

    /// The value of a template that Meta picks by itself for each person: the products it shows.
    pub fn picks(kind: &TemplateKind) -> Option<&'static str> {
        match kind {
            TemplateKind::OneProduct => Some("product"),
            TemplateKind::ProductCarousel(_) => Some("products"),
            _ => None,
        }
    }

    /// `people` are the columns with somebody's name. Nothing when the template takes something
    /// that Meta can't put in by itself, such as a product or the end of an offer.
    pub fn new(
        template: &Template,
        values: &BTreeMap<String, ValueFrom>,
        people: &[String],
    ) -> Option<ChosenTemplate> {
        let fits = match &template.kind {
            TemplateKind::Default => !matches!(template.header, Header::Location { .. }),
            TemplateKind::Carousel(_) => true,
            TemplateKind::OneProduct | TemplateKind::ProductCarousel(_) => true,
            TemplateKind::LimitedOffer(offer) => !offer.shows_end,
            _ => false,
        };
        if !fits {
            return None;
        }
        let mut given: Vec<(&str, &String, String)> = Vec::new();
        let (mut names, mut texts) = (BTreeMap::new(), BTreeMap::new());
        let mut samples = BTreeMap::new();
        let picks = ChosenTemplate::picks(&template.kind);
        for slot in slots(template) {
            if picks == Some(slot.key.as_str()) {
                continue;
            }
            let column = match values.get(&slot.key)? {
                ValueFrom::Column(column) => column,
                ValueFrom::Text(text) => {
                    texts.insert(slot.key, on_one_line(text));
                    continue;
                }
            };
            let (kind, most) = match slot.key.as_str() {
                "code" => CODE,
                key if key.starts_with("button.") => LINK_END,
                _ if people.contains(column) => (NAME, 1),
                _ => OTHER,
            };
            let known = given
                .iter()
                .find(|(of, from, _)| (*of, *from) == (kind, column));
            let name = match known {
                Some((.., name)) => name.clone(),
                // Every name of a person is the same to Meta.
                None if kind == NAME => NAME.to_string(),
                None => {
                    let place = given.iter().filter(|(of, ..)| *of == kind).count() + 1;
                    if place > most {
                        return None;
                    }
                    let name = format!("{kind}_{place}");
                    given.push((kind, column, name.clone()));
                    name
                }
            };
            samples.insert(name.clone(), slot.sample);
            names.insert(slot.key, name);
        }
        let template = written_for(template, &texts, &names, samples);
        Some(ChosenTemplate { template, names })
    }

    /// What Meta is asked with for its review, under a name that no other template has.
    pub fn for_review(&self, name: &str, ids: &TemplateIds) -> Option<Value> {
        let mut whole = self.template.for_review(ids)?;
        whole["name"] = name.into();
        whole["parameter_format"] = "named".into();
        let mut links = self
            .names
            .iter()
            .filter(|(key, _)| key.starts_with("button."));
        let parts = all(&mut whole, "components");
        for button in parts.flat_map(|part| all(part, "buttons")) {
            let differs = button["url"]
                .as_str()
                .is_some_and(|url| url.ends_with("{{1}}"));
            let name = match button["type"].as_str() {
                Some("URL") if differs => links.next().map(|(_, name)| name),
                Some("COPY_CODE") => self.names.get("code"),
                _ => None,
            };
            if let Some(name) = name {
                button["param_name"] = name.as_str().into();
            }
        }
        Some(whole)
    }

    /// Lets Meta pick the products of each person from a part of the catalog, in what it is asked
    /// with for its review. Every product opens a website here, and `website` is for a template
    /// that has none. Meta prefers the address that the product has in the catalog.
    pub fn pick_from(&self, part: &str, website: &str, whole: &mut Value) {
        let (label, address) = match &self.template.kind {
            TemplateKind::ProductCarousel(cards) if cards.website => {
                (cards.label.trim(), cards.address.trim())
            }
            _ => (SEE_PRODUCT, website),
        };
        whole["product_set_id"] = part.into();
        let open = json!([{ "type": "URL", "text": label, "url": address }]);
        for part in all(whole, "components") {
            if part["type"] == "BUTTONS" {
                part["buttons"] = open.clone();
            }
            // One card stands for all of them.
            if let Some(cards) = part.get_mut("cards").and_then(Value::as_array_mut) {
                cards.truncate(1);
            }
            let parts = all(part, "cards").flat_map(|card| all(card, "components"));
            for part in parts.filter(|part| part["type"] == "BUTTONS") {
                part["buttons"] = open.clone();
            }
        }
    }

    /// The files that go along as samples.
    pub fn template(&self) -> &Template {
        &self.template
    }

    /// One person of the list with what their message says, and with nothing else about them.
    pub fn person(&self, phone: &str, values: &BTreeMap<String, String>) -> Value {
        let (mut person, mut others) = (None, Map::new());
        for (key, name) in &self.names {
            let value = values.get(key).map(|value| on_one_line(value));
            let Some(value) = value.filter(|value| !value.is_empty()) else {
                continue;
            };
            match name.as_str() {
                NAME => person = Some(value),
                _ => drop(others.insert(name.clone(), value.into())),
            }
        }
        let others = (!others.is_empty()).then_some(others);
        json!([digits(phone), person, others])
    }
}

/// Everything in a list of this name, when there is one. Going there by the name alone would put
/// an empty one in.
fn all<'a>(whole: &'a mut Value, name: &str) -> impl Iterator<Item = &'a mut Value> {
    let list = whole.get_mut(name).and_then(Value::as_array_mut);
    list.into_iter().flatten()
}

/// The template with what is the same for everybody, and Meta's names for the rest.
fn written_for(
    template: &Template,
    texts: &BTreeMap<String, String>,
    names: &BTreeMap<String, String>,
    samples: BTreeMap<String, String>,
) -> Template {
    let put = |text: &str, before: &str| {
        replace_brackets(text, |name| {
            let key = format!("{before}{name}");
            match (texts.get(&key), names.get(&key)) {
                (Some(text), _) => text.clone(),
                (None, known) => written(known.map_or(name, String::as_str)),
            }
        })
    };
    let mut new = template.clone();
    new.variables = VariableKind::Name;
    // Meta bids by itself within the budget.
    (new.highest_price, new.ready) = (None, None);
    new.body = put(&template.body, "");
    if let Header::Text { text } = &mut new.header {
        *text = put(text, "header.");
    }
    (new.header_samples, new.samples) = (samples.clone(), samples);
    for (place, button) in new.buttons.iter_mut().enumerate() {
        match button.kind {
            ButtonKind::Website if button.dynamic => {
                if let Some(end) = texts.get(&format!("button.{place}")) {
                    button.value.push_str(end);
                    button.dynamic = false;
                }
            }
            ButtonKind::CopyCode => {
                button.value = texts.get("code").unwrap_or(&button.value).clone()
            }
            _ => {}
        }
    }
    if let TemplateKind::LimitedOffer(offer) = &mut new.kind {
        if let Some(code) = texts.get("code") {
            offer.code.clone_from(code);
        }
        if let Some(end) = texts.get("button.0").filter(|_| offer.dynamic) {
            offer.address.push_str(end);
            offer.dynamic = false;
        }
    }
    new
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::TemplateButton;

    #[test]
    fn meta_puts_in_what_comes_from_a_column() {
        let website = TemplateButton {
            value: "https://example.com/".to_string(),
            dynamic: true,
            sample: "https://example.com/sale".to_string(),
            ..TemplateButton::new(ButtonKind::Website, "Look")
        };
        let samples = [("1", "Nora"), ("2", "pots"), ("3", "20%"), ("4", "pots")];
        let template = Template {
            body: "Hi {{1}}, {{2}} are {{3}} off. Buy {{4}}!".to_string(),
            samples: samples
                .map(|(key, value)| (key.into(), value.into()))
                .into(),
            buttons: vec![website],
            ..Template::default()
        };
        let column = |name: &str| ValueFrom::Column(name.to_string());
        let mut values: BTreeMap<String, ValueFrom> = [
            ("1", column("Name")),
            ("2", column("Likes")),
            ("3", ValueFrom::Text("30%".to_string())),
            ("4", column("Likes")),
            ("button.0", column("Code")),
        ]
        .map(|(key, value)| (key.to_string(), value))
        .into();
        let people = ["Name".to_string()];
        let chosen = ChosenTemplate::new(&template, &values, &people).unwrap();
        let asked = chosen
            .for_review("sale_1", &TemplateIds::default())
            .unwrap();
        let (body, buttons) = (&asked["components"][0], &asked["components"][1]["buttons"]);
        assert_eq!(asked["name"], "sale_1");
        assert!(body.get("buttons").is_none());
        assert_eq!(
            body["text"],
            "Hi {{fn_plain}}, {{custom_param_1}} are 30% off. Buy {{custom_param_1}}!"
        );
        assert_eq!(buttons[0]["param_name"], "url_suffix_1");

        let of_person = [("1", "Ravi"), ("2", "pans"), ("3", "30%"), ("button.0", "")];
        let of_person = of_person.map(|(key, value)| (key.to_string(), value.to_string()));
        let person = chosen.person("+91 98765 43210", &of_person.into());
        assert_eq!(
            person,
            json!(["919876543210", "Ravi", { "custom_param_1": "pans" }])
        );

        values.remove("3");
        assert!(ChosenTemplate::new(&template, &values, &people).is_none());
    }

    #[test]
    fn meta_picks_the_products_of_each_person() {
        let template = Template {
            body: "A few things that are ready today.".to_string(),
            kind: TemplateKind::ProductCarousel(Default::default()),
            ..Template::default()
        };
        let chosen = ChosenTemplate::new(&template, &BTreeMap::new(), &[]).unwrap();
        let mut asked = chosen
            .for_review("ready_1", &TemplateIds::default())
            .unwrap();
        chosen.pick_from("77", "https://example.com", &mut asked);
        let button = json!({ "type": "URL", "text": "View", "url": "https://example.com" });
        let card = json!({ "components": [
            { "type": "HEADER", "format": "PRODUCT" },
            { "type": "BUTTONS", "buttons": [button] },
        ] });
        assert_eq!(asked["product_set_id"], "77");
        assert_eq!(asked["components"][1]["cards"], json!([card]));
    }
}
