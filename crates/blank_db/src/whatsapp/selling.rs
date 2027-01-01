//! The catalog as Meta has it, and payments that are asked for in a chat.

use anyhow::Context;
use sqlx::postgres::Postgres;
use sqlx::{AssertSqlSafe, QueryBuilder};

use super::find::{WhatsAppList, WhatsAppListed};
use super::kept::{kept, select};
use super::{Stored, StoredObject, WhatsAppBy, WhatsAppRow, WhatsAppWith, read};
use crate::Database;

kept! {
    "whatsapp.products",
    "code = {}",
    "code name price in_stock state why currency about picture meta_id row !state_at !changed_at",
    /// One product. Moments are seconds since 1970 (UTC).
    #[derive(Debug)]
    pub struct WhatsAppProduct {
        pub code: String,
        pub name: String,
        /// In the smallest unit of the currency.
        pub price: Option<i64>,
        /// How many there are. Missing when the owner's list doesn't say.
        pub in_stock: Option<i32>,
        /// `shown`, `in review`, `rejected` or `not sent`, and why.
        pub state: String,
        pub why: Option<String>,
        pub currency: Option<String>,
        pub about: String,
        /// Where its picture lies in the workspace's files folder.
        pub picture: Option<String>,
        pub meta_id: Option<String>,
        /// The key of its row in the owner's list.
        pub row: Option<Stored<serde_json::Value>>,
        pub state_at: i64,
        pub changed_at: i64,
    }
}

/// Products by their names.
impl WhatsAppListed for WhatsAppProduct {
    type Of = ();
    const LIST: WhatsAppList = WhatsAppList {
        from: "whatsapp.products t",
        row: WhatsAppProduct::COLUMNS,
        besides: "",
        columns: &[
            ("name", "t.name"),
            ("code", "t.code"),
            ("state", "t.state"),
            ("#price", "t.price"),
            ("#in_stock", "t.in_stock"),
            ("@changed_at", "t.changed_at"),
        ],
        words: "t.name, t.code",
        order: "t.name, t.code",
    };

    fn only(_: &(), sql: &mut QueryBuilder<Postgres>) {
        sql.push("true");
    }
}

kept! {
    "whatsapp.payment_accounts",
    "name = {}",
    "name through address state sells_code purpose_code !changed_at",
    /// Where payments are paid. No key of a payment company is ever here.
    #[derive(Debug)]
    pub struct WhatsAppPaymentAccount {
        pub name: String,
        /// The company it goes through, or a UPI ID with its address.
        pub through: String,
        pub address: Option<String>,
        /// `active`, `needs connecting` or `needs testing`.
        pub state: String,
        pub sells_code: Option<String>,
        pub purpose_code: Option<String>,
        pub changed_at: i64,
    }
}

kept! {
    "whatsapp.payments",
    "order_number = {}",
    "order_number chat amount through state !at why number currency message content @pay_until \
     !state_at @paid_at paid_with meta_id step !step_at refunded refunds reference @ask_at \
     list row =company",
    /// One payment asked for in a chat. Amounts are in the smallest unit of the currency. It
    /// has no `Debug`, because of the customer's address.
    pub struct WhatsAppPayment {
        pub order_number: String,
        pub chat: String,
        pub amount: i64,
        /// The name of the payment account. Missing once that is removed.
        pub through: Option<String>,
        /// `waiting`, `paid`, `failed`, `not paid in time`, `canceled` or `refunded`.
        pub state: String,
        pub at: i64,
        pub why: Option<String>,
        pub number: String,
        pub currency: String,
        /// The message that asks for it.
        pub message: Option<String>,
        /// What is paid for, and where it goes.
        pub content: StoredObject,
        pub pay_until: Option<i64>,
        pub state_at: i64,
        pub paid_at: Option<i64>,
        pub paid_with: Option<String>,
        pub meta_id: Option<String>,
        /// How far the order is, as the customer sees it.
        pub step: String,
        pub step_at: i64,
        pub refunded: i64,
        pub refunds: Stored<Vec<serde_json::Value>>,
        /// What Meta knows the order by, with only the signs that Meta takes. Postgres gives it
        /// one, and it can only change to another one that Meta was given for this order.
        pub reference: String,
        /// When Meta is asked next how it stands. Missing when nothing more is expected.
        pub ask_at: Option<i64>,
        /// The owner's list it is in, and the key of its row there.
        pub list: Option<String>,
        pub row: Option<Stored<serde_json::Value>>,
        /// The company it goes through as Meta calls it, or `upi`. It stays when the account is
        /// removed. Postgres fills it in.
        pub company: Option<String>,
    }
}

impl WhatsAppPayment {
    /// The order this money came for when that was paid already. Such a payment has a number of
    /// its own, and no message asks for it.
    pub fn again_for(&self) -> Option<&str> {
        let order = self.content.0.get("order")?.as_str()?;
        (order != self.order_number).then_some(order)
    }
}

/// Payments by their `at`, the newest first.
impl WhatsAppListed for WhatsAppWith<WhatsAppPayment> {
    type Of = ();
    const LIST: WhatsAppList = WhatsAppList {
        from: "whatsapp.payments t JOIN whatsapp.chats c ON c.id = t.chat",
        row: WhatsAppPayment::COLUMNS,
        besides: ", c.person AS of_person, c.phone AS of_phone",
        columns: &[
            ("order_number", "t.order_number"),
            ("person", "coalesce(nullif(c.person, ''), c.phone)"),
            ("#amount", "t.amount"),
            ("through", "t.through"),
            ("state", "t.state"),
            ("number", "t.number"),
            ("@at", "t.at"),
        ],
        words: "t.order_number, c.person, c.phone",
        order: "t.at DESC, t.order_number",
    };

    fn only(_: &(), sql: &mut QueryBuilder<Postgres>) {
        sql.push("true");
    }
}

impl Database {
    /// The accounts payments go to by their names, each with how many orders wait to be paid
    /// through it.
    pub fn whatsapp_payment_accounts(
        &self,
        by: WhatsAppBy,
    ) -> impl Future<Output = anyhow::Result<Vec<(WhatsAppPaymentAccount, i64)>>> + Send + 'static
    {
        let db = self.clone();
        self.run(async move {
            read(&db, by, async |conn| {
                let sql = format!(
                    "SELECT {} FROM whatsapp.payment_accounts t ORDER BY t.name",
                    select("t", WhatsAppPaymentAccount::COLUMNS)
                );
                let accounts: Vec<WhatsAppPaymentAccount> = sqlx::query_as(AssertSqlSafe(sql))
                    .fetch_all(&mut *conn)
                    .await
                    .context("read the payment accounts")?;
                let waiting: Vec<(Option<String>, i64)> = sqlx::query_as(
                    "SELECT through, count(*) FROM whatsapp.payments \
                      WHERE state IN ('waiting', 'failed') GROUP BY through",
                )
                .fetch_all(&mut *conn)
                .await
                .context("count the payments that wait")?;
                let count = |name: &str| {
                    let own = waiting.iter().find(|(by, _)| by.as_deref() == Some(name));
                    own.map_or(0, |(_, count)| *count)
                };
                Ok(accounts
                    .into_iter()
                    .map(|account| {
                        let waiting = count(&account.name);
                        (account, waiting)
                    })
                    .collect())
            })
            .await
        })
    }

    /// The payments that these messages ask for.
    pub fn whatsapp_payments_of(
        &self,
        chat: &str,
        messages: Vec<String>,
    ) -> impl Future<Output = anyhow::Result<Vec<WhatsAppPayment>>> + Send + 'static {
        let (db, chat) = (self.clone(), chat.to_string());
        self.run(async move {
            read(&db, WhatsAppBy::Person, async |conn| {
                let sql = format!(
                    "SELECT {} FROM whatsapp.payments t WHERE t.chat = $1 AND t.message = ANY($2)",
                    select("t", WhatsAppPayment::COLUMNS)
                );
                sqlx::query_as(AssertSqlSafe(sql))
                    .bind(&chat)
                    .bind(&messages)
                    .fetch_all(&mut *conn)
                    .await
                    .context("read the payments of messages")
            })
            .await
        })
    }

    /// What came for these orders of a chat when they were paid already, the oldest first.
    pub fn whatsapp_paid_again(
        &self,
        chat: &str,
        orders: Vec<String>,
    ) -> impl Future<Output = anyhow::Result<Vec<WhatsAppPayment>>> + Send + 'static {
        let (db, chat) = (self.clone(), chat.to_string());
        self.run(async move {
            read(&db, WhatsAppBy::Person, async |conn| {
                let sql = format!(
                    "SELECT {} FROM whatsapp.payments t \
                      WHERE t.chat = $1 AND t.content->>'order' = ANY($2) \
                        AND t.order_number <> t.content->>'order' \
                      ORDER BY t.paid_at, t.order_number",
                    select("t", WhatsAppPayment::COLUMNS)
                );
                sqlx::query_as(AssertSqlSafe(sql))
                    .bind(&chat)
                    .bind(&orders)
                    .fetch_all(&mut *conn)
                    .await
                    .context("read what was paid again")
            })
            .await
        })
    }
}
