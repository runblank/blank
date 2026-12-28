//! Suggestions made from email that belong to several people at once.

use crate::Database;
use anyhow::Context;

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
