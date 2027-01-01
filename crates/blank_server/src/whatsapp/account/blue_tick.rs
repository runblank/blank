//! The blue tick of a number: what Meta asks for, and what it answered.

use blank_db::{WhatsAppAccount, WhatsAppNumber};
use blank_protocol::whatsapp::{BlueTick, BlueTickAnswer};
use blank_whatsapp::TickAtMeta;

/// How long after a no Meta takes another request, and how long a number has to be on its
/// platform before the first one.
const WAITS: i64 = 30 * 24 * 60 * 60;

/// How long after a request Meta may still say how the one before it stood.
const SINKS_IN: i64 = 60 * 60;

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

/// Meta told that it gave the tick or said no. That can come late and twice.
pub(in crate::whatsapp) fn decided(row: &mut WhatsAppNumber, given: bool, at: i64) {
    if given {
        row.blue_tick = true;
        row.blue_tick_at = Some(row.blue_tick_at.map_or(at, |known| known.min(at)));
    } else {
        row.blue_tick_refused_at = row.blue_tick_refused_at.max(Some(at));
    }
}

/// Takes over what Meta says when it is asked. It doesn't say since when.
pub(super) fn take_over(row: &mut WhatsAppNumber, tick: TickAtMeta, now: i64) {
    let (asked, refused) = (row.blue_tick_asked_at, row.blue_tick_refused_at);
    let waits = asked > refused;
    let just_asked = asked.is_some_and(|asked| asked > now - SINKS_IN);
    match tick {
        TickAtMeta::Given => {
            row.blue_tick = true;
            row.blue_tick_at = row.blue_tick_at.or(asked.map(|_| now));
        }
        TickAtMeta::Refused if (waits || refused.is_none()) && !just_asked => {
            row.blue_tick_refused_at = Some(now);
        }
        // Somebody asked for it at Meta.
        TickAtMeta::Waiting if !waits => row.blue_tick_asked_at = Some(now),
        TickAtMeta::NotAsked if waits && !just_asked => row.blue_tick_asked_at = None,
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_no_counts_for_the_request_before_it() {
        let mut row = WhatsAppNumber {
            blue_tick_asked_at: Some(1_000),
            ..WhatsAppNumber::default()
        };
        let no = |at| BlueTickAnswer::No {
            at,
            again_at: at + WAITS,
        };
        decided(&mut row, false, 5_000);
        decided(&mut row, false, 5_000);
        assert_eq!(answer(&row), no(5_000));
        take_over(&mut row, TickAtMeta::Refused, 9_000);
        assert_eq!(answer(&row), no(5_000));
        // Asked once more, and the old no is told again.
        let asked_at = 5_000 + WAITS;
        row.blue_tick_asked_at = Some(asked_at);
        decided(&mut row, false, 5_000);
        take_over(&mut row, TickAtMeta::Refused, asked_at + 60);
        assert_eq!(answer(&row), BlueTickAnswer::Waiting { asked_at });
        let later = asked_at + 2 * SINKS_IN;
        take_over(&mut row, TickAtMeta::Refused, later);
        assert_eq!(answer(&row), no(later));
        decided(&mut row, true, later + 10);
        assert_eq!(answer(&row), BlueTickAnswer::Yes { at: later + 10 });
    }
}
