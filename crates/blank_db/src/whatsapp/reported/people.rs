//! What people are called: in the phone book of a number's phone, and in a group.

use anyhow::Context;
use sqlx::PgConnection;

use super::WhatsAppReport;
use crate::Database;
use crate::whatsapp::{WhatsAppBy, WhatsAppChat, WhatsAppMember, quickly, write};

/// Somebody in the phone book of a number's phone. It has no `Debug`, so that nobody's name
/// or phone number is printed by accident.
#[derive(Clone)]
pub struct WhatsAppContact {
    pub phone: Option<String>,
    /// Meta's id of them.
    pub meta_id: Option<String>,
    /// Missing once they were taken out of the phone book.
    pub name: Option<String>,
    /// When that was, in seconds since 1970 (UTC).
    pub at: i64,
}

/// A member of a group, by what Meta names them with, and what they are called.
pub(super) struct Named {
    pub who: String,
    pub name: String,
}

impl Database {
    /// Takes in names from the phone book of a number's phone, and gives the ids of the chats
    /// that have another name now. Somebody who is taken out of it keeps their name in Blank.
    pub fn whatsapp_contacts_came(
        &self,
        number: &str,
        contacts: Vec<WhatsAppContact>,
    ) -> impl Future<Output = anyhow::Result<Vec<String>>> + Send + 'static {
        let (db, number) = (self.clone(), number.to_string());
        self.run(async move {
            write(&db, WhatsAppBy::Blank, async |conn| {
                quickly(conn).await?;
                let mut renamed = Vec::new();
                for contact in &contacts {
                    let both = [&contact.phone, &contact.meta_id];
                    for who in both.into_iter().flatten() {
                        sqlx::query(
                            "INSERT INTO blank_core.whatsapp_contacts AS c \
                                    (number, who, name, changed_at) \
                             SELECT n.meta_id, $2, $3, to_timestamp($4) \
                               FROM whatsapp.numbers n WHERE n.name = $1 \
                             ON CONFLICT (number, who) DO UPDATE \
                                SET name = excluded.name, changed_at = excluded.changed_at \
                              WHERE c.changed_at <= excluded.changed_at",
                        )
                        .bind(&number)
                        .bind(who)
                        .bind(&contact.name)
                        .bind(contact.at)
                        .execute(&mut *conn)
                        .await
                        .context("keep a name from a phone book")?;
                    }
                    let chats: Vec<String> = sqlx::query_scalar(
                        "UPDATE whatsapp.chats t SET person = c.name \
                           FROM whatsapp.numbers n, blank_core.whatsapp_contacts c \
                          WHERE t.number = $1 AND (t.phone = $2 OR t.meta_id = $3) \
                            AND n.name = t.number AND c.number = n.meta_id \
                            AND c.who = coalesce($2, $3) AND c.name <> t.person \
                          RETURNING t.id",
                    )
                    .bind(&number)
                    .bind(&contact.phone)
                    .bind(&contact.meta_id)
                    .fetch_all(&mut *conn)
                    .await
                    .context("name a chat as the phone book does")?;
                    renamed.extend(chats);
                }
                Ok(renamed)
            })
            .await
        })
    }
}

/// What somebody is called in the phone book of their chat's number, when they stand in it.
pub(super) async fn in_phone_book(
    conn: &mut PgConnection,
    chat: &WhatsAppChat,
) -> anyhow::Result<Option<String>> {
    sqlx::query_scalar(
        "SELECT c.name FROM blank_core.whatsapp_contacts c \
           JOIN whatsapp.numbers n ON n.meta_id = c.number \
          WHERE n.name = $1 AND c.who IN ($2, $3) AND c.name IS NOT NULL \
          ORDER BY c.changed_at DESC LIMIT 1",
    )
    .bind(&chat.number)
    .bind(&chat.phone)
    .bind(&chat.meta_id)
    .fetch_optional(conn)
    .await
    .context("look for a name in a phone book")
}

/// What somebody in a group is called: as their own chat or the phone book has them, or else as
/// whoever reports it says. Empty when nobody knows.
pub(super) async fn called(
    conn: &mut PgConnection,
    number: &str,
    who: &WhatsAppMember,
) -> anyhow::Result<String> {
    let in_a_chat: Option<String> = sqlx::query_scalar(
        "SELECT c.person FROM whatsapp.chats c \
          WHERE c.person <> '' AND NOT c.is_group \
            AND (c.number = $1 AND c.meta_id = $2 OR c.phone = $3) \
          ORDER BY c.number = $1 DESC, c.place LIMIT 1",
    )
    .bind(number)
    .bind(&who.meta_id)
    .bind(&who.phone)
    .fetch_optional(&mut *conn)
    .await
    .context("look for the chat of somebody in a group")?;
    if let Some(name) = in_a_chat {
        return Ok(name);
    }
    let chat = WhatsAppChat {
        number: number.to_string(),
        phone: who.phone.clone(),
        meta_id: who.meta_id.clone(),
        ..WhatsAppChat::default()
    };
    let name = in_phone_book(conn, &chat).await?;
    Ok(name.unwrap_or_else(|| who.person.clone()))
}

/// Who of a group did this, called as the group has them, or else as Meta says.
pub(super) async fn member(
    conn: &mut PgConnection,
    report: &WhatsAppReport,
) -> anyhow::Result<Option<Named>> {
    let Some(member) = &report.member else {
        return Ok(None);
    };
    let Some(who) = member.meta_id.as_ref().or(member.phone.as_ref()) else {
        return Ok(None);
    };
    let known: Option<String> = sqlx::query_scalar(
        "SELECT m.person FROM whatsapp.group_members m \
           JOIN whatsapp.chats c ON c.id = m.group_id \
          WHERE c.number = $1 AND c.meta_id = $2 AND (m.meta_id = $3 OR m.phone = $4) \
            AND m.person <> '' LIMIT 1",
    )
    .bind(&report.who.number)
    .bind(&report.who.meta_id)
    .bind(&member.meta_id)
    .bind(&member.phone)
    .fetch_optional(&mut *conn)
    .await
    .context("look for a member of a group")?;
    let said = Some(&member.person).filter(|name| !name.is_empty());
    if let (None, Some(name)) = (&known, said) {
        is_called(conn, report, member, name).await?;
    }
    let name = known.or_else(|| said.or(member.phone.as_ref()).cloned());
    Ok(Some(Named {
        who: who.clone(),
        name: name.unwrap_or_default(),
    }))
}

/// Names somebody in a group whose name nobody knew until now.
async fn is_called(
    conn: &mut PgConnection,
    report: &WhatsAppReport,
    member: &WhatsAppMember,
    name: &str,
) -> anyhow::Result<()> {
    sqlx::query(
        "UPDATE whatsapp.group_members m SET person = $5 \
           FROM whatsapp.chats c \
          WHERE c.id = m.group_id AND c.number = $1 AND c.meta_id = $2 \
            AND (m.meta_id = $3 OR m.phone = $4) AND m.person = ''",
    )
    .bind(&report.who.number)
    .bind(&report.who.meta_id)
    .bind(&member.meta_id)
    .bind(&member.phone)
    .bind(name)
    .execute(conn)
    .await
    .context("name somebody in a group")?;
    Ok(())
}

/// How many people are in the group with this chat.
pub(super) async fn members(conn: &mut PgConnection, chat: &str) -> anyhow::Result<i64> {
    sqlx::query_scalar(
        "SELECT count(*) FROM whatsapp.group_members WHERE group_id = $1 AND state = 'in'",
    )
    .bind(chat)
    .fetch_one(conn)
    .await
    .context("count the members of a group")
}
