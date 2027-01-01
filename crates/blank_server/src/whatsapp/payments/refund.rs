//! Gives money back. The payment company does it, in as many parts as somebody likes, and never
//! more than was paid: the payment says so before Meta is asked, and it stays said until Meta
//! surely didn't do it.

use std::sync::{Arc, OnceLock};

use blank_db::{Database, WhatsAppBy, WhatsAppNumber, WhatsAppPayment, WhatsAppPaymentAccount};
use blank_whatsapp::{
    BY_UPI, Money, Refund, RefundAtMeta, RefundSpeed, Refusal, Stands, payment_company,
    refusals::selling::{no_account, not_paid, refund_by_hand, refund_there, refunded},
    rules::selling::{more_than_left, wrong_refund},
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
    let payment = goes_first(work, payment).await?;
    let order = payment.again_for().unwrap_or(&payment.order_number);
    let all = accounts(work).await?;
    let account = (all.iter()).find(|account| Some(&account.name) == payment.through.as_ref());
    let (paid, left) = (paid(&payment), left(&payment));
    let amount = match with.amount {
        Some(amount) => Money::of(amount, &payment.currency),
        None => Some(left.clone()),
    };
    let refused = if payment.company.as_deref() == Some(BY_UPI) {
        Some(refund_by_hand())
    } else {
        let gone = || account.is_none().then(|| account_gone(&payment, &all));
        let refused = cant_refund(&payment).or_else(gone);
        refused.or_else(|| wrong_refund(with.amount?, &paid, &left))
    };
    let amount = amount.filter(|_| refused.is_none());
    let Some((amount, account)) = amount.zip(account) else {
        return Err(refused.into_iter().collect());
    };
    if step == Step::Check {
        let mut would = json!({ "order": order, "amount": amount });
        if payment.again_for().is_some() {
            would["paid_again"] = json!(payment.order_number);
        }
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
    begin(work, &payment, asked.clone()).await?;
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
    let number = &payment.order_number;
    keep(work, &db, number, asked, said.ok(), refused.is_some()).await;
    match refused {
        Some(refused) => Err(vec![refused]),
        None => {
            let gives = Stands {
                name: order.to_string(),
                state: "Processing".to_string(),
            };
            Ok((Came::Done(gives), Vec::new()))
        }
    }
}

/// The payment that goes back first. What came for an order that was paid already never belonged
/// to it, so that goes back before the order's own.
async fn goes_first(work: &Work, order: WhatsAppPayment) -> Result<WhatsAppPayment, Vec<Refusal>> {
    let orders = vec![order.order_number.clone()];
    let again = work.db.whatsapp_paid_again(&order.chat, orders);
    let mut again = again.await.map_err(broke)?.into_iter();
    Ok(again.find(isnt_back).unwrap_or(order))
}

/// Whether something of it is still there. As long as nobody knows whether Meta took a refund,
/// somebody who asks once more means the same one.
fn isnt_back(payment: &WhatsAppPayment) -> bool {
    let unsure = |refund: &Refunded| refund.is_on_its_way() && refund.id.is_none();
    Refunds::left(payment) > 0 || Refunds::of(payment).iter().any(unsure)
}

fn paid(payment: &WhatsAppPayment) -> Money {
    Money {
        amount: payment.amount,
        currency: payment.currency.clone(),
    }
}

/// What can still go back.
fn left(payment: &WhatsAppPayment) -> Money {
    Money {
        amount: Refunds::left(payment),
        currency: payment.currency.clone(),
    }
}

/// Why nothing of it can go back now.
fn cant_refund(payment: &WhatsAppPayment) -> Option<Refusal> {
    match payment.state.as_str() {
        "paid" | "refunded" if Refunds::left(payment) == 0 => Some(refunded()),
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

/// Writes down that it was asked for, as the person who asks. When two ask at the same time,
/// the second gets what the first left.
async fn begin(work: &Work, before: &WhatsAppPayment, asked: Refunded) -> Result<(), Vec<Refusal>> {
    let refused = Arc::new(OnceLock::new());
    let change = {
        let refused = refused.clone();
        let seen = Refunds::of(before);
        move |payment: &mut WhatsAppPayment| {
            if let Err(why) = note(payment, asked, &seen) {
                refused.get_or_init(|| why);
            }
        }
    };
    let changed = work
        .db
        .change_whatsapp_row(WhatsAppBy::Person, &[&before.order_number], change);
    let payment = changed.await.map_err(broke)?.ok_or_else(not_allowed)?;
    if let Some(why) = refused.get() {
        return Err(vec![why.clone()]);
    }
    super::changed(&work.shared, &payment.chat);
    Ok(())
}

/// Notes a refund on its payment, or says why it can't go back. `seen` are the refunds that were
/// there when somebody asked for it.
fn note(payment: &mut WhatsAppPayment, asked: Refunded, seen: &[Refunded]) -> Result<(), Refusal> {
    if let Some(why) = cant_refund(payment) {
        return Err(why);
    }
    let mut refunds = Refunds::of(payment);
    // Somebody who asks for the same once more, before Meta said whether it took it, means the
    // same one, also when Meta said it before this is written down.
    let taken =
        |known: &Refunded| known.id.is_some() && seen.iter().any(|seen| seen.id == known.id);
    let same =
        |known: &Refunded| known.amount == asked.amount && !known.has_failed() && !taken(known);
    if refunds.iter().any(same) {
        return Err(refunded());
    }
    let left = left(payment);
    if asked.amount > left.amount {
        return Err(more_than_left(&paid(payment), &left));
    }
    payment.ask_at = Some(asked.asked_at + LOOKS_AFTER);
    refunds.push(asked);
    Refunds::keep(payment, &refunds);
    Ok(())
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
    fn never_more_goes_back_than_was_paid() {
        let mut payment = WhatsAppPayment {
            state: "paid".to_string(),
            amount: 16_800,
            currency: "INR".to_string(),
            ..WhatsAppPayment::default()
        };
        let asked = |amount: i64, at: i64| Refunded {
            amount,
            state: RefundStands::OnItsWay,
            at,
            id: None,
            instant: false,
            asked_at: at,
        };
        let why = |said: Result<(), Refusal>| said.map_err(|refusal| refusal.why);
        let note = |payment: &mut WhatsAppPayment, asked: Refunded| {
            let seen = Refunds::of(payment);
            note(payment, asked, &seen)
        };
        assert_eq!(why(note(&mut payment, asked(6_800, 100))), Ok(()));
        // Pressed twice.
        let twice = why(note(&mut payment, asked(6_800, 105)));
        assert_eq!(twice, Err("Done".to_string()));
        // Somebody else wanted to give everything back at the same time.
        let whole = why(note(&mut payment, asked(16_800, 105)));
        let left = "₹100 is left. You can't refund more than that.";
        assert_eq!(whole, Err(left.to_string()));
        assert_eq!(why(note(&mut payment, asked(10_000, 110))), Ok(()));
        let over = why(note(&mut payment, asked(1, 115)));
        assert_eq!(over, Err("Done".to_string()));
        assert_eq!(Refunds::of(&payment).len(), 2);

        // It can be tried again once it surely failed.
        let mut refunds = Refunds::of(&payment);
        refunds[0].state = RefundStands::Failed;
        Refunds::keep(&mut payment, &refunds);
        assert_eq!(why(note(&mut payment, asked(6_800, 900))), Ok(()));
        payment.state = "waiting".to_string();
        assert!(cant_refund(&payment).is_some());
    }

    #[test]
    fn pressed_at_once_it_goes_once_however_fast_meta_is() {
        let mut payment = WhatsAppPayment {
            state: "paid".to_string(),
            amount: 16_800,
            ..WhatsAppPayment::default()
        };
        let asked = Refunded {
            amount: 6_800,
            state: RefundStands::OnItsWay,
            at: 100,
            id: None,
            instant: false,
            asked_at: 100,
        };
        assert!(note(&mut payment, asked.clone(), &[]).is_ok());
        let mut refunds = Refunds::of(&payment);
        refunds[0].id = Some("R1".to_string());
        Refunds::keep(&mut payment, &refunds);
        assert!(note(&mut payment, asked.clone(), &[]).is_err());
        // Somebody who saw it gives the same back once more.
        assert!(note(&mut payment, asked, &refunds).is_ok());
    }

    #[test]
    fn what_came_again_isnt_back_until_meta_took_all_of_it() {
        let mut again = WhatsAppPayment {
            state: "paid".to_string(),
            amount: 16_800,
            ..WhatsAppPayment::default()
        };
        let mut whole = Refunded {
            amount: 16_800,
            state: RefundStands::OnItsWay,
            at: 100,
            id: None,
            instant: false,
            asked_at: 100,
        };
        assert!(isnt_back(&again));
        Refunds::keep(&mut again, &[whole.clone()]);
        assert!(isnt_back(&again));
        whole.id = Some("R1".to_string());
        Refunds::keep(&mut again, &[whole.clone()]);
        assert!(!isnt_back(&again));
        whole.state = RefundStands::Failed;
        Refunds::keep(&mut again, &[whole]);
        assert!(isnt_back(&again));
    }
}
