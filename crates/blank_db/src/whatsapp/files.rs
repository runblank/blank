//! The files that came in and still lie at Meta. Only Blank's own role reaches them.

use anyhow::Context;
use serde_json::{Map, Value};
use sqlx::PgConnection;

use super::kept::{get, save};
use super::{WhatsAppBy, WhatsAppCall, WhatsAppChat, WhatsAppMessage, write};
use crate::Database;

/// A file that has to be fetched.
#[derive(Clone, PartialEq)]
pub struct WhatsAppFile {
    pub place: i64,
    /// The name of the number it came to.
    pub number: String,
    pub of: WhatsAppFileOf,
    /// What the file is called, or for a call what the customer is called.
    pub name: String,
    /// Meta's id of the file, or the address of the picture.
    pub at_meta: String,
    /// How many seconds ago it came in.
    pub age: i64,
}

/// What a file belongs to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WhatsAppFileOf {
    Message,
    /// What somebody added in a flow. The message can have many of these.
    Answer,
    /// The picture of an ad that brought somebody here.
    Ad,
    /// What a customer said after the tone, when nobody took their call.
    Voicemail,
    /// The sound of a call.
    Recording,
    /// What was said in a call.
    Transcript,
}

impl WhatsAppFileOf {
    /// What the file of a call is, as its table has it.
    fn part(self) -> Option<&'static str> {
        Some(match self {
            WhatsAppFileOf::Message | WhatsAppFileOf::Answer | WhatsAppFileOf::Ad => return None,
            WhatsAppFileOf::Voicemail => "voicemail",
            WhatsAppFileOf::Recording => "recording",
            WhatsAppFileOf::Transcript => "transcript",
        })
    }

    fn read(part: Option<&str>, message: bool) -> WhatsAppFileOf {
        match part {
            Some("answer") => WhatsAppFileOf::Answer,
            Some("voicemail") => WhatsAppFileOf::Voicemail,
            Some("recording") => WhatsAppFileOf::Recording,
            Some(_) => WhatsAppFileOf::Transcript,
            None if message => WhatsAppFileOf::Message,
            None => WhatsAppFileOf::Ad,
        }
    }
}

/// Keeps that a file of a call has to be fetched.
pub(super) async fn wanted(
    conn: &mut PgConnection,
    call: &str,
    of: WhatsAppFileOf,
    at_meta: &str,
) -> anyhow::Result<()> {
    sqlx::query(
        "INSERT INTO blank_core.whatsapp_files (call, part, at_meta) VALUES ($1, $2, $3) \
         ON CONFLICT DO NOTHING",
    )
    .bind(call)
    .bind(of.part())
    .bind(at_meta)
    .execute(conn)
    .await
    .context("keep that the file of a call has to be fetched")?;
    Ok(())
}

impl Database {
    /// The files whose time has come, the newest first, because somebody waits for those.
    pub fn whatsapp_files_due(
        &self,
        count: u32,
    ) -> impl Future<Output = anyhow::Result<Vec<WhatsAppFile>>> + Send + 'static {
        let db = self.clone();
        self.run(async move {
            type Row = (i64, String, Option<String>, bool, String, String, i64);
            let rows: Vec<Row> = sqlx::query_as(
                "SELECT f.place, coalesce(m.number, c.number, k.number), \
                        CASE WHEN m.kind = 'flow_answer' THEN 'answer' ELSE f.part END, \
                        f.message IS NOT NULL, \
                        coalesce(m.content->'file'->>'name', \
                                 jsonb_path_query_first(m.content, \
                                     '$.answers[*].answer.value[*] ? (@.at_meta == $id)', \
                                     jsonb_build_object('id', f.at_meta))->>'name', \
                                 nullif(o.person, ''), o.phone, \
                                 o.username, ''), f.at_meta, \
                        floor(extract(epoch FROM now() - f.came_at))::bigint \
                   FROM blank_core.whatsapp_files f \
                   LEFT JOIN whatsapp.messages m ON m.id = f.message \
                   LEFT JOIN whatsapp.chats c ON c.id = f.chat \
                   LEFT JOIN whatsapp.calls k ON k.id = f.call \
                   LEFT JOIN whatsapp.chats o ON o.id = k.chat \
                  WHERE f.next_try_at <= now() \
                    AND coalesce(m.number, c.number, k.number) IS NOT NULL \
                  ORDER BY f.place DESC LIMIT $1",
            )
            .bind(i64::from(count))
            .fetch_all(db.core())
            .await
            .context("read the files that have to be fetched")?;
            let file = |(place, number, part, message, name, at_meta, age): Row| WhatsAppFile {
                place,
                number,
                of: WhatsAppFileOf::read(part.as_deref(), message),
                name,
                at_meta,
                age,
            };
            Ok(rows.into_iter().map(file).collect())
        })
    }

    /// Puts a fetched file into its message, or into what the ad showed: `file` is what is
    /// known of it now, and `seconds` how long a voice message is. Gives the chat's id, or
    /// nothing when the message was taken back meanwhile.
    pub fn whatsapp_file_came(
        &self,
        place: i64,
        file: Map<String, Value>,
        seconds: Option<u32>,
    ) -> impl Future<Output = anyhow::Result<Option<String>>> + Send + 'static {
        let db = self.clone();
        self.run(async move {
            write(&db, WhatsAppBy::Blank, async |conn| {
                let of: Option<(Option<String>, Option<String>)> = sqlx::query_as(
                    "DELETE FROM blank_core.whatsapp_files WHERE place = $1 \
                     RETURNING message, chat",
                )
                .bind(place)
                .fetch_optional(&mut *conn)
                .await
                .context("take out a file that is there")?;
                match of {
                    Some((Some(id), _)) => {
                        let id = [id];
                        let Some(before) = get::<WhatsAppMessage>(&mut *conn, &id, true).await?
                        else {
                            return Ok(None);
                        };
                        let mut message = before.clone();
                        message.file = file["path"].as_str().map(str::to_string);
                        let content = &mut message.content.0;
                        let known = content.entry("file").or_insert(Value::Null);
                        match known.as_object_mut() {
                            Some(known) => known.extend(file),
                            None => *known = Value::Object(file),
                        }
                        if let Some(seconds) = seconds {
                            content.insert("seconds".to_string(), seconds.into());
                        }
                        save(&mut *conn, &id, &before, &message).await?;
                        Ok(Some(message.chat))
                    }
                    Some((_, Some(id))) => {
                        let id = [id];
                        let Some(before) = get::<WhatsAppChat>(&mut *conn, &id, true).await? else {
                            return Ok(None);
                        };
                        let mut chat = before.clone();
                        if let Some(ad) = &mut chat.ad {
                            ad.0.insert("picture".to_string(), Value::Object(file));
                        }
                        save(&mut *conn, &id, &before, &chat).await?;
                        Ok(Some(chat.id))
                    }
                    _ => Ok(None),
                }
            })
            .await
        })
    }

    /// Keeps that a file of a call has to be fetched.
    pub fn whatsapp_call_file(
        &self,
        call: &str,
        of: WhatsAppFileOf,
        at_meta: &str,
    ) -> impl Future<Output = anyhow::Result<()>> + Send + 'static {
        let (db, call, at_meta) = (self.clone(), call.to_string(), at_meta.to_string());
        self.run(async move {
            write(&db, WhatsAppBy::Blank, async |conn| {
                wanted(conn, &call, of, &at_meta).await
            })
            .await
        })
    }

    /// Takes out a fetched file of a call and lets `change` put it into the call. Gives the
    /// chat's id, or nothing when the call isn't there any more.
    pub fn whatsapp_call_file_came(
        &self,
        place: i64,
        change: impl FnOnce(&mut WhatsAppCall) + Send + 'static,
    ) -> impl Future<Output = anyhow::Result<Option<String>>> + Send + 'static {
        let db = self.clone();
        self.run(async move {
            write(&db, WhatsAppBy::Blank, async |conn| {
                let of: Option<Option<String>> = sqlx::query_scalar(
                    "DELETE FROM blank_core.whatsapp_files WHERE place = $1 RETURNING call",
                )
                .bind(place)
                .fetch_optional(&mut *conn)
                .await
                .context("take out a file of a call that is there")?;
                let Some(call) = of.flatten() else {
                    return Ok(None);
                };
                let key = [call];
                let Some(before) = get::<WhatsAppCall>(&mut *conn, &key, true).await? else {
                    return Ok(None);
                };
                let mut call = before.clone();
                change(&mut call);
                save(&mut *conn, &key, &before, &call).await?;
                Ok(Some(call.chat))
            })
            .await
        })
    }

    /// Tries a file again after some seconds. Why must hold no name, no number and no address.
    pub fn whatsapp_file_failed(
        &self,
        place: i64,
        why: &str,
        seconds: u32,
    ) -> impl Future<Output = anyhow::Result<()>> + Send + 'static {
        let (db, why) = (self.clone(), why.to_string());
        self.run(async move {
            sqlx::query(
                "UPDATE blank_core.whatsapp_files \
                    SET tries = tries + 1, error = $2, \
                        next_try_at = now() + make_interval(secs => $3) \
                  WHERE place = $1",
            )
            .bind(place)
            .bind(&why)
            .bind(f64::from(seconds))
            .execute(db.core())
            .await
            .context("put off a file")?;
            Ok(())
        })
    }

    /// Takes out a file that Meta doesn't have any more.
    pub fn whatsapp_file_gone(
        &self,
        place: i64,
    ) -> impl Future<Output = anyhow::Result<()>> + Send + 'static {
        let db = self.clone();
        self.run(async move {
            sqlx::query("DELETE FROM blank_core.whatsapp_files WHERE place = $1")
                .bind(place)
                .execute(db.core())
                .await
                .context("take out a file that is gone")?;
            Ok(())
        })
    }
}
