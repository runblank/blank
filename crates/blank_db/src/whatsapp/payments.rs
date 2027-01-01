//! How a payment goes on after it was asked for.

use anyhow::Context;
use sqlx::AssertSqlSafe;

use super::kept::select;
use super::{WhatsAppBy, WhatsAppPayment, WhatsAppRow, read, write};
use crate::Database;

impl Database {
    /// Meta told something about an order, by the number it has there. Meta is asked about it
    /// at once. Gives whether there is such an order.
    pub fn whatsapp_payment_told(
        &self,
        reference: &str,
    ) -> impl Future<Output = anyhow::Result<bool>> + Send + 'static {
        let (db, reference) = (self.clone(), reference.to_string());
        self.run(async move {
            write(&db, WhatsAppBy::Blank, async |conn| {
                let told =
                    sqlx::query("UPDATE whatsapp.payments SET ask_at = now() WHERE reference = $1")
                        .bind(&reference)
                        .execute(conn)
                        .await
                        .context("note that a payment has news")?;
                Ok(told.rows_affected() > 0)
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
}
