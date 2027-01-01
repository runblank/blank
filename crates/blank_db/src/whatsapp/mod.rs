//! WhatsApp: the connected numbers, their chats, messages and calls, and everything else
//! that stands in the schema `whatsapp`.
//!
//! What a screen shows or a person does runs as that person, so Postgres decides what they
//! see and may do. What Meta reports is written by Blank's own role.

use std::collections::HashSet;

use anyhow::Context;
use sqlx::PgConnection;
/// A JSON value with a known shape, as a column keeps it.
pub use sqlx::types::Json as Stored;

use crate::Database;

pub(crate) mod about;
mod answer_list;
mod answer_person;
mod answer_row;
mod answer_value;
mod answers;
pub(crate) mod audience;
pub(crate) mod begins;
mod calls;
mod came;
mod campaign_results;
mod campaigns;
mod catalog;
pub(crate) mod chat_readings;
mod chats;
pub(crate) mod choices;
mod days;
mod events;
mod figures;
mod files;
mod find;
mod first;
mod flows;
pub(crate) mod going_out;
mod groups;
mod handing;
mod kept;
mod link_people;
mod links;
mod list_columns;
mod may;
mod messages;
mod numbers;
mod opens;
mod order_into_list;
mod order_row;
mod pages;
mod payments;
mod people;
pub(crate) mod records;
mod reported;
pub(crate) mod rest;
mod selling;
mod standing;
pub(crate) mod standing_still;
mod template_copy;
mod template_days;
mod template_groups;
mod template_known;
mod templates;
pub(crate) mod today;
mod uploads;

pub use answer_list::WhatsAppAnswerList;
pub use answer_person::WhatsAppAnswering;
pub use answer_value::{WhatsAppAnswerValue, WhatsAppAnswerValues};
pub use audience::{
    WhatsAppAudience, WhatsAppAudienceOf, WhatsAppAudiencePage, WhatsAppAudiencePerson,
    WhatsAppHome, WhatsAppPhoneList,
};
pub use calls::{WhatsAppCall, WhatsAppCalls, WhatsAppWith};
pub use came::WhatsAppMoved;
pub use campaign_results::WhatsAppCampaignCounted;
pub use campaigns::{WhatsAppCampaign, WhatsAppCampaignPerson, WhatsAppCampaigns};
pub use catalog::{
    WhatsAppInCatalog, WhatsAppProductAtMeta, WhatsAppProductColumns, WhatsAppProductList,
    WhatsAppProductPicture, WhatsAppProductRow,
};
pub use chats::{WhatsAppChat, WhatsAppChatLine, WhatsAppChats};
pub use days::{
    WhatsAppCallDay, WhatsAppCostDay, WhatsAppCounted, WhatsAppDays, WhatsAppMessageDay,
};
pub use events::WhatsAppEvent;
pub use figures::{WhatsAppFigure, WhatsAppFigures, WhatsAppFiguresKept, WhatsAppFiguresOf};
pub use files::{WhatsAppFile, WhatsAppFileOf};
pub use find::{WhatsAppFind, WhatsAppList, WhatsAppListed, WhatsAppPart};
pub use first::WhatsAppFirst;
pub use flows::{WhatsAppFlow, WhatsAppFlowAnswer};
pub use groups::{WhatsAppGroup, WhatsAppMember};
pub use handing::WhatsAppLost;
pub use kept::{WhatsAppBy, WhatsAppRow};
pub use link_people::WhatsAppLinkPerson;
pub use links::{WhatsAppLink, WhatsAppLinks};
pub use list_columns::WhatsAppNewColumn;
pub use messages::{WhatsAppLine, WhatsAppLines, WhatsAppMessage, WhatsAppPlace};
pub use numbers::{WhatsAppAccount, WhatsAppNumber};
pub use order_into_list::{WhatsAppOrderRow, WhatsAppOrdered};
pub use order_row::WhatsAppOrderList;
pub use pages::WhatsAppPage;
pub use people::WhatsAppPerson;
pub use reported::{
    WHATSAPP_ASKED, WhatsAppCalled, WhatsAppContact, WhatsAppGroupReport, WhatsAppGroupSaid,
    WhatsAppGroupTold, WhatsAppReport, WhatsAppReported, WhatsAppStatus, WhatsAppTaken,
};
pub use selling::{WhatsAppPayment, WhatsAppPaymentAccount, WhatsAppProduct};
pub use standing::WhatsAppCounts;
pub use template_days::WhatsAppTemplateAtMeta;
pub use template_groups::WhatsAppInGroup;
pub use template_known::WhatsAppBeside;
pub use templates::{WhatsAppTemplate, WhatsAppTemplateDay, WhatsAppTemplateGroup};

/// Any JSON object, such as the settings of a number.
pub type StoredObject = Stored<serde_json::Map<String, serde_json::Value>>;

/// A person has no right to what they wanted to change in WhatsApp's tables.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WhatsAppNotAllowed;

impl std::fmt::Display for WhatsAppNotAllowed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("the person has no right to this in WhatsApp")
    }
}

impl std::error::Error for WhatsAppNotAllowed {}

/// Reads as the person asking, or as Blank. Somebody without the right to what is read
/// gets nothing, and no error that says it is there.
async fn read<T: Default>(
    db: &Database,
    by: WhatsAppBy,
    work: impl AsyncFnOnce(&mut PgConnection) -> anyhow::Result<T>,
) -> anyhow::Result<T> {
    if by == WhatsAppBy::Blank {
        let mut conn = db.core().acquire().await.context("take a connection")?;
        return work(&mut conn).await;
    }
    match crate::lists::read_only(db, work).await {
        Err(error) if not_allowed(&error) => Ok(T::default()),
        read => read,
    }
}

/// Writes as the person asking, or as Blank: all of it or nothing. What the person may not
/// do fails with [`WhatsAppNotAllowed`].
async fn write<T>(
    db: &Database,
    by: WhatsAppBy,
    work: impl AsyncFnOnce(&mut PgConnection) -> anyhow::Result<T>,
) -> anyhow::Result<T> {
    let pool = match by {
        WhatsAppBy::Person => db.org(),
        WhatsAppBy::Blank => db.core(),
    };
    let mut tx = pool.begin().await.context("begin a change in WhatsApp")?;
    match work(&mut tx).await {
        Ok(value) => {
            tx.commit().await.context("keep a change in WhatsApp")?;
            Ok(value)
        }
        Err(error) if not_allowed(&error) => Err(WhatsAppNotAllowed.into()),
        Err(error) => Err(error),
    }
}

/// Doesn't wait for the disk at the end of this change. What is lost when the computer stops
/// at that moment is taken in again, because the event it came with is then still there.
async fn quickly(conn: &mut PgConnection) -> anyhow::Result<()> {
    sqlx::query("SET LOCAL synchronous_commit = off")
        .execute(conn)
        .await
        .context("write without waiting for the disk")?;
    Ok(())
}

/// Whether Postgres refused this because the person has no right to it.
fn not_allowed(error: &anyhow::Error) -> bool {
    error.chain().any(|cause| {
        matches!(
            cause.downcast_ref::<sqlx::Error>(),
            Some(sqlx::Error::Database(refused)) if refused.code().as_deref() == Some("42501")
        )
    })
}

/// Whether whoever asks may read this table. Asked where a read would do without it.
async fn allowed(conn: &mut PgConnection, table: &str) -> anyhow::Result<bool> {
    sqlx::query_scalar("SELECT has_table_privilege($1, 'SELECT')")
        .bind(table)
        .fetch_one(conn)
        .await
        .context("ask whether a WhatsApp table may be read")
}

/// A moment as seconds since 1970 (UTC). One without an end, such as a permission for
/// good, is the largest number.
fn seconds(column: &str) -> String {
    format!(
        "CASE WHEN {column} = 'infinity' THEN {} \
              ELSE floor(extract(epoch FROM {column}))::bigint END",
        i64::MAX
    )
}

impl Database {
    /// Whether the person asking may add a number. Before the first one there is none that
    /// anybody could see.
    pub fn whatsapp_may_connect(
        &self,
    ) -> impl Future<Output = anyhow::Result<bool>> + Send + 'static {
        let db = self.clone();
        self.run(async move {
            read(&db, WhatsAppBy::Person, async |conn| {
                sqlx::query_scalar("SELECT has_table_privilege('whatsapp.numbers', 'INSERT')")
                    .fetch_one(&mut *conn)
                    .await
                    .context("ask whether the person may connect a WhatsApp number")
            })
            .await
        })
    }

    /// WhatsApp's tables in words, as far as the person may read them: all of them, or the
    /// ones named in the order they are named.
    pub fn whatsapp_tables(
        &self,
        named: &[&str],
    ) -> impl Future<Output = anyhow::Result<Option<String>>> + Send + 'static {
        let db = self.clone();
        let named: Vec<String> = named.iter().map(|name| name.to_string()).collect();
        self.run(async move {
            read(&db, WhatsAppBy::Person, async |conn| {
                sqlx::query_scalar("SELECT blank.whatsapp_tables(nullif($1, '{}'))")
                    .bind(named)
                    .fetch_one(&mut *conn)
                    .await
                    .context("read WhatsApp's tables in words")
            })
            .await
        })
    }

    /// Whether the person asking has this right on one of WhatsApp's tables, such as
    /// `("whatsapp.messages", "INSERT")`, and sees at least one number.
    pub fn whatsapp_allows(
        &self,
        table: &str,
        right: &str,
    ) -> impl Future<Output = anyhow::Result<bool>> + Send + 'static {
        let (db, table, right) = (self.clone(), table.to_string(), right.to_string());
        self.run(async move {
            read(&db, WhatsAppBy::Person, async |conn| {
                sqlx::query_scalar(
                    "SELECT has_table_privilege($1, $2) \
                            AND EXISTS (SELECT 1 FROM whatsapp.numbers)",
                )
                .bind(&table)
                .bind(&right)
                .fetch_one(&mut *conn)
                .await
                .context("ask whether the person has a right on WhatsApp")
            })
            .await
        })
    }

    /// Which of these chats the person asking sees.
    pub fn whatsapp_chats_seen(
        &self,
        chats: Vec<String>,
    ) -> impl Future<Output = anyhow::Result<HashSet<String>>> + Send + 'static {
        let db = self.clone();
        self.run(async move {
            if chats.is_empty() {
                return Ok(HashSet::new());
            }
            read(&db, WhatsAppBy::Person, async |conn| {
                let seen = sqlx::query_scalar("SELECT id FROM whatsapp.chats WHERE id = ANY($1)")
                    .bind(&chats)
                    .fetch_all(&mut *conn)
                    .await
                    .context("ask which chats the person sees")?;
                Ok(seen.into_iter().collect())
            })
            .await
        })
    }
}
