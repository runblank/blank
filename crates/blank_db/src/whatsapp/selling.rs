//! The catalog as Meta has it.

use sqlx::QueryBuilder;
use sqlx::postgres::Postgres;

use super::find::{WhatsAppList, WhatsAppListed};
use super::kept::kept;
use super::{Stored, WhatsAppRow};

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
