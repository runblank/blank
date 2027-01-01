//! Where the words of the special kinds stand, by the names that the rules have for them, such
//! as `kind.notes` or `kind.cards.0.text`.

use blank_whatsapp::{CodeApps, TemplateKind};

/// What stands in front of the name of every field that only one kind of template has.
pub const OF_KIND: &str = "kind.";

/// The words that the field `at` of this kind holds. `None` when it has no such field.
pub fn words_of<'a>(kind: &'a mut TemplateKind, at: &str) -> Option<&'a mut String> {
    let field = at.strip_prefix(OF_KIND)?;
    Some(match (kind, field) {
        (TemplateKind::Booking(booking), "join") => &mut booking.join,
        (TemplateKind::Booking(booking), "change") => &mut booking.change,
        (TemplateKind::Booking(booking), "notes") => &mut booking.notes,
        (TemplateKind::Carousel(carousel), field) => {
            let (place, field) = field.strip_prefix("cards.")?.split_once('.')?;
            let card = carousel.cards.get_mut(place.parse::<usize>().ok()?)?;
            match field {
                "text" => &mut card.text,
                "labels.0" => &mut card.labels[0],
                "labels.1" => &mut card.labels[1],
                "values.0" => &mut card.values[0],
                "values.1" => &mut card.values[1],
                _ => return None,
            }
        }
        (TemplateKind::LimitedOffer(offer), field) => match field {
            "offer" => &mut offer.offer,
            "code" => &mut offer.code,
            "label" => &mut offer.label,
            "address" => &mut offer.address,
            "sample" => &mut offer.sample,
            _ => return None,
        },
        (TemplateKind::ProductCarousel(cards), field) => match field {
            "label" => &mut cards.label,
            "address" => &mut cards.address,
            _ => return None,
        },
        (TemplateKind::CheckoutButton { quick_replies }, field) => {
            let place = field.strip_prefix("quick_replies.")?;
            quick_replies.get_mut(place.parse::<usize>().ok()?)?
        }
        (kind, "label") => &mut apps_of(kind)?.label,
        (kind, field) => {
            let (place, field) = field.strip_prefix("apps.")?.split_once('.')?;
            let app = apps_of(kind)?.apps.get_mut(place.parse::<usize>().ok()?)?;
            match field {
                "package" => &mut app.package,
                "hash" => &mut app.hash,
                _ => return None,
            }
        }
    })
}

/// The apps of a login code, when it is one that an app fills in.
pub fn apps_of(kind: &mut TemplateKind) -> Option<&mut CodeApps> {
    match kind {
        TemplateKind::OneTap(code) | TemplateKind::ZeroTap(code) => Some(code),
        _ => None,
    }
}
