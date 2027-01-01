//! What people are called in the phone book of a number's phone.

use anyhow::Context;
use sqlx::PgConnection;

use crate::Database;
use crate::whatsapp::{WhatsAppBy, WhatsAppChat, quickly, write};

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
