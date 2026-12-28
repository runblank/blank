//! Which emails the AI may read by itself: noting new mail, the addresses a person keeps
//! switched off, the queue of readings, and what stands beside a thread.

use std::collections::HashSet;

use anyhow::Context;
use blank_core::{FieldKind, Json, TodayItem};
use serde_json::Value;
use sqlx::{AssertSqlSafe, PgConnection, Postgres, Transaction};

use crate::{Database, MailParty, MailThreadLine};

/// What stands beside one of a person's threads for the AI.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MailBesideInfo {
    /// A reading of this thread is waiting or under way.
    pub reading: bool,
    /// The newest email of the thread was read.
    pub read: bool,
    /// The other side of the thread, when it is outside the workspace and on no record.
    pub stranger: Option<MailParty>,
    /// The row this thread has on Today, if it has one.
    pub suggestion: Option<TodayItem>,
}

/// One address of a record and whether the AI may read its mail by itself.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MailAddressPermission {
    pub address: String,
    pub may_read: bool,
}

/// One page of a person's threads with an address that stands on a record.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MailRecordThreads {
    pub threads: Vec<MailThreadLine>,
    pub total: u64,
    pub addresses: Vec<MailAddressPermission>,
}

/// One reading taken from the queue and marked as under way.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MailReadingQueued {
    pub id: i64,
    pub person: String,
    pub thread_id: i64,
    pub fingerprint: String,
    pub manual: bool,
    pub add: Option<String>,
    pub later_count: i64,
    pub fail_count: i64,
}

/// One person whose own mailbox holds an email, with the thread it is in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MailReadingHolder {
    pub person: String,
    pub thread_id: i64,
    pub account_address: String,
    pub addresses: Vec<String>,
    pub first_id: i64,
}

fn clean_address(address: &str) -> String {
    address.replace('\0', "").trim().to_lowercase()
}

fn parse_parties(text: &str) -> Vec<MailParty> {
    serde_json::from_str::<Vec<MailParty>>(text).unwrap_or_default()
}

fn normalize_addresses(addresses: &[String]) -> Vec<String> {
    let mut out = Vec::new();
    for address in addresses {
        let address = clean_address(address);
        if !address.is_empty() && !out.contains(&address) {
            out.push(address);
        }
    }
    out
}

/// Notes one new email in the same transaction that kept it. Only a fingerprint never
/// noted before is recorded; several new emails of one thread waiting together join one
/// reading, of the newest.
pub(crate) async fn note_new_mail(
    tx: &mut Transaction<'_, Postgres>,
    person: &str,
    thread_id: i64,
    fingerprint: &str,
    time: i64,
    addresses: &[String],
) -> anyhow::Result<()> {
    let claimed: Option<String> = sqlx::query_scalar(
        "INSERT INTO blank_core.mail_reading_fingerprints (fingerprint, person) \
         VALUES ($1, $2) \
         ON CONFLICT (fingerprint) DO NOTHING \
         RETURNING fingerprint",
    )
    .bind(fingerprint)
    .bind(person)
    .fetch_optional(&mut **tx)
    .await
    .context("claim the email's fingerprint for a reading")?;
    if claimed.is_none() {
        return Ok(());
    }
    let addresses = normalize_addresses(addresses);
    let other_copies: bool = sqlx::query_scalar(
        "SELECT EXISTS ( \
             SELECT 1 FROM blank_core.mail_accounts a \
              WHERE a.person <> $1 AND a.address = ANY($2::text[]) \
                AND (a.person = 'admin' OR EXISTS ( \
                        SELECT 1 FROM blank_core.people p \
                         WHERE p.login = a.person AND p.left_at IS NULL)))",
    )
    .bind(person)
    .bind(&addresses)
    .fetch_one(&mut **tx)
    .await
    .context("look for other people with the email")?;
    type WaitingRow = (i64, bool, f64);
    let waiting: Option<WaitingRow> = sqlx::query_as(
        "SELECT id, manual, extract(epoch FROM newest_time)::double precision \
           FROM blank_core.mail_readings \
          WHERE person = $1 AND thread_id = $2 AND status = 'waiting' \
          ORDER BY id LIMIT 1 FOR UPDATE",
    )
    .bind(person)
    .bind(thread_id)
    .fetch_optional(&mut **tx)
    .await
    .context("look for a waiting reading of the thread")?;
    if let Some((id, manual, newest_epoch)) = waiting {
        if (time as f64) > newest_epoch {
            sqlx::query(
                "UPDATE blank_core.mail_readings \
                    SET fingerprint = $2, newest_time = to_timestamp($3::double precision) \
                  WHERE id = $1",
            )
            .bind(id)
            .bind(fingerprint)
            .bind(time as f64)
            .execute(&mut **tx)
            .await
            .context("move the waiting reading to the newest email")?;
        }
        if other_copies && !manual {
            sqlx::query(
                "UPDATE blank_core.mail_readings \
                    SET wait_until = GREATEST(wait_until, now() + interval '90 seconds') \
                  WHERE id = $1",
            )
            .bind(id)
            .execute(&mut **tx)
            .await
            .context("wait for the other copies of the email")?;
        }
        return Ok(());
    }
    sqlx::query(
        "INSERT INTO blank_core.mail_readings \
             (person, thread_id, fingerprint, newest_time, wait_until) \
         VALUES ($1, $2, $3, to_timestamp($4::double precision), \
                 CASE WHEN $5 THEN now() + interval '90 seconds' ELSE now() END)",
    )
    .bind(person)
    .bind(thread_id)
    .bind(fingerprint)
    .bind(time as f64)
    .bind(other_copies)
    .execute(&mut **tx)
    .await
    .context("note a new reading")?;
    Ok(())
}

/// Puts a reading that was under way back to waiting, joining any other waiting reading
/// of the same thread and choosing the newest email of both.
async fn waiting_again(
    tx: &mut Transaction<'_, Postgres>,
    id: i64,
    wait_seconds: i64,
    later_count: Option<i64>,
    fail_count: Option<i64>,
) -> anyhow::Result<()> {
    type CurrentRow = (String, i64, bool, Option<String>, String, f64);
    let current: Option<CurrentRow> = sqlx::query_as(
        "SELECT person, thread_id, manual, add_address, fingerprint, \
                extract(epoch FROM newest_time)::double precision \
           FROM blank_core.mail_readings \
          WHERE id = $1 AND status = 'under_way' FOR UPDATE",
    )
    .bind(id)
    .fetch_optional(&mut **tx)
    .await
    .context("read the reading that is under way")?;
    let Some((person, thread_id, manual, add, fingerprint, newest_epoch)) = current else {
        return Ok(());
    };
    type OtherRow = (i64, bool, Option<String>, String, f64);
    let other: Option<OtherRow> = sqlx::query_as(
        "SELECT id, manual, add_address, fingerprint, \
                extract(epoch FROM newest_time)::double precision \
           FROM blank_core.mail_readings \
          WHERE person = $1 AND thread_id = $2 AND status = 'waiting' AND id <> $3 \
          ORDER BY id LIMIT 1 FOR UPDATE",
    )
    .bind(&person)
    .bind(thread_id)
    .bind(id)
    .fetch_optional(&mut **tx)
    .await
    .context("look for another waiting reading of the thread")?;
    if let Some((other_id, other_manual, other_add, other_fingerprint, other_epoch)) = other {
        if other_manual && !manual {
            sqlx::query("DELETE FROM blank_core.mail_readings WHERE id = $1")
                .bind(id)
                .execute(&mut **tx)
                .await
                .context("drop the superseded reading")?;
            return Ok(());
        }
        let (fingerprint, newest_epoch) = if other_epoch > newest_epoch {
            (other_fingerprint, other_epoch)
        } else {
            (fingerprint, newest_epoch)
        };
        let manual = manual || other_manual;
        let add = add.or(other_add);
        sqlx::query("DELETE FROM blank_core.mail_readings WHERE id = $1")
            .bind(other_id)
            .execute(&mut **tx)
            .await
            .context("fold one waiting reading into another")?;
        sqlx::query(
            "UPDATE blank_core.mail_readings \
                SET manual = $2, add_address = $3, fingerprint = $4, \
                    newest_time = to_timestamp($5::double precision) \
              WHERE id = $1",
        )
        .bind(id)
        .bind(manual)
        .bind(add)
        .bind(fingerprint)
        .bind(newest_epoch)
        .execute(&mut **tx)
        .await
        .context("keep the newest email and button of both readings")?;
    }
    sqlx::query(
        "UPDATE blank_core.mail_readings \
            SET status = 'waiting', \
                wait_until = now() + ($2 * interval '1 second'), \
                later_count = coalesce($3, later_count), \
                fail_count = coalesce($4, fail_count) \
          WHERE id = $1",
    )
    .bind(id)
    .bind(wait_seconds)
    .bind(later_count)
    .bind(fail_count)
    .execute(&mut **tx)
    .await
    .context("put the reading back to waiting")?;
    Ok(())
}

async fn record_addresses(
    conn: &mut PgConnection,
    list_id: &str,
    key: &Value,
) -> anyhow::Result<Vec<String>> {
    let Some(declaration) = crate::edits::list_declaration(&mut *conn, list_id).await? else {
        return Ok(Vec::new());
    };
    let email_columns: Vec<String> = declaration
        .columns
        .iter()
        .filter(|column| column.spec.kind == FieldKind::Email)
        .filter_map(|column| column.view_column.clone())
        .filter(|name| !name.is_empty())
        .collect();
    if email_columns.is_empty() {
        return Ok(Vec::new());
    }
    let map_text: Option<String> = sqlx::query_scalar("SELECT blank.list_row_key_map($1)::text")
        .bind(list_id)
        .fetch_one(&mut *conn)
        .await
        .context("read the list's row key")?;
    let Some(Json::Object(map)) = map_text.as_deref().and_then(blank_core::parse_json) else {
        return Ok(Vec::new());
    };
    if map.is_empty() {
        return Ok(Vec::new());
    }
    let key_object = match key.as_object() {
        Some(object) => object.clone(),
        None => match key
            .as_str()
            .and_then(blank_core::parse_json)
            .and_then(|value| match value {
                Json::Object(object) => Some(object),
                _ => None,
            }) {
            Some(object) => object,
            None => return Ok(Vec::new()),
        },
    };
    let mut where_parts = Vec::new();
    let mut binds = Vec::new();
    for (table_column, view_column) in map {
        let Json::String(view_column) = view_column else {
            return Ok(Vec::new());
        };
        let Some(value) = key_object
            .get(&table_column)
            .or_else(|| key_object.get(&view_column))
        else {
            return Ok(Vec::new());
        };
        let text = match value {
            Value::String(text) => text.clone(),
            Value::Number(number) => number.to_string(),
            Value::Bool(flag) => flag.to_string(),
            _ => return Ok(Vec::new()),
        };
        binds.push(text);
        where_parts.push(format!(
            "v.{}::text = ${}",
            crate::quote_identifier(&view_column),
            binds.len()
        ));
    }
    let columns_sql = email_columns
        .iter()
        .map(|column| format!("v.{}::text", crate::quote_identifier(column)))
        .collect::<Vec<_>>()
        .join(", ");
    let sql = format!(
        "SELECT ARRAY[{columns_sql}]::text[] FROM org.{} v WHERE {} LIMIT 1",
        crate::quote_identifier(list_id),
        where_parts.join(" AND ")
    );
    let mut query = sqlx::query_scalar::<_, Vec<Option<String>>>(AssertSqlSafe(sql));
    for value in binds {
        query = query.bind(value);
    }
    let row = query
        .fetch_optional(&mut *conn)
        .await
        .context("read the record's email addresses")?;
    let Some(values) = row else {
        return Ok(Vec::new());
    };
    let mut out = Vec::new();
    for value in values.into_iter().flatten() {
        let address = clean_address(&value);
        if !address.is_empty() && !out.contains(&address) {
            out.push(address);
        }
    }
    Ok(out)
}

impl Database {
    /// What stands beside one of this person's threads for the AI. `None` when the thread
    /// is not theirs.
    pub fn mail_beside(
        &self,
        person: &str,
        thread: i64,
    ) -> impl Future<Output = anyhow::Result<Option<MailBesideInfo>>> + Send + 'static {
        let db = self.clone();
        let person = person.to_string();
        self.run(async move {
            let people_text: Option<String> = sqlx::query_scalar(
                "SELECT people::text FROM blank_core.mail_threads \
                  WHERE id = $1 AND person = $2",
            )
            .bind(thread)
            .bind(&person)
            .fetch_optional(db.core())
            .await
            .context("read the thread beside the mail")?;
            let Some(people_text) = people_text else {
                return Ok(None);
            };
            let reading: bool = sqlx::query_scalar(
                "SELECT EXISTS ( \
                     SELECT 1 FROM blank_core.mail_readings r \
                      WHERE r.status IN ('waiting', 'under_way') \
                        AND ((r.person = $1 AND r.thread_id = $2) \
                             OR EXISTS (SELECT 1 FROM blank_core.mail_messages m \
                                         WHERE m.person = $1 AND m.thread_id = $2 \
                                           AND m.fingerprint = r.fingerprint)))",
            )
            .bind(&person)
            .bind(thread)
            .fetch_one(db.core())
            .await
            .context("ask whether the thread is being read")?;
            let read: bool = sqlx::query_scalar(
                "SELECT EXISTS ( \
                     SELECT 1 FROM blank_core.mail_reading_fingerprints f \
                      WHERE f.read AND f.fingerprint = ( \
                            SELECT m.fingerprint FROM blank_core.mail_messages m \
                             WHERE m.person = $1 AND m.thread_id = $2 \
                             ORDER BY m.time DESC, m.id DESC LIMIT 1))",
            )
            .bind(&person)
            .bind(thread)
            .fetch_one(db.core())
            .await
            .context("ask whether the newest email was read")?;
            let account_address: Option<String> = sqlx::query_scalar(
                "SELECT address FROM blank_core.mail_accounts WHERE person = $1",
            )
            .bind(&person)
            .fetch_optional(db.core())
            .await
            .context("read the person's mailbox address")?;
            let parties = parse_parties(&people_text);
            let party_addresses: Vec<String> =
                parties.iter().map(|party| party.address.clone()).collect();
            let team: HashSet<String> = db
                .mail_team_addresses(party_addresses)
                .await?
                .into_iter()
                .collect();
            let mut seen = HashSet::new();
            let mut external = Vec::new();
            for party in parties {
                let address = clean_address(&party.address);
                if address.is_empty()
                    || account_address.as_deref() == Some(address.as_str())
                    || team.contains(&address)
                    || !seen.insert(address.clone())
                {
                    continue;
                }
                external.push(MailParty {
                    name: party.name,
                    address,
                });
            }
            let stranger = if external.len() == 1 {
                let found = db
                    .mail_records_for_addresses(vec![external[0].address.clone()])
                    .await?;
                found.is_empty().then(|| external.remove(0))
            } else {
                None
            };
            let suggestion = crate::mail_suggestions::item_of_thread(&db, &person, thread).await?;
            Ok(Some(MailBesideInfo {
                reading,
                read,
                stranger,
                suggestion,
            }))
        })
    }

    /// Turns an address on or off for this person's own mailbox, and answers whether
    /// anything changed.
    pub fn set_mail_ai_address(
        &self,
        person: &str,
        address: &str,
        may_read: bool,
    ) -> impl Future<Output = anyhow::Result<bool>> + Send + 'static {
        let db = self.clone();
        let person = person.to_string();
        let address = clean_address(address);
        self.run(async move {
            anyhow::ensure!(!address.is_empty(), "an address is needed");
            let done = sqlx::query(
                "INSERT INTO blank_core.mail_ai_addresses (person, address, may_read) \
                 VALUES ($1, $2, $3) \
                 ON CONFLICT (person, address) DO UPDATE SET may_read = EXCLUDED.may_read \
                 WHERE blank_core.mail_ai_addresses.may_read IS DISTINCT FROM EXCLUDED.may_read",
            )
            .bind(&person)
            .bind(&address)
            .bind(may_read)
            .execute(db.core())
            .await
            .context("keep whether an address may be read")?;
            Ok(done.rows_affected() > 0)
        })
    }

    /// The addresses this person switched off for their own mailbox.
    pub fn mail_ai_off_addresses(
        &self,
        person: &str,
    ) -> impl Future<Output = anyhow::Result<Vec<String>>> + Send + 'static {
        let db = self.clone();
        let person = person.to_string();
        self.run(async move {
            let off: Vec<String> = sqlx::query_scalar(
                "SELECT address FROM blank_core.mail_ai_addresses \
                  WHERE person = $1 AND NOT may_read ORDER BY address",
            )
            .bind(&person)
            .fetch_all(db.core())
            .await
            .context("read the addresses switched off for the mailbox")?;
            Ok(off)
        })
    }

    /// One page of this person's threads with an address that stands on a record, newest
    /// first, and each address of the record with whether the AI may read it.
    pub fn mail_of_record(
        &self,
        person: &str,
        list: &str,
        key: Value,
        offset: u32,
        limit: u32,
    ) -> impl Future<Output = anyhow::Result<MailRecordThreads>> + Send + 'static {
        let db = self.clone();
        let person = person.to_string();
        let list = list.to_string();
        self.run(async move {
            let addresses = crate::lists::read_only(&db, async |conn| {
                record_addresses(&mut *conn, &list, &key).await
            })
            .await
            .context("read the email addresses of a record")?;
            if addresses.is_empty() {
                return Ok(MailRecordThreads {
                    threads: Vec::new(),
                    total: 0,
                    addresses: Vec::new(),
                });
            }
            let off: Vec<String> = sqlx::query_scalar(
                "SELECT address FROM blank_core.mail_ai_addresses \
                  WHERE person = $1 AND address = ANY($2::text[]) AND NOT may_read",
            )
            .bind(&person)
            .bind(&addresses)
            .fetch_all(db.core())
            .await
            .context("read which of the record's addresses are switched off")?;
            let off: HashSet<String> = off.into_iter().collect();
            let permissions = addresses
                .iter()
                .map(|address| MailAddressPermission {
                    address: address.clone(),
                    may_read: !off.contains(address),
                })
                .collect();
            type LineRow = (i64, String, String, String, i64, bool, i32, bool);
            let limit = i64::from(limit);
            let offset = i64::from(offset);
            let rows: Vec<LineRow> = sqlx::query_as(
                "SELECT t.id, t.people::text, t.subject, t.preview, \
                        floor(extract(epoch FROM t.newest_at))::bigint, t.unread, \
                        t.message_count, t.has_attachments \
                   FROM blank_core.mail_threads t \
                  WHERE t.person = $1 \
                    AND EXISTS (SELECT 1 FROM blank_core.mail_messages m \
                                 WHERE m.person = $1 AND m.thread_id = t.id \
                                   AND m.addresses && $2::text[]) \
                  ORDER BY t.newest_at DESC, t.id DESC LIMIT $3 OFFSET $4",
            )
            .bind(&person)
            .bind(&addresses)
            .bind(limit)
            .bind(offset)
            .fetch_all(db.core())
            .await
            .context("read the threads of a record")?;
            let total: i64 = sqlx::query_scalar(
                "SELECT count(*) FROM blank_core.mail_threads t \
                  WHERE t.person = $1 \
                    AND EXISTS (SELECT 1 FROM blank_core.mail_messages m \
                                 WHERE m.person = $1 AND m.thread_id = t.id \
                                   AND m.addresses && $2::text[])",
            )
            .bind(&person)
            .bind(&addresses)
            .fetch_one(db.core())
            .await
            .context("count the threads of a record")?;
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
            Ok(MailRecordThreads {
                threads,
                total: u64::try_from(total).unwrap_or(0),
                addresses: permissions,
            })
        })
    }

    /// Queues a reading of the newest email of each of this person's threads straight
    /// away, for the button. Threads of other people are left out in silence. Answers
    /// whether anything changed.
    pub fn queue_mail_readings_by_ai(
        &self,
        person: &str,
        threads: Vec<i64>,
        add: Option<String>,
    ) -> impl Future<Output = anyhow::Result<bool>> + Send + 'static {
        let db = self.clone();
        let person = person.to_string();
        let add = add
            .map(|address| clean_address(&address))
            .filter(|a| !a.is_empty());
        self.run(async move {
            let mut tx = db
                .core()
                .begin()
                .await
                .context("begin queueing readings by the button")?;
            let mut seen = HashSet::new();
            let mut changed = false;
            for thread in threads {
                if !seen.insert(thread) {
                    continue;
                }
                let newest: Option<(String, i64)> = sqlx::query_as(
                    "SELECT m.fingerprint, floor(extract(epoch FROM m.time))::bigint \
                       FROM blank_core.mail_messages m \
                       JOIN blank_core.mail_threads t \
                         ON t.id = m.thread_id AND t.person = m.person \
                      WHERE m.person = $1 AND m.thread_id = $2 \
                      ORDER BY m.time DESC, m.id DESC LIMIT 1 FOR UPDATE",
                )
                .bind(&person)
                .bind(thread)
                .fetch_optional(&mut *tx)
                .await
                .context("read the newest email of a thread for the button")?;
                let Some((fingerprint, time)) = newest else {
                    continue;
                };
                let active: Vec<(i64, bool, String)> = sqlx::query_as(
                    "SELECT id, manual, status FROM blank_core.mail_readings \
                      WHERE person = $1 AND thread_id = $2 \
                        AND status IN ('waiting', 'under_way') FOR UPDATE",
                )
                .bind(&person)
                .bind(thread)
                .fetch_all(&mut *tx)
                .await
                .context("read what waits or runs for the thread")?;
                if active.iter().any(|(_, manual, _)| *manual) {
                    continue;
                }
                let waiting = active
                    .iter()
                    .find(|(_, _, status)| status == "waiting")
                    .map(|(id, _, _)| *id);
                if let Some(id) = waiting {
                    sqlx::query(
                        "UPDATE blank_core.mail_readings \
                            SET manual = true, fingerprint = $2, \
                                newest_time = to_timestamp($3::double precision), \
                                wait_until = now(), add_address = $4, \
                                later_count = 0, fail_count = 0 \
                          WHERE id = $1",
                    )
                    .bind(id)
                    .bind(&fingerprint)
                    .bind(time as f64)
                    .bind(&add)
                    .execute(&mut *tx)
                    .await
                    .context("make the waiting reading a button's reading")?;
                } else {
                    sqlx::query(
                        "INSERT INTO blank_core.mail_readings \
                             (person, thread_id, fingerprint, newest_time, manual, \
                              add_address, wait_until) \
                         VALUES ($1, $2, $3, to_timestamp($4::double precision), true, $5, now())",
                    )
                    .bind(&person)
                    .bind(thread)
                    .bind(&fingerprint)
                    .bind(time as f64)
                    .bind(&add)
                    .execute(&mut *tx)
                    .await
                    .context("queue a button's reading")?;
                }
                sqlx::query(
                    "INSERT INTO blank_core.mail_reading_fingerprints (fingerprint, person) \
                     VALUES ($1, $2) ON CONFLICT (fingerprint) DO NOTHING",
                )
                .bind(&fingerprint)
                .bind(&person)
                .execute(&mut *tx)
                .await
                .context("note the email as read by a reading")?;
                changed = true;
            }
            tx.commit()
                .await
                .context("commit queueing readings by the button")?;
            Ok(changed)
        })
    }

    /// Puts readings that were under way when Blank closed back to waiting, due now, and
    /// drops the readings of people whose place in the workspace is gone.
    pub fn reset_mail_readings(&self) -> impl Future<Output = anyhow::Result<()>> + Send + 'static {
        let db = self.clone();
        self.run(async move {
            let mut tx = db
                .core()
                .begin()
                .await
                .context("begin resetting the readings")?;
            sqlx::query(
                "DELETE FROM blank_core.mail_readings r \
                  WHERE NOT (r.person = 'admin' OR EXISTS ( \
                      SELECT 1 FROM blank_core.people p \
                       WHERE p.login = r.person AND p.left_at IS NULL))",
            )
            .execute(&mut *tx)
            .await
            .context("drop readings of people who are gone")?;
            let ids: Vec<(i64,)> = sqlx::query_as(
                "SELECT id FROM blank_core.mail_readings \
                  WHERE status = 'under_way' ORDER BY id FOR UPDATE",
            )
            .fetch_all(&mut *tx)
            .await
            .context("read the readings that were under way")?;
            for (id,) in ids {
                waiting_again(&mut tx, id, 0, None, None).await?;
            }
            tx.commit().await.context("commit resetting the readings")?;
            Ok(())
        })
    }

    /// Takes the next reading that is due: buttons first, then the oldest, and marks it
    /// under way. `None` when none is due.
    pub fn next_due_mail_reading(
        &self,
    ) -> impl Future<Output = anyhow::Result<Option<MailReadingQueued>>> + Send + 'static {
        let db = self.clone();
        self.run(async move {
            let mut tx = db
                .core()
                .begin()
                .await
                .context("begin taking the next reading")?;
            type DueRow = (i64, String, i64, String, bool, Option<String>, i64, i64);
            let row: Option<DueRow> = sqlx::query_as(
                "SELECT r.id, r.person, r.thread_id, r.fingerprint, r.manual, \
                        r.add_address, r.later_count, r.fail_count \
                   FROM blank_core.mail_readings r \
                  WHERE r.status = 'waiting' AND r.wait_until <= now() \
                    AND (r.person = 'admin' OR EXISTS ( \
                        SELECT 1 FROM blank_core.people p \
                         WHERE p.login = r.person AND p.left_at IS NULL)) \
                  ORDER BY r.manual DESC, r.created_at ASC, r.id ASC \
                  LIMIT 1 FOR UPDATE SKIP LOCKED",
            )
            .fetch_optional(&mut *tx)
            .await
            .context("find the next due reading")?;
            let Some((id, person, thread_id, fingerprint, manual, add, later_count, fail_count)) =
                row
            else {
                tx.commit().await.context("commit no due reading")?;
                return Ok(None);
            };
            sqlx::query("UPDATE blank_core.mail_readings SET status = 'under_way' WHERE id = $1")
                .bind(id)
                .execute(&mut *tx)
                .await
                .context("mark the reading under way")?;
            tx.commit()
                .await
                .context("commit taking the next reading")?;
            Ok(Some(MailReadingQueued {
                id,
                person,
                thread_id,
                fingerprint,
                manual,
                add,
                later_count,
                fail_count,
            }))
        })
    }

    /// How long until a waiting reading comes due, in seconds. `None` when none waits.
    pub fn mail_reading_wait_seconds(
        &self,
    ) -> impl Future<Output = anyhow::Result<Option<i64>>> + Send + 'static {
        let db = self.clone();
        self.run(async move {
            let wait: Option<i64> = sqlx::query_scalar(
                "SELECT ceil(extract(epoch FROM (min(wait_until) - now())))::bigint \
                   FROM blank_core.mail_readings WHERE status = 'waiting'",
            )
            .fetch_one(db.core())
            .await
            .context("read when the next reading comes due")?;
            Ok(wait)
        })
    }

    /// The fingerprints of all emails in one person's thread, oldest first. `None` when
    /// the thread is gone or empty.
    pub fn mail_thread_fingerprints(
        &self,
        person: &str,
        thread: i64,
    ) -> impl Future<Output = anyhow::Result<Option<Vec<String>>>> + Send + 'static {
        let db = self.clone();
        let person = person.to_string();
        self.run(async move {
            let exists: bool = sqlx::query_scalar(
                "SELECT EXISTS (SELECT 1 FROM blank_core.mail_threads \
                                 WHERE id = $1 AND person = $2)",
            )
            .bind(thread)
            .bind(&person)
            .fetch_one(db.core())
            .await
            .context("look for the reading's thread")?;
            if !exists {
                return Ok(None);
            }
            let fingerprints: Vec<String> = sqlx::query_scalar(
                "SELECT fingerprint FROM blank_core.mail_messages \
                  WHERE person = $1 AND thread_id = $2 ORDER BY time ASC, id ASC",
            )
            .bind(&person)
            .bind(thread)
            .fetch_all(db.core())
            .await
            .context("read the fingerprints of the thread")?;
            Ok((!fingerprints.is_empty()).then_some(fingerprints))
        })
    }

    /// Every active person whose own mailbox holds this email, with the thread it is in.
    pub fn mail_reading_holders(
        &self,
        fingerprint: &str,
    ) -> impl Future<Output = anyhow::Result<Vec<MailReadingHolder>>> + Send + 'static {
        let db = self.clone();
        let fingerprint = fingerprint.to_string();
        self.run(async move {
            type HolderRow = (String, i64, String, Vec<String>, i64);
            let rows: Vec<HolderRow> = sqlx::query_as(
                "SELECT DISTINCT ON (m.person) m.person, m.thread_id, a.address, \
                        m.addresses, m.id \
                   FROM blank_core.mail_messages m \
                   JOIN blank_core.mail_accounts a ON a.person = m.person \
                  WHERE m.fingerprint = $1 \
                    AND (m.person = 'admin' OR EXISTS ( \
                        SELECT 1 FROM blank_core.people p \
                         WHERE p.login = m.person AND p.left_at IS NULL)) \
                  ORDER BY m.person, m.id ASC",
            )
            .bind(&fingerprint)
            .fetch_all(db.core())
            .await
            .context("read who holds the email to read")?;
            Ok(rows
                .into_iter()
                .map(
                    |(person, thread_id, account_address, addresses, first_id)| MailReadingHolder {
                        person,
                        thread_id,
                        account_address,
                        addresses,
                        first_id,
                    },
                )
                .collect())
        })
    }

    /// Sends an under-way reading to one person's own thread and answers the fingerprints
    /// of all its emails. `None` when the reading or that thread is gone.
    pub fn choose_mail_reading(
        &self,
        id: i64,
        person: &str,
        thread: i64,
    ) -> impl Future<Output = anyhow::Result<Option<Vec<String>>>> + Send + 'static {
        let db = self.clone();
        let person = person.to_string();
        self.run(async move {
            let mut tx = db
                .core()
                .begin()
                .await
                .context("begin choosing who reads the email")?;
            let found: Option<(i64,)> = sqlx::query_as(
                "SELECT id FROM blank_core.mail_readings \
                  WHERE id = $1 AND status = 'under_way' FOR UPDATE",
            )
            .bind(id)
            .fetch_optional(&mut *tx)
            .await
            .context("look for the reading under way")?;
            if found.is_none() {
                return Ok(None);
            }
            let active: bool = sqlx::query_scalar(
                "SELECT $1 = 'admin' OR EXISTS ( \
                     SELECT 1 FROM blank_core.people p \
                      WHERE p.login = $1 AND p.left_at IS NULL)",
            )
            .bind(&person)
            .fetch_one(&mut *tx)
            .await
            .context("check whether the reader is still here")?;
            if !active {
                return Ok(None);
            }
            let fingerprints: Vec<String> = sqlx::query_scalar(
                "SELECT fingerprint FROM blank_core.mail_messages \
                  WHERE person = $1 AND thread_id = $2 ORDER BY time ASC, id ASC",
            )
            .bind(&person)
            .bind(thread)
            .fetch_all(&mut *tx)
            .await
            .context("read the fingerprints of the chosen thread")?;
            if fingerprints.is_empty() {
                sqlx::query("DELETE FROM blank_core.mail_readings WHERE id = $1")
                    .bind(id)
                    .execute(&mut *tx)
                    .await
                    .context("drop the reading whose thread is gone")?;
                tx.commit().await.context("commit dropping the reading")?;
                return Ok(None);
            }
            sqlx::query(
                "UPDATE blank_core.mail_readings SET person = $2, thread_id = $3 WHERE id = $1",
            )
            .bind(id)
            .bind(&person)
            .bind(thread)
            .execute(&mut *tx)
            .await
            .context("bind the reading to the person who may read it")?;
            tx.commit()
                .await
                .context("commit choosing who reads the email")?;
            Ok(Some(fingerprints))
        })
    }

    /// Ends a reading that was made (suggested or nothing) and marks every fingerprint of
    /// its thread as read. Answers whether the reading was still under way.
    pub fn finish_mail_reading_read(
        &self,
        id: i64,
        fingerprints: Vec<String>,
    ) -> impl Future<Output = anyhow::Result<bool>> + Send + 'static {
        let db = self.clone();
        self.run(async move {
            let mut tx = db
                .core()
                .begin()
                .await
                .context("begin finishing the reading")?;
            let reader: Option<(String,)> = sqlx::query_as(
                "UPDATE blank_core.mail_readings SET status = 'read' \
                  WHERE id = $1 AND status = 'under_way' RETURNING person",
            )
            .bind(id)
            .fetch_optional(&mut *tx)
            .await
            .context("mark the reading read")?;
            let Some((person,)) = reader else {
                tx.commit()
                    .await
                    .context("commit the reading that was gone")?;
                return Ok(false);
            };
            sqlx::query(
                "INSERT INTO blank_core.mail_reading_fingerprints (fingerprint, person, read) \
                 SELECT f, $2, true FROM unnest($1::text[]) AS f \
                 ON CONFLICT (fingerprint) DO UPDATE SET read = true",
            )
            .bind(&fingerprints)
            .bind(&person)
            .execute(&mut *tx)
            .await
            .context("mark the thread's emails read")?;
            tx.commit().await.context("commit finishing the reading")?;
            Ok(true)
        })
    }

    /// Ends a reading without reading anything, because nobody may read the email.
    pub fn finish_mail_reading_none(
        &self,
        id: i64,
    ) -> impl Future<Output = anyhow::Result<()>> + Send + 'static {
        let db = self.clone();
        self.run(async move {
            sqlx::query(
                "UPDATE blank_core.mail_readings SET status = 'done' \
                  WHERE id = $1 AND status = 'under_way'",
            )
            .bind(id)
            .execute(db.core())
            .await
            .context("finish the reading without reading")?;
            Ok(())
        })
    }

    /// Drops one reading whose thread or email is gone.
    pub fn drop_mail_reading(
        &self,
        id: i64,
    ) -> impl Future<Output = anyhow::Result<()>> + Send + 'static {
        let db = self.clone();
        self.run(async move {
            sqlx::query("DELETE FROM blank_core.mail_readings WHERE id = $1")
                .bind(id)
                .execute(db.core())
                .await
                .context("drop a reading that is gone")?;
            Ok(())
        })
    }

    /// Puts a reading back to waiting after the AI was not ready, for another try later.
    pub fn later_mail_reading(
        &self,
        id: i64,
        later_count: i64,
        delay_seconds: i64,
    ) -> impl Future<Output = anyhow::Result<()>> + Send + 'static {
        let db = self.clone();
        self.run(async move {
            let mut tx = db
                .core()
                .begin()
                .await
                .context("begin waiting to read again")?;
            waiting_again(&mut tx, id, delay_seconds, Some(later_count), None).await?;
            tx.commit().await.context("commit waiting to read again")?;
            Ok(())
        })
    }

    /// Counts one failed reading, or ends it once its two more tries are used.
    pub fn fail_mail_reading(
        &self,
        id: i64,
        fail_count: i64,
        retry: bool,
    ) -> impl Future<Output = anyhow::Result<()>> + Send + 'static {
        let db = self.clone();
        self.run(async move {
            if retry {
                let mut tx = db
                    .core()
                    .begin()
                    .await
                    .context("begin trying the reading again")?;
                waiting_again(&mut tx, id, 0, None, Some(fail_count)).await?;
                tx.commit()
                    .await
                    .context("commit trying the reading again")?;
            } else {
                sqlx::query(
                    "UPDATE blank_core.mail_readings SET status = 'failed', fail_count = $2 \
                      WHERE id = $1 AND status = 'under_way'",
                )
                .bind(id)
                .bind(fail_count)
                .execute(db.core())
                .await
                .context("end the failed reading")?;
            }
            Ok(())
        })
    }

    /// The people who still hold any of these emails, for telling their windows that a
    /// reading changed.
    pub fn mail_reading_people(
        &self,
        fingerprints: Vec<String>,
    ) -> impl Future<Output = anyhow::Result<Vec<String>>> + Send + 'static {
        let db = self.clone();
        self.run(async move {
            if fingerprints.is_empty() {
                return Ok(Vec::new());
            }
            let people: Vec<String> = sqlx::query_scalar(
                "SELECT DISTINCT m.person FROM blank_core.mail_messages m \
                  WHERE m.fingerprint = ANY($1::text[]) \
                    AND (m.person = 'admin' OR EXISTS ( \
                        SELECT 1 FROM blank_core.people p \
                         WHERE p.login = m.person AND p.left_at IS NULL)) \
                  ORDER BY m.person",
            )
            .bind(&fingerprints)
            .fetch_all(db.core())
            .await
            .context("read who holds the emails of a reading")?;
            Ok(people)
        })
    }
}
