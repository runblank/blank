//! Why a template can't be sent, edited or deleted now.

use crate::{Clock, FEWEST_COMPARED, Refusal, rules::text::thousands};

const BECAUSE: &str = "because people reported it or didn't read it";

/// How many templates Meta archives, takes back or deletes at once.
pub const MOST_AT_ONCE: usize = 100;

/// A business that may write to no more people a day than this can't use ready templates that
/// have a form.
pub const TOO_FEW_FOR_FORMS: u32 = 250;

/// How many templates Meta allows a business that it has verified.
const MOST_TEMPLATES: u64 = 6_000;

pub fn paused(at: i64, again_at: i64, clock: &Clock) -> Refusal {
    let (at, again) = (clock.date_and_time(at), clock.date_and_time(again_at));
    Refusal::new(format!(
        "Meta paused this template on {at} {BECAUSE}. You can send it again on {again}."
    ))
    .next("another active template, or wait")
}

pub fn disabled(at: i64, clock: &Clock) -> Refusal {
    let at = clock.date(at);
    Refusal::new(format!(
        "Meta disabled this template on {at} after pausing it twice. You can't send, edit or \
         delete it. To use it again, duplicate it and change the message."
    ))
    .next("change_template with duplicate")
}

/// Somebody archived it, or Meta did because nobody used it for a year.
pub fn archived(at: i64, by_meta: bool, deleted_on: i64, clock: &Clock) -> Refusal {
    let (at, gone) = (clock.date(at), clock.date(deleted_on));
    let what = match by_meta {
        true => {
            format!("Meta archived this template on {at} because nobody used it for 12 months.")
        }
        false => format!("You archived this template on {at}."),
    };
    Refusal::new(format!(
        "{what} It will be deleted on {gone} unless you unarchive it."
    ))
    .next("change_template with unarchive")
}

/// Meta allows one edit in 24 hours.
pub fn edited(at: i64, again_at: i64, clock: &Clock) -> Refusal {
    let (at, again) = (clock.date_and_time(at), clock.date_and_time(again_at));
    Refusal::new(format!(
        "You edited this template on {at}. Meta allows one edit every 24 hours, so you can edit \
         it again on {again}."
    ))
    .next("change_template with duplicate")
}

/// All the edits of 30 days are used up.
pub fn edits_used_up(again_at: i64, clock: &Clock) -> Refusal {
    let again = clock.date(again_at);
    Refusal::new(format!(
        "Meta allows 10 edits in 30 days, and you've used them all. You can edit this template \
         again on {again}."
    ))
    .next("change_template with duplicate")
}

/// The business has all the templates Meta allows.
pub fn all_used(most: u64) -> Refusal {
    let mut why = format!("You've reached the limit of {} templates.", thousands(most));
    if most < MOST_TEMPLATES {
        let more = thousands(MOST_TEMPLATES);
        why += &format!(" Meta raises it to {more} once it has verified your business.");
    }
    Refusal::new(why).next("delete_template for one nobody uses")
}

/// Meta doesn't let a business that writes to so few people use ready templates with a form.
pub fn no_forms_yet() -> Refusal {
    Refusal::new(format!(
        "You can use templates with a form once Meta lets you write to more than \
         {TOO_FEW_FOR_FORMS} people a day."
    ))
    .next("find_ready_template for one without a form")
}

/// More templates are picked than Meta takes.
pub fn too_many_at_once() -> Refusal {
    Refusal::new(format!("Meta takes {MOST_AT_ONCE} at a time."))
}

/// A campaign that hasn't gone out yet sends this template.
pub fn in_use(campaign: &str) -> Refusal {
    Refusal::new(format!("{campaign} is scheduled with this template."))
        .next("change or stop that campaign first")
}

/// Meta compares only templates that were sent often enough. These, each with how often it was
/// sent, were not.
pub fn too_few_sent(few: &[(&str, u64)], from: i64, to: i64, clock: &Clock) -> Refusal {
    let (from, to) = (clock.date(from), clock.date(to));
    let each = few.iter().map(|(name, sent)| match sent {
        1 => format!("{name} was sent 1 time"),
        sent => format!("{name} was sent {} times", thousands(*sent)),
    });
    let each = each.collect::<Vec<_>>().join(" and ");
    let fewest = thousands(FEWEST_COMPARED);
    Refusal::new(format!(
        "{each} from {from} to {to}. Meta only compares templates sent {fewest} times or more."
    ))
    .next("read both rows in whatsapp.templates")
}
