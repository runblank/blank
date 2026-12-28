//! Each person's mailbox account: the kind of mailbox they connected, its address, where
//! its next fetch goes on from, and taking it out again.

use std::collections::{HashMap, HashSet};

use crate::Database;
use anyhow::Context;
use blank_core::{FieldKind, Json, parse_json};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sqlx::{AssertSqlSafe, PgConnection, Postgres, Transaction};

/// Which kind of mailbox a person connected.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MailKind {
    Gmail,
    Outlook,
}

impl MailKind {
    /// The kind as the database keeps it.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Gmail => "gmail",
            Self::Outlook => "outlook",
        }
    }

    fn from_db(text: &str) -> anyhow::Result<Self> {
        match text {
            "gmail" => Ok(Self::Gmail),
            "outlook" => Ok(Self::Outlook),
            other => anyhow::bail!("unknown mail kind: {other}"),
        }
    }
}

/// Which folder an email is kept in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MailFolder {
    Inbox,
    Sent,
    Archive,
}

impl MailFolder {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Inbox => "inbox",
            Self::Sent => "sent",
            Self::Archive => "archive",
        }
    }

    fn from_db(text: &str) -> anyhow::Result<Self> {
        match text {
            "inbox" => Ok(Self::Inbox),
            "sent" => Ok(Self::Sent),
            "archive" => Ok(Self::Archive),
            other => anyhow::bail!("unknown mail folder: {other}"),
        }
    }
}

/// One person's connected mailbox. It has no `Debug`, so that its address is never printed
/// by accident.
#[derive(Clone, PartialEq)]
pub struct MailAccount {
    /// The login of the person whose mailbox this is.
    pub person: String,
    /// Which kind of mailbox it is.
    pub kind: MailKind,
    /// The mailbox's own address.
    pub address: String,
    /// Where the provider's next fetch goes on from, as the provider names it.
    pub place: Value,
    /// Counts passes over the mailbox; a full pass after a stale place gets a new one.
    pub pass: i64,
    /// Whether a full pass is under way to find mail the new pass no longer sees.
    pub resync: bool,
    /// When the person connected the mailbox, in seconds since 1970 (UTC).
    pub connected_at: i64,
}

/// One person on an email: their name, when known, and address.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MailParty {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    pub address: String,
}

/// One thread as a list shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MailThreadLine {
    pub id: i64,
    pub people: Vec<MailParty>,
    pub subject: String,
    pub preview: String,
    pub time: i64,
    pub unread: bool,
    pub count: u32,
    pub attachments: bool,
}

/// One page of threads and how many there are in all.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MailThreadPage {
    pub threads: Vec<MailThreadLine>,
    pub total: u64,
}

/// One attachment as a message lists it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MailAttachment {
    pub id: i64,
    pub name: String,
    pub mime_type: String,
    pub size: u64,
}

/// One email in a thread.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MailMessage {
    pub id: i64,
    pub folder: MailFolder,
    pub from: MailParty,
    pub to: Vec<MailParty>,
    pub cc: Vec<MailParty>,
    pub bcc: Vec<MailParty>,
    pub subject: String,
    pub text: String,
    pub time: i64,
    pub read: bool,
    pub attachments: Vec<MailAttachment>,
}

/// One thread with all its emails, oldest first.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MailThreadFound {
    pub id: i64,
    pub subject: String,
    pub people: Vec<MailParty>,
    pub messages: Vec<MailMessage>,
}

/// One attachment of an email about to be kept.
#[derive(Clone, PartialEq, Eq)]
pub struct NewAttachment {
    pub name: String,
    pub mime_type: String,
    pub size: u64,
    /// What the provider needs to fetch its bytes.
    pub provider: Value,
}

/// One email about to be kept.
#[derive(Clone, PartialEq, Eq)]
pub struct NewMail {
    pub provider_id: String,
    pub provider_thread_id: String,
    pub message_id: Option<String>,
    pub in_reply_to: Option<String>,
    pub references: Option<String>,
    pub folder: MailFolder,
    pub from: MailParty,
    pub to: Vec<MailParty>,
    pub cc: Vec<MailParty>,
    pub bcc: Vec<MailParty>,
    pub subject: String,
    pub text: String,
    pub time: i64,
    pub read: bool,
    pub fingerprint: String,
    pub attachments: Vec<NewAttachment>,
}

/// One batch of changes from a provider, ready to keep with its place.
#[derive(Clone, PartialEq, Eq)]
pub struct NewMailBatch {
    pub emails: Vec<NewMail>,
    pub gone: Vec<String>,
    pub place: Value,
}

/// What keeping one batch did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MailBatchOutcome {
    /// Whether anything in the mailbox changed.
    pub changed: bool,
    /// How many emails were kept.
    pub stored: usize,
    /// How many emails could not be stored and were skipped.
    pub skipped: usize,
}

/// One attachment whose bytes still wait at the provider.
#[derive(Clone, PartialEq, Eq)]
pub struct MailAttachmentSource {
    pub name: String,
    pub mime_type: String,
    pub size: u64,
    pub provider: Value,
}

/// The headers of an email a reply answers.
#[derive(Clone, PartialEq, Eq)]
pub struct MailReplySource {
    pub thread_id: i64,
    pub provider_id: String,
    pub provider_thread_id: String,
    pub message_id: Option<String>,
    pub references: Option<String>,
}

/// A record of a list that holds one of the addresses asked about.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MailRecordMatch {
    pub address: String,
    pub list: String,
    pub list_name: String,
    pub key: serde_json::Value,
}

impl Database {
    /// One person's mailbox account, when they have one.
    pub fn mail_account(
        &self,
        person: &str,
    ) -> impl Future<Output = anyhow::Result<Option<MailAccount>>> + Send + 'static {
        let db = self.clone();
        let person = person.to_string();
        self.run(async move {
            let row: Option<(String, String, String, Value, i64, bool, i64)> = sqlx::query_as(
                "SELECT person, kind, address, place, pass, resync, \
                        floor(extract(epoch FROM connected_at))::bigint \
                   FROM blank_core.mail_accounts WHERE person = $1",
            )
            .bind(&person)
            .fetch_optional(db.core())
            .await
            .context("read the person's mail account")?;
            row.map(account_from_row).transpose()
        })
    }

    /// Every connected mailbox, for starting each person's fetch.
    pub fn mail_accounts(
        &self,
    ) -> impl Future<Output = anyhow::Result<Vec<MailAccount>>> + Send + 'static {
        let db = self.clone();
        self.run(async move {
            let rows: Vec<(String, String, String, Value, i64, bool, i64)> = sqlx::query_as(
                "SELECT person, kind, address, place, pass, resync, \
                        floor(extract(epoch FROM connected_at))::bigint \
                   FROM blank_core.mail_accounts ORDER BY person",
            )
            .fetch_all(db.core())
            .await
            .context("read the mail accounts")?;
            rows.into_iter().map(account_from_row).collect()
        })
    }

    /// Keeps a person's mailbox account, replacing an earlier one. When the earlier account
    /// was of another kind or address, the mail copied for it is taken out first.
    pub fn set_mail_account(
        &self,
        person: &str,
        kind: MailKind,
        address: &str,
        place: Value,
    ) -> impl Future<Output = anyhow::Result<MailAccount>> + Send + 'static {
        let db = self.clone();
        let person = person.to_string();
        let address = address.replace('\0', "").trim().to_lowercase();
        self.run(async move {
            let mut tx = db
                .core()
                .begin()
                .await
                .context("begin keeping the mail account")?;
            let earlier: Option<(String, String)> = sqlx::query_as(
                "SELECT kind, address FROM blank_core.mail_accounts WHERE person = $1 FOR UPDATE",
            )
            .bind(&person)
            .fetch_optional(&mut *tx)
            .await
            .context("read the earlier mail account")?;
            let changed = earlier.as_ref().is_some_and(|(old_kind, old_address)| {
                old_kind.as_str() != kind.as_str() || old_address.as_str() != address.as_str()
            });
            if changed {
                sqlx::query("DELETE FROM blank_core.mail_threads WHERE person = $1")
                    .bind(&person)
                    .execute(&mut *tx)
                    .await
                    .context("take out the mail of the earlier account")?;
            }
            let row: (String, String, String, Value, i64, bool, i64) = sqlx::query_as(
                "INSERT INTO blank_core.mail_accounts (person, kind, address, place, pass, resync) \
                 VALUES ($1, $2, $3, $4, 1, false) \
                 ON CONFLICT (person) DO UPDATE \
                 SET kind = excluded.kind, address = excluded.address, \
                     place = CASE WHEN mail_accounts.kind = excluded.kind \
                                       AND mail_accounts.address = excluded.address \
                                  THEN mail_accounts.place ELSE excluded.place END, \
                     pass = CASE WHEN mail_accounts.kind = excluded.kind \
                                      AND mail_accounts.address = excluded.address \
                                 THEN mail_accounts.pass ELSE 1 END, \
                     resync = CASE WHEN mail_accounts.kind = excluded.kind \
                                        AND mail_accounts.address = excluded.address \
                                   THEN mail_accounts.resync ELSE false END, \
                     connected_at = now() \
                 RETURNING person, kind, address, place, pass, resync, \
                           floor(extract(epoch FROM connected_at))::bigint",
            )
            .bind(&person)
            .bind(kind.as_str())
            .bind(&address)
            .bind(&place)
            .fetch_one(&mut *tx)
            .await
            .context("keep the person's mail account")?;
            tx.commit()
                .await
                .context("commit keeping the mail account")?;
            account_from_row(row)
        })
    }

    /// Moves a person's mailbox account on to `place`, after a batch of changes was kept.
    pub fn set_mail_place(
        &self,
        person: &str,
        place: Value,
    ) -> impl Future<Output = anyhow::Result<()>> + Send + 'static {
        let db = self.clone();
        let person = person.to_string();
        self.run(async move {
            let done =
                sqlx::query("UPDATE blank_core.mail_accounts SET place = $2 WHERE person = $1")
                    .bind(&person)
                    .bind(&place)
                    .execute(db.core())
                    .await
                    .context("move the person's mail place on")?;
            if done.rows_affected() == 0 {
                anyhow::bail!("there is no mailbox for this person");
            }
            Ok(())
        })
    }

    /// Takes a person's mailbox account out, and with it its threads, emails and
    /// attachments.
    pub fn delete_mail_account(
        &self,
        person: &str,
    ) -> impl Future<Output = anyhow::Result<()>> + Send + 'static {
        let db = self.clone();
        let person = person.to_string();
        self.run(async move {
            sqlx::query("DELETE FROM blank_core.mail_accounts WHERE person = $1")
                .bind(&person)
                .execute(db.core())
                .await
                .context("take the person's mail account out")?;
            Ok(())
        })
    }

    /// How many threads in a person's mailbox have anything unread.
    pub fn mail_unread_count(
        &self,
        person: &str,
    ) -> impl Future<Output = anyhow::Result<u64>> + Send + 'static {
        let db = self.clone();
        let person = person.to_string();
        self.run(async move {
            let count: i64 = sqlx::query_scalar(
                "SELECT count(*) FROM blank_core.mail_threads WHERE person = $1 AND unread",
            )
            .bind(&person)
            .fetch_one(db.core())
            .await
            .context("count the unread threads")?;
            Ok(u64::try_from(count).unwrap_or(0))
        })
    }

    /// How many emails a person's mailbox holds in Blank.
    pub fn mail_message_count(
        &self,
        person: &str,
    ) -> impl Future<Output = anyhow::Result<u64>> + Send + 'static {
        let db = self.clone();
        let person = person.to_string();
        self.run(async move {
            let count: i64 = sqlx::query_scalar(
                "SELECT count(*) FROM blank_core.mail_messages WHERE person = $1",
            )
            .bind(&person)
            .fetch_one(db.core())
            .await
            .context("count the emails")?;
            Ok(u64::try_from(count).unwrap_or(0))
        })
    }

    /// The name on the newest email this person sent that carries one.
    pub fn mail_sent_name(
        &self,
        person: &str,
    ) -> impl Future<Output = anyhow::Result<Option<String>>> + Send + 'static {
        let db = self.clone();
        let person = person.to_string();
        self.run(async move {
            let name: Option<String> = sqlx::query_scalar(
                "SELECT from_name FROM blank_core.mail_messages \
                  WHERE person = $1 AND folder = 'sent' \
                    AND from_name IS NOT NULL AND btrim(from_name) <> '' \
                  ORDER BY time DESC, id DESC LIMIT 1",
            )
            .bind(&person)
            .fetch_optional(db.core())
            .await
            .context("read the name the person sends with")?
            .flatten();
            Ok(name)
        })
    }

    /// Begins a full pass over the mailbox after a place was too old: counts a new pass and
    /// starts again from no place, without emptying the mailbox first.
    pub fn begin_mail_resync(
        &self,
        person: &str,
    ) -> impl Future<Output = anyhow::Result<()>> + Send + 'static {
        let db = self.clone();
        let person = person.to_string();
        self.run(async move {
            let done = sqlx::query(
                "UPDATE blank_core.mail_accounts \
                    SET pass = pass + 1, resync = true, place = 'null'::jsonb \
                  WHERE person = $1",
            )
            .bind(&person)
            .execute(db.core())
            .await
            .context("begin a full pass over the mailbox")?;
            if done.rows_affected() == 0 {
                anyhow::bail!("there is no mailbox for this person");
            }
            Ok(())
        })
    }

    /// Ends a full pass begun after a stale place: removes what the new pass did not see
    /// and answers whether anything was removed. The pass looks at only the `newest` emails,
    /// so older ones it did not see are kept.
    pub fn finish_mail_resync(
        &self,
        person: &str,
        newest: usize,
    ) -> impl Future<Output = anyhow::Result<bool>> + Send + 'static {
        let db = self.clone();
        let person = person.to_string();
        let last = i64::try_from(newest).unwrap_or(i64::MAX).saturating_sub(1);
        self.run(async move {
            let mut tx = db
                .core()
                .begin()
                .await
                .context("begin ending the full pass")?;
            let state: Option<(i64, bool)> = sqlx::query_as(
                "SELECT pass, resync FROM blank_core.mail_accounts WHERE person = $1 FOR UPDATE",
            )
            .bind(&person)
            .fetch_optional(&mut *tx)
            .await
            .context("read the full pass")?;
            let Some((pass, resync)) = state else {
                anyhow::bail!("there is no mailbox for this person");
            };
            if !resync {
                tx.commit().await.context("commit ending the full pass")?;
                return Ok(false);
            }
            let removed: Vec<(i64,)> = sqlx::query_as(
                "DELETE FROM blank_core.mail_messages \
                      WHERE person = $1 AND seen_pass < $2 \
                        AND time >= COALESCE((SELECT time FROM blank_core.mail_messages \
                                               WHERE person = $1 AND seen_pass = $2 \
                                               ORDER BY time DESC OFFSET $3 LIMIT 1), \
                                             '-infinity') \
                  RETURNING thread_id",
            )
            .bind(&person)
            .bind(pass)
            .bind(last)
            .fetch_all(&mut *tx)
            .await
            .context("remove the mail the full pass did not see")?;
            let affected: HashSet<i64> = removed.iter().map(|(id,)| *id).collect();
            refresh_threads(&mut tx, &person, &affected).await?;
            sqlx::query("UPDATE blank_core.mail_accounts SET resync = false WHERE person = $1")
                .bind(&person)
                .execute(&mut *tx)
                .await
                .context("finish the full pass")?;
            tx.commit().await.context("commit ending the full pass")?;
            Ok(!removed.is_empty())
        })
    }

    /// Which visible records of the workspace hold any of these addresses, asked with the
    /// person's own rights. Answers one entry for each address and record pair.
    pub fn mail_records_for_addresses(
        &self,
        addresses: Vec<String>,
    ) -> impl Future<Output = anyhow::Result<Vec<MailRecordMatch>>> + Send + 'static {
        let db = self.clone();
        let addresses = normalized_addresses(&addresses);
        self.run(async move {
            if addresses.is_empty() {
                return Ok(Vec::new());
            }
            crate::lists::read_only(&db, async |conn| {
                let lists: Vec<(String, String)> =
                    sqlx::query_as("SELECT id, name FROM blank.lists()")
                        .fetch_all(&mut *conn)
                        .await
                        .context("read the lists to search for addresses")?;
                let mut out = Vec::new();
                let mut seen = HashSet::new();
                for (list_id, list_name) in lists {
                    sqlx::query("SAVEPOINT blank_mail_records")
                        .execute(&mut *conn)
                        .await
                        .context("mark one list's address search")?;
                    match record_matches_in_list(&mut *conn, &list_id, &list_name, &addresses).await
                    {
                        Ok(mut found) => {
                            sqlx::query("RELEASE SAVEPOINT blank_mail_records")
                                .execute(&mut *conn)
                                .await
                                .context("keep one list's address search")?;
                            for found in found.drain(..) {
                                let key = found.key.to_string();
                                if seen.insert((found.address.clone(), found.list.clone(), key)) {
                                    out.push(found);
                                }
                            }
                        }
                        Err(error) if has_database_error(&error) => {
                            sqlx::query("ROLLBACK TO SAVEPOINT blank_mail_records")
                                .execute(&mut *conn)
                                .await
                                .context("roll back one list's address search")?;
                            sqlx::query("RELEASE SAVEPOINT blank_mail_records")
                                .execute(&mut *conn)
                                .await
                                .context("release one list's address search")?;
                            tracing::warn!(
                                list = %list_id,
                                "a list could not be searched for addresses"
                            );
                        }
                        Err(error) => return Err(error),
                    }
                }
                Ok(out)
            })
            .await
            .context("find records that hold an address")
        })
    }

    /// Which of these addresses belong to the workspace's people. Answers them in small
    /// letters, in the order asked and without repeats.
    pub fn mail_team_addresses(
        &self,
        addresses: Vec<String>,
    ) -> impl Future<Output = anyhow::Result<Vec<String>>> + Send + 'static {
        let db = self.clone();
        let asked = normalized_addresses(&addresses);
        self.run(async move {
            if asked.is_empty() {
                return Ok(Vec::new());
            }
            let found: Vec<String> = sqlx::query_scalar(
                "SELECT DISTINCT email FROM ( \
                     SELECT lower(btrim(o.email)) AS email \
                       FROM blank_core.owner o WHERE o.id AND o.email IS NOT NULL \
                     UNION ALL \
                     SELECT lower(btrim(p.email)) \
                       FROM blank_core.people p WHERE p.left_at IS NULL \
                 ) e WHERE email = ANY($1::text[])",
            )
            .bind(&asked)
            .fetch_all(db.core())
            .await
            .context("find the addresses of the workspace's people")?;
            let found: HashSet<String> = found.into_iter().collect();
            Ok(asked
                .into_iter()
                .filter(|address| found.contains(address))
                .collect())
        })
    }

    /// The email a reply answers, when it belongs to this person.
    pub fn mail_reply_source(
        &self,
        person: &str,
        message: i64,
    ) -> impl Future<Output = anyhow::Result<Option<MailReplySource>>> + Send + 'static {
        let db = self.clone();
        let person = person.to_string();
        self.run(async move {
            type ReplyRow = (i64, String, String, Option<String>, Option<String>);
            let row: Option<ReplyRow> = sqlx::query_as(
                "SELECT thread_id, provider_id, provider_thread_id, message_id, \
                        references_header \
                   FROM blank_core.mail_messages WHERE person = $1 AND id = $2",
            )
            .bind(&person)
            .bind(message)
            .fetch_optional(db.core())
            .await
            .context("read the email a reply answers")?;
            Ok(row.map(
                |(thread_id, provider_id, provider_thread_id, message_id, references)| {
                    MailReplySource {
                        thread_id,
                        provider_id,
                        provider_thread_id,
                        message_id,
                        references,
                    }
                },
            ))
        })
    }

    /// The attachments of an email this person forwards, when it belongs to them.
    pub fn mail_forward_attachments(
        &self,
        person: &str,
        message: i64,
    ) -> impl Future<Output = anyhow::Result<Option<Vec<MailAttachmentSource>>>> + Send + 'static
    {
        let db = self.clone();
        let person = person.to_string();
        self.run(async move {
            let exists: bool = sqlx::query_scalar(
                "SELECT EXISTS (SELECT 1 FROM blank_core.mail_messages \
                                 WHERE person = $1 AND id = $2)",
            )
            .bind(&person)
            .bind(message)
            .fetch_one(db.core())
            .await
            .context("look for the email to forward")?;
            if !exists {
                return Ok(None);
            }
            let rows: Vec<(String, String, i64, String)> = sqlx::query_as(
                "SELECT a.name, a.mime_type, a.size, a.provider::text \
                   FROM blank_core.mail_attachments a \
                   JOIN blank_core.mail_messages m ON m.id = a.message_id \
                  WHERE m.person = $1 AND m.id = $2 ORDER BY a.id",
            )
            .bind(&person)
            .bind(message)
            .fetch_all(db.core())
            .await
            .context("read the attachments of the forwarded email")?;
            Ok(Some(rows.into_iter().map(attachment_source).collect()))
        })
    }

    /// One attachment this person may fetch, when it belongs to them.
    pub fn mail_attachment_source(
        &self,
        person: &str,
        attachment: i64,
    ) -> impl Future<Output = anyhow::Result<Option<MailAttachmentSource>>> + Send + 'static {
        let db = self.clone();
        let person = person.to_string();
        self.run(async move {
            let row: Option<(String, String, i64, String)> = sqlx::query_as(
                "SELECT a.name, a.mime_type, a.size, a.provider::text \
                   FROM blank_core.mail_attachments a \
                   JOIN blank_core.mail_messages m ON m.id = a.message_id \
                  WHERE m.person = $1 AND a.id = $2",
            )
            .bind(&person)
            .bind(attachment)
            .fetch_optional(db.core())
            .await
            .context("read one attachment")?;
            Ok(row.map(attachment_source))
        })
    }

    /// Marks a person's threads read or unread, and answers whether any email changed.
    pub fn mail_mark_read(
        &self,
        person: &str,
        threads: Vec<i64>,
        read: bool,
    ) -> impl Future<Output = anyhow::Result<bool>> + Send + 'static {
        let db = self.clone();
        let person = person.to_string();
        self.run(async move {
            if threads.is_empty() {
                return Ok(false);
            }
            let mut tx = db
                .core()
                .begin()
                .await
                .context("begin marking the threads")?;
            sqlx::query(
                "UPDATE blank_core.mail_messages SET read = $3 \
                  WHERE person = $1 AND thread_id = ANY($2)",
            )
            .bind(&person)
            .bind(&threads)
            .bind(read)
            .execute(&mut *tx)
            .await
            .context("mark the threads")?;
            let affected: HashSet<i64> = threads.into_iter().collect();
            refresh_threads(&mut tx, &person, &affected).await?;
            tx.commit().await.context("commit marking the threads")?;
            Ok(true)
        })
    }

    /// Deletes a person's threads and their emails, and answers whether any thread went.
    pub fn mail_delete(
        &self,
        person: &str,
        threads: Vec<i64>,
    ) -> impl Future<Output = anyhow::Result<bool>> + Send + 'static {
        let db = self.clone();
        let person = person.to_string();
        self.run(async move {
            if threads.is_empty() {
                return Ok(false);
            }
            let done = sqlx::query(
                "DELETE FROM blank_core.mail_threads WHERE person = $1 AND id = ANY($2)",
            )
            .bind(&person)
            .bind(&threads)
            .execute(db.core())
            .await
            .context("delete the threads")?;
            Ok(done.rows_affected() > 0)
        })
    }

    /// The provider ids of every email in these threads of this person.
    pub fn mail_message_provider_ids(
        &self,
        person: &str,
        threads: Vec<i64>,
    ) -> impl Future<Output = anyhow::Result<Vec<String>>> + Send + 'static {
        let db = self.clone();
        let person = person.to_string();
        self.run(async move {
            if threads.is_empty() {
                return Ok(Vec::new());
            }
            let ids: Vec<String> = sqlx::query_scalar(
                "SELECT provider_id FROM blank_core.mail_messages \
                  WHERE person = $1 AND thread_id = ANY($2) ORDER BY time ASC, id ASC",
            )
            .bind(&person)
            .bind(&threads)
            .fetch_all(db.core())
            .await
            .context("read the provider ids of the threads")?;
            Ok(ids)
        })
    }

    /// One person's thread with all its emails, oldest first. `None` when the person has
    /// no such thread, whoever it belongs to.
    pub fn mail_thread(
        &self,
        person: &str,
        thread: i64,
    ) -> impl Future<Output = anyhow::Result<Option<MailThreadFound>>> + Send + 'static {
        let db = self.clone();
        let person = person.to_string();
        self.run(async move {
            let head: Option<(i64, String, String)> = sqlx::query_as(
                "SELECT id, subject, people::text FROM blank_core.mail_threads \
                  WHERE id = $1 AND person = $2",
            )
            .bind(thread)
            .bind(&person)
            .fetch_optional(db.core())
            .await
            .context("read the thread")?;
            let Some((id, subject, people)) = head else {
                return Ok(None);
            };
            type MessageRow = (
                i64,
                String,
                Option<String>,
                String,
                String,
                String,
                String,
                String,
                String,
                i64,
                bool,
            );
            let rows: Vec<MessageRow> = sqlx::query_as(
                "SELECT id, folder, from_name, from_address, to_people::text, cc_people::text, \
                        bcc_people::text, subject, text, \
                        floor(extract(epoch FROM time))::bigint, read \
                   FROM blank_core.mail_messages \
                  WHERE thread_id = $1 AND person = $2 ORDER BY time ASC, id ASC",
            )
            .bind(thread)
            .bind(&person)
            .fetch_all(db.core())
            .await
            .context("read the emails of the thread")?;
            let attachment_rows: Vec<(i64, i64, String, String, i64)> = sqlx::query_as(
                "SELECT a.message_id, a.id, a.name, a.mime_type, a.size \
                   FROM blank_core.mail_attachments a \
                   JOIN blank_core.mail_messages m ON m.id = a.message_id \
                  WHERE m.thread_id = $1 AND m.person = $2 ORDER BY a.id",
            )
            .bind(thread)
            .bind(&person)
            .fetch_all(db.core())
            .await
            .context("read the thread's attachments")?;
            let mut attachments: HashMap<i64, Vec<MailAttachment>> = HashMap::new();
            for (message_id, id, name, mime_type, size) in attachment_rows {
                attachments
                    .entry(message_id)
                    .or_default()
                    .push(MailAttachment {
                        id,
                        name,
                        mime_type,
                        size: u64::try_from(size).unwrap_or(0),
                    });
            }
            let mut messages = Vec::with_capacity(rows.len());
            for (
                message_id,
                folder,
                from_name,
                from_address,
                to_people,
                cc_people,
                bcc_people,
                subject,
                text,
                time,
                read,
            ) in rows
            {
                messages.push(MailMessage {
                    id: message_id,
                    folder: MailFolder::from_db(&folder)?,
                    from: MailParty {
                        name: from_name,
                        address: from_address,
                    },
                    to: parse_parties(&to_people),
                    cc: parse_parties(&cc_people),
                    bcc: parse_parties(&bcc_people),
                    subject,
                    text,
                    time,
                    read,
                    attachments: attachments.remove(&message_id).unwrap_or_default(),
                });
            }
            Ok(Some(MailThreadFound {
                id,
                subject,
                people: parse_parties(&people),
                messages,
            }))
        })
    }

    /// One page of a person's threads, newest first. With words, searches all folders in
    /// addresses, names, subject and text.
    pub fn mail_threads(
        &self,
        person: &str,
        folder: MailFolder,
        search: &str,
        offset: u32,
        limit: u32,
    ) -> impl Future<Output = anyhow::Result<MailThreadPage>> + Send + 'static {
        let db = self.clone();
        let person = person.to_string();
        let search = clean(search).trim().to_string();
        let limit = i64::from(limit);
        let offset = i64::from(offset);
        self.run(async move {
            type LineRow = (i64, String, String, String, i64, bool, i32, bool);
            let (rows, total): (Vec<LineRow>, i64) = if search.is_empty() {
                let column = folder_column(folder);
                let filter = format!("person = $1 AND {column} IS NOT NULL");
                let rows = sqlx::query_as(AssertSqlSafe(format!(
                    "SELECT id, people::text, subject, preview, \
                                floor(extract(epoch FROM newest_at))::bigint, unread, \
                                message_count, has_attachments \
                           FROM blank_core.mail_threads WHERE {filter} \
                          ORDER BY {column} DESC, id DESC LIMIT $2 OFFSET $3"
                )))
                .bind(&person)
                .bind(limit)
                .bind(offset)
                .fetch_all(db.core())
                .await
                .context("read the threads of a folder")?;
                let total: i64 = sqlx::query_scalar(AssertSqlSafe(format!(
                    "SELECT count(*) FROM blank_core.mail_threads WHERE {filter}"
                )))
                .bind(&person)
                .fetch_one(db.core())
                .await
                .context("count the threads of a folder")?;
                (rows, total)
            } else {
                let rows = sqlx::query_as(
                    "SELECT t.id, t.people::text, t.subject, t.preview, \
                                floor(extract(epoch FROM t.newest_at))::bigint, t.unread, \
                                t.message_count, t.has_attachments \
                           FROM blank_core.mail_threads t \
                           JOIN (SELECT m.thread_id FROM blank_core.mail_messages m \
                                  WHERE m.person = $1 \
                                    AND m.search @@ plainto_tsquery('simple', $2) \
                                  GROUP BY m.thread_id) hit ON hit.thread_id = t.id \
                          WHERE t.person = $1 \
                          ORDER BY t.newest_at DESC, t.id DESC LIMIT $3 OFFSET $4",
                )
                .bind(&person)
                .bind(&search)
                .bind(limit)
                .bind(offset)
                .fetch_all(db.core())
                .await
                .context("search the threads")?;
                let total: i64 = sqlx::query_scalar(
                    "SELECT count(DISTINCT m.thread_id) FROM blank_core.mail_messages m \
                          WHERE m.person = $1 \
                            AND m.search @@ plainto_tsquery('simple', $2)",
                )
                .bind(&person)
                .bind(&search)
                .fetch_one(db.core())
                .await
                .context("count the threads found")?;
                (rows, total)
            };
            let threads = rows
                .into_iter()
                .map(
                    |(id, people, subject, preview, time, unread, count, attachments)| {
                        MailThreadLine {
                            id,
                            people: parse_parties(&people),
                            subject,
                            preview,
                            time,
                            unread,
                            count: u32::try_from(count).unwrap_or(0),
                            attachments,
                        }
                    },
                )
                .collect();
            Ok(MailThreadPage {
                threads,
                total: u64::try_from(total).unwrap_or(0),
            })
        })
    }

    /// Keeps one batch of changes and its place together in one transaction. The same
    /// batch kept twice changes nothing. One email that cannot be kept is skipped and
    /// logged by its provider id.
    pub fn store_mail_batch(
        &self,
        person: &str,
        batch: NewMailBatch,
    ) -> impl Future<Output = anyhow::Result<MailBatchOutcome>> + Send + 'static {
        let db = self.clone();
        let person = person.to_string();
        self.run(async move {
            let mut tx = db
                .core()
                .begin()
                .await
                .context("begin keeping a mail batch")?;
            let (pass, connected_at) = lock_account(&mut tx, &person).await?;
            let mut affected: HashSet<i64> = HashSet::new();
            let mut changed = false;
            let mut stored = 0usize;
            let mut skipped = 0usize;
            for email in &batch.emails {
                sqlx::query("SAVEPOINT blank_mail_email")
                    .execute(&mut *tx)
                    .await
                    .context("mark one email's place")?;
                match store_one(&mut tx, &person, email, pass, connected_at).await {
                    Ok((thread_id, old_thread, did_change)) => {
                        sqlx::query("RELEASE SAVEPOINT blank_mail_email")
                            .execute(&mut *tx)
                            .await
                            .context("keep one email's place")?;
                        affected.insert(thread_id);
                        if let Some(old) = old_thread
                            && old != thread_id
                        {
                            affected.insert(old);
                        }
                        changed |= did_change;
                        stored += 1;
                    }
                    Err(error) => {
                        sqlx::query("ROLLBACK TO SAVEPOINT blank_mail_email")
                            .execute(&mut *tx)
                            .await
                            .context("roll back one email")?;
                        sqlx::query("RELEASE SAVEPOINT blank_mail_email")
                            .execute(&mut *tx)
                            .await
                            .context("release one email's place")?;
                        if has_database_error(&error) {
                            tracing::warn!(
                                provider_id = %clean(&email.provider_id),
                                "an email could not be kept and was skipped"
                            );
                            skipped += 1;
                        } else {
                            return Err(error).context("keep an email");
                        }
                    }
                }
            }
            let gone: Vec<String> = batch
                .gone
                .iter()
                .map(|id| clean(id))
                .filter(|id| !id.is_empty())
                .collect();
            if !gone.is_empty() {
                let removed: Vec<(i64,)> = sqlx::query_as(
                    "DELETE FROM blank_core.mail_messages \
                          WHERE person = $1 AND provider_id = ANY($2) RETURNING thread_id",
                )
                .bind(&person)
                .bind(&gone)
                .fetch_all(&mut *tx)
                .await
                .context("remove the emails that are gone")?;
                for (thread_id,) in removed {
                    affected.insert(thread_id);
                    changed = true;
                }
            }
            refresh_threads(&mut tx, &person, &affected).await?;
            let moved =
                sqlx::query("UPDATE blank_core.mail_accounts SET place = $2 WHERE person = $1")
                    .bind(&person)
                    .bind(&batch.place)
                    .execute(&mut *tx)
                    .await
                    .context("keep the batch's place")?;
            if moved.rows_affected() == 0 {
                anyhow::bail!("there is no mailbox for this person");
            }
            tx.commit().await.context("commit keeping the mail batch")?;
            Ok(MailBatchOutcome {
                changed,
                stored,
                skipped,
            })
        })
    }

    /// Keeps an email this person just sent, in its thread, and answers that thread's id.
    pub fn store_sent_mail(
        &self,
        person: &str,
        email: NewMail,
    ) -> impl Future<Output = anyhow::Result<i64>> + Send + 'static {
        let db = self.clone();
        let person = person.to_string();
        self.run(async move {
            let mut tx = db
                .core()
                .begin()
                .await
                .context("begin keeping a sent email")?;
            let (pass, connected_at) = lock_account(&mut tx, &person).await?;
            let (thread_id, old_thread, _) =
                store_one(&mut tx, &person, &email, pass, connected_at).await?;
            let mut affected = HashSet::new();
            affected.insert(thread_id);
            if let Some(old) = old_thread {
                affected.insert(old);
            }
            refresh_threads(&mut tx, &person, &affected).await?;
            tx.commit().await.context("commit keeping a sent email")?;
            Ok(thread_id)
        })
    }
}

fn account_from_row(
    row: (String, String, String, Value, i64, bool, i64),
) -> anyhow::Result<MailAccount> {
    let (person, kind, address, place, pass, resync, connected_at) = row;
    Ok(MailAccount {
        person,
        kind: MailKind::from_db(&kind)?,
        address,
        place,
        pass,
        resync,
        connected_at,
    })
}

fn parse_parties(text: &str) -> Vec<MailParty> {
    serde_json::from_str::<Vec<MailParty>>(text).unwrap_or_default()
}

fn folder_column(folder: MailFolder) -> &'static str {
    match folder {
        MailFolder::Inbox => "inbox_at",
        MailFolder::Sent => "sent_at",
        MailFolder::Archive => "archive_at",
    }
}

fn attachment_source(row: (String, String, i64, String)) -> MailAttachmentSource {
    let (name, mime_type, size, provider) = row;
    MailAttachmentSource {
        name,
        mime_type,
        size: u64::try_from(size).unwrap_or(0),
        provider: serde_json::from_str::<Value>(&provider).unwrap_or(Value::Null),
    }
}

fn normalized_addresses(addresses: &[String]) -> Vec<String> {
    let mut out = Vec::new();
    for address in addresses {
        let address = clean(address).trim().to_lowercase();
        if !address.is_empty() && !out.contains(&address) {
            out.push(address);
        }
    }
    out
}

/// Finds the records of one list that hold any of the addresses, as the person may see
/// them. Lists that declare no email column are passed over.
async fn record_matches_in_list(
    conn: &mut PgConnection,
    list_id: &str,
    list_name: &str,
    addresses: &[String],
) -> anyhow::Result<Vec<MailRecordMatch>> {
    let Some(declaration) = crate::edits::list_declaration(&mut *conn, list_id).await? else {
        return Ok(Vec::new());
    };
    let email_columns: Vec<String> = declaration
        .columns
        .iter()
        .filter(|column| {
            column.spec.kind == FieldKind::Email
                && column
                    .view_column
                    .as_deref()
                    .is_some_and(|name| !name.is_empty())
        })
        .filter_map(|column| column.view_column.clone())
        .collect();
    if email_columns.is_empty() {
        return Ok(Vec::new());
    }
    let map_text: Option<String> = sqlx::query_scalar("SELECT blank.list_row_key_map($1)::text")
        .bind(list_id)
        .fetch_one(&mut *conn)
        .await
        .context("read the list's row key")?;
    let Some(Json::Object(map)) = map_text.as_deref().and_then(parse_json) else {
        return Ok(Vec::new());
    };
    if map.is_empty() {
        return Ok(Vec::new());
    }
    let mut pairs = Vec::with_capacity(map.len());
    for (table_column, view_column) in map {
        let Json::String(view_column) = view_column else {
            return Ok(Vec::new());
        };
        pairs.push(format!(
            "{}, v.{}",
            crate::quote_literal(&table_column),
            crate::quote_identifier(&view_column)
        ));
    }
    let key_expr = format!("jsonb_build_object({})", pairs.join(", "));
    let list_ident = crate::quote_identifier(list_id);
    let mut out = Vec::new();
    for view_column in email_columns {
        let column = crate::quote_identifier(&view_column);
        let sql = format!(
            "SELECT DISTINCT lower(v.{column}::text), ({key_expr})::text \
               FROM org.{list_ident} v \
              WHERE v.{column} IS NOT NULL \
                AND lower(v.{column}::text) = ANY($1::text[])"
        );
        let rows: Vec<(String, String)> = sqlx::query_as(AssertSqlSafe(sql))
            .bind(addresses)
            .fetch_all(&mut *conn)
            .await
            .context("search a list's email column")?;
        for (address, key) in rows {
            let Some(key) = crate::edits::parse_row_key(Some(&key))? else {
                continue;
            };
            out.push(MailRecordMatch {
                address,
                list: list_id.to_string(),
                list_name: list_name.to_string(),
                key,
            });
        }
    }
    Ok(out)
}

/// Replaces byte zero, which Postgres refuses in text, and keeps the rest.
fn clean(text: &str) -> String {
    if text.contains('\0') {
        text.replace('\0', "")
    } else {
        text.to_string()
    }
}

fn clean_opt(text: Option<&String>) -> Option<String> {
    text.and_then(|text| {
        let cleaned = clean(text);
        (!cleaned.is_empty()).then_some(cleaned)
    })
}

fn clean_party(party: &MailParty) -> MailParty {
    let name = party
        .name
        .as_deref()
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .map(clean);
    let address = clean(party.address.trim()).to_lowercase();
    MailParty { name, address }
}

fn clean_parties(parties: &[MailParty]) -> Vec<MailParty> {
    parties
        .iter()
        .map(clean_party)
        .filter(|party| !party.address.is_empty())
        .collect()
}

fn has_database_error(error: &anyhow::Error) -> bool {
    error.chain().any(|cause| {
        matches!(
            cause.downcast_ref::<sqlx::Error>(),
            Some(sqlx::Error::Database(_))
        )
    })
}

async fn lock_account(
    tx: &mut Transaction<'_, Postgres>,
    person: &str,
) -> anyhow::Result<(i64, f64)> {
    let row: Option<(i64, f64)> = sqlx::query_as(
        "SELECT pass, extract(epoch FROM connected_at)::double precision \
           FROM blank_core.mail_accounts WHERE person = $1 FOR UPDATE",
    )
    .bind(person)
    .fetch_optional(&mut **tx)
    .await
    .context("read the mailbox's pass")?;
    row.ok_or_else(|| anyhow::anyhow!("there is no mailbox for this person"))
}

/// Keeps one email and its attachments in its thread. Gives the thread's id, the thread
/// the email was in before when it moved, and whether anything changed.
async fn store_one(
    tx: &mut Transaction<'_, Postgres>,
    person: &str,
    email: &NewMail,
    pass: i64,
    connected_at: f64,
) -> anyhow::Result<(i64, Option<i64>, bool)> {
    let provider_id = clean(&email.provider_id);
    let provider_thread_id = clean(&email.provider_thread_id);
    let thread_id: i64 = match sqlx::query_as(
        "INSERT INTO blank_core.mail_threads (person, provider_thread_id, newest_at) \
         VALUES ($1, $2, to_timestamp($3::double precision)) \
         ON CONFLICT (person, provider_thread_id) DO NOTHING RETURNING id",
    )
    .bind(person)
    .bind(&provider_thread_id)
    .bind(email.time as f64)
    .fetch_optional(&mut **tx)
    .await
    .context("keep the email's thread")?
    {
        Some((id,)) => id,
        None => sqlx::query_scalar(
            "SELECT id FROM blank_core.mail_threads \
              WHERE person = $1 AND provider_thread_id = $2",
        )
        .bind(person)
        .bind(&provider_thread_id)
        .fetch_one(&mut **tx)
        .await
        .context("find the email's thread")?,
    };
    let existing: Option<(i64, i64)> = sqlx::query_as(
        "SELECT id, thread_id FROM blank_core.mail_messages \
          WHERE person = $1 AND provider_id = $2",
    )
    .bind(person)
    .bind(&provider_id)
    .fetch_optional(&mut **tx)
    .await
    .context("look for an earlier copy of the email")?;
    let was_new = existing.is_none();
    let from = clean_party(&email.from);
    let to = clean_parties(&email.to);
    let cc = clean_parties(&email.cc);
    let bcc = clean_parties(&email.bcc);
    let message_id = clean_opt(email.message_id.as_ref());
    let in_reply_to = clean_opt(email.in_reply_to.as_ref());
    let references = clean_opt(email.references.as_ref());
    let subject = clean(&email.subject);
    let text = clean(&email.text);
    let fingerprint = clean(&email.fingerprint);
    let to_json = serde_json::to_string(&to).context("write the recipients")?;
    let cc_json = serde_json::to_string(&cc).context("write the copied recipients")?;
    let bcc_json = serde_json::to_string(&bcc).context("write the hidden recipients")?;
    let upserted: Option<(i64,)> = sqlx::query_as(
        "INSERT INTO blank_core.mail_messages ( \
             person, thread_id, provider_id, provider_thread_id, message_id, in_reply_to, \
             references_header, folder, from_name, from_address, to_people, cc_people, \
             bcc_people, subject, text, time, read, fingerprint, seen_pass) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11::jsonb, $12::jsonb, \
                 $13::jsonb, $14, $15, to_timestamp($16::double precision), $17, $18, $19) \
         ON CONFLICT (person, provider_id) DO UPDATE SET \
             thread_id = EXCLUDED.thread_id, \
             provider_thread_id = EXCLUDED.provider_thread_id, \
             message_id = EXCLUDED.message_id, \
             in_reply_to = EXCLUDED.in_reply_to, \
             references_header = EXCLUDED.references_header, \
             folder = EXCLUDED.folder, \
             from_name = EXCLUDED.from_name, \
             from_address = EXCLUDED.from_address, \
             to_people = EXCLUDED.to_people, \
             cc_people = EXCLUDED.cc_people, \
             bcc_people = EXCLUDED.bcc_people, \
             subject = EXCLUDED.subject, \
             text = EXCLUDED.text, \
             time = EXCLUDED.time, \
             read = EXCLUDED.read, \
             fingerprint = EXCLUDED.fingerprint, \
             seen_pass = EXCLUDED.seen_pass \
         WHERE mail_messages.thread_id IS DISTINCT FROM EXCLUDED.thread_id \
            OR mail_messages.provider_thread_id IS DISTINCT FROM EXCLUDED.provider_thread_id \
            OR mail_messages.message_id IS DISTINCT FROM EXCLUDED.message_id \
            OR mail_messages.in_reply_to IS DISTINCT FROM EXCLUDED.in_reply_to \
            OR mail_messages.references_header IS DISTINCT FROM EXCLUDED.references_header \
            OR mail_messages.folder IS DISTINCT FROM EXCLUDED.folder \
            OR mail_messages.from_name IS DISTINCT FROM EXCLUDED.from_name \
            OR mail_messages.from_address IS DISTINCT FROM EXCLUDED.from_address \
            OR mail_messages.to_people IS DISTINCT FROM EXCLUDED.to_people \
            OR mail_messages.cc_people IS DISTINCT FROM EXCLUDED.cc_people \
            OR mail_messages.bcc_people IS DISTINCT FROM EXCLUDED.bcc_people \
            OR mail_messages.subject IS DISTINCT FROM EXCLUDED.subject \
            OR mail_messages.text IS DISTINCT FROM EXCLUDED.text \
            OR mail_messages.time IS DISTINCT FROM EXCLUDED.time \
            OR mail_messages.read IS DISTINCT FROM EXCLUDED.read \
            OR mail_messages.fingerprint IS DISTINCT FROM EXCLUDED.fingerprint \
            OR mail_messages.seen_pass IS DISTINCT FROM EXCLUDED.seen_pass \
         RETURNING id",
    )
    .bind(person)
    .bind(thread_id)
    .bind(&provider_id)
    .bind(&provider_thread_id)
    .bind(&message_id)
    .bind(&in_reply_to)
    .bind(&references)
    .bind(email.folder.as_str())
    .bind(&from.name)
    .bind(&from.address)
    .bind(&to_json)
    .bind(&cc_json)
    .bind(&bcc_json)
    .bind(&subject)
    .bind(&text)
    .bind(email.time as f64)
    .bind(email.read)
    .bind(&fingerprint)
    .bind(pass)
    .fetch_optional(&mut **tx)
    .await
    .context("keep the email")?;
    let old_thread = existing.map(|(_, thread)| thread);
    let wanted: Vec<(String, String, i64, Value)> = email
        .attachments
        .iter()
        .map(|attachment| {
            (
                clean(&attachment.name),
                clean(&attachment.mime_type),
                i64::try_from(attachment.size).unwrap_or(i64::MAX),
                attachment.provider.clone(),
            )
        })
        .collect();
    let replacement = match upserted {
        Some((message_id,)) => Some(message_id),
        None => {
            let (message_id, _) =
                existing.ok_or_else(|| anyhow::anyhow!("the email vanished while it was kept"))?;
            let before: Vec<(String, String, i64, String)> = sqlx::query_as(
                "SELECT name, mime_type, size, provider::text \
                   FROM blank_core.mail_attachments WHERE message_id = $1 ORDER BY id",
            )
            .bind(message_id)
            .fetch_all(&mut **tx)
            .await
            .context("read the email's earlier attachments")?;
            let before: Vec<(String, String, i64, Value)> = before
                .into_iter()
                .map(|(name, mime_type, size, provider)| {
                    (
                        name,
                        mime_type,
                        size,
                        serde_json::from_str::<Value>(&provider).unwrap_or(Value::Null),
                    )
                })
                .collect();
            (before != wanted).then_some(message_id)
        }
    };
    if let Some(message_id) = replacement {
        sqlx::query("DELETE FROM blank_core.mail_attachments WHERE message_id = $1")
            .bind(message_id)
            .execute(&mut **tx)
            .await
            .context("take out the email's earlier attachments")?;
        for (name, mime_type, size, provider) in wanted {
            sqlx::query(
                "INSERT INTO blank_core.mail_attachments \
                     (message_id, name, mime_type, size, provider) \
                 VALUES ($1, $2, $3, $4, $5)",
            )
            .bind(message_id)
            .bind(name)
            .bind(mime_type)
            .bind(size)
            .bind(provider)
            .execute(&mut **tx)
            .await
            .context("keep the email's attachment")?;
        }
    }
    if was_new && (email.time as f64) > connected_at {
        let mut addresses = vec![from.address.clone()];
        addresses.extend(to.iter().map(|party| party.address.clone()));
        addresses.extend(cc.iter().map(|party| party.address.clone()));
        addresses.extend(bcc.iter().map(|party| party.address.clone()));
        crate::mail_readings::note_new_mail(
            tx,
            person,
            thread_id,
            &fingerprint,
            email.time,
            &addresses,
        )
        .await?;
    }
    Ok((thread_id, old_thread, replacement.is_some()))
}

/// Brings the list line of every thread named up to date, and drops threads with no emails.
async fn refresh_threads(
    tx: &mut Transaction<'_, Postgres>,
    person: &str,
    affected: &HashSet<i64>,
) -> anyhow::Result<()> {
    if affected.is_empty() {
        return Ok(());
    }
    let ids: Vec<i64> = affected.iter().copied().collect();
    sqlx::query(
        "DELETE FROM blank_core.mail_threads t \
          WHERE t.person = $1 AND t.id = ANY($2) \
            AND NOT EXISTS (SELECT 1 FROM blank_core.mail_messages m WHERE m.thread_id = t.id)",
    )
    .bind(person)
    .bind(&ids)
    .execute(&mut **tx)
    .await
    .context("drop the threads with no emails")?;
    sqlx::query(
        "UPDATE blank_core.mail_threads t \
            SET subject = n.subject, \
                preview = left(btrim(regexp_replace(n.text, '\\s+', ' ', 'g')), 240), \
                newest_at = n.time, \
                inbox_at = (SELECT max(m.time) FROM blank_core.mail_messages m \
                             WHERE m.thread_id = t.id AND m.folder = 'inbox'), \
                sent_at = (SELECT max(m.time) FROM blank_core.mail_messages m \
                            WHERE m.thread_id = t.id AND m.folder = 'sent'), \
                archive_at = (SELECT max(m.time) FROM blank_core.mail_messages m \
                               WHERE m.thread_id = t.id AND m.folder = 'archive'), \
                unread = EXISTS (SELECT 1 FROM blank_core.mail_messages m \
                                  WHERE m.thread_id = t.id AND NOT m.read), \
                message_count = (SELECT count(*)::integer FROM blank_core.mail_messages m \
                                  WHERE m.thread_id = t.id), \
                has_attachments = EXISTS ( \
                    SELECT 1 FROM blank_core.mail_messages m \
                    JOIN blank_core.mail_attachments a ON a.message_id = m.id \
                    WHERE m.thread_id = t.id) \
           FROM ( \
               SELECT DISTINCT ON (m.thread_id) m.thread_id, m.subject, m.text, m.time \
                 FROM blank_core.mail_messages m \
                WHERE m.person = $1 AND m.thread_id = ANY($2) \
                ORDER BY m.thread_id, m.time DESC, m.id DESC \
           ) n \
          WHERE t.person = $1 AND t.id = n.thread_id",
    )
    .bind(person)
    .bind(&ids)
    .execute(&mut **tx)
    .await
    .context("bring the thread lines up to date")?;
    let party_rows: Vec<(i64, Option<String>, String, String, String, String)> = sqlx::query_as(
        "SELECT thread_id, from_name, from_address, to_people::text, cc_people::text, \
                bcc_people::text \
           FROM blank_core.mail_messages \
          WHERE person = $1 AND thread_id = ANY($2) ORDER BY thread_id, time ASC, id ASC",
    )
    .bind(person)
    .bind(&ids)
    .fetch_all(&mut **tx)
    .await
    .context("read the people on the threads")?;
    let mut people: HashMap<i64, Vec<MailParty>> = HashMap::new();
    for (thread_id, from_name, from_address, to_people, cc_people, bcc_people) in party_rows {
        let list = people.entry(thread_id).or_default();
        let mut add = |party: MailParty| {
            if party.address.is_empty() {
                return;
            }
            match list.iter_mut().find(|known| known.address == party.address) {
                Some(known) => {
                    if party.name.is_some() {
                        known.name = party.name;
                    }
                }
                None => list.push(party),
            }
        };
        add(MailParty {
            name: from_name,
            address: from_address,
        });
        for party in parse_parties(&to_people) {
            add(party);
        }
        for party in parse_parties(&cc_people) {
            add(party);
        }
        for party in parse_parties(&bcc_people) {
            add(party);
        }
    }
    for thread_id in ids {
        let people = people.remove(&thread_id).unwrap_or_default();
        let json = serde_json::to_string(&people).context("write the people on the thread")?;
        sqlx::query(
            "UPDATE blank_core.mail_threads SET people = $3::jsonb \
              WHERE id = $2 AND person = $1",
        )
        .bind(person)
        .bind(thread_id)
        .bind(&json)
        .execute(&mut **tx)
        .await
        .context("keep the people on the thread")?;
    }
    Ok(())
}
