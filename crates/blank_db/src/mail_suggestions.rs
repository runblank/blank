//! Suggestions made from email that belong to several people at once.

use crate::dry_run;
use crate::{ActionTime, Database};
use anyhow::Context;
use blank_core::{ItemState, Moment, TodayEmail, TodayItem, TodayLine};
use serde_json::Value;
use sqlx::PgConnection;
use std::collections::{HashMap, HashSet};

/// How a suggestion made from email stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MailSuggestionStatus {
    Waiting,
    Approved,
    Failed,
    Withdrawn,
}

impl MailSuggestionStatus {
    fn from_db(text: &str) -> anyhow::Result<Self> {
        match text {
            "waiting" => Ok(Self::Waiting),
            "approved" => Ok(Self::Approved),
            "failed" => Ok(Self::Failed),
            "withdrawn" => Ok(Self::Withdrawn),
            other => anyhow::bail!("unknown mail suggestion status: {other}"),
        }
    }
}

/// One suggestion made from email, as seen by one of the people it is for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MailSuggestion {
    pub id: i64,
    pub status: MailSuggestionStatus,
    /// What the row on Today says, as JSON text (an object).
    pub card: String,
    /// The row changes approving makes, as JSON text (a list).
    pub changes: String,
    /// The emails it is based on, as fingerprints.
    pub fingerprints: Vec<String>,
    /// The people still on it.
    pub people: Vec<String>,
}

type SuggestionDbRow = (i64, String, String, String, Vec<String>);

async fn suggestion_from_row(
    db: &Database,
    row: SuggestionDbRow,
) -> anyhow::Result<MailSuggestion> {
    let (id, status, card, changes, fingerprints) = row;
    let people: Vec<String> = sqlx::query_scalar(
        "SELECT person FROM blank_core.mail_suggestion_people \
          WHERE suggestion_id = $1 AND declined_at IS NULL \
          ORDER BY person",
    )
    .bind(id)
    .fetch_all(db.core())
    .await
    .context("read who a mail suggestion is for")?;
    Ok(MailSuggestion {
        id,
        status: MailSuggestionStatus::from_db(&status)?,
        card,
        changes,
        fingerprints,
        people,
    })
}

fn clean_fingerprints(fingerprints: Vec<String>) -> Vec<String> {
    let mut cleaned: Vec<String> = fingerprints
        .into_iter()
        .map(|fingerprint| fingerprint.trim().to_string())
        .filter(|fingerprint| !fingerprint.is_empty())
        .collect();
    cleaned.sort();
    cleaned.dedup();
    cleaned
}

impl Database {
    /// The suggestion belonging to one of this person's threads: waiting, or approved
    /// today. `None` when there is none, or when this person may not see it.
    pub fn mail_suggestion_of_thread(
        &self,
        person: impl Into<String>,
        thread: i64,
    ) -> impl Future<Output = anyhow::Result<Option<MailSuggestion>>> + Send + 'static {
        let db = self.clone();
        let person = person.into();
        self.run(async move {
            let row: Option<SuggestionDbRow> = sqlx::query_as(
                "SELECT s.id, s.status, s.card::text, s.changes::text, s.fingerprints \
                   FROM blank_core.mail_suggestions s \
                  WHERE s.status IN ('waiting', 'approved') \
                    AND (s.status = 'waiting' OR s.decided_at::date = current_date) \
                    AND blank_core.mail_suggestion_visible(s.id, $1) \
                    AND EXISTS (SELECT 1 FROM blank_core.mail_messages m \
                                 WHERE m.person = $1 AND m.thread_id = $2 \
                                   AND m.fingerprint = ANY (s.fingerprints)) \
                  ORDER BY (s.status = 'waiting') DESC, s.decided_at DESC NULLS LAST, s.id DESC \
                  LIMIT 1",
            )
            .bind(&person)
            .bind(thread)
            .fetch_optional(db.core())
            .await
            .context("read the suggestion of a thread")?;
            match row {
                Some(row) => Ok(Some(suggestion_from_row(&db, row).await?)),
                None => Ok(None),
            }
        })
    }

    /// What waits on the same conversation as these emails, for the person using Blank:
    /// the newest waiting suggestion sharing any of them, when they may see it.
    pub fn waiting_mail_suggestion(
        &self,
        fingerprints: Vec<String>,
    ) -> impl Future<Output = anyhow::Result<Option<MailSuggestion>>> + Send + 'static {
        let db = self.clone();
        let fingerprints = clean_fingerprints(fingerprints);
        self.run(async move {
            if fingerprints.is_empty() {
                return Ok(None);
            }
            let viewer = db.person().to_string();
            let row: Option<SuggestionDbRow> = sqlx::query_as(
                "SELECT s.id, s.status, s.card::text, s.changes::text, s.fingerprints \
                   FROM blank_core.mail_suggestions s \
                  WHERE s.status = 'waiting' \
                    AND s.fingerprints && $2::text[] \
                    AND blank_core.mail_suggestion_visible(s.id, $1) \
                  ORDER BY s.id DESC \
                  LIMIT 1",
            )
            .bind(&viewer)
            .bind(&fingerprints)
            .fetch_optional(db.core())
            .await
            .context("read what waits on a conversation")?;
            match row {
                Some(row) => Ok(Some(suggestion_from_row(&db, row).await?)),
                None => Ok(None),
            }
        })
    }
}

impl Database {
    /// Everybody who is on a waiting suggestion that shares an email with these
    /// fingerprints, for telling their windows that something changed.
    pub fn waiting_mail_suggestion_people(
        &self,
        fingerprints: Vec<String>,
    ) -> impl Future<Output = anyhow::Result<Vec<String>>> + Send + 'static {
        let db = self.clone();
        let fingerprints = clean_fingerprints(fingerprints);
        self.run(async move {
            if fingerprints.is_empty() {
                return Ok(Vec::new());
            }
            let people: Vec<String> = sqlx::query_scalar(
                "SELECT DISTINCT mp.person \
                   FROM blank_core.mail_suggestion_people mp \
                   JOIN blank_core.mail_suggestions s ON s.id = mp.suggestion_id \
                  WHERE s.status = 'waiting' AND s.fingerprints && $1::text[] \
                  ORDER BY mp.person",
            )
            .bind(&fingerprints)
            .fetch_all(db.core())
            .await
            .context("read who is on the waiting suggestions")?;
            Ok(people)
        })
    }

    /// Takes away every waiting suggestion that shares an email with these fingerprints,
    /// because the newest email made them void. Answers the people who were on them.
    pub fn drop_waiting_mail_suggestion(
        &self,
        fingerprints: Vec<String>,
    ) -> impl Future<Output = anyhow::Result<Vec<String>>> + Send + 'static {
        let db = self.clone();
        let fingerprints = clean_fingerprints(fingerprints);
        self.run(async move {
            if fingerprints.is_empty() {
                return Ok(Vec::new());
            }
            let mut tx = db
                .core()
                .begin()
                .await
                .context("begin dropping the waiting suggestions")?;
            let ids: Vec<i64> = sqlx::query_scalar(
                "SELECT id FROM blank_core.mail_suggestions \
                  WHERE status = 'waiting' AND fingerprints && $1::text[] FOR UPDATE",
            )
            .bind(&fingerprints)
            .fetch_all(&mut *tx)
            .await
            .context("find the waiting suggestions to drop")?;
            if ids.is_empty() {
                tx.commit()
                    .await
                    .context("commit dropping no waiting suggestions")?;
                return Ok(Vec::new());
            }
            let people: Vec<String> = sqlx::query_scalar(
                "SELECT DISTINCT person FROM blank_core.mail_suggestion_people \
                  WHERE suggestion_id = ANY($1::bigint[]) ORDER BY person",
            )
            .bind(&ids)
            .fetch_all(&mut *tx)
            .await
            .context("read who was on the waiting suggestions")?;
            sqlx::query(
                "UPDATE blank_core.mail_suggestions \
                    SET status = 'withdrawn', withdrawn_at = now(), token = NULL, \
                        token_actor = NULL \
                  WHERE id = ANY($1::bigint[]) AND status = 'waiting'",
            )
            .bind(&ids)
            .execute(&mut *tx)
            .await
            .context("drop the waiting suggestions")?;
            tx.commit()
                .await
                .context("commit dropping the waiting suggestions")?;
            Ok(people)
        })
    }
}

/// What storing a suggestion made from email did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MailSuggestionAdded {
    /// It is stored, for these people.
    Added { id: i64, people: Vec<String> },
    /// Nobody who holds every email may make all of its changes.
    Nobody,
    /// The changes would not work, as a trial found.
    BadChanges(String),
}

async fn person_active(db: &Database, login: &str) -> anyhow::Result<bool> {
    if login == "admin" {
        return Ok(true);
    }
    let active: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM blank_core.people \
                         WHERE login = $1 AND left_at IS NULL)",
    )
    .bind(login)
    .fetch_one(db.core())
    .await
    .context("check whether a person is still in the workspace")?;
    Ok(active)
}

async fn holders_of(db: &Database, fingerprints: &[String]) -> anyhow::Result<Vec<String>> {
    sqlx::query_scalar(
        "SELECT person FROM blank_core.mail_messages \
          WHERE fingerprint = ANY ($1::text[]) \
          GROUP BY person \
         HAVING count(DISTINCT fingerprint) = cardinality($1::text[]) \
          ORDER BY person",
    )
    .bind(fingerprints)
    .fetch_all(db.core())
    .await
    .context("read who holds every email")
}

impl Database {
    /// Stores a suggestion made from a conversation, for every person given who still
    /// holds all of its emails and whose own rights let them make all of its changes.
    /// A waiting suggestion sharing any of its emails is replaced in the same step. Gives
    /// the id and the people it is for, or that nobody may make it, or why the changes do
    /// not work. With a time it waits for that once one of them says yes.
    pub fn add_mail_suggestion(
        &self,
        actor: impl Into<String>,
        fingerprints: Vec<String>,
        card: impl Into<String>,
        changes: impl Into<String>,
        people: Vec<String>,
        time: Option<ActionTime>,
    ) -> impl Future<Output = anyhow::Result<MailSuggestionAdded>> + Send + 'static {
        let _actor = actor.into();
        let db = self.clone();
        let fingerprints = clean_fingerprints(fingerprints);
        let card = card.into();
        let changes = changes.into();
        self.run(async move {
            let card_json: Value =
                serde_json::from_str(&card).context("the mail suggestion's card is not JSON")?;
            if !card_json.is_object() {
                anyhow::bail!("the mail suggestion's card must be a JSON object");
            }
            let changes_json: Value = match serde_json::from_str(&changes) {
                Ok(value) => value,
                Err(_) => {
                    return Ok(MailSuggestionAdded::BadChanges(
                        "the row changes are not JSON".to_string(),
                    ));
                }
            };
            if !changes_json.is_array() {
                return Ok(MailSuggestionAdded::BadChanges(
                    "the row changes must be a list".to_string(),
                ));
            }
            if fingerprints.is_empty() {
                return Ok(MailSuggestionAdded::Nobody);
            }
            if let Some(why) = crate::proposals::try_rows_for(&db, "admin", &changes).await? {
                return Ok(MailSuggestionAdded::BadChanges(why));
            }
            let holders = holders_of(&db, &fingerprints).await?;
            let candidates: Vec<String> = if people.is_empty() {
                holders.clone()
            } else {
                let mut seen = HashSet::new();
                people
                    .into_iter()
                    .filter(|person| {
                        holders.iter().any(|holder| holder == person) && seen.insert(person.clone())
                    })
                    .collect()
            };
            let mut allowed = Vec::new();
            for login in candidates {
                if !person_active(&db, &login).await? {
                    continue;
                }
                if crate::proposals::try_rows_for(&db, &login, &changes)
                    .await?
                    .is_none()
                {
                    allowed.push(login);
                }
            }
            if allowed.is_empty() {
                return Ok(MailSuggestionAdded::Nobody);
            }
            let stands = crate::scheduled::stands(&db, time, &changes).await?;
            let mut tx = db
                .core()
                .begin()
                .await
                .context("begin storing the mail suggestion")?;
            sqlx::query(
                "UPDATE blank_core.mail_suggestions \
                    SET status = 'withdrawn', withdrawn_at = now(), token = NULL, \
                        token_actor = NULL \
                  WHERE status = 'waiting' AND fingerprints && $1::text[]",
            )
            .bind(&fingerprints)
            .execute(&mut *tx)
            .await
            .context("replace waiting suggestions on the same conversation")?;
            let id: i64 = sqlx::query_scalar(
                "INSERT INTO blank_core.mail_suggestions \
                        (id, card, changes, fingerprints, run_at, stands) \
                 VALUES (nextval(pg_get_serial_sequence('blank_core.proposals', 'id')), \
                         $1::jsonb, $2::jsonb, $3::text[], to_timestamp($4), $5::jsonb) \
                 RETURNING id",
            )
            .bind(&card)
            .bind(&changes)
            .bind(&fingerprints)
            .bind(time.map(|time| time.at as f64))
            .bind(&stands)
            .fetch_one(&mut *tx)
            .await
            .context("store the mail suggestion")?;
            sqlx::query(
                "INSERT INTO blank_core.mail_suggestion_people (suggestion_id, person) \
                 SELECT $1, unnest($2::text[])",
            )
            .bind(id)
            .bind(&allowed)
            .execute(&mut *tx)
            .await
            .context("store who the mail suggestion is for")?;
            tx.commit()
                .await
                .context("commit storing the mail suggestion")?;
            Ok(MailSuggestionAdded::Added {
                id,
                people: allowed,
            })
        })
    }
}

/// Whether this id belongs to a suggestion made from email. One with a time is its person's own
/// action once they said yes.
pub(crate) async fn is_suggestion(db: &Database, id: i64) -> anyhow::Result<bool> {
    let found: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM blank_core.mail_suggestions WHERE id = $1) \
            AND NOT EXISTS (SELECT 1 FROM blank_core.proposals WHERE id = $1)",
    )
    .bind(id)
    .fetch_one(db.core())
    .await
    .context("look for a mail suggestion")?;
    Ok(found)
}

/// Makes a waiting suggestion with a time a row of this person alone, under the same number.
/// Gives the people it was for, or nobody when there is no such suggestion for this person.
pub(crate) async fn hand_over(db: &Database, id: i64) -> anyhow::Result<Vec<String>> {
    let taken = sqlx::query(
        "WITH taken AS ( \
            UPDATE blank_core.mail_suggestions s SET status = 'withdrawn', withdrawn_at = now() \
             WHERE s.id = $1 AND s.status = 'waiting' AND s.run_at IS NOT NULL \
               AND s.token IS NULL AND blank_core.mail_suggestion_visible(s.id, $2) \
            RETURNING s.id, s.card, s.changes, s.stands, s.run_at, s.created_at) \
         INSERT INTO blank_core.proposals (id, card, changes, stands, run_at, created_at, person) \
         OVERRIDING SYSTEM VALUE \
         SELECT id, card, changes, stands, run_at, created_at, $2 FROM taken",
    )
    .bind(id)
    .bind(db.person())
    .execute(db.core())
    .await
    .context("hand a mail suggestion to the person who says yes")?;
    if taken.rows_affected() == 0 {
        return Ok(Vec::new());
    }
    people_logins(db, id).await
}

/// Adds to rows of one person's Today the email they came from, for those that were a
/// suggestion before, and what each record says now and would become.
pub(crate) async fn add_emails(
    db: &Database,
    viewer: &str,
    items: &mut [TodayItem],
) -> anyhow::Result<()> {
    let ids: Vec<i64> = items.iter().map(|item| item.id).collect();
    let were: Vec<(i64, Vec<String>, String)> = sqlx::query_as(
        "SELECT s.id, s.fingerprints, s.changes::text FROM blank_core.mail_suggestions s \
          WHERE s.id = ANY ($1) \
            AND EXISTS (SELECT 1 FROM blank_core.proposals p WHERE p.id = s.id)",
    )
    .bind(&ids)
    .fetch_all(db.core())
    .await
    .context("read which rows of Today came from an email")?;
    for (id, fingerprints, changes) in were {
        if let Some(item) = items.iter_mut().find(|item| item.id == id) {
            item.email = suggestion_email(db, viewer, &fingerprints).await?;
            item.lines = build_lines(db, &changes).await.unwrap_or_default();
        }
    }
    Ok(())
}

async fn visible_status(db: &Database, id: i64, person: &str) -> anyhow::Result<Option<String>> {
    sqlx::query_scalar(
        "SELECT s.status FROM blank_core.mail_suggestions s \
          WHERE s.id = $1 AND blank_core.mail_suggestion_visible(s.id, $2)",
    )
    .bind(id)
    .bind(person)
    .fetch_optional(db.core())
    .await
    .context("read a mail suggestion this person may see")
}

async fn people_logins(db: &Database, id: i64) -> anyhow::Result<Vec<String>> {
    sqlx::query_scalar(
        "SELECT person FROM blank_core.mail_suggestion_people \
          WHERE suggestion_id = $1 ORDER BY person",
    )
    .bind(id)
    .fetch_all(db.core())
    .await
    .context("read who a mail suggestion is for")
}

fn not_found(id: i64) -> String {
    format!("There is no row with number {id}.")
}

async fn record_suggestion_failure(db: &Database, id: i64, shown: &str) -> anyhow::Result<()> {
    sqlx::query(
        "UPDATE blank_core.mail_suggestions \
            SET status = 'failed', error = $2, decided_at = now(), \
                token = NULL, token_actor = NULL \
          WHERE id = $1 AND status = 'waiting'",
    )
    .bind(id)
    .bind(shown)
    .execute(db.core())
    .await
    .context("record the failed mail suggestion")?;
    Ok(())
}

/// Applies a waiting mail suggestion with the rights of the person saying yes, once.
pub(crate) async fn approve(
    db: &Database,
    id: i64,
    actor: String,
) -> anyhow::Result<crate::DecisionOutcome> {
    use crate::DecisionOutcome;
    let person = db.person().to_string();
    let _guard = db.inner.org_writes.lock().await;
    let status = visible_status(db, id, &person).await?;
    let Some(status) = status else {
        return Ok(DecisionOutcome::failed(not_found(id), vec![person]));
    };
    if status == "approved" {
        let tell = people_logins(db, id).await?;
        return Ok(DecisionOutcome::failed(
            "This suggestion was already approved.".to_string(),
            tell,
        ));
    }
    if status != "waiting" {
        let tell = people_logins(db, id).await?;
        return Ok(DecisionOutcome::failed(
            "This suggestion is no longer waiting.".to_string(),
            tell,
        ));
    }
    let key: Option<(String, String)> = sqlx::query_as(
        "UPDATE blank_core.mail_suggestions \
            SET token = gen_random_uuid(), token_actor = $2 \
          WHERE id = $1 AND status = 'waiting' \
         RETURNING token::text, changes::text",
    )
    .bind(id)
    .bind(&actor)
    .fetch_optional(db.core())
    .await
    .context("issue the mail suggestion's approve key")?;
    let Some((token, changes)) = key else {
        let tell = people_logins(db, id).await?;
        return Ok(DecisionOutcome::failed(
            "This suggestion was already approved.".to_string(),
            tell,
        ));
    };
    let mut conn = db.org().acquire().await.context("take an org connection")?;
    let result: anyhow::Result<Result<(), (String, String)>> = async {
        let mut tx = sqlx::Connection::begin(&mut *conn)
            .await
            .context("begin the approve transaction")?;
        sqlx::query("SET LOCAL statement_timeout = '30s'")
            .execute(&mut *tx)
            .await
            .context("set the approve statement timeout")?;
        let undo: String = match sqlx::query_scalar("SELECT blank.apply_changes($1::jsonb)::text")
            .bind(&changes)
            .fetch_one(&mut *tx)
            .await
        {
            Ok(undo) => undo,
            Err(sqlx::Error::Database(database)) => {
                tx.rollback()
                    .await
                    .context("roll back the refused approve transaction")?;
                let refusal = dry_run::refusal(database.as_ref());
                return Ok(Err((refusal.technical, refusal.for_person)));
            }
            Err(error) => return Err(error).context("apply the mail suggestion's changes"),
        };
        sqlx::query("SELECT blank.mail_suggestion_approved($1, $2::uuid, $3::jsonb)")
            .bind(id)
            .bind(&token)
            .bind(&undo)
            .execute(&mut *tx)
            .await
            .context("record the approved mail suggestion")?;
        tx.commit()
            .await
            .context("commit the approve transaction")?;
        Ok(Ok(()))
    }
    .await;
    crate::close_quietly(conn).await;
    let tell = people_logins(db, id).await?;
    match result? {
        Ok(()) => Ok(DecisionOutcome::done(tell)),
        Err((technical, for_person)) => {
            record_suggestion_failure(db, id, &for_person).await?;
            Ok(DecisionOutcome::failed(technical, tell))
        }
    }
}

async fn record_suggestion_undo_failure(db: &Database, id: i64, shown: &str) -> anyhow::Result<()> {
    sqlx::query(
        "UPDATE blank_core.mail_suggestions \
            SET error = $2, token = NULL, token_actor = NULL \
          WHERE id = $1 AND status = 'approved'",
    )
    .bind(id)
    .bind(shown)
    .execute(db.core())
    .await
    .context("record the failed mail suggestion undo")?;
    Ok(())
}

/// Takes an approved mail suggestion back with the rights of the person asking. Each
/// person on it may do this once.
pub(crate) async fn undo(
    db: &Database,
    id: i64,
    actor: String,
) -> anyhow::Result<crate::DecisionOutcome> {
    use crate::DecisionOutcome;
    let person = db.person().to_string();
    let _guard = db.inner.org_writes.lock().await;
    let Some(status) = visible_status(db, id, &person).await? else {
        return Ok(DecisionOutcome::failed(not_found(id), vec![person]));
    };
    let tell = people_logins(db, id).await?;
    if status != "approved" {
        return Ok(DecisionOutcome::failed(
            "This suggestion is not approved.".to_string(),
            tell,
        ));
    }
    let used: Option<bool> = sqlx::query_scalar(
        "SELECT undone_at IS NOT NULL FROM blank_core.mail_suggestion_people \
          WHERE suggestion_id = $1 AND person = $2",
    )
    .bind(id)
    .bind(&person)
    .fetch_optional(db.core())
    .await
    .context("check whether this person already took the suggestion back")?;
    if used == Some(true) {
        return Ok(DecisionOutcome::failed(
            "This was already taken back once.".to_string(),
            tell,
        ));
    }
    let key: Option<(String, String)> = sqlx::query_as(
        "UPDATE blank_core.mail_suggestions \
            SET token = gen_random_uuid(), token_actor = $2 \
          WHERE id = $1 AND status = 'approved' \
         RETURNING token::text, undo::text",
    )
    .bind(id)
    .bind(&actor)
    .fetch_optional(db.core())
    .await
    .context("issue the mail suggestion's undo key")?;
    let Some((token, undo)) = key else {
        return Ok(DecisionOutcome::failed(
            "This suggestion is not approved.".to_string(),
            tell,
        ));
    };
    let mut conn = db.org().acquire().await.context("take an org connection")?;
    let result: anyhow::Result<Result<(), (String, String)>> = async {
        let mut tx = sqlx::Connection::begin(&mut *conn)
            .await
            .context("begin the undo transaction")?;
        sqlx::query("SET LOCAL statement_timeout = '30s'")
            .execute(&mut *tx)
            .await
            .context("set the undo statement timeout")?;
        match sqlx::query("SELECT blank.apply_changes($1::jsonb)")
            .bind(&undo)
            .execute(&mut *tx)
            .await
        {
            Ok(_) => {}
            Err(sqlx::Error::Database(database)) => {
                tx.rollback()
                    .await
                    .context("roll back the refused undo transaction")?;
                let refusal = dry_run::refusal(database.as_ref());
                return Ok(Err((refusal.technical, refusal.for_person)));
            }
            Err(error) => return Err(error).context("take the mail suggestion's changes back"),
        }
        sqlx::query("SELECT blank.mail_suggestion_undone($1, $2::uuid, $3)")
            .bind(id)
            .bind(&token)
            .bind(&person)
            .execute(&mut *tx)
            .await
            .context("record the undone mail suggestion")?;
        tx.commit().await.context("commit the undo transaction")?;
        Ok(Ok(()))
    }
    .await;
    crate::close_quietly(conn).await;
    match result? {
        Ok(()) => Ok(DecisionOutcome::done(tell)),
        Err((technical, for_person)) => {
            record_suggestion_undo_failure(db, id, &for_person).await?;
            Ok(DecisionOutcome::failed(technical, tell))
        }
    }
}

/// Says no to a waiting mail suggestion for one person. When everybody on it has said no,
/// it is withdrawn. Returns the logins whose windows should read Today again.
pub(crate) async fn withdraw(db: &Database, id: i64) -> anyhow::Result<crate::DecisionOutcome> {
    use crate::DecisionOutcome;
    let person = db.person().to_string();
    let _guard = db.inner.org_writes.lock().await;
    let membership: Option<(String, bool)> = sqlx::query_as(
        "SELECT s.status, mp.declined_at IS NOT NULL \
           FROM blank_core.mail_suggestions s \
           JOIN blank_core.mail_suggestion_people mp \
             ON mp.suggestion_id = s.id AND mp.person = $2 \
          WHERE s.id = $1",
    )
    .bind(id)
    .bind(&person)
    .fetch_optional(db.core())
    .await
    .context("read the person's place on a mail suggestion")?;
    let Some((status, declined)) = membership else {
        return Ok(DecisionOutcome::failed(not_found(id), vec![person]));
    };
    let tell = people_logins(db, id).await?;
    if declined {
        return Ok(DecisionOutcome::failed(
            format!("Row {id} was already withdrawn."),
            tell,
        ));
    }
    if visible_status(db, id, &person).await?.is_none() {
        return Ok(DecisionOutcome::failed(not_found(id), vec![person]));
    }
    match status.as_str() {
        "approved" => {
            return Ok(DecisionOutcome::failed(
                format!("Row {id} is approved. The person undoes approved rows themselves."),
                tell,
            ));
        }
        "withdrawn" => {
            return Ok(DecisionOutcome::failed(
                format!("Row {id} was already withdrawn."),
                tell,
            ));
        }
        "waiting" | "failed" => {}
        _ => {
            return Ok(DecisionOutcome::failed(
                format!("Row {id} cannot be withdrawn."),
                tell,
            ));
        }
    }
    let mut tx = db
        .core()
        .begin()
        .await
        .context("begin withdrawing a mail suggestion for one person")?;
    sqlx::query(
        "UPDATE blank_core.mail_suggestion_people \
            SET declined_at = now() \
          WHERE suggestion_id = $1 AND person = $2 AND declined_at IS NULL",
    )
    .bind(id)
    .bind(&person)
    .execute(&mut *tx)
    .await
    .context("record the person saying no")?;
    let left: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM blank_core.mail_suggestion_people \
          WHERE suggestion_id = $1 AND declined_at IS NULL",
    )
    .bind(id)
    .fetch_one(&mut *tx)
    .await
    .context("count who is still on the suggestion")?;
    if left == 0 {
        sqlx::query(
            "UPDATE blank_core.mail_suggestions \
                SET status = 'withdrawn', withdrawn_at = now(), \
                    token = NULL, token_actor = NULL \
              WHERE id = $1",
        )
        .bind(id)
        .execute(&mut *tx)
        .await
        .context("mark the suggestion withdrawn")?;
    }
    tx.commit()
        .await
        .context("commit withdrawing a mail suggestion")?;
    let tell = people_logins(db, id).await?;
    Ok(DecisionOutcome::done(tell))
}

/// One row a mail suggestion puts on a person's Today, with what sorts it among the
/// other rows.
pub(crate) struct SharedToday {
    pub item: TodayItem,
    pub approved: bool,
    pub decided_micro: Option<i64>,
}

async fn suggestion_email(
    db: &Database,
    viewer: &str,
    fingerprints: &[String],
) -> anyhow::Result<Option<TodayEmail>> {
    let row: Option<(i64, Option<String>, Option<i64>)> = sqlx::query_as(
        "SELECT m.thread_id, \
                (SELECT coalesce(nullif(x.from_name, ''), x.from_address) \
                   FROM blank_core.mail_messages x \
                  WHERE x.person = $1 AND x.thread_id = m.thread_id \
                  ORDER BY x.time DESC, x.id DESC LIMIT 1), \
                (SELECT floor(extract(epoch FROM x.time))::bigint \
                   FROM blank_core.mail_messages x \
                  WHERE x.person = $1 AND x.thread_id = m.thread_id \
                  ORDER BY x.time DESC, x.id DESC LIMIT 1) \
           FROM blank_core.mail_messages m \
          WHERE m.person = $1 AND m.fingerprint = ANY ($2::text[]) \
          ORDER BY m.time DESC, m.id DESC \
          LIMIT 1",
    )
    .bind(viewer)
    .bind(fingerprints)
    .fetch_optional(db.core())
    .await
    .context("read the thread a mail suggestion came from")?;
    Ok(row.and_then(|(thread, from, time)| {
        Some(TodayEmail {
            thread,
            from: from?,
            time: time?,
        })
    }))
}

/// The mail suggestions on one person's Today: waiting, or decided today. Widened when
/// the person still holds every email, and with the viewer's own thread and newest email.
type TodaySuggestionRow = (
    i64,
    String,
    String,
    String,
    String,
    bool,
    i64,
    Option<String>,
    Option<String>,
    Option<bool>,
    Option<i64>,
    Option<String>,
    Option<i64>,
    Vec<String>,
    String,
    Option<i64>,
);

const TODAY_SUGGESTION_COLUMNS: &str = "\
    s.id, s.status, s.card::text, \
    to_char(s.created_at, 'FMHH12:MI am'), to_char(s.created_at, 'Mon FMDD'), \
    s.created_at::date = current_date, floor(extract(epoch FROM now() - s.created_at))::bigint, \
    to_char(s.decided_at, 'FMHH12:MI am'), to_char(s.decided_at, 'Mon FMDD'), \
    s.decided_at::date = current_date, floor(extract(epoch FROM now() - s.decided_at))::bigint, \
    s.error, (extract(epoch FROM s.decided_at) * 1000000)::bigint, \
    s.fingerprints, s.changes::text, floor(extract(epoch FROM s.run_at))::bigint";

async fn prepare_today(
    db: &Database,
    viewer: &str,
    row: TodaySuggestionRow,
) -> anyhow::Result<Option<SharedToday>> {
    let (
        id,
        status,
        card,
        prepared_clock,
        prepared_day,
        prepared_today,
        prepared_seconds_ago,
        decided_clock,
        decided_day,
        decided_today,
        decided_seconds_ago,
        error,
        decided_micro,
        fingerprints,
        changes,
        at,
    ) = row;
    let state = match MailSuggestionStatus::from_db(&status)? {
        MailSuggestionStatus::Withdrawn => return Ok(None),
        MailSuggestionStatus::Waiting => ItemState::Waiting,
        MailSuggestionStatus::Approved => ItemState::Approved,
        MailSuggestionStatus::Failed => ItemState::Failed,
    };
    let decided = match (
        decided_clock,
        decided_day,
        decided_today,
        decided_seconds_ago,
    ) {
        (Some(clock), Some(day), Some(today), Some(seconds_ago)) => Some(Moment {
            clock,
            day,
            today,
            seconds_ago,
        }),
        _ => None,
    };
    let prepared = Moment {
        clock: prepared_clock,
        day: prepared_day,
        today: prepared_today,
        seconds_ago: prepared_seconds_ago,
    };
    let mut item = TodayItem::from_card(
        id,
        state,
        &card,
        &prepared,
        decided.as_ref(),
        error.as_deref(),
    );
    item.email = suggestion_email(db, viewer, &fingerprints).await?;
    item.lines = build_lines(db, &changes).await.unwrap_or_default();
    item.at = at;
    Ok(Some(SharedToday {
        approved: state == ItemState::Approved,
        decided_micro,
        item,
    }))
}

pub(crate) async fn today_items(db: &Database, viewer: &str) -> anyhow::Result<Vec<SharedToday>> {
    let sql = format!(
        "SELECT {TODAY_SUGGESTION_COLUMNS} \
           FROM blank_core.mail_suggestions s \
           JOIN blank_core.mail_suggestion_people mp \
             ON mp.suggestion_id = s.id AND mp.person = $1 \
          WHERE mp.declined_at IS NULL \
            AND s.status <> 'withdrawn' \
            AND (s.status = 'waiting' OR s.decided_at::date = current_date) \
            AND blank_core.mail_suggestion_visible(s.id, $1)"
    );
    let rows: Vec<TodaySuggestionRow> = sqlx::query_as(sqlx::AssertSqlSafe(sql))
        .bind(viewer)
        .fetch_all(db.core())
        .await
        .context("read the mail suggestions on Today")?;
    let mut out = Vec::new();
    for row in rows {
        if let Some(shared) = prepare_today(db, viewer, row).await? {
            out.push(shared);
        }
    }
    Ok(out)
}

/// The today row a thread has for this person, when one is waiting or approved today.
pub(crate) async fn item_of_thread(
    db: &Database,
    viewer: &str,
    thread: i64,
) -> anyhow::Result<Option<TodayItem>> {
    let sql = format!(
        "SELECT {TODAY_SUGGESTION_COLUMNS} \
           FROM blank_core.mail_suggestions s \
           JOIN blank_core.mail_suggestion_people mp \
             ON mp.suggestion_id = s.id AND mp.person = $1 \
          WHERE mp.declined_at IS NULL \
            AND s.status <> 'withdrawn' \
            AND (s.status = 'waiting' OR s.decided_at::date = current_date) \
            AND blank_core.mail_suggestion_visible(s.id, $1) \
            AND EXISTS (SELECT 1 FROM blank_core.mail_messages m \
                         WHERE m.person = $1 AND m.thread_id = $2 \
                           AND m.fingerprint = ANY (s.fingerprints)) \
          ORDER BY (s.status = 'waiting') DESC, s.decided_at DESC NULLS LAST, s.id DESC \
          LIMIT 1"
    );
    let row: Option<TodaySuggestionRow> = sqlx::query_as(sqlx::AssertSqlSafe(sql))
        .bind(viewer)
        .bind(thread)
        .fetch_optional(db.core())
        .await
        .context("read the suggestion beside a thread")?;
    match row {
        Some(row) => Ok(prepare_today(db, viewer, row)
            .await?
            .map(|shared| shared.item)),
        None => Ok(None),
    }
}

fn quote_ident(name: &str) -> String {
    format!("\"{}\"", name.replace('"', "\"\""))
}

fn scalar_text(value: &Value) -> String {
    match value {
        Value::Null => String::new(),
        Value::Bool(true) => "Yes".to_string(),
        Value::Bool(false) => "No".to_string(),
        Value::String(text) => text.clone(),
        Value::Number(number) => number.to_string(),
        Value::Array(items) => items.iter().map(scalar_text).collect::<Vec<_>>().join(", "),
        Value::Object(_) => String::new(),
    }
}

fn pretty_column(column: &str) -> String {
    let mut out = String::new();
    for (index, word) in column
        .split('_')
        .filter(|word| !word.is_empty())
        .enumerate()
    {
        if index > 0 {
            out.push(' ');
        }
        let mut chars = word.chars();
        if let Some(first) = chars.next() {
            out.push(first.to_ascii_uppercase());
            out.extend(chars);
        }
    }
    if out.is_empty() {
        column.to_string()
    } else {
        out
    }
}

fn resolve_ref(value: &Value, named: &HashMap<String, Value>) -> Option<Value> {
    let Some(reference) = value.get("$ref").and_then(Value::as_str) else {
        return Some(value.clone());
    };
    let (label, column) = reference.split_once('.')?;
    named.get(label)?.get(column).cloned()
}

fn key_text(key: &serde_json::Map<String, Value>) -> String {
    key.values().map(scalar_text).collect::<Vec<_>>().join(" ")
}

struct ListView {
    id: String,
    shape: Vec<(String, bool, Option<String>)>,
    key_map: HashMap<String, String>,
    edits: HashMap<String, String>,
}

async fn table_pk(conn: &mut PgConnection, table: &str) -> Option<Vec<String>> {
    sqlx::query_scalar(
        "SELECT a.attname::text FROM pg_class c \
           JOIN pg_index i ON i.indrelid = c.oid AND i.indisprimary \
           CROSS JOIN LATERAL unnest(i.indkey::smallint[]) WITH ORDINALITY AS k(attnum, ord) \
           JOIN pg_attribute a ON a.attrelid = i.indrelid AND a.attnum = k.attnum \
          WHERE c.relnamespace = 'org'::regnamespace AND c.relname = $1 \
            AND c.relkind IN ('r', 'p') ORDER BY k.ord",
    )
    .bind(table)
    .fetch_all(&mut *conn)
    .await
    .ok()
}

/// The list a table's rows are shown in, when the viewer may open it.
async fn list_for_table(
    conn: &mut PgConnection,
    table: &str,
    pk: &[String],
) -> anyhow::Result<Option<ListView>> {
    let views: Vec<(String, Option<String>)> = sqlx::query_as(
        "SELECT relname::text, obj_description(oid, 'pg_class') FROM pg_class \
          WHERE relnamespace = 'org'::regnamespace AND relkind IN ('r', 'p', 'v', 'm') \
            AND (has_table_privilege(oid, 'SELECT') \
                 OR has_any_column_privilege(oid, 'SELECT')) \
          ORDER BY relname",
    )
    .fetch_all(&mut *conn)
    .await
    .context("read the workspace's lists")?;
    for (id, comment) in views {
        let Some(comment) = comment else { continue };
        let Ok(doc) = serde_json::from_str::<Value>(&comment) else {
            continue;
        };
        let Some(list) = doc.get("list") else {
            continue;
        };
        let Some(rows) = list.get("rows") else {
            continue;
        };
        if rows.get("table").and_then(Value::as_str) != Some(table) {
            continue;
        }
        let mut key_map = HashMap::new();
        if let Some(keys) = rows.get("key").and_then(Value::as_object) {
            for (table_column, view_column) in keys {
                if let Some(view_column) = view_column.as_str() {
                    key_map.insert(table_column.clone(), view_column.to_string());
                }
            }
        }
        if pk.iter().any(|column| !key_map.contains_key(column)) {
            continue;
        }
        let shape: Vec<(String, bool, Option<String>)> = sqlx::query_as(
            "SELECT s.name, s.shown, blank.list_cell_expr($1, s.name) \
               FROM blank.list_shape($1) s ORDER BY s.place",
        )
        .bind(&id)
        .fetch_all(&mut *conn)
        .await
        .context("read a list's columns")?;
        if shape.is_empty() {
            continue;
        }
        let mut edits = HashMap::new();
        if let Some(edit) = list.get("edit").and_then(Value::as_object) {
            for (view_column, value) in edit {
                let column = value
                    .as_str()
                    .or_else(|| value.get("column").and_then(Value::as_str));
                if let Some(column) = column {
                    edits.insert(column.to_string(), view_column.clone());
                }
            }
        }
        return Ok(Some(ListView {
            id,
            shape,
            key_map,
            edits,
        }));
    }
    Ok(None)
}

/// One row as the list shows it, each shown column already written ready to read.
async fn read_list_row(
    conn: &mut PgConnection,
    list: &ListView,
    pk: &[String],
    key: &serde_json::Map<String, Value>,
) -> Option<HashMap<String, String>> {
    let mut where_parts = Vec::new();
    let mut binds = Vec::new();
    for column in pk {
        let view_column = list.key_map.get(column)?;
        let value = key.get(column)?;
        binds.push(scalar_text(value));
        where_parts.push(format!(
            "t.{}::text = ${}",
            quote_ident(view_column),
            binds.len()
        ));
    }
    let mut selects = Vec::new();
    let mut names = Vec::new();
    for (name, _, expr) in &list.shape {
        let Some(expr) = expr else { continue };
        selects.push(format!("({expr})::text"));
        names.push(name.clone());
    }
    if selects.is_empty() {
        return None;
    }
    let sql = format!(
        "SELECT {} FROM org.{} t WHERE {} LIMIT 1",
        selects.join(", "),
        quote_ident(&list.id),
        where_parts.join(" AND ")
    );
    let mut query = sqlx::query(sqlx::AssertSqlSafe(sql));
    for value in binds {
        query = query.bind(value);
    }
    let row = query.fetch_optional(&mut *conn).await.ok()??;
    use sqlx::Row;
    let mut values = HashMap::new();
    for (index, name) in names.into_iter().enumerate() {
        let value: Option<String> = row.try_get(index).ok().flatten();
        values.insert(name, value.unwrap_or_default());
    }
    Some(values)
}

/// Reads the row a change speaks of with the viewer's own rights, as it stands now.
async fn read_row(
    conn: &mut PgConnection,
    table: &str,
    key: &serde_json::Map<String, Value>,
) -> Option<Value> {
    let pk = table_pk(&mut *conn, table).await?;
    let mut where_parts = Vec::new();
    let mut binds = Vec::new();
    for column in pk {
        let value = key.get(&column)?;
        binds.push(scalar_text(value));
        where_parts.push(format!(
            "t.{}::text = ${}",
            quote_ident(&column),
            binds.len()
        ));
    }
    if where_parts.is_empty() {
        return None;
    }
    let sql = format!(
        "SELECT to_jsonb(t) FROM org.{} t WHERE {} LIMIT 1",
        quote_ident(table),
        where_parts.join(" AND ")
    );
    let mut query = sqlx::query_scalar(sqlx::AssertSqlSafe(sql));
    for value in binds {
        query = query.bind(value);
    }
    query.fetch_optional(&mut *conn).await.ok()?
}

/// A value as a person reads it: a link shows the name of the row it points to.
async fn value_text(conn: &mut PgConnection, table: &str, column: &str, value: &Value) -> String {
    if matches!(value, Value::Null | Value::Object(_) | Value::Array(_)) {
        return scalar_text(value);
    }
    if let Ok(Some(target)) = crate::edits::link_target(&mut *conn, table, column, None).await {
        let sql = format!(
            "SELECT coalesce(t.{}::text, '') FROM org.{} t \
              WHERE to_jsonb(t.{}) = $1::jsonb LIMIT 1",
            quote_ident(&target.label_column),
            quote_ident(&target.table),
            quote_ident(&target.key_column)
        );
        if let Ok(Some(label)) = sqlx::query_scalar::<_, String>(sqlx::AssertSqlSafe(sql))
            .bind(value.to_string())
            .fetch_optional(&mut *conn)
            .await
        {
            return label;
        }
    }
    scalar_text(value)
}

fn record_of(row: Option<&Value>, key: &serde_json::Map<String, Value>) -> String {
    if let Some(row) = row.and_then(Value::as_object) {
        if let Some(text) = row
            .values()
            .filter_map(|value| match value {
                Value::String(text) if !text.is_empty() => Some(text.clone()),
                _ => None,
            })
            .next()
        {
            return text;
        }
        if let Some(value) = row.values().find(|value| !value.is_null()) {
            let text = scalar_text(value);
            if !text.is_empty() {
                return text;
            }
        }
    }
    key_text(key)
}

async fn build_lines(db: &Database, changes: &str) -> anyhow::Result<Vec<TodayLine>> {
    let Ok(Value::Array(changes)) = serde_json::from_str::<Value>(changes) else {
        return Ok(Vec::new());
    };
    crate::lists::read_only(db, async |conn| {
        let mut lines = Vec::new();
        let mut named: HashMap<String, Value> = HashMap::new();
        for change in changes {
            let Some(object) = change.as_object() else {
                continue;
            };
            let Some(table) = object.get("table").and_then(Value::as_str) else {
                continue;
            };
            let op = object.get("op").and_then(Value::as_str).unwrap_or("");
            let pk = table_pk(&mut *conn, table).await.unwrap_or_default();
            let list = if pk.is_empty() {
                None
            } else {
                list_for_table(&mut *conn, table, &pk).await?
            };
            let label_of = |column: &str| {
                list.as_ref()
                    .and_then(|list| list.edits.get(column).cloned())
                    .unwrap_or_else(|| pretty_column(column))
            };
            if op == "insert" {
                let Some(row) = object.get("row").and_then(Value::as_object) else {
                    continue;
                };
                if let Some(name) = object.get("as").and_then(Value::as_str) {
                    named.insert(name.to_string(), Value::Object(row.clone()));
                }
                let filled: Vec<(String, Value)> = row
                    .iter()
                    .filter_map(|(column, raw)| Some((column.clone(), resolve_ref(raw, &named)?)))
                    .collect();
                let record = list
                    .as_ref()
                    .and_then(|list| {
                        list.shape.iter().filter(|(_, shown, _)| *shown).find_map(
                            |(view_column, _, _)| {
                                let column = list
                                    .edits
                                    .iter()
                                    .find(|(_, label)| *label == view_column)?
                                    .0;
                                let value = filled
                                    .iter()
                                    .find(|(name, _)| name == column)
                                    .map(|(_, value)| value)?;
                                let text = scalar_text(value);
                                (!text.is_empty()).then_some(text)
                            },
                        )
                    })
                    .or_else(|| {
                        filled
                            .iter()
                            .filter_map(|(_, value)| match value {
                                Value::String(text) if !text.is_empty() => Some(text.clone()),
                                _ => None,
                            })
                            .next()
                    })
                    .or_else(|| filled.first().map(|(_, value)| scalar_text(value)))
                    .unwrap_or_default();
                for (column, value) in filled {
                    let then = value_text(&mut *conn, table, &column, &value).await;
                    lines.push(TodayLine {
                        record: record.clone(),
                        field: label_of(&column),
                        now: String::new(),
                        then,
                    });
                }
                continue;
            }
            let Some(key) = object.get("key").and_then(Value::as_object) else {
                continue;
            };
            let list_row = match &list {
                Some(list) if pk.iter().all(|column| key.contains_key(column)) => {
                    read_list_row(&mut *conn, list, &pk, key).await
                }
                _ => None,
            };
            let row = if list_row.is_some() {
                None
            } else {
                read_row(&mut *conn, table, key).await
            };
            let record = list_row
                .as_ref()
                .zip(list.as_ref())
                .and_then(|(row, list)| {
                    list.shape
                        .iter()
                        .filter(|(_, shown, _)| *shown)
                        .find_map(|(name, _, _)| {
                            let text = row.get(name).cloned().unwrap_or_default();
                            (!text.is_empty()).then_some(text)
                        })
                })
                .unwrap_or_else(|| record_of(row.as_ref(), key));
            if op == "delete" {
                lines.push(TodayLine {
                    record: record.clone(),
                    field: String::new(),
                    now: record.clone(),
                    then: String::new(),
                });
                continue;
            }
            if op != "update" {
                continue;
            }
            let Some(set) = object.get("set").and_then(Value::as_object) else {
                continue;
            };
            for (column, raw) in set {
                let Some(value) = resolve_ref(raw, &named) else {
                    continue;
                };
                lines.push(TodayLine {
                    record: record.clone(),
                    field: label_of(column),
                    now: list_row
                        .as_ref()
                        .zip(list.as_ref())
                        .and_then(|(row, list)| {
                            let view_column = list.edits.get(column)?;
                            row.get(view_column).cloned()
                        })
                        .or_else(|| {
                            row.as_ref()
                                .and_then(|row| row.get(column))
                                .map(scalar_text)
                        })
                        .unwrap_or_default(),
                    then: scalar_text(&value),
                });
            }
        }
        Ok(lines)
    })
    .await
}
