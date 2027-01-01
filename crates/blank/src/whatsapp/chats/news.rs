//! The words for what happened to a chat itself.

use blank_ui::icons;
use blank_whatsapp::SystemNews;

use super::NewsLine;
use crate::whatsapp::parts::{When, written_phone};

/// The line for `news`, which came `at`. Missing for what the chat shows elsewhere: a changed
/// security code stands at the box for writing until somebody has looked at it.
pub fn news_line(news: &SystemNews, at: When) -> Option<NewsLine> {
    let (icon, words) = match news {
        SystemNews::Blocked => (
            icons::BAN,
            format!("You blocked them on {}", at.full_date_and_time()),
        ),
        SystemNews::Unblocked => (
            icons::BAN,
            format!("You unblocked them on {}", at.full_date_and_time()),
        ),
        SystemNews::SamePerson => (
            icons::SHIELD_CHECK,
            format!(
                "You confirmed it's the same person on {}",
                at.full_date_and_time()
            ),
        ),
        SystemNews::OffersStopped => (
            icons::BELL_OFF,
            format!("They stopped your offers in WhatsApp on {}", at.full_date()),
        ),
        SystemNews::NumberChanged { phone } => (
            icons::PHONE,
            format!(
                "They changed their number to {} on {}",
                written_phone(phone),
                at.full_date()
            ),
        ),
        SystemNews::FreeUntil { at } => (
            icons::TAG,
            format!(
                "Your messages to them are free until {}",
                When::at(*at).full_date_and_time()
            ),
        ),
        SystemNews::CallsMissed { calls } => (
            icons::PHONE_OFF,
            format!("They missed {calls} of your calls in a row. Ask again before you call."),
        ),
        SystemNews::CodeChanged | SystemNews::OffersResumed => return None,
    };
    Some(NewsLine::new(icon, words))
}
