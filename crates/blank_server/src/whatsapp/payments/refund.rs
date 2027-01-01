//! Gives money back. The payment company does it, and only once for each order: the payment
//! says so before Meta is asked, and it stays said until Meta surely didn't do it.

use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

use blank_db::{Database, WhatsAppBy, WhatsAppNumber, WhatsAppPayment, WhatsAppPaymentAccount};
use blank_whatsapp::{
    BY_UPI, Money, Refund, RefundAtMeta, RefundSpeed, Refusal, Stands, payment_company,
    refusals::selling::{no_account, not_paid, refund_by_hand, refund_there, refunded},
    rules::selling::wrong_refund,
};
use serde_json::{Value, json};

use super::{
    goes_on::goes_on,
    refunds::{RefundStands, Refunded, Refunds},
    stands::told,
};
use crate::{
    shared::unix_secs,
    whatsapp::{
        functions::{Answer, Came, Step, Work, broke, not_allowed},
        meta::MetaError,
        send::{accounts, called, no_order, post_to},
    },
};

/// Meta's numbers for when it is out of service for a moment. It may have done it all the same.
const MAY_BE_DONE: [i64; 4] = [1, 2, 131_000, 131_016];

/// When Meta is asked what became of it, in seconds.
const LOOKS_AFTER: i64 = 60;

pub(in crate::whatsapp) async fn refund(work: &Work, with: Refund, step: Step) -> Answer<Refund> {
    let by = WhatsAppBy::Person;
    let payment = work.db.whatsapp_row::<WhatsAppPayment>(by, &[&with.order]);
    let Some(payment) = payment.await.map_err(broke)? else {
        return Err(vec![no_order()]);
    };
    let all = accounts(work).await?;
    let account = (all.iter()).find(|account| Some(&account.name) == payment.through.as_ref());
    let paid = Money {
        amount: payment.amount,
        currency: payment.currency.clone(),
    };
    let amount = match with.amount {
        Some(amount) => Money::of(amount, &payment.currency),
        None => Some(paid.clone()),
    };
    let refused = if payment.company.as_deref() == Some(BY_UPI) {
        Some(refund_by_hand())
    } else {
        let gone = || account.is_none().then(|| account_gone(&payment, &all));
        let refused = cant_refund(&payment).or_else(gone);
        refused.or_else(|| wrong_refund(with.amount?, &paid))
    };
    let amount = amount.filter(|_| refused.is_none());
    let Some((amount, account)) = amount.zip(account) else {
        return Err(refused.into_iter().collect());
    };
    if step == Step::Check {
        let would = json!({ "order": payment.order_number, "amount": amount });
        return Ok((Came::Would(would), Vec::new()));
    }

    let Some(db) = work.shared.database() else {
        return Err(vec![MetaError::NotReached.refusal()]);
    };
    let number = db.whatsapp_row::<WhatsAppNumber>(WhatsAppBy::Blank, &[&payment.number]);
    let number = number.await.map_err(broke)?.unwrap_or_default();
    let speed = with.speed.unwrap_or_default();
    let asked = Refunded {
        amount: amount.amount,
        state: RefundStands::OnItsWay,
        at: unix_secs() as i64,
        id: None,
        instant: speed == RefundSpeed::Instant,
        asked_at: unix_secs() as i64,
    };
    begin(work, &payment.order_number, asked.clone()).await?;
    let body = json!({
        "reference_id": payment.reference,
        "speed": speed,
        "payment_config_id": account.name,
        "amount": {
            "currency": amount.currency,
            "value": amount.amount.to_string(),
            "offset": "100",
        },
    });
    let said = post_to(&work.shared, &number, "payments_refund", &body).await;
    let refused = match &said {
        Err(MetaError::No(no)) if MAY_BE_DONE.contains(&no.number) => None,
        Err(MetaError::NoAnswer) | Ok(_) => None,
        Err(why) => Some(why.refusal()),
    };
    let order = &payment.order_number;
    keep(work, &db, order, asked, said.ok(), refused.is_some()).await;
    match refused {
        Some(refused) => Err(vec![refused]),
        None => {
            let gives = Stands {
                name: payment.order_number,
                state: "Processing".to_string(),
            };
            Ok((Came::Done(gives), Vec::new()))
        }
    }
}

/// Why nothing of it can go back now.
fn cant_refund(payment: &WhatsAppPayment) -> Option<Refusal> {
    let gone = Refunds::of(payment)
        .iter()
        .any(|refund| refund.state != RefundStands::Failed);
    match payment.state.as_str() {
        _ if gone => Some(refunded()),
        "refunded" => Some(refunded()),
        "paid" => None,
        _ => Some(not_paid(&payment.order_number)),
    }
}

/// Where the money has to be given back once the account it went to was removed.
fn account_gone(payment: &WhatsAppPayment, all: &[WhatsAppPaymentAccount]) -> Refusal {
    let Some(company) = &payment.company else {
        return no_account();
    };
    let name = payment.content.0.get("through").and_then(Value::as_str);
    let name = name.unwrap_or_else(|| payment_company(company));
    refund_there(called(all, name, company))
}

/// Writes down that it was asked for, as the person who asks. Only the first of two who ask at
/// the same time comes through here.
async fn begin(work: &Work, order: &str, asked: Refunded) -> Result<(), Vec<Refusal>> {
    let first = Arc::new(AtomicBool::new(false));
    let change = {
        let first = first.clone();
        move |payment: &mut WhatsAppPayment| {
            first.store(is_first(payment, asked), Ordering::Relaxed);
        }
    };
    let changed = work
        .db
        .change_whatsapp_row(WhatsAppBy::Person, &[order], change);
    let payment = changed.await.map_err(broke)?.ok_or_else(not_allowed)?;
    if !first.load(Ordering::Relaxed) {
        return Err(vec![refunded()]);
    }
    super::changed(&work.shared, &payment.chat);
    Ok(())
}

/// Notes a refund on its payment, unless one is there already.
fn is_first(payment: &mut WhatsAppPayment, asked: Refunded) -> bool {
    if cant_refund(payment).is_some() {
        return false;
    }
    payment.ask_at = Some(asked.asked_at + LOOKS_AFTER);
    let mut refunds = Refunds::of(payment);
    refunds.push(asked);
    Refunds::keep(payment, &refunds);
    true
}

/// Keeps what Meta said about it. When it surely didn't do it, it is as if nobody had asked.
async fn keep(
    work: &Work,
    db: &Database,
    order: &str,
    asked: Refunded,
    said: Option<Value>,
    refused: bool,
) {
    let said = said.as_ref().and_then(RefundAtMeta::read);
    let change = move |payment: &mut WhatsAppPayment| {
        let mut refunds = Refunds::of(payment);
        let Some(place) = refunds.iter().rposition(|refund| *refund == asked) else {
            // Meta's news of it was faster.
            return;
        };
        match &said {
            Some(said) => told(&mut refunds[place], said, unix_secs() as i64),
            None if refused => {
                refunds.remove(place);
            }
            None => return,
        }
        Refunds::keep(payment, &refunds);
    };
    if let Err(error) = goes_on(&work.shared, db, order, change).await {
        // Meta is asked about it all the same.
        tracing::warn!(reason = %error.root_cause(), "what became of a refund was not kept");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_refund_pressed_twice_goes_once() {
        let mut payment = WhatsAppPayment {
            state: "paid".to_string(),
            amount: 16_800,
            ..WhatsAppPayment::default()
        };
        let asked = |at: i64| Refunded {
            amount: 6_800,
            state: RefundStands::OnItsWay,
            at,
            id: None,
            instant: false,
            asked_at: at,
        };
        assert!(is_first(&mut payment, asked(100)));
        assert!(!is_first(&mut payment, asked(100)));
        assert!(!is_first(&mut payment, asked(105)));
        assert_eq!(Refunds::of(&payment).len(), 1);

        // It can be tried again once it surely failed.
        let mut refunds = Refunds::of(&payment);
        refunds[0].state = RefundStands::Failed;
        Refunds::keep(&mut payment, &refunds);
        assert!(is_first(&mut payment, asked(900)));
        payment.state = "waiting".to_string();
        assert!(cant_refund(&payment).is_some());
    }
}
