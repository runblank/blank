//! Links that open a chat or a call, greetings for ads, and links to sign up for offers.

use sqlx::QueryBuilder;
use sqlx::postgres::Postgres;

use super::find::{WhatsAppList, WhatsAppListed};
use super::kept::kept;
use super::{StoredObject, WhatsAppRow};

kept! {
    "whatsapp.links",
    "place = {}::text::bigint",
    "=place kind name number address text opened signed_up meta_id is_on !edited_at content",
    /// One link, ad greeting or sign-up link. Moments are seconds since 1970 (UTC).
    #[derive(Debug)]
    pub struct WhatsAppLink {
        /// Its id.
        pub place: i64,
        /// `chat`, `call`, `ad greeting` or `sign-up`.
        pub kind: String,
        pub name: String,
        /// Missing only on an ad greeting, which belongs to no single number.
        pub number: Option<String>,
        pub address: Option<String>,
        /// The first message, the greeting, or what the sign-up link says.
        pub text: String,
        pub opened: i32,
        pub signed_up: i32,
        pub meta_id: Option<String>,
        pub is_on: bool,
        pub edited_at: i64,
        /// What only its kind has.
        pub content: StoredObject,
    }
}

/// Which links a list is about.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum WhatsAppLinks {
    /// The ones that open a chat or a call.
    #[default]
    Open,
    AdGreetings,
    SignUp,
}

/// Links by their `edited_at`, the newest first.
impl WhatsAppListed for WhatsAppLink {
    type Of = WhatsAppLinks;
    const LIST: WhatsAppList = WhatsAppList {
        from: "whatsapp.links t",
        row: WhatsAppLink::COLUMNS,
        besides: "",
        columns: &[
            ("name", "t.name"),
            ("text", "nullif(t.text, '')"),
            ("kind", "t.kind"),
            ("number", "t.number"),
            ("is_on", "t.is_on"),
            ("#signed_up", "t.signed_up"),
            ("@edited_at", "t.edited_at"),
        ],
        words: "t.name, t.text",
        order: "t.edited_at DESC, t.place DESC",
    };

    fn only(of: &WhatsAppLinks, sql: &mut QueryBuilder<Postgres>) {
        sql.push(match of {
            WhatsAppLinks::Open => "t.kind IN ('chat', 'call')",
            WhatsAppLinks::AdGreetings => "t.kind = 'ad greeting'",
            WhatsAppLinks::SignUp => "t.kind = 'sign-up'",
        });
    }
}
