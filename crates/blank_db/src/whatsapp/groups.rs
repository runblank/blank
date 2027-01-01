//! WhatsApp groups and who is in them. What is written in one stands in its chat.

use sqlx::QueryBuilder;
use sqlx::postgres::Postgres;

use super::WhatsAppRow;
use super::find::{WhatsAppList, WhatsAppListed};
use super::kept::kept;

kept! {
    "whatsapp.groups",
    "id = {}",
    "id name about number state link =people =@can_write_until meta_id !state_at why approves photo",
    /// One group. Moments are seconds since 1970 (UTC).
    #[derive(Debug)]
    pub struct WhatsAppGroup {
        /// The id of its chat.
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
        pub why: Option<String>,
        /// Whether each person is approved before they are in.
        pub approves: bool,
        pub photo: Option<String>,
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
    "=place group_id person state number phone meta_id !at request why",
    /// Somebody in a group, or who wants to be. It has no `Debug`, so that nobody's name or
    /// phone number is printed by accident.
    pub struct WhatsAppMember {
        pub place: i64,
        pub group_id: String,
        pub person: String,
        /// `in`, `asked to join`, `left` or `removed`, and since when.
        pub state: String,
        pub number: String,
        pub phone: Option<String>,
        pub meta_id: Option<String>,
        pub at: i64,
        /// Meta's id of their wish to join.
        pub request: Option<String>,
        pub why: Option<String>,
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
