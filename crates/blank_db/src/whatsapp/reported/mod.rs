//! What Meta reports about chats, worked off many at a time. Meta tells it late, twice and in
//! any order, so all of it can be taken in again and is the same in the end.

mod calls;
mod groups;
mod join;
mod may_call;
mod members;
mod messages;
mod news;
mod people;
mod statuses;

use anyhow::Context;
use sqlx::{AssertSqlSafe, PgConnection};

pub use calls::WhatsAppCalled;
pub use groups::{WHATSAPP_ASKED, WhatsAppGroupReport, WhatsAppGroupSaid, WhatsAppGroupTold};
pub use people::WhatsAppContact;
pub use statuses::WhatsAppStatus;

use join::join;

use super::came::{chat_of, find};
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
    /// What somebody said after the tone, because nobody took their call: Meta's ids of the call
    /// and of the sound.
    Voicemail { call: String, file: String },
    /// How far a message of the business got.
    Status(Box<WhatsAppStatus>),
    /// A reaction to a message, or none any more.
    Reaction {
        to: String,
        emoji: Option<String>,
        from_customer: bool,
    },
    /// A message, or what stands under its file, has other words.
    Edited { message: String, text: String },
    /// A message was taken back.
    Deleted { message: String },
    /// The customer stopped offers in WhatsApp, or takes them again.
    Offers { stopped: bool },
    /// The customer said whether the business may call them, and until when: the largest number
    /// for good. Meta says it for them when they call, or after they missed too many calls.
    MayCall { until: Option<i64>, by_itself: bool },
    /// The customer's security code changed.
    CodeChanged,
    /// They have another phone number now, or another id at Meta. Meta's own message about it
    /// has this id.
    Moved {
        message: String,
        phone: Option<String>,
        meta_id: Option<String>,
    },
}

/// What became of one report.
#[derive(Clone, PartialEq)]
pub enum WhatsAppTaken {
    /// It is about a message or a group that Blank doesn't know, or not yet.
    Unknown,
    /// Blank knew it already.
    Same,
    /// The chat with this id is different now.
    Changed(String),
    /// The message that came in, as it is kept.
    Came(Box<WhatsAppMessage>),
    /// A message that had come in before, as it is kept.
    Again(Box<WhatsAppMessage>),
    /// A message of the business got further, or Meta said what it counts as.
    Moved(Box<WhatsAppMessage>),
    /// A call has a voicemail, which has to be fetched.
    Voicemail,
    /// A message in the chat with this id was taken back, and this file of it isn't needed
    /// any more.
    TakenBack(String, Option<String>),
}

impl WhatsAppTaken {
    fn changed(chat: &str, changed: bool) -> WhatsAppTaken {
        match changed {
            true => WhatsAppTaken::Changed(chat.to_string()),
            false => WhatsAppTaken::Same,
        }
    }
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
    let at = report.at;
    match &report.what {
        WhatsAppReported::Message(message, file) => {
            messages::came(conn, report, message, file.as_deref()).await
        }
        WhatsAppReported::Voicemail { call, file } => calls::voicemail(conn, call, file).await,
        WhatsAppReported::Status(status) => statuses::came(conn, report, status).await,
        WhatsAppReported::Reaction {
            to,
            emoji,
            from_customer,
        } => {
            let by = people::member(&mut *conn, report).await?;
            messages::change(conn, to, |message| {
                let from = (*from_customer, by.as_ref());
                messages::react(&mut message.reactions.0, from, emoji.as_deref(), at);
            })
            .await
        }
        WhatsAppReported::Edited { message, text } => {
            messages::change(conn, message, |message| messages::edit(message, text, at)).await
        }
        WhatsAppReported::Deleted { message } => messages::take_back(conn, message, at).await,
        WhatsAppReported::Offers { stopped } => news::offers(conn, report, *stopped).await,
        WhatsAppReported::MayCall { until, by_itself } => {
            may_call::said(conn, report, *until, *by_itself).await
        }
        WhatsAppReported::CodeChanged => news::another_code(conn, report).await,
        WhatsAppReported::Moved {
            message,
            phone,
            meta_id,
        } => news::moved(conn, report, message, phone.as_deref(), meta_id.as_deref()).await,
    }
}

/// The chat a report is about, with what Meta says of the person in it and of the ad that
/// brought them here. Gives nothing for a group Blank doesn't know.
async fn chat(
    conn: &mut PgConnection,
    report: &WhatsAppReport,
) -> anyhow::Result<Option<WhatsAppChat>> {
    let who = &report.who;
    // A chat that is made here begins without the ad, so that the ad is news for it too.
    let without_ad = WhatsAppChat {
        from_ad: None,
        ad: None,
        from_ad_at: None,
        ..who.clone()
    };
    let Some(before) = chat_with(&mut *conn, &without_ad).await? else {
        return Ok(None);
    };
    if who.is_group || who.from_ad_at <= before.from_ad_at {
        return Ok(Some(before));
    }
    let chat = WhatsAppChat {
        from_ad: who.from_ad.clone(),
        ad: who.ad.clone(),
        from_ad_at: who.from_ad_at,
        ..before.clone()
    };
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
    change(&mut *conn, &before, &chat).await?;
    Ok(Some(chat))
}

/// The chat with somebody, with what Meta says of them. Gives nothing for a group Blank
/// doesn't know.
async fn chat_with(
    conn: &mut PgConnection,
    who: &WhatsAppChat,
) -> anyhow::Result<Option<WhatsAppChat>> {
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
    let mut before = chat_of(&mut *conn, who).await?;
    // Another chat has the phone number: somebody the business wrote to before Meta said who
    // it is.
    if before.phone.is_none() && who.phone.is_some() {
        for other in find(&mut *conn, who).await? {
            if other.id != before.id && other.meta_id.is_none() {
                join(&mut *conn, &before.id, &other.id).await?;
                before = chat_of(&mut *conn, who).await?;
            }
        }
    }
    let mut chat = before.clone();
    if let Some(name) = people::in_phone_book(&mut *conn, &chat).await? {
        chat.person = name;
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
