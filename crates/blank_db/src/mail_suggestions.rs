//! Suggestions made from email that belong to several people at once.

use crate::Database;
use anyhow::Context;
use serde_json::Value;
use std::collections::HashSet;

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
    /// not work.
    pub fn add_mail_suggestion(
        &self,
        actor: impl Into<String>,
        fingerprints: Vec<String>,
        card: impl Into<String>,
        changes: impl Into<String>,
        people: Vec<String>,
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
                "INSERT INTO blank_core.mail_suggestions (id, card, changes, fingerprints) \
                 VALUES (nextval(pg_get_serial_sequence('blank_core.proposals', 'id')), \
                         $1::jsonb, $2::jsonb, $3::text[]) \
                 RETURNING id",
            )
            .bind(&card)
            .bind(&changes)
            .bind(&fingerprints)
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
