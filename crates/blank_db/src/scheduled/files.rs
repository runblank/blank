//! What the workspace keeps of edits to a file with a time. The files themselves are the
//! server's to read and write.

use std::future::Future;

use anyhow::Context;

use super::{DueAction, note};
use crate::{Database, DecisionOutcome};

/// An edit to a file that is being taken back. Whoever took it ends it, and nobody else.
pub struct FileBack {
    pub id: i64,
    /// The edit, as JSON text (an object).
    pub file: String,
    key: String,
}

/// The other edits that wait and were prepared on what the file held before: they start from
/// what it holds now, so that several edits to one file all run.
const FOLLOW: &str = "UPDATE blank_core.proposals p \
    SET file = jsonb_set(p.file, '{hash}', to_jsonb(done.now_held)) \
   FROM done \
  WHERE p.id <> done.id AND p.file->>'path' = done.path AND p.file->>'hash' = done.held \
    AND (p.status IN ('waiting', 'scheduled') OR (p.status = 'failed' AND p.again))";

impl Database {
    /// Keeps how far an action is, as JSON text (an object).
    pub fn action_moved_on(
        &self,
        due: &DueAction,
        progress: String,
    ) -> impl Future<Output = anyhow::Result<()>> + Send + 'static {
        let db = self.clone();
        let (id, key) = (due.id, due.key.clone());
        self.run(async move {
            sqlx::query(
                "UPDATE blank_core.proposals SET progress = $3::jsonb \
                  WHERE id = $1 AND token = $2::uuid AND status = 'scheduled'",
            )
            .bind(id)
            .bind(&key)
            .bind(&progress)
            .execute(db.core())
            .await
            .context("keep how far an action is")?;
            Ok(())
        })
    }

    /// Keeps that the edit of a due action is in the file, which holds `after` now.
    pub fn file_written(
        &self,
        due: &DueAction,
        after: String,
    ) -> impl Future<Output = anyhow::Result<DecisionOutcome>> + Send + 'static {
        let db = self.clone();
        let (id, key, person) = (due.id, due.key.clone(), due.person.clone());
        self.run(async move {
            sqlx::query(sqlx::AssertSqlSafe(format!(
                "WITH done AS ( \
                    UPDATE blank_core.proposals \
                       SET status = 'approved', error = NULL, again = false, \
                           token = NULL, token_actor = NULL, \
                           decided_at = date_trunc('second', now()), \
                           file = file || jsonb_build_object('after', $3) \
                     WHERE id = $1 AND token = $2::uuid AND status = 'scheduled' \
                    RETURNING id, file->>'path' AS path, file->>'hash' AS held, $3 AS now_held) \
                 {FOLLOW}"
            )))
            .bind(id)
            .bind(&key)
            .bind(&after)
            .execute(db.core())
            .await
            .context("keep that a file was edited")?;
            note(&db, &person, "proposal.approved", id, None).await?;
            Ok(DecisionOutcome::done(vec![person]))
        })
    }

    /// Takes an edit to a file that is to be taken back. `None` when the row is none, or was
    /// decided before.
    pub fn take_file_back(
        &self,
        id: i64,
    ) -> impl Future<Output = anyhow::Result<Option<FileBack>>> + Send + 'static {
        let db = self.clone();
        self.run(async move {
            let taken: Option<(String, String)> = sqlx::query_as(
                "UPDATE blank_core.proposals SET token = gen_random_uuid(), token_actor = person \
                  WHERE id = $1 AND person = $2 AND status = 'approved' \
                    AND file IS NOT NULL AND token IS NULL \
                  RETURNING file::text, token::text",
            )
            .bind(id)
            .bind(db.person())
            .fetch_optional(db.core())
            .await
            .context("take an edit to a file back")?;
            Ok(taken.map(|(file, key)| FileBack { id, file, key }))
        })
    }

    /// Keeps how taking an edit back went: the row waits on Today again, or stays done with
    /// the reason `refused`.
    pub fn file_taken_back(
        &self,
        back: FileBack,
        refused: Option<String>,
    ) -> impl Future<Output = anyhow::Result<DecisionOutcome>> + Send + 'static {
        let db = self.clone();
        self.run(async move {
            let FileBack { id, key, .. } = back;
            let person = db.person().to_string();
            if let Some(why) = refused {
                sqlx::query(
                    "UPDATE blank_core.proposals SET error = $3, token = NULL, token_actor = NULL \
                      WHERE id = $1 AND token = $2::uuid",
                )
                .bind(id)
                .bind(&key)
                .bind(&why)
                .execute(db.core())
                .await
                .context("keep why a file was not taken back")?;
                note(&db, &person, "proposal.undo_failed", id, Some(&why)).await?;
                return Ok(DecisionOutcome::failed(why, vec![person]));
            }
            sqlx::query(sqlx::AssertSqlSafe(format!(
                "WITH taken AS ( \
                    SELECT id, file FROM blank_core.proposals \
                     WHERE id = $1 AND token = $2::uuid AND status = 'approved' FOR UPDATE \
                 ), done AS ( \
                    UPDATE blank_core.proposals p \
                       SET status = 'waiting', error = NULL, token = NULL, token_actor = NULL, \
                           decided_at = NULL, started_at = NULL, progress = NULL, \
                           file = p.file - 'after' \
                      FROM taken WHERE p.id = taken.id \
                    RETURNING p.id, p.file->>'path' AS path, taken.file->>'after' AS held, \
                              taken.file->>'hash' AS now_held) \
                 {FOLLOW}"
            )))
            .bind(id)
            .bind(&key)
            .execute(db.core())
            .await
            .context("keep that an edit to a file was taken back")?;
            note(&db, &person, "proposal.undone", id, None).await?;
            Ok(DecisionOutcome::done(vec![person]))
        })
    }

    /// Which of these actions edited a file in the last 30 days and weren't taken back.
    pub fn files_to_keep(
        &self,
        ids: Vec<i64>,
    ) -> impl Future<Output = anyhow::Result<Vec<i64>>> + Send + 'static {
        let db = self.clone();
        self.run(async move {
            sqlx::query_scalar(
                "SELECT id FROM blank_core.proposals \
                  WHERE id = ANY($1) AND file IS NOT NULL AND status IN ('approved', 'scheduled') \
                    AND coalesce(decided_at, now()) > now() - interval '30 days'",
            )
            .bind(ids)
            .fetch_all(db.core())
            .await
            .context("read which files from before are still needed")
        })
    }
}
