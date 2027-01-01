use std::collections::BTreeMap;

use blank_whatsapp::{
    Booking, ButtonKind, Carousel, FileRef, Header, LimitedOffer, SentBooking, SentButton,
    SentCard, SentSpecial, SentTemplate, Template, TemplateKind,
};

/// The code that stands in a login message while nobody has asked for one.
const CODE: &str = "123456";

/// How long an offer runs in a preview, and how far away a visit is, in seconds.
const A_MONTH: i64 = 31 * 24 * 60 * 60;
const A_WEEK: i64 = 7 * 24 * 60 * 60;

/// How a template will look once it is sent, with its samples in the places of its variables.
/// A variable without a sample stays as it is written.
///
/// What only some kinds have and the template doesn't hold, such as the products or the
/// order, is left out: whoever shows the template puts it into `special`.
pub fn with_samples(template: &Template) -> SentTemplate {
    let mut sent = SentTemplate {
        name: template.name.clone(),
        language: template.language.clone(),
        category: template.category,
        header: match &template.header {
            Header::Text { text } => Header::Text {
                text: filled(text, &template.header_samples),
            },
            header => header.clone(),
        },
        body: filled(&template.body, &template.samples),
        footer: template.footer.clone(),
        buttons: template
            .buttons
            .iter()
            .map(|button| one_button(button.kind, &button.text, &button.value))
            .collect(),
        ..SentTemplate::default()
    };
    match &template.kind {
        TemplateKind::Carousel(carousel) => sent.special = Some(slides(carousel)),
        TemplateKind::LimitedOffer(offer) => {
            sent.buttons = vec![one_button(
                ButtonKind::Website,
                &offer.label,
                &offer.address,
            )];
            sent.special = Some(limited(offer));
        }
        TemplateKind::Booking(booking) => sent.special = Some(visit(booking)),
        TemplateKind::CopyCode => {
            login(&mut sent, template, &template.code.button, CODE);
        }
        TemplateKind::OneTap(apps) | TemplateKind::ZeroTap(apps) => {
            login(&mut sent, template, &apps.label, "");
        }
        TemplateKind::Catalog => sent.special = Some(SentSpecial::Catalog { product: None }),
        TemplateKind::ProductCarousel(cards) => {
            sent.special = Some(SentSpecial::ProductCards {
                products: Vec::new(),
                label: cards.website.then(|| cards.label.clone()),
            });
        }
        TemplateKind::CheckoutButton { quick_replies } => {
            sent.buttons = quick_replies
                .iter()
                .map(|words| one_button(ButtonKind::Reply, words, ""))
                .collect();
        }
        TemplateKind::Default
        | TemplateKind::OneProduct
        | TemplateKind::SeveralProducts
        | TemplateKind::OrderDetails
        | TemplateKind::OrderStatus => {}
    }
    sent
}

fn one_button(kind: ButtonKind, text: &str, value: &str) -> SentButton {
    SentButton {
        kind,
        text: text.to_owned(),
        value: value.to_owned(),
    }
}

/// The words with each `{{name}}` that has a sample replaced by it.
fn filled(words: &str, samples: &BTreeMap<String, String>) -> String {
    let mut out = String::new();
    let mut rest = words;
    while let Some((before, after)) = rest.split_once("{{") {
        out.push_str(before);
        let sample = after.split_once("}}").and_then(|(name, after)| {
            let sample = samples.get(name).filter(|sample| !sample.is_empty())?;
            Some((sample, after))
        });
        match sample {
            Some((sample, after)) => {
                out.push_str(sample);
                rest = after;
            }
            None => {
                out.push_str("{{");
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

/// The cards to slide through. Where a card may have words and has none yet, an empty line
/// holds their place.
fn slides(carousel: &Carousel) -> SentSpecial {
    let missing = || FileRef {
        mime: if carousel.video { "video/mp4" } else { "" }.to_owned(),
        ..FileRef::default()
    };
    SentSpecial::Carousel {
        cards: carousel
            .cards
            .iter()
            .map(|card| SentCard {
                file: Some(card.file.clone().unwrap_or_else(missing)),
                text: match (carousel.has_text, card.text.is_empty()) {
                    (false, _) => String::new(),
                    (true, true) => "\u{a0}".to_owned(),
                    (true, false) => card.text.clone(),
                },
                buttons: carousel
                    .buttons
                    .iter()
                    .zip(card.labels.iter().zip(&card.values))
                    .filter_map(|(kind, (label, value))| Some(one_button((*kind)?, label, value)))
                    .collect(),
            })
            .collect(),
    }
}

fn limited(offer: &LimitedOffer) -> SentSpecial {
    SentSpecial::LimitedOffer {
        offer: offer.offer.clone(),
        code: offer.code.clone(),
        ends: offer.shows_end.then(|| now() + A_MONTH),
    }
}

fn visit(booking: &Booking) -> SentSpecial {
    SentSpecial::Booking(SentBooking {
        starts: now() + A_WEEK,
        join: booking.join.clone(),
        change: booking.change.clone(),
        notes: booking.notes.clone(),
        ..SentBooking::default()
    })
}

/// The words of a login code, which are Meta's own.
fn login(sent: &mut SentTemplate, template: &Template, button: &str, value: &str) {
    let code = template.samples.get("1").map_or(CODE, String::as_str);
    sent.body = format!("*{code}* is your verification code.");
    if template.code.security {
        sent.body
            .push_str(" For your security, do not share this code.");
    }
    sent.footer = match template.code.expires_minutes {
        Some(minutes) => format!("This code expires in {minutes} minutes."),
        None => String::new(),
    };
    sent.buttons = vec![one_button(ButtonKind::CopyCode, button, value)];
}

fn now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| since.as_secs() as i64)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_variable_without_a_sample_stays_as_it_is() {
        let samples = BTreeMap::from([
            ("1".to_owned(), "Alex".to_owned()),
            ("day".to_owned(), String::new()),
        ]);
        assert_eq!(
            filled("Hi {{1}}, see you {{day}} at {{2}}. {{", &samples),
            "Hi Alex, see you {{day}} at {{2}}. {{"
        );
    }
}
