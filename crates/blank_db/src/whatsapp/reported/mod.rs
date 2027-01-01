//! What Meta reports about chats, worked off many at a time. Meta tells it late, twice and in
//! any order, so all of it can be taken in again and is the same in the end.

mod messages;
mod people;

use anyhow::Context;
use sqlx::{AssertSqlSafe, PgConnection};

pub use people::WhatsAppContact;

use super::came::chat_of;
use super::kept::{save, select};
use super::{
    WhatsAppBy, WhatsAppChat, WhatsAppMember, WhatsAppMessage, WhatsAppRow, quickly, write,
};
use crate::Database;

/// One thing Meta reports about a chat. Other messages are named by Meta's ids of them. It
/// has no `Debug`, because of the words and numbers in it.
#[derive(Clone)]
pub struct WhatsAppReport {
    /// Whose chat it is, as far as Meta says: the number, and what is known of the person or
    /// group on it. A person gets a chat when they have none.
    pub who: WhatsAppChat,
    /// In a group: who of it did this.
    pub member: Option<WhatsAppMember>,
    /// The address of the picture of the ad that brought them here.
    pub ad_picture: Option<String>,
    /// In seconds since 1970 (UTC).
    pub at: i64,
    pub what: WhatsAppReported,
}

#[derive(Clone)]
pub enum WhatsAppReported {
    /// A message, with Meta's id of the file in it. What it answers is Meta's id too.
    Message(Box<WhatsAppMessage>, Option<String>),
}

/// What became of one report.
#[derive(Clone, PartialEq)]
pub enum WhatsAppTaken {
    /// It is about a message or a group that Blank doesn't know, or not yet.
    Unknown,
    /// Blank knew it already.
    Same,
    /// The message that came in, as it is kept.
    Came(Box<WhatsAppMessage>),
    /// A message that had come in before, as it is kept.
    Again(Box<WhatsAppMessage>),
}

impl Database {
    /// Takes in what Meta reports, in this order, all of it or nothing, and gives what became
    /// of each.
    pub fn whatsapp_reported(
        &self,
        reports: Vec<WhatsAppReport>,
    ) -> impl Future<Output = anyhow::Result<Vec<WhatsAppTaken>>> + Send + 'static {
        let db = self.clone();
        self.run(async move {
            write(&db, WhatsAppBy::Blank, async |conn| {
                quickly(conn).await?;
                let mut taken = Vec::with_capacity(reports.len());
                for report in &reports {
                    taken.push(take(&mut *conn, report).await?);
                }
                Ok(taken)
            })
            .await
        })
    }
}

async fn take(conn: &mut PgConnection, report: &WhatsAppReport) -> anyhow::Result<WhatsAppTaken> {
    match &report.what {
        WhatsAppReported::Message(message, file) => {
            messages::came(conn, report, message, file.as_deref()).await
        }
    }
}

/// The chat a report is about, with what Meta says of the person in it. Gives nothing for a
/// group Blank doesn't know.
async fn chat(
    conn: &mut PgConnection,
    report: &WhatsAppReport,
) -> anyhow::Result<Option<WhatsAppChat>> {
    let who = &report.who;
    if who.is_group {
        let sql = format!(
            "SELECT {} FROM whatsapp.chats t \
              WHERE t.number = $1 AND t.meta_id = $2 AND t.is_group FOR UPDATE",
            select("t", WhatsAppChat::COLUMNS)
        );
        return sqlx::query_as(AssertSqlSafe(sql))
            .bind(&who.number)
            .bind(&who.meta_id)
            .fetch_optional(conn)
            .await
            .context("look for the chat of a group");
    }
    let before = chat_of(&mut *conn, who).await?;
    let mut chat = before.clone();
    if let Some(name) = people::in_phone_book(&mut *conn, &chat).await? {
        chat.person = name;
    }
    if who.from_ad_at > before.from_ad_at {
        chat.from_ad = who.from_ad.clone();
        chat.ad = who.ad.clone();
        chat.from_ad_at = who.from_ad_at;
        if let Some(picture) = &report.ad_picture {
            sqlx::query(
                "INSERT INTO blank_core.whatsapp_files AS f (chat, at_meta) VALUES ($1, $2) \
                 ON CONFLICT (chat) DO UPDATE SET at_meta = excluded.at_meta, tries = 0",
            )
            .bind(&chat.id)
            .bind(picture)
            .execute(&mut *conn)
            .await
            .context("keep that the picture of an ad has to be fetched")?;
        }
    }
    change(&mut *conn, &before, &chat).await?;
    Ok(Some(chat))
}

async fn change(
    conn: &mut PgConnection,
    before: &WhatsAppChat,
    chat: &WhatsAppChat,
) -> anyhow::Result<()> {
    save(conn, std::slice::from_ref(&before.id), before, chat).await
}
