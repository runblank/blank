//! What was sent, what it cost, and calls, by day: as Meta counted it, and for the days it
//! hasn't counted yet from the messages and calls that are here.

use anyhow::Context;
use serde::Serialize;
use sqlx::AssertSqlSafe;

use super::{Stored, WhatsAppBy, read, write};
use crate::Database;

/// The messages of one kind on one day, with people of one country.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct WhatsAppMessageDay {
    pub day: String,
    pub number: String,
    /// `template`, `reply` or `received`.
    pub kind: String,
    pub country: String,
    pub sent: i64,
    pub delivered: i64,
}

/// What Meta charged on one day for one kind.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct WhatsAppCostDay {
    pub day: String,
    pub number: String,
    /// `marketing`, `utility`, `authentication`, `reply` or `call`.
    pub category: String,
    pub country: String,
    pub free: bool,
    pub messages: i64,
    /// How many of the free ones were free because an ad had brought the customer.
    pub after_ad: i64,
    /// In the whole currency.
    pub cost: f64,
    /// Missing when Meta doesn't say what it charged.
    pub currency: Option<String>,
}

/// The calls of one day one way, with people of one country.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct WhatsAppCallDay {
    pub day: String,
    pub number: String,
    pub from_customer: bool,
    pub country: String,
    pub calls: i64,
    pub seconds: i64,
}

/// Days that Meta counted, as far as it was asked. What the calls cost is among the costs.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct WhatsAppDays {
    pub messages: Vec<WhatsAppMessageDay>,
    pub costs: Vec<WhatsAppCostDay>,
    pub calls: Vec<WhatsAppCallDay>,
}

/// The last day of a number that Meta counted, like `2027-01-31`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WhatsAppCounted {
    pub number: String,
    pub messages: Option<String>,
    pub costs: Option<String>,
    pub calls: Option<String>,
}

/// The same for the database.
pub(super) const COUNTED: &str = "SELECT n.name AS number, n.connected_at, \
           (SELECT max(d.day) FROM whatsapp.message_days d WHERE d.number = n.name) AS messages, \
           (SELECT max(d.day) FROM whatsapp.costs d \
             WHERE d.number = n.name AND d.category <> 'call') AS costs, \
           (SELECT max(d.day) FROM whatsapp.call_days d WHERE d.number = n.name) AS calls \
      FROM whatsapp.numbers n";

impl Database {
    /// Up to which day Meta counted each number.
    pub fn whatsapp_counted(
        &self,
    ) -> impl Future<Output = anyhow::Result<Vec<WhatsAppCounted>>> + Send + 'static {
        let db = self.clone();
        self.run(async move {
            read(&db, WhatsAppBy::Blank, async |conn| {
                let sql = format!(
                    "SELECT number, messages::text, costs::text, calls::text FROM ({COUNTED}) c"
                );
                let counted = sqlx::query_as(AssertSqlSafe(sql)).fetch_all(conn).await;
                let counted = counted.context("read up to which day Meta counted")?;
                let one = |(number, messages, costs, calls)| WhatsAppCounted {
                    number,
                    messages,
                    costs,
                    calls,
                };
                Ok(counted.into_iter().map(one).collect())
            })
            .await
        })
    }

    /// Takes in days that Meta counted. Each day of a number is replaced as a whole, so the same
    /// day can come again. Days that don't come stay.
    pub fn whatsapp_days_came(
        &self,
        days: WhatsAppDays,
    ) -> impl Future<Output = anyhow::Result<()>> + Send + 'static {
        let db = self.clone();
        self.run(async move {
            // What calls cost is asked for by itself.
            let calls = "AND (d.category = 'call') = (c.category = 'call')";
            let messages = serde_json::to_value(days.messages);
            let tables = [
                ("message_days", "", messages),
                ("costs", calls, serde_json::to_value(days.costs)),
                ("call_days", "", serde_json::to_value(days.calls)),
            ];
            write(&db, WhatsAppBy::Blank, async |conn| {
                for (table, and, rows) in tables {
                    let rows = Stored(rows.context("write down days that Meta counted")?);
                    let came = format!("jsonb_populate_recordset(NULL::whatsapp.{table}, $1)");
                    for sql in [
                        format!(
                            "DELETE FROM whatsapp.{table} d WHERE EXISTS (SELECT 1 FROM {came} c \
                              WHERE c.day = d.day AND c.number = d.number {and})"
                        ),
                        format!("INSERT INTO whatsapp.{table} SELECT * FROM {came}"),
                    ] {
                        let took = sqlx::query(AssertSqlSafe(sql)).bind(&rows);
                        let took = took.execute(&mut *conn).await;
                        took.context("take in days that Meta counted")?;
                    }
                }
                Ok(())
            })
            .await
        })
    }
}
