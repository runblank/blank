//! A template with its values, as Meta puts it together.

use serde_json::{Value, json};

use crate::{
    ButtonKind, Clock, Header, SentCard, SentSpecial, SentTemplate, TAKES_GROUP, Template,
    TemplateKind, VariableKind, language_code, rules::text::variables,
};

use super::{
    MetaIds,
    selling::{of_catalog, order_status, order_to_pay, product_section},
};

impl SentTemplate {
    /// What goes under `template`. Meta holds `of` itself and only wants the values for it, each
    /// in its place. Nothing when an id is missing. The clock is the one of the business.
    pub fn for_meta(&self, of: &Template, ids: &MetaIds, clock: &Clock) -> Option<Value> {
        let mut parts = Vec::new();
        let header = match (&self.special, &self.header) {
            (Some(SentSpecial::Product { product }), _) => {
                vec![json!({ "type": "product", "product": of_catalog(product, ids)? })]
            }
            (_, Header::Text { .. }) => match &of.header {
                Header::Text { text } => self.texts(text, "header.", of),
                _ => Vec::new(),
            },
            (_, Header::Location { place }) => {
                let place = place.as_ref()?;
                let place = json!({
                    "latitude": place.latitude.to_string(),
                    "longitude": place.longitude.to_string(),
                    "name": place.name,
                    "address": place.address,
                });
                vec![json!({ "type": "location", "location": place })]
            }
            (_, Header::None) => Vec::new(),
            (_, header) => vec![file(header, ids)?],
        };
        if !header.is_empty() {
            parts.push(json!({ "type": "header", "parameters": header }));
        }
        let body = self.texts(&of.body, "", of);
        if !body.is_empty() {
            parts.push(json!({ "type": "body", "parameters": body }));
        }
        self.add_buttons(of, &mut parts);
        if let Some(special) = &self.special {
            self.add_special(special, of, ids, clock, &mut parts)?;
        }
        let code = language_code(&self.language).unwrap_or(&self.language);
        Some(json!({
            "name": self.name,
            "language": { "code": code },
            "components": parts,
        }))
    }

    fn value(&self, key: &str) -> &str {
        self.values.get(key).map_or("", String::as_str)
    }

    /// The values of the variables in a text. Numbers go by their order, names by their names.
    fn texts(&self, text: &str, before: &str, of: &Template) -> Vec<Value> {
        let mut names = variables(text);
        if of.variables == VariableKind::Number {
            names.sort_by_key(|name| name.parse::<u32>().unwrap_or(u32::MAX));
        }
        let names = names.iter();
        names
            .map(|name| {
                let value = self.value(&format!("{before}{name}"));
                let takes = of.ready_types.get(name).filter(|_| before.is_empty());
                let mut all = match takes.map(String::as_str) {
                    // Meta puts the link of the group there itself.
                    Some(TAKES_GROUP) => json!({ "type": "group_id", "group_id": value }),
                    _ => json!({ "type": "text", "text": value }),
                };
                if of.variables == VariableKind::Name {
                    all["parameter_name"] = name.as_str().into();
                }
                all
            })
            .collect()
    }

    /// The buttons that take a value, each by its place.
    fn add_buttons(&self, of: &Template, parts: &mut Vec<Value>) {
        let text = |text: &str| json!({ "type": "text", "text": text });
        let code = |code: &str| json!({ "type": "coupon_code", "coupon_code": code });
        match &of.kind {
            // Meta wants the code of a login twice, and calls its button a website.
            TemplateKind::CopyCode | TemplateKind::OneTap(_) | TemplateKind::ZeroTap(_) => {
                parts.push(button("url", 0, text(self.value("1"))));
            }
            TemplateKind::LimitedOffer(offer) => {
                parts.push(button("copy_code", 0, code(self.value("code"))));
                if offer.dynamic {
                    parts.push(button("url", 1, text(self.value("button.0"))));
                }
            }
            _ => {
                let buttons = of.buttons.iter().enumerate();
                parts.extend(buttons.filter_map(|(place, one)| match one.kind {
                    ButtonKind::Website if one.dynamic => {
                        let value = self.value(&format!("button.{place}"));
                        Some(button("url", place, text(value)))
                    }
                    ButtonKind::CopyCode => {
                        Some(button("copy_code", place, code(self.value("code"))))
                    }
                    ButtonKind::Flow => {
                        let opens = action(json!({ "flow_token": "unused" }));
                        Some(button("flow", place, opens))
                    }
                    _ => None,
                }));
            }
        }
    }
}

/// What a button gets.
fn button(kind: &str, place: usize, given: Value) -> Value {
    json!({
        "type": "button",
        "sub_type": kind,
        "index": place.to_string(),
        "parameters": [given],
    })
}

fn action(action: Value) -> Value {
    json!({ "type": "action", "action": action })
}

/// The file at the top.
fn file(header: &Header, ids: &MetaIds) -> Option<Value> {
    let file = header.file()?;
    let mut given = ids.file(file)?;
    let kind = match header {
        Header::Image { .. } => "image",
        Header::Document { .. } => {
            given["filename"] = file.name.as_str().into();
            "document"
        }
        _ => "video",
    };
    Some(json!({ "type": kind, kind: given }))
}

impl SentTemplate {
    /// Adds what only a special kind takes.
    fn add_special(
        &self,
        special: &SentSpecial,
        of: &Template,
        ids: &MetaIds,
        clock: &Clock,
        parts: &mut Vec<Value>,
    ) -> Option<()> {
        match special {
            SentSpecial::Carousel { cards } => {
                let cards = cards.iter().enumerate();
                let cards = cards.map(|(place, one)| card(place, one, ids));
                let cards: Vec<Value> = cards.collect::<Option<_>>()?;
                parts.push(json!({ "type": "carousel", "cards": cards }));
            }
            SentSpecial::LimitedOffer { ends, .. } => {
                if let Some(ends) = ends {
                    let ends = json!({ "expiration_time_ms": ends * 1000 });
                    let kind = "limited_time_offer";
                    let given = json!({ "type": kind, kind: ends });
                    parts.push(json!({ "type": kind, "parameters": [given] }));
                }
            }
            SentSpecial::Booking(booking) => {
                let mut visit = json!({ "start_datetime": clock.stamp(booking.starts) });
                if let Some(ends) = booking.ends {
                    visit["end_datetime"] = clock.stamp(ends).into();
                }
                for (key, value) in [
                    ("location", &booking.place),
                    ("phone_number", &booking.phone),
                    ("email", &booking.email),
                ] {
                    if !value.is_empty() {
                        visit[key] = value.as_str().into();
                    }
                }
                let visit = action(json!({ "booking_status": visit }));
                parts.push(button("booking_status", 0, visit));
            }
            SentSpecial::Catalog { product } => {
                let picture = product.as_ref().map(|product| &product.code);
                let opens = action(json!({ "thumbnail_product_retailer_id": picture }));
                parts.push(button("catalog", 0, opens));
            }
            // It stands at the top.
            SentSpecial::Product { .. } => {}
            SentSpecial::Products { sections } => {
                let first = sections.iter().flat_map(|section| &section.products).next();
                let sections = sections.iter();
                let sections: Vec<Value> = sections
                    .map(|section| product_section(&section.title, &section.products))
                    .collect();
                let opens = action(json!({
                    "thumbnail_product_retailer_id": first?.code,
                    "sections": sections,
                }));
                parts.push(button("mpm", 0, opens));
            }
            SentSpecial::ProductCards { products, .. } => {
                let dynamic = matches!(&of.kind, TemplateKind::ProductCarousel(cards) if cards.website && cards.dynamic);
                let cards = products.iter().enumerate().map(|(place, product)| {
                    let given = json!({ "type": "product", "product": of_catalog(product, ids)? });
                    let mut inside = vec![json!({ "type": "header", "parameters": [given] })];
                    if dynamic {
                        // The address of each card ends with the code of its product.
                        let code = json!({ "type": "text", "text": product.code });
                        inside.push(button("url", 0, code));
                    }
                    Some(json!({ "card_index": place, "components": inside }))
                });
                let cards: Vec<Value> = cards.collect::<Option<_>>()?;
                parts.push(json!({ "type": "carousel", "cards": cards }));
            }
            SentSpecial::Payment(payment) => {
                let order = action(json!({ "order_details": order_to_pay(payment, ids)? }));
                parts.push(button("order_details", 0, order));
            }
            SentSpecial::OrderStatus(status) => {
                let kind = "order_status";
                let given = json!({ "type": kind, kind: order_status(status, ids) });
                parts.push(json!({ "type": kind, "parameters": [given] }));
            }
        }
        Some(())
    }
}

/// One card of a carousel. Its answers come back with the words on them.
fn card(place: usize, card: &SentCard, ids: &MetaIds) -> Option<Value> {
    let file = card.file.as_ref()?;
    let kind = match file.mime.starts_with("video/") {
        true => "video",
        false => "image",
    };
    let given = json!({ "type": kind, kind: ids.file(file)? });
    let mut inside = vec![json!({ "type": "header", "parameters": [given] })];
    let buttons = card.buttons.iter().enumerate();
    inside.extend(buttons.filter_map(|(place, one)| {
        let payload = json!({ "type": "payload", "payload": one.text });
        (one.kind == ButtonKind::Reply).then(|| button("quick_reply", place, payload))
    }));
    Some(json!({ "card_index": place, "components": inside }))
}
