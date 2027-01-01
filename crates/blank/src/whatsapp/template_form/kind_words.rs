//! Where the words of the special kinds stand, by the names that the rules have for them, such
//! as `kind.notes` or `kind.cards.0.text`.

use blank_whatsapp::TemplateKind;

/// What stands in front of the name of every field that only one kind of template has.
pub const OF_KIND: &str = "kind.";

/// The words that the field `at` of this kind holds. `None` when it has no such field.
pub fn words_of<'a>(kind: &'a mut TemplateKind, at: &str) -> Option<&'a mut String> {
    let field = at.strip_prefix(OF_KIND)?;
    Some(match (kind, field) {
        (TemplateKind::Booking(booking), "join") => &mut booking.join,
        (TemplateKind::Booking(booking), "change") => &mut booking.change,
        (TemplateKind::Booking(booking), "notes") => &mut booking.notes,
        (TemplateKind::LimitedOffer(offer), field) => match field {
            "offer" => &mut offer.offer,
            "code" => &mut offer.code,
            "label" => &mut offer.label,
            "address" => &mut offer.address,
            "sample" => &mut offer.sample,
            _ => return None,
        },
        _ => return None,
    })
}
