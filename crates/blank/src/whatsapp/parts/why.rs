//! Why messages did not arrive, in a few words.

use blank_protocol::whatsapp::WhyNot;

/// The words beside the number of messages that did not arrive for one reason.
pub fn why_words(why: WhyNot) -> &'static str {
    match why {
        WhyNot::NotOnWhatsApp => "May not be on WhatsApp",
        WhyNot::HeldBack => "Held back by Meta",
        WhyNot::OffersStopped => "Stopped your offers",
        WhyNot::Price => "Price or quality too low",
        WhyNot::OfferEnded => "After the offer ended",
        WhyNot::Other => "Not delivered",
    }
}
