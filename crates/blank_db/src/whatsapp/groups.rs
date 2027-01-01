//! WhatsApp groups and who is in them. What is written in one stands in its chat.

use anyhow::Context;
use sqlx::postgres::Postgres;
use sqlx::{AssertSqlSafe, QueryBuilder};

use super::find::{WhatsAppList, WhatsAppListed};
use super::kept::{kept, select};
use super::{WhatsAppBy, WhatsAppRow, read};
use crate::Database;

kept! {
    "whatsapp.groups",
    "id = {}",
    "id name about number state link =people =@can_write_until meta_id !state_at why approves photo \
     request new_photo @changed_at @people_read_at",
    /// One group. Moments are seconds since 1970 (UTC).
    #[derive(Debug)]
    pub struct WhatsAppGroup {
        /// The id of its chat. A new group leaves it empty and gets a chat.
        pub id: String,
        pub name: String,
        pub about: String,
        pub number: String,
        /// `making`, `open`, `closed`, `deleting`, `deleted` or `failed`.
        pub state: String,
        /// The address that lets somebody join.
        pub link: Option<String>,
        pub people: i32,
        pub can_write_until: Option<i64>,
        pub meta_id: Option<String>,
        pub state_at: i64,
        /// Why Meta didn't do what it was asked last.
        pub why: Option<String>,
        /// Whether each person is approved before they are in.
        pub approves: bool,
        pub photo: Option<String>,
        /// Meta's id of what it was asked and hasn't answered, and `asked` until it gave one.
        pub request: Option<String>,
        /// The photo it gets, until Meta took it.
        pub new_photo: Option<String>,
        /// When Meta last changed its name, its photo or what it is for.
        pub changed_at: Option<i64>,
        /// Since when Blank knows who is in it. Until then, they are to be read at Meta.
        pub people_read_at: Option<i64>,
    }
}

/// Groups, the open ones first, by their names.
impl WhatsAppListed for WhatsAppGroup {
    type Of = ();
    const LIST: WhatsAppList = WhatsAppList {
        from: "whatsapp.groups t",
        row: WhatsAppGroup::COLUMNS,
        besides: "",
        columns: &[
            ("name", "t.name"),
            ("number", "t.number"),
            ("state", "t.state"),
            ("#people", "t.people"),
        ],
        words: "t.name, t.about",
        order: "t.state <> 'open', t.name, t.id",
    };

    fn only(_: &(), sql: &mut QueryBuilder<Postgres>) {
        sql.push("true");
    }
}

kept! {
    "whatsapp.group_members",
    "place = {}::text::bigint",
    "=place group_id person state number phone meta_id !at request why waits",
    /// Somebody in a group, or who wants to be. It has no `Debug`, so that nobody's name or
    /// phone number is printed by accident.
    pub struct WhatsAppMember {
        pub place: i64,
        pub group_id: String,
        pub person: String,
        /// `in`, `asked to join`, `left`, `removed`, `turned away` or `took it back`, and since
        /// when. Of a wish to join, when they asked.
        pub state: String,
        pub number: String,
        pub phone: Option<String>,
        pub meta_id: Option<String>,
        pub at: i64,
        /// Meta's id of their wish to join.
        pub request: Option<String>,
        /// Why Meta didn't do with them what it was asked.
        pub why: Option<String>,
        /// What Meta was asked and hasn't done yet: `approve`, `reject` or `remove`.
        pub waits: Option<String>,
    }
}

/// The people of the group with this id, the longest in it first.
impl WhatsAppListed for WhatsAppMember {
    type Of = String;
    const LIST: WhatsAppList = WhatsAppList {
        from: "whatsapp.group_members t",
        row: WhatsAppMember::COLUMNS,
        besides: "",
        columns: &[
            ("person", "t.person"),
            ("state", "t.state"),
            ("@at", "t.at"),
        ],
        words: "t.person, t.phone",
        order: "t.at, t.place",
    };

    fn only(group: &String, sql: &mut QueryBuilder<Postgres>) {
        sql.push("t.group_id = ").push_bind(group.clone());
    }
}

impl Database {
    /// The groups of a number that there are or may be at Meta: all but those that are deleted
    /// or were never made. With `waits`, only those for which Meta hasn't done everything yet
    /// that it was asked.
    pub fn whatsapp_groups_of(
        &self,
        number: &str,
        waits: bool,
    ) -> impl Future<Output = anyhow::Result<Vec<WhatsAppGroup>>> + Send + 'static {
        let (db, number) = (self.clone(), number.to_string());
        self.run(async move {
            read(&db, WhatsAppBy::Blank, async |conn| {
                let sql = format!(
                    "SELECT {} FROM whatsapp.groups t \
                      WHERE t.number = $1 AND t.state NOT IN ('deleted', 'failed') \
                        AND (NOT $2 OR t.request IS NOT NULL OR t.new_photo IS NOT NULL \
                             OR EXISTS (SELECT 1 FROM whatsapp.group_members m \
                                         WHERE m.group_id = t.id AND m.waits IS NOT NULL)) \
                      ORDER BY t.state_at, t.id",
                    select("t", WhatsAppGroup::COLUMNS)
                );
                sqlx::query_as(AssertSqlSafe(sql))
                    .bind(&number)
                    .bind(waits)
                    .fetch_all(conn)
                    .await
                    .context("read the groups of a number")
            })
            .await
        })
    }
}
