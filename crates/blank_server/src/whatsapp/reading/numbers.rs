//! What is set for each number, and how the account at Meta stands that they share.

use blank_db::WhatsAppNumber;
use blank_protocol::whatsapp::{Number, NumberState};

/// One connected number as most screens show it.
pub(super) fn number(number: WhatsAppNumber) -> Number {
    Number {
        state: match number.state.as_str() {
            "disconnected" => NumberState::Disconnected,
            "stopped" => NumberState::Stopped,
            "locked" => NumberState::Locked,
            _ => NumberState::Working,
        },
        name: number.name,
        phone: number.phone,
        on_phone: number.on_phone,
        can_call: number.can_call,
        blue_tick: number.blue_tick,
        username: number.username,
        people_a_day: number.people_a_day.and_then(|most| most.try_into().ok()),
        people_left_today: number
            .people_left_today
            .and_then(|left| left.try_into().ok()),
        history_percent: number.history_percent.and_then(|part| part.try_into().ok()),
    }
}
