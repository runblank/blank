//! How a payment goes on after it was asked for: when Meta is asked about it next, and what
//! changes with it in the same step.

use anyhow::Context;
use serde_json::Value;
use sqlx::{AssertSqlSafe, PgConnection};

use super::kept::{add_many, get, save, select};
use super::order_row::{OrderRow, order_row};
use super::{Stored, WhatsAppBy, WhatsAppOrderList, WhatsAppPayment, WhatsAppRow, read, write};
use crate::Database;
use crate::edits::apply_hand_changes_with;

/// The words the row of an order is to say, such as `Paid`.
type OrderWords = Vec<&'static str>;

impl Database {
    /// Meta told something about an order, by any of the references that it was given. Meta is
    /// asked about it at once. Gives whether there is such an order.
    pub fn whatsapp_payment_told(
        &self,
        reference: &str,
    ) -> impl Future<Output = anyhow::Result<bool>> + Send + 'static {
        let (db, reference) = (self.clone(), reference.to_string());
        self.run(async move {
            write(&db, WhatsAppBy::Blank, async |conn| {
                let told = sqlx::query(
                    "UPDATE whatsapp.payments p SET ask_at = now() \
                       FROM blank_core.whatsapp_references r \
                      WHERE r.reference = $1 AND p.order_number = r.order_number",
                )
                .bind(&reference)
                .execute(conn)
                .await
                .context("note that a payment has news")?;
                Ok(told.rows_affected() > 0)
            })
            .await
        })
    }

    /// Every reference that Meta was ever given for an order. The customer can pay by each.
    pub fn whatsapp_payment_references(
        &self,
        order: &str,
    ) -> impl Future<Output = anyhow::Result<Vec<String>>> + Send + 'static {
        let (db, order) = (self.clone(), order.to_string());
        self.run(async move {
            read(&db, WhatsAppBy::Blank, async |conn| {
                sqlx::query_scalar(
                    "SELECT reference FROM blank_core.whatsapp_references \
                      WHERE order_number = $1 ORDER BY reference",
                )
                .bind(&order)
                .fetch_all(conn)
                .await
                .context("read the references of an order")
            })
            .await
        })
    }

    /// Keeps the money that came for an order a second time as a payment of its own, so that it
    /// can go back to where it came from. `paid` is that payment with the reference it was paid
    /// by, and gets an order number that is free. Does nothing when it is kept already. Gives
    /// whether it is new.
    pub fn whatsapp_paid_twice(
        &self,
        paid: WhatsAppPayment,
    ) -> impl Future<Output = anyhow::Result<bool>> + Send + 'static {
        let db = self.clone();
        self.run(async move {
            write(&db, WhatsAppBy::Blank, async |conn| {
                let moved: Option<String> = sqlx::query_scalar(
                    "UPDATE blank_core.whatsapp_references r SET order_number = ( \
                         SELECT free FROM generate_series(1, 1000) n, \
                                LATERAL (SELECT r.reference || CASE WHEN n > 1 THEN '-' || n \
                                                                    ELSE '' END) f (free) \
                          WHERE NOT EXISTS (SELECT 1 FROM whatsapp.payments p \
                                             WHERE p.order_number = free) \
                          ORDER BY n LIMIT 1) \
                      WHERE r.reference = $1 AND r.order_number = $2 RETURNING r.order_number",
                )
                .bind(&paid.reference)
                .bind(&paid.order_number)
                .fetch_optional(&mut *conn)
                .await
                .context("find a number for what was paid twice")?;
                let Some(order_number) = moved else {
                    return Ok(false);
                };
                let paid = WhatsAppPayment {
                    order_number,
                    ..paid
                };
                add_many(conn, &[paid], false).await?;
                Ok(true)
            })
            .await
        })
    }

    /// Meta is asked at once about every order that waits to be paid through this account.
    pub fn whatsapp_payments_through_due(
        &self,
        account: &str,
    ) -> impl Future<Output = anyhow::Result<()>> + Send + 'static {
        let (db, account) = (self.clone(), account.to_string());
        self.run(async move {
            write(&db, WhatsAppBy::Blank, async |conn| {
                sqlx::query(
                    "UPDATE whatsapp.payments SET ask_at = now() \
                      WHERE through = $1 AND state IN ('waiting', 'failed')",
                )
                .bind(&account)
                .execute(conn)
                .await
                .context("note that the payments of an account are due")?;
                Ok(())
            })
            .await
        })
    }

    /// Takes the payments that Meta is to be asked about now, the longest due first. Unless
    /// something comes of it, they are due again after so many seconds.
    pub fn whatsapp_payments_due(
        &self,
        count: u32,
        again: u32,
    ) -> impl Future<Output = anyhow::Result<Vec<WhatsAppPayment>>> + Send + 'static {
        let db = self.clone();
        self.run(async move {
            write(&db, WhatsAppBy::Blank, async |conn| {
                let sql = format!(
                    "UPDATE whatsapp.payments t SET ask_at = now() + $2 * interval '1 second' \
                       FROM (SELECT order_number FROM whatsapp.payments WHERE ask_at <= now() \
                              ORDER BY ask_at LIMIT $1 FOR UPDATE SKIP LOCKED) due \
                      WHERE t.order_number = due.order_number RETURNING {}",
                    select("t", WhatsAppPayment::COLUMNS)
                );
                sqlx::query_as(AssertSqlSafe(sql))
                    .bind(i64::from(count))
                    .bind(f64::from(again))
                    .fetch_all(conn)
                    .await
                    .context("take the payments to ask about")
            })
            .await
        })
    }

    /// In how many seconds the next payment is due, when one is.
    pub fn whatsapp_payments_next(
        &self,
    ) -> impl Future<Output = anyhow::Result<Option<u32>>> + Send + 'static {
        let db = self.clone();
        self.run(async move {
            read(&db, WhatsAppBy::Blank, async |conn| {
                let next: Option<i32> = sqlx::query_scalar(
                    "SELECT least(86400, ceil(extract(epoch FROM min(ask_at) - now())))::int \
                       FROM whatsapp.payments WHERE ask_at IS NOT NULL",
                )
                .fetch_one(conn)
                .await
                .context("read when a payment is due")?;
                Ok(next.map(|next| next.max(0).unsigned_abs()))
            })
            .await
        })
    }

    /// Changes a payment as Blank, and in the same step its row in the owner's list. `says`
    /// gives the words that row is to say, out of what the payment was and what it is now. A
    /// list that doesn't take them never holds the payment up. Gives the payment as it was and
    /// as it is, and whether the list changed.
    pub fn whatsapp_payment_goes_on(
        &self,
        order: &str,
        change: impl Fn(&mut WhatsAppPayment) + Send + Sync + 'static,
        says: impl Fn(&WhatsAppPayment, &WhatsAppPayment) -> OrderWords + Send + Sync + 'static,
        list: WhatsAppOrderList,
    ) -> impl Future<Output = anyhow::Result<Option<(WhatsAppPayment, WhatsAppPayment, bool)>>>
    + Send
    + 'static {
        let (db, key) = (self.clone(), vec![order.to_string()]);
        self.run(async move {
            let _guard = db.inner.org_writes.lock().await;
            let before = read(&db, WhatsAppBy::Blank, async |conn| {
                get::<WhatsAppPayment>(conn, &key, false).await
            });
            let Some(before) = before.await? else {
                return Ok(None);
            };
            let mut after = before.clone();
            change(&mut after);
            let words = says(&before, &after);
            let row = match words.is_empty() {
                true => None,
                false => crate::lists::read_only(&db, async |conn| {
                    order_row(conn, &before, &words, &list).await
                })
                .await
                .unwrap_or_else(|error| {
                    tracing::warn!(reason = %error.root_cause(), "the row of an order was not found");
                    None
                }),
            };
            let place = row.as_ref().map(|row| (row.list.clone(), row.key.clone()));
            let change = |payment: &mut WhatsAppPayment| {
                change(payment);
                if let Some((list, key)) = &place {
                    payment.list = Some(list.clone());
                    payment.row = Some(Stored(key.clone()));
                }
            };
            if let Some(OrderRow { change: Some(row), .. }) = row {
                let mut kept = None;
                let done = apply_hand_changes_with(&db, vec![row], async |conn, _: &Value| {
                    kept = changed(conn, &key, &change).await?;
                    Ok(())
                });
                if done.await?.done {
                    return Ok(kept.map(|(before, after)| (before, after, true)));
                }
            }
            let kept = write(&db, WhatsAppBy::Blank, async |conn| {
                changed(conn, &key, &change).await
            });
            Ok(kept.await?.map(|(before, after)| (before, after, false)))
        })
    }
}

/// Changes the payment as it stands at this moment, which nobody else changes meanwhile.
async fn changed(
    conn: &mut PgConnection,
    key: &[String],
    change: &(impl Fn(&mut WhatsAppPayment) + Sync),
) -> anyhow::Result<Option<(WhatsAppPayment, WhatsAppPayment)>> {
    let Some(before) = get::<WhatsAppPayment>(&mut *conn, key, true).await? else {
        return Ok(None);
    };
    let mut after = before.clone();
    change(&mut after);
    save(conn, key, &before, &after).await?;
    Ok(Some((before, after)))
}
