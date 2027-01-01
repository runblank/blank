//! Whether Meta gets its money from the business: what it has to charge, and what it
//! couldn't charge.

use blank_db::WhatsAppAccount;
use blank_protocol::whatsapp::Problem;
use blank_whatsapp::{Clock, Money};

/// Added money below this soon runs out, in the smallest unit of its currency.
const LOW: i64 = 100 * 100;

/// A business in this country has to pay Meta in this currency from January 1, 2027.
const PAYS_IN: (&str, &str, i64) = ("IN", "INR", 1_798_761_600);

/// What is wrong with how this account pays.
pub(in crate::whatsapp) fn problems(
    account: &WhatsAppAccount,
    clock: &Clock,
    now: i64,
) -> Vec<Problem> {
    let mut found = Vec::new();
    // Meta gives the free replies anew each month.
    let this_month = |at: &i64| clock.month(*at) == clock.month(now);
    if account.no_card_at.filter(this_month).is_some() {
        found.push(Problem::NoCard);
    }
    if let Some(at) = account.card_failed_at {
        found.push(Problem::CardFailed { at });
    }
    let currency = account.currency.as_deref();
    match account.money_left {
        Some(left) if account.pays_by.as_deref() == Some("money added") => {
            if left <= 0 {
                found.push(Problem::MoneyUsedUp);
            } else if left < LOW {
                let currency = currency.unwrap_or_default().to_string();
                let left = Money {
                    amount: left,
                    currency,
                };
                found.push(Problem::MoneyLow { left });
            }
        }
        _ => {}
    }
    let (country, needs, from) = PAYS_IN;
    if let Some(now) = currency.filter(|now| *now != needs)
        && account.country.as_deref() == Some(country)
    {
        found.push(Problem::Currency {
            now: now.to_string(),
            needs: needs.to_string(),
            from,
        });
    }
    found
}
