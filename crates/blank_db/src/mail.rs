//! Each person's mailbox account: the kind of mailbox they connected, its address, where
//! its next fetch goes on from, and taking it out again.

use std::collections::{HashMap, HashSet};

use crate::Database;
use anyhow::Context;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sqlx::{Postgres, Transaction};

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
    /// and answers whether anything was removed.
    pub fn finish_mail_resync(
        &self,
        person: &str,
    ) -> impl Future<Output = anyhow::Result<bool>> + Send + 'static {
        let db = self.clone();
        let person = person.to_string();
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
                      WHERE person = $1 AND seen_pass < $2 RETURNING thread_id",
            )
            .bind(&person)
            .bind(pass)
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
