//! Why a message or a call can't go out now.

use crate::{Clock, Refusal, rules::text::thousands};

const WAIT: &str = "the same call after that time";

/// Nobody wrote for 24 hours, so only a template gets through.
pub fn only_a_template() -> Refusal {
    Refusal::new(
        "No message from them in the last 24 hours. Until they reply, you can only send a \
         template.",
    )
    .next("send_template")
}

pub fn blocked(at: i64, number: &str, clock: &Clock) -> Refusal {
    let at = clock.date_and_time(at);
    Refusal::new(format!(
        "You blocked them on {at}. They can't message or call {number}."
    ))
    .next("change_person, if the owner wants to write to them again")
}

pub fn code_changed(at: i64, clock: &Clock) -> Refusal {
    let at = clock.date_and_time(at);
    Refusal::new(format!(
        "The security code for this chat changed on {at}. Someone else may be using this number \
         now. Meta holds your messages until you confirm who it is."
    ))
    .next("change_person, once a person here has checked")
}

/// The same message went to the same person in this request.
pub fn sent_already() -> Refusal {
    Refusal::new("You sent this already. It's in the chat.")
        .next("nothing, unless they should really get it twice")
}

pub fn stopped_offers() -> Refusal {
    Refusal::new(
        "They stopped your offers in WhatsApp, so Meta won't deliver a Marketing template.",
    )
    .next("a Utility template, if it isn't an offer")
}

pub fn no_offers_to_us() -> Refusal {
    Refusal::new("Meta doesn't deliver Marketing templates to US numbers.")
        .next("nothing: tell the person")
}

/// The business has written to as many people today as Meta lets it.
pub fn people_a_day(most: u64) -> Refusal {
    let most = thousands(most);
    Refusal::new(format!(
        "Meta lets you write to {most} people a day across all your numbers."
    ))
    .next("send it the next day")
}

/// Meta held an offer back. It can be tried again at this time.
pub fn held_back(again_at: i64, clock: &Clock) -> Refusal {
    let at = clock.date_and_time(again_at);
    Refusal::new(format!(
        "Meta asks for 24 hours between tries. You can send again on {at}."
    ))
    .next(WAIT)
}

pub fn not_on_whatsapp() -> Refusal {
    Refusal::new("Not delivered. This number may not be on WhatsApp.")
        .next("another way to reach them")
}

/// Meta takes no reaction to a message that is older than 30 days.
pub fn too_old_to_react() -> Refusal {
    Refusal::new("Meta doesn't allow reactions on messages older than 30 days.").next("a reply")
}

pub fn too_late_to_block() -> Refusal {
    Refusal::new("Meta only lets you block someone who wrote in the last 24 hours.")
        .next("nothing until they write again")
}

/// Calls need Meta's trust first. The limit is how many people the number can write to a day.
pub fn no_calls_yet(limit: u64) -> Refusal {
    let limit = thousands(limit);
    Refusal::new(format!(
        "Meta turns on calls once you can write to 2,000 people a day. Your limit is {limit} \
         until Meta has verified your business."
    ))
    .next("ask_person with verify business")
}

pub fn calls_on_the_phone() -> Refusal {
    Refusal::new("Calls ring on the phone.").next("tell the person to call from the phone")
}

/// What they said when they were asked whether the business may call.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SaidToCalls {
    Nothing,
    Yes,
    /// At this moment.
    No(i64),
}

/// They were asked a short time ago whether the business may call.
pub fn asked_to_call(at: i64, again_at: i64, said: SaidToCalls, clock: &Clock) -> Refusal {
    let again = format!("You can ask again on {}.", clock.date(again_at));
    Refusal::new(match said {
        SaidToCalls::Nothing => {
            let at = clock.date_and_time(at);
            format!("You asked on {at} and they haven't answered yet. {again}")
        }
        SaidToCalls::Yes => again,
        SaidToCalls::No(at) => format!("They said no to calls on {}. {again}", clock.date(at)),
    })
    .next("send_message")
}

/// Meta lets a business call only who said that it may.
pub fn calls_not_allowed() -> Refusal {
    Refusal::new("They haven't allowed calls yet. Ask to call them first.").next("ask_to_call")
}

pub fn calls_turned_off(number: &str) -> Refusal {
    Refusal::new(format!(
        "Calls are turned off for {number}. Turn them on in Settings."
    ))
    .next("set_calls, if the owner wants calls")
}

/// The company's own phone system has the calls of this number.
pub fn calls_in_the_phone_system(number: &str) -> Refusal {
    Refusal::new(format!(
        "Calls to {number} ring in your phone system instead of Blank."
    ))
}

pub fn calls_stopped(number: &str, until: i64, clock: &Clock) -> Refusal {
    let until = clock.date(until);
    Refusal::new(format!(
        "Meta has stopped calls from {number} until {until} because people blocked or reported \
         them. People can still call you."
    ))
    .next("wait, and tell the person")
}

/// Nothing answers where the phone system should be.
pub fn no_phone_system(server: &str, port: u32) -> Refusal {
    Refusal::at(
        "server",
        format!(
            "{server} didn't answer over TLS on port {port}. Meta only calls servers that use \
             TLS, which usually runs on port 5061."
        ),
    )
    .next("the right server and port from whoever runs it")
}
