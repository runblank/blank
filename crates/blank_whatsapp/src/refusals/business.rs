//! What stands in the way of everything a business does: the account, its money and Meta's terms.

use crate::{Clock, Refusal, WhyLeft, rules::text::thousands};

const WAIT: &str = "wait, and tell the person";

/// Meta stopped everything the business sends.
pub fn stopped(until: i64, clock: &Clock) -> Refusal {
    let until = clock.date(until);
    Refusal::new(format!(
        "Meta has stopped all messages from your numbers until {until} because people reported \
         them."
    ))
    .next(WAIT)
}

/// Meta stopped only what the business sends by template.
pub fn templates_stopped(until: i64, clock: &Clock) -> Refusal {
    let until = clock.date(until);
    Refusal::new(format!(
        "Meta has stopped your templates until {until} because people reported them. You can \
         still reply to anyone who wrote in the last 24 hours."
    ))
    .next("wait")
}

pub fn locked(at: i64, clock: &Clock) -> Refusal {
    let at = clock.date(at);
    Refusal::new(format!(
        "Meta locked your WhatsApp account on {at}. You can't send anything unless Meta unlocks \
         it after a review."
    ))
    .next("ask_person with ask Meta for a review")
}

/// The number no longer works in Blank.
pub fn disconnected(number: &str, at: i64, why: WhyLeft, clock: &Clock) -> Refusal {
    let at = clock.date(at);
    let why = match why {
        WhyLeft::PhoneUnused => format!(
            "{number} was disconnected on {at} because nobody opened WhatsApp Business on its \
             phone for two weeks."
        ),
        WhyLeft::OnItsPhone => format!("{number} was disconnected on its phone on {at}."),
        WhyLeft::NotSaid => format!("{number} was disconnected on {at}."),
    };
    Refusal::new(why).next("ask_person with connect again")
}

pub fn money_used_up() -> Refusal {
    Refusal::new("You've used up the money you added at Meta. Add more to send again.")
        .next("ask_person with add money")
}

/// The free replies of a month are used up and there is no card. The moment lies in the month.
pub fn card_needed(free: u64, month: i64, clock: &Clock) -> Refusal {
    let (free, month) = (thousands(free), clock.month(month));
    Refusal::new(format!(
        "You've used your {free} free replies for {month}. Add a card at Meta to send more."
    ))
    .next("ask_person with add card")
}

/// The card at Meta could not be charged.
pub fn card_failed(at: i64, clock: &Clock) -> Refusal {
    let at = clock.date(at);
    Refusal::new(format!(
        "Meta couldn't charge your card on {at}. You can't send anything until you pay."
    ))
    .next("ask_person with add card")
}

pub fn no_way_to_pay() -> Refusal {
    Refusal::new("Meta has no payment method for you. Add one at Meta.")
        .next("ask_person with add card")
}

/// Meta sends offers only for businesses that accepted its terms.
pub fn offer_terms() -> Refusal {
    Refusal::new(
        "From October 13, 2027, Meta will send offers only for businesses that have accepted its \
         new terms. You accept them once for all your numbers.",
    )
    .next("ask_person with accept offer terms")
}

pub fn no_price_agreement() -> Refusal {
    Refusal::new("Meta needs a signed agreement before you can set a price. You only sign once.")
        .next("ask_person with sign price agreement")
}

/// Flows need a verified business.
pub fn flows_need_verifying() -> Refusal {
    Refusal::new(
        "You can publish a flow once Meta has verified your business. Until then, you can make \
         one and save it as a draft.",
    )
    .next("ask_person with verify business")
}

/// Meta lets nobody open this flow any more.
pub fn flow_stopped(flow: &str) -> Refusal {
    Refusal::new(format!("Meta stopped {flow}. Choose another flow."))
        .next("another published flow")
}

/// A template still opens the flow that should go.
pub fn flow_in_use(template: &str) -> Refusal {
    Refusal::new(format!("{template} opens this flow.")).next("change that template first")
}
