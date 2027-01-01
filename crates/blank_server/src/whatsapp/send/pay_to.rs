//! Whether an order can be paid in a chat, and which payment account its money goes to.

use blank_db::{WhatsAppBy, WhatsAppPayment, WhatsAppPaymentAccount};
use blank_whatsapp::{
    BY_UPI, Money, Refusal, payment_company,
    refusals::selling,
    rules::selling::{MOST_BY_UPI, above_upi, used_order},
};

use super::{message::IN_A_GROUP, whom::Whom};
use crate::whatsapp::{
    functions::{Work, broke},
    payments,
};

/// Meta takes payments in no other currency.
pub(super) const RUPEES: &str = "INR";

/// Meta takes payments only between Indian numbers, and only in the chat of one person.
pub(super) fn cant_pay(whom: &Whom) -> Option<Refusal> {
    if whom.chat.is_group {
        return Some(Refusal::at("to", IN_A_GROUP));
    }
    let indian = |phone: &str| phone.starts_with("+91");
    let both = indian(&whom.number.phone) && whom.chat.phone.as_deref().is_some_and(indian);
    (!both).then(selling::only_indian_numbers)
}

/// Every order needs a number of its own. Others may have used this one where the person who
/// asks can't see it.
pub(super) async fn used(work: &Work, order: &str) -> Result<Option<Refusal>, Vec<Refusal>> {
    let Some(db) = work.shared.database() else {
        return Ok(None);
    };
    let known = db.whatsapp_row::<WhatsAppPayment>(WhatsAppBy::Blank, &[order]);
    let known = known.await.map_err(broke)?;
    Ok(known.map(|known| match known.state.as_str() {
        "paid" => selling::paid(order),
        _ => used_order(order),
    }))
}

pub(in crate::whatsapp) fn no_order() -> Refusal {
    Refusal::at("order", "There is no order with this number.")
}

/// The name of the account the money goes to, which is the one that is named or the only one
/// there is, and why it can't go there.
pub(super) async fn pay_to(
    work: &Work,
    named: Option<&str>,
    total: &Money,
) -> Result<(String, Option<Refusal>), Vec<Refusal>> {
    let mut all = accounts(work).await?;
    let works = |account: &&WhatsAppPaymentAccount| account.state == "active";
    let usable = match named {
        Some(named) => all.iter().any(|one| one.name == named && works(&one)),
        None => all.iter().any(|one| works(&one)),
    };
    // Somebody may have signed in to the payment company since Blank last looked.
    if !usable && payments::accounts::copy(&work.shared).await.is_ok() {
        all = accounts(work).await?;
    }
    let found = match named {
        Some(named) => all.iter().find(|one| one.name == named),
        None => {
            let active: Vec<_> = all.iter().filter(works).collect();
            match active[..] {
                [only] => Some(only),
                [] => all.first(),
                _ => None,
            }
        }
    };
    let Some(found) = found else {
        let names: Vec<&str> = all.iter().map(|one| one.name.as_str()).collect();
        let refused = match names.is_empty() {
            true => selling::no_account(),
            false => Refusal::at(
                "through",
                format!("through is one of {}.", names.join(", ")),
            ),
        };
        return Ok((String::new(), Some(refused)));
    };
    let refused = match found.state.as_str() {
        "active" => (found.through == BY_UPI && total.amount > MOST_BY_UPI).then(above_upi),
        "needs testing" => {
            let company = called(&all, &found.name, &found.through);
            Some(selling::test_payment_first(company))
        }
        _ => {
            let company = payment_company(&found.through);
            Some(selling::not_connected(&found.name, company))
        }
    };
    Ok((found.name.clone(), refused))
}

/// Every account that the person who asks sees.
pub(in crate::whatsapp) async fn accounts(
    work: &Work,
) -> Result<Vec<WhatsAppPaymentAccount>, Vec<Refusal>> {
    let all = work.db.whatsapp_payment_accounts(WhatsAppBy::Person).await;
    let all = all.map_err(broke)?.into_iter();
    Ok(all.map(|(account, _)| account).collect())
}

/// What a sentence calls an account: like its payment company, or by its own name when there is
/// another one of that company.
pub(in crate::whatsapp) fn called<'a>(
    all: &[WhatsAppPaymentAccount],
    name: &'a str,
    company: &'a str,
) -> &'a str {
    let mut others = all.iter().filter(|one| one.name != name);
    match others.any(|one| one.through == company) {
        true => name,
        false => payment_company(company),
    }
}
