//! Asks Meta how payments stand: at once when Meta told something about one, and now and then
//! otherwise, because that news can get lost. Everything stands in the tables, so a restart goes
//! on where it stopped.

use std::{
    sync::{Arc, Mutex, PoisonError},
    time::Duration,
};

use blank_db::{Database, WhatsAppBy, WhatsAppNumber, WhatsAppPayment, WhatsAppPaymentAccount};
use blank_whatsapp::{BY_UPI, PaymentAtMeta, PaymentTold};
use futures_util::{StreamExt, stream};
use serde_json::Value;
use tokio::sync::Notify;

use super::{
    goes_on::{goes_on, moves_up},
    stands::{Answer, alone, settle},
};
use crate::{
    shared::{Shared, unix_secs},
    whatsapp::meta::{Meta, MetaError},
};

/// How many payments are looked at together, and how many of them at the same time.
const TOGETHER: u32 = 40;
const AT_ONCE: usize = 4;

/// When a payment is looked at again that nothing came of, in seconds.
const AGAIN: u32 = 5 * 60;

/// The longest rest. What is asked for meanwhile is never due sooner.
const REST: Duration = Duration::from_secs(60);

/// How long until the payments are read again after the database had trouble.
const AFTER_TROUBLE: Duration = Duration::from_secs(5);

/// Meta's number for a question about something it doesn't have.
const NOT_KNOWN: i64 = 100;

/// Wakes the one that looks.
#[derive(Default)]
pub(in crate::whatsapp) struct Looking(Notify);

impl Looking {
    /// A payment is due, perhaps at once.
    pub(super) fn wake(&self) {
        self.0.notify_one();
    }
}

/// Whether this status of a message is about a payment.
pub(in crate::whatsapp) fn is_about_one(status: &Value) -> bool {
    PaymentTold::read(status).is_some()
}

/// Meta told something about payments. What it told can be old or come twice, so Meta is asked
/// how they stand now. One that Blank didn't ask for is somebody else's.
pub(in crate::whatsapp) async fn told(
    shared: &Shared,
    db: &Database,
    statuses: &Value,
) -> anyhow::Result<()> {
    let statuses = statuses.as_array().into_iter().flatten();
    let mut known = false;
    for told in statuses.filter_map(PaymentTold::read) {
        known |= db.whatsapp_payment_told(&told.reference).await?;
    }
    if known {
        shared.whatsapp.payments.wake();
    }
    Ok(())
}

/// Meta didn't take a message. When that one canceled an order, somebody may have paid it just
/// before, and its payment is due at once.
pub(in crate::whatsapp) fn refused(shared: &Shared, statuses: &Value) {
    let mut statuses = statuses.as_array().into_iter().flatten();
    if statuses.any(|status| status["status"] == "failed") {
        shared.whatsapp.payments.wake();
    }
}

/// Looks after the payments as long as the server runs.
pub(crate) async fn work(shared: Arc<Shared>) {
    let mut watch = shared.workspace_watch();
    loop {
        let rest = match shared.database().filter(|_| !shared.is_moving()) {
            Some(db) => round(&shared, &db).await.unwrap_or_else(|error| {
                tracing::warn!(reason = %error.root_cause(), "the payments were not looked at");
                AFTER_TROUBLE
            }),
            None => AFTER_TROUBLE,
        };
        tokio::select! {
            () = shared.whatsapp.payments.0.notified() => {}
            () = tokio::time::sleep(rest) => {}
            opened = watch.changed() => if opened.is_err() { return },
        }
    }
}

/// Looks at every payment that is due. Gives how long until the next one is.
pub(super) async fn round(shared: &Arc<Shared>, db: &Database) -> anyhow::Result<Duration> {
    loop {
        let due = db.whatsapp_payments_due(TOGETHER, AGAIN).await?;
        if due.is_empty() {
            let next = db.whatsapp_payments_next().await?;
            let next = next.map(|next| Duration::from_secs(u64::from(next.max(1))));
            return Ok(next.unwrap_or(REST).min(REST));
        }
        let looks = stream::iter(due).map(|payment| look(shared, db, payment));
        let mut looks = looks.buffer_unordered(AT_ONCE);
        let mut reached = true;
        while let Some(looked) = looks.next().await {
            match looked {
                Ok(there) => reached &= there,
                Err(error) => {
                    tracing::warn!(reason = %error.root_cause(), "a payment was not looked at");
                }
            }
        }
        if !reached {
            return Ok(REST);
        }
    }
}

/// Asks Meta how one payment stands, and keeps what came of it. Gives whether Meta was there to
/// be asked.
async fn look(
    shared: &Arc<Shared>,
    db: &Database,
    payment: WhatsAppPayment,
) -> anyhow::Result<bool> {
    let by = WhatsAppBy::Blank;
    let account = match &payment.through {
        Some(name) => {
            db.whatsapp_row::<WhatsAppPaymentAccount>(by, &[name])
                .await?
        }
        None => None,
    };
    let taken_until = payment.ask_at;
    let order = payment.order_number.clone();
    let Some(account) = account.filter(|account| account.through != BY_UPI) else {
        let by_upi = payment.company.as_deref() == Some(BY_UPI);
        let change = move |payment: &mut WhatsAppPayment| {
            if payment.ask_at == taken_until {
                alone(payment, by_upi, unix_secs() as i64);
            }
        };
        goes_on(shared, db, &order, change).await?;
        return Ok(true);
    };
    let number = db.whatsapp_row::<WhatsAppNumber>(by, &[&payment.number]);
    let number = number.await?.unwrap_or_default();
    let mut answers = Vec::new();
    for reference in db.whatsapp_payment_references(&order).await? {
        let Some(answer) = ask(shared, &number, &account.name, &reference).await else {
            return Ok(false);
        };
        answers.push((reference, answer));
    }
    let twice = Arc::new(Mutex::new(Vec::new()));
    let kept = twice.clone();
    goes_on(shared, db, &order, move |payment| {
        // More may have happened while Meta was asked. Then it is due once more.
        let due = payment.ask_at.filter(|_| payment.ask_at != taken_until);
        let besides = settle(&answers, payment, unix_secs() as i64);
        *kept.lock().unwrap_or_else(PoisonError::into_inner) = besides;
        payment.ask_at = due.or(payment.ask_at);
    })
    .await?;
    let twice = std::mem::take(&mut *twice.lock().unwrap_or_else(PoisonError::into_inner));
    for paid in twice {
        let at = paid.paid_at.unwrap_or(paid.state_at);
        if db.whatsapp_paid_twice(paid).await? {
            moves_up(shared, db, &payment.chat, at).await?;
            super::changed(shared, &payment.chat);
        }
    }
    Ok(true)
}

/// What Meta says about one reference of an order, or nothing when it can't be reached.
async fn ask(
    shared: &Shared,
    number: &WhatsAppNumber,
    account: &str,
    reference: &str,
) -> Option<Answer> {
    let (Some(of), Some(number)) = (&number.account_id, &number.meta_id) else {
        return Some(Answer::None);
    };
    let said = match Meta::of(shared, of) {
        Ok(meta) => meta.payment(number, account, reference).await,
        Err(error) => Err(error),
    };
    Some(match said {
        Ok(said) => PaymentAtMeta::read(&said, reference).map_or(Answer::None, Answer::Stands),
        Err(MetaError::No(no)) if no.number == NOT_KNOWN => Answer::Unknown,
        Err(MetaError::No(_) | MetaError::NoKey) => Answer::None,
        Err(MetaError::NotReached | MetaError::NoAnswer) => return None,
    })
}
