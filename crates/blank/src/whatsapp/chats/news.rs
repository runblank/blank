//! The words for what happened to a chat itself.

use blank_ui::icons;
use blank_whatsapp::{GroupNews, SystemNews};

use super::NewsLine;
use crate::whatsapp::parts::{When, amount::count, written_phone};

/// The line for `news`, which came `at`.
pub fn news_line(news: &SystemNews, at: When) -> NewsLine {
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
        SystemNews::OffersResumed => (
            icons::BELL,
            format!("They take your offers again since {}", at.full_date()),
        ),
        SystemNews::CodeChanged => (
            icons::CIRCLE_ALERT,
            format!(
                "The security code for this chat changed on {}",
                at.full_date()
            ),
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
    };
    NewsLine::new(icon, words)
}

/// The line for `news` of a group, which came `at`. Missing for the end of a group, which the
/// box for writing tells.
pub fn group_line(news: &GroupNews, at: When) -> Option<NewsLine> {
    let at = at.full_date_and_time();
    let words = match news {
        GroupNews::Made => format!("You made this group on {at}"),
        GroupNews::Joined { person } => format!("{person} joined on {at}"),
        GroupNews::Left { person } => format!("{person} left the group"),
        GroupNews::Removed { person } => format!("You removed {person} on {at}"),
        GroupNews::LinkSent { people: 1 } => format!("You sent the link to 1 person on {at}"),
        GroupNews::LinkSent { people } => {
            let people = count(u64::from(*people));
            format!("You sent the link to {people} people on {at}")
        }
        GroupNews::Deleted | GroupNews::Closed => return None,
    };
    Some(NewsLine::new(icons::USERS, words))
}
