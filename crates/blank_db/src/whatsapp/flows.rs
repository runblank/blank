//! The flows, which are forms inside WhatsApp, and what people filled in.

use anyhow::Context;
use sqlx::postgres::Postgres;
use sqlx::{AssertSqlSafe, QueryBuilder};

use super::find::{WhatsAppList, WhatsAppListed};
use super::kept::{kept, select};
use super::{Stored, StoredObject, WhatsAppBy, WhatsAppRow, WhatsAppWith, read};
use crate::Database;

kept! {
    "whatsapp.flows",
    "name = {}",
    "name state screens answers_go_to sent answered meta_id why text button !edited_at !state_at \
     list asked state_at_meta fixed edited_here",
    /// One flow. Moments are seconds since 1970 (UTC).
    #[derive(Debug)]
    pub struct WhatsAppFlow {
        pub name: String,
        /// `draft`, `published`, `slowed down`, `stopped` or `deprecated`.
        pub state: String,
        /// Its screens with their questions, and the column each answer is saved in.
        pub screens: Stored<Vec<serde_json::Value>>,
        /// The owner's own list that an answer becomes a row of.
        pub answers_go_to: Option<String>,
        pub sent: i32,
        pub answered: i32,
        pub meta_id: Option<String>,
        pub why: Option<String>,
        /// The words and the button it is sent with.
        pub text: String,
        pub button: String,
        pub edited_at: i64,
        pub state_at: i64,
        /// The id of the list the answers go to, which stays when the list gets another name.
        pub list: Option<String>,
        /// Everything customers may still be asked, by the name Meta gives an answer back under.
        pub asked: StoredObject,
        /// How it stands at Meta, and nothing while Meta doesn't have it.
        pub state_at_meta: Option<String>,
        /// It has more in it than Blank knows, so it can be sent and not changed.
        pub fixed: bool,
        /// It was changed here since Meta got it last.
        pub edited_here: bool,
    }
}

/// How many parts of a flow ask something.
const QUESTIONS: &str = "(SELECT count(*) \
     FROM jsonb_array_elements(t.screens) screen, jsonb_array_elements(screen->'parts') part \
     WHERE part->>'kind' NOT IN \
           ('large heading', 'small heading', 'body', 'caption', 'image'))";

/// Flows by their `edited_at`, the newest first. `rate` is how many of 100 answered.
impl WhatsAppListed for WhatsAppFlow {
    type Of = ();
    const LIST: WhatsAppList = WhatsAppList {
        from: "whatsapp.flows t",
        row: WhatsAppFlow::COLUMNS,
        besides: "",
        columns: &[
            ("name", "t.name"),
            ("state", "t.state"),
            ("#questions", QUESTIONS),
            ("answers_go_to", "t.answers_go_to"),
            ("#sent", "t.sent"),
            ("#answered", "t.answered"),
            ("#rate", "round(t.answered * 100.0 / nullif(t.sent, 0))"),
            ("@edited_at", "t.edited_at"),
        ],
        words: "t.name, t.text",
        order: "t.edited_at DESC, t.name",
    };

    fn only(_: &(), sql: &mut QueryBuilder<Postgres>) {
        sql.push("true");
    }
}

kept! {
    "whatsapp.flow_answers",
    "place = {}::text::bigint",
    "=place flow chat !at answers row number message list",
    /// What one person filled in. It has no `Debug`, so that it is never printed by accident.
    pub struct WhatsAppFlowAnswer {
        pub place: i64,
        pub flow: String,
        pub chat: String,
        pub at: i64,
        /// In the order they were asked.
        pub answers: Stored<Vec<serde_json::Value>>,
        /// The key of the row it became in the owner's list.
        pub row: Option<Stored<serde_json::Value>>,
        pub number: String,
        /// The message that brought it. The same one never counts twice.
        pub message: Option<String>,
        /// The id of the list that the row is in.
        pub list: Option<String>,
    }
}

/// What people filled in in the flow with this name, the newest first.
impl WhatsAppListed for WhatsAppWith<WhatsAppFlowAnswer> {
    type Of = String;
    const LIST: WhatsAppList = WhatsAppList {
        from: "whatsapp.flow_answers t JOIN whatsapp.chats c ON c.id = t.chat",
        row: WhatsAppFlowAnswer::COLUMNS,
        besides: ", c.person AS of_person, c.phone AS of_phone",
        columns: &[
            ("person", "coalesce(nullif(c.person, ''), c.phone)"),
            ("number", "t.number"),
            ("@at", "t.at"),
        ],
        words: "c.person, c.phone",
        order: "t.at DESC, t.place DESC",
    };

    fn only(flow: &String, sql: &mut QueryBuilder<Postgres>) {
        sql.push("t.flow = ").push_bind(flow.clone());
    }
}

impl Database {
    /// The flow that asks for all of these, by the names the answers come back under. The one
    /// changed last, when several do.
    pub fn whatsapp_flow_asking(
        &self,
        names: Vec<String>,
    ) -> impl Future<Output = anyhow::Result<Option<WhatsAppFlow>>> + Send + 'static {
        let db = self.clone();
        self.run(async move {
            read(&db, WhatsAppBy::Blank, async |conn| {
                let sql = format!(
                    "SELECT {} FROM whatsapp.flows t \
                      WHERE $1 <> '{{}}'::text[] AND t.asked ?& $1 \
                      ORDER BY t.edited_at DESC, t.name LIMIT 1",
                    select("t", WhatsAppFlow::COLUMNS)
                );
                sqlx::query_as(AssertSqlSafe(sql))
                    .bind(names)
                    .fetch_optional(&mut *conn)
                    .await
                    .context("look for the flow that asks for something")
            })
            .await
        })
    }

    /// The flow with this name, whatever the size of its letters, because nobody tells two
    /// such names apart.
    pub fn whatsapp_flow_named(
        &self,
        by: WhatsAppBy,
        name: &str,
    ) -> impl Future<Output = anyhow::Result<Option<WhatsAppFlow>>> + Send + 'static {
        let (db, name) = (self.clone(), name.to_string());
        self.run(async move {
            read(&db, by, async |conn| {
                let sql = format!(
                    "SELECT {} FROM whatsapp.flows t WHERE lower(t.name) = lower($1) \
                      ORDER BY t.name = $1 DESC LIMIT 1",
                    select("t", WhatsAppFlow::COLUMNS)
                );
                sqlx::query_as(AssertSqlSafe(sql))
                    .bind(&name)
                    .fetch_optional(&mut *conn)
                    .await
                    .context("look for a flow by its name")
            })
            .await
        })
    }
}
