//! The templates.

use sqlx::QueryBuilder;
use sqlx::postgres::Postgres;

use super::find::{WhatsAppList, WhatsAppListed};
use super::kept::kept;
use super::{StoredObject, WhatsAppRow};

kept! {
    "whatsapp.templates",
    "name = {} AND language = {}",
    "name language category state why text variables parts group_name @sendable_again_at \
     @editable_again_at sent read tapped moves_to @moves_on meta_id content kind quality \
     delivered !state_at !edited_at *edits @used_at moved_from @moved_at compared",
    /// One template. Its name and its language belong to it together. Moments are seconds
    /// since 1970 (UTC).
    #[derive(Debug)]
    pub struct WhatsAppTemplate {
        pub name: String,
        pub language: String,
        /// `Utility`, `Marketing` or `Authentication`.
        pub category: String,
        /// `draft`, `in review`, `active`, `paused`, `disabled`, `rejected` or `archived`,
        /// and why Meta says so.
        pub state: String,
        pub why: Option<String>,
        pub text: String,
        /// A sample for each variable.
        pub variables: StoredObject,
        /// Its header, footer and buttons.
        pub parts: StoredObject,
        pub group_name: Option<String>,
        pub sendable_again_at: Option<i64>,
        pub editable_again_at: Option<i64>,
        pub sent: i64,
        pub read: i64,
        pub tapped: i64,
        pub moves_to: Option<String>,
        pub moves_on: Option<i64>,
        pub meta_id: Option<String>,
        /// The whole template as the form holds it, and which kind of form that is.
        pub content: StoredObject,
        pub kind: String,
        /// `High`, `Medium`, `Low` or `pending`.
        pub quality: Option<String>,
        pub delivered: i64,
        pub state_at: i64,
        pub edited_at: i64,
        /// Each edit Meta counts, the newest last.
        pub edits: Vec<i64>,
        pub used_at: Option<i64>,
        pub moved_from: Option<String>,
        pub moved_at: Option<i64>,
        pub compared: Option<StoredObject>,
    }
}

/// Templates by their `edited_at`, the newest first.
impl WhatsAppListed for WhatsAppTemplate {
    type Of = ();
    const LIST: WhatsAppList = WhatsAppList {
        from: "whatsapp.templates t",
        row: WhatsAppTemplate::COLUMNS,
        besides: "",
        columns: &[
            ("name", "t.name"),
            ("language", "t.language"),
            ("category", "t.category"),
            ("state", "t.state"),
            ("quality", "t.quality"),
            ("text", "t.text"),
            ("kind", "t.kind"),
            ("group_name", "t.group_name"),
            ("#sent", "t.sent"),
            ("#delivered", "t.delivered"),
            ("#read", "t.read"),
            ("@edited_at", "t.edited_at"),
            ("@used_at", "t.used_at"),
        ],
        words: "t.name, replace(t.name, '_', ' '), t.text",
        order: "t.edited_at DESC, t.name, t.language",
    };

    fn only(_: &(), sql: &mut QueryBuilder<Postgres>) {
        sql.push("true");
    }
}
