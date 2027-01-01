//! Asks Meta how payments stand: at once when Meta told something about one, and now and then
//! otherwise, because that news can get lost. Everything stands in the tables, so a restart goes
//! on where it stopped.

use std::{sync::Arc, time::Duration};

use blank_db::{Database, WhatsAppBy, WhatsAppPayment, WhatsAppPaymentAccount};
use blank_whatsapp::BY_UPI;
use futures_util::{StreamExt, stream};
use tokio::sync::Notify;

use super::{goes_on::goes_on, stands::alone};
use crate::shared::{Shared, unix_secs};

/// How many payments are looked at together, and how many of them at the same time.
const TOGETHER: u32 = 40;
const AT_ONCE: usize = 4;

/// When a payment is looked at again that nothing came of, in seconds.
const AGAIN: u32 = 5 * 60;

/// The longest rest. What is asked for meanwhile is never due sooner.
const REST: Duration = Duration::from_secs(60);

/// How long until the payments are read again after the database had trouble.
const AFTER_TROUBLE: Duration = Duration::from_secs(5);

/// Wakes the one that looks.
#[derive(Default)]
pub(in crate::whatsapp) struct Looking(Notify);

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
async fn round(shared: &Arc<Shared>, db: &Database) -> anyhow::Result<Duration> {
    loop {
        let due = db.whatsapp_payments_due(TOGETHER, AGAIN).await?;
        if due.is_empty() {
            let next = db.whatsapp_payments_next().await?;
            let next = next.map(|next| Duration::from_secs(u64::from(next.max(1))));
            return Ok(next.unwrap_or(REST).min(REST));
        }
        let looks = stream::iter(due).for_each_concurrent(AT_ONCE, async |payment| {
            if let Err(error) = look(shared, db, payment).await {
                tracing::warn!(reason = %error.root_cause(), "a payment was not looked at");
            }
        });
        looks.await;
    }
}

/// Looks at one payment, and keeps what came of it.
async fn look(shared: &Arc<Shared>, db: &Database, payment: WhatsAppPayment) -> anyhow::Result<()> {
    let by = WhatsAppBy::Blank;
    let account = match &payment.through {
        Some(name) => {
            db.whatsapp_row::<WhatsAppPaymentAccount>(by, &[name])
                .await?
        }
        None => None,
    };
    let account = account.filter(|account| account.through != BY_UPI);
    if account.is_some() {
        return Ok(());
    }
    let (taken_until, by_upi) = (payment.ask_at, payment.through.is_some());
    let change = move |payment: &mut WhatsAppPayment| {
        if payment.ask_at == taken_until {
            alone(payment, by_upi, unix_secs() as i64);
        }
    };
    goes_on(shared, db, &payment.order_number, change).await
}
