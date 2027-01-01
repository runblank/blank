//! The blue tick of a number: what Meta asks for, and what it answered.

use blank_db::{WhatsAppAccount, WhatsAppNumber};
use blank_protocol::whatsapp::{BlueTick, BlueTickAnswer};

/// How long after a no Meta takes another request, and how long a number has to be on its
/// platform before the first one.
const WAITS: i64 = 30 * 24 * 60 * 60;

/// How a number stands with it.
pub(in crate::whatsapp) fn stands(
    number: &WhatsAppNumber,
    account: Option<&WhatsAppAccount>,
) -> BlueTick {
    BlueTick {
        since: number.connected_at,
        verified_at: account.and_then(|account| account.verified_at),
        name_approved: number.shown_name.is_some(),
        answer: answer(number),
    }
}

fn answer(number: &WhatsAppNumber) -> BlueTickAnswer {
    let asked = number.blue_tick_asked_at;
    if number.blue_tick {
        let at = number.blue_tick_at.or(asked);
        return BlueTickAnswer::Yes {
            at: at.unwrap_or(number.connected_at),
        };
    }
    match (asked, number.blue_tick_refused_at) {
        (asked, Some(at)) if asked.is_none_or(|asked| asked <= at) => BlueTickAnswer::No {
            at,
            again_at: at + WAITS,
        },
        (Some(asked_at), _) => BlueTickAnswer::Waiting { asked_at },
        (None, _) => BlueTickAnswer::NotAsked,
    }
}
