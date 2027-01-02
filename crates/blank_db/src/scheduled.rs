//! Actions with a time: rows of Today that wait for it once a person approved them, and then
//! run by themselves. Every change of where one stands is a single step that says what it must
//! find, so that nothing runs twice when two things happen at once.

use std::future::Future;

use anyhow::Context;

use crate::{Database, DecisionOutcome, Outcome, audit, proposals::ProposalStatus};

/// Why an action ended that the person stopped.
pub(crate) const STOPPED: &str = "You stopped it.";

/// Says that a running action should stop. It holds `true` once somebody asked.
pub type Stop = tokio::sync::watch::Receiver<bool>;

/// Waits until somebody asks to stop, which may be never.
pub(crate) async fn asked_to_stop(stop: Option<Stop>) {
    if let Some(mut stop) = stop
        && stop.wait_for(|asked| *asked).await.is_ok()
    {
        return;
    }
    std::future::pending().await
}

/// When an action should run, and the request it was prepared in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ActionTime {
    /// In seconds since 1970.
    pub at: i64,
    /// The turn's id.
    pub turn: Option<i64>,
}

/// What a yes to a row did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ActionAgreed {
    /// The row has no time: it is approved as any other.
    NoTime,
    /// It waits for its time, which is still to come.
    Waits(i64),
    /// Its time has come: it runs now.
    Due,
    /// It was decided before, or it runs already.
    Decided,
}

/// What a row that runs says to whoever wants to change it.
pub(crate) fn runs_now(id: i64) -> String {
    format!("Row {id} is running now.")
}

/// What the rows that these changes touch hold now, as JSON text. An empty list for a row
/// without a time, which is checked as its changes say themselves.
pub(crate) async fn stands(
    db: &Database,
    time: Option<ActionTime>,
    changes: &str,
) -> anyhow::Result<String> {
    if time.is_none() {
        return Ok("[]".to_string());
    }
    sqlx::query_scalar("SELECT blank.rows_stand($1::jsonb)::text")
        .bind(changes)
        .fetch_one(db.org())
        .await
        .context("read what an action's rows hold")
}

impl Database {
    /// A person says yes to a row. One with a time waits for it from now on, also when it
    /// couldn't be done before and trying again can help.
    pub fn agree_to_action(
        &self,
        id: i64,
    ) -> impl Future<Output = anyhow::Result<ActionAgreed>> + Send + 'static {
        let db = self.clone();
        self.run(async move {
            let agreed: Option<(i64, bool)> = sqlx::query_as(
                "UPDATE blank_core.proposals \
                    SET status = 'scheduled', agreed_at = date_trunc('second', now()), \
                        run_at = CASE status WHEN 'failed' THEN date_trunc('second', now()) ELSE run_at END, \
                        started_at = NULL, decided_at = NULL, progress = NULL, error = NULL, again = false \
                  WHERE id = $1 AND person = $2 AND run_at IS NOT NULL AND token IS NULL \
                    AND (status = 'waiting' OR (status = 'failed' AND again)) \
                  RETURNING floor(extract(epoch FROM run_at))::bigint, run_at <= now()",
            )
            .bind(id)
            .bind(db.person())
            .fetch_optional(db.core())
            .await
            .context("say yes to an action with a time")?;
            if let Some((at, due)) = agreed {
                let person = db.person().to_string();
                note(&db, &person, "proposal.scheduled", id, None).await?;
                return Ok(if due {
                    ActionAgreed::Due
                } else {
                    ActionAgreed::Waits(at)
                });
            }
            let timed: Option<bool> = sqlx::query_scalar(
                "SELECT run_at IS NOT NULL FROM blank_core.proposals WHERE id = $1 AND person = $2",
            )
            .bind(id)
            .bind(db.person())
            .fetch_optional(db.core())
            .await
            .context("ask whether a row has a time")?;
            Ok(match timed {
                Some(true) => ActionAgreed::Decided,
                _ => ActionAgreed::NoTime,
            })
        })
    }

    /// Takes the yes to an action back that still waits for its time. It is on Today again.
    /// Gives whether there was one.
    pub fn disagree_to_action(
        &self,
        id: i64,
    ) -> impl Future<Output = anyhow::Result<bool>> + Send + 'static {
        let db = self.clone();
        self.run(async move {
            let done = sqlx::query(
                "UPDATE blank_core.proposals SET status = 'waiting', agreed_at = NULL \
                  WHERE id = $1 AND person = $2 AND status = 'scheduled' AND token IS NULL",
            )
            .bind(id)
            .bind(db.person())
            .execute(db.core())
            .await
            .context("take the yes to an action back")?;
            Ok(done.rows_affected() > 0)
        })
    }

    /// Moves an action that waits for its time, or for a yes, to another one.
    pub fn move_action(
        &self,
        id: i64,
        at: i64,
    ) -> impl Future<Output = anyhow::Result<DecisionOutcome>> + Send + 'static {
        let db = self.clone();
        self.run(async move {
            let moved = sqlx::query(
                "UPDATE blank_core.proposals SET run_at = to_timestamp($3) \
                  WHERE id = $1 AND person = $2 AND run_at IS NOT NULL AND token IS NULL \
                    AND status IN ('waiting', 'scheduled')",
            )
            .bind(id)
            .bind(db.person())
            .bind(at as f64)
            .execute(db.core())
            .await
            .context("move an action")?;
            changed(&db, id, moved.rows_affected(), "proposal.moved").await
        })
    }

    /// Lets an action run now: one that waits for its time, one that couldn't be done and can
    /// be tried again, or one that was taken back after it ran.
    pub fn run_action_now(
        &self,
        id: i64,
    ) -> impl Future<Output = anyhow::Result<DecisionOutcome>> + Send + 'static {
        let db = self.clone();
        self.run(async move {
            let due = sqlx::query(
                "UPDATE blank_core.proposals \
                    SET status = 'scheduled', run_at = date_trunc('second', now()), \
                        started_at = NULL, decided_at = NULL, progress = NULL, error = NULL, again = false \
                  WHERE id = $1 AND person = $2 AND run_at IS NOT NULL AND token IS NULL \
                    AND agreed_at IS NOT NULL \
                    AND (status IN ('waiting', 'scheduled') OR (status = 'failed' AND again))",
            )
            .bind(id)
            .bind(db.person())
            .execute(db.core())
            .await
            .context("let an action run now")?;
            changed(&db, id, due.rows_affected(), "proposal.run_now").await
        })
    }

    /// Takes a cancel back: the action waits for its time again.
    pub fn put_action_back(
        &self,
        id: i64,
    ) -> impl Future<Output = anyhow::Result<DecisionOutcome>> + Send + 'static {
        let db = self.clone();
        self.run(async move {
            let back = sqlx::query(
                "UPDATE blank_core.proposals SET status = 'scheduled', withdrawn_at = NULL \
                  WHERE id = $1 AND person = $2 AND status = 'withdrawn' \
                    AND run_at IS NOT NULL AND agreed_at IS NOT NULL",
            )
            .bind(id)
            .bind(db.person())
            .execute(db.core())
            .await
            .context("take the cancel of an action back")?;
            changed(&db, id, back.rows_affected(), "proposal.put_back").await
        })
    }
}

/// Writes a line about an action into the audit log.
async fn note(
    db: &Database,
    actor: &str,
    action: &str,
    id: i64,
    why: Option<&str>,
) -> anyhow::Result<()> {
    let mut conn = db.core().acquire().await.context("take a connection")?;
    audit::record(&mut conn, actor, action, &format!("proposal:{id}"), why).await
}

/// The answer about an action that was to be changed: done, or what stands in the way.
async fn changed(
    db: &Database,
    id: i64,
    rows: u64,
    action: &str,
) -> anyhow::Result<DecisionOutcome> {
    let person = db.person().to_string();
    if rows > 0 {
        note(db, &person, action, id, None).await?;
        return Ok(DecisionOutcome::done(vec![person]));
    }
    let stands: Option<(String, bool, bool)> = sqlx::query_as(
        "SELECT status, token IS NOT NULL, run_at IS NOT NULL \
           FROM blank_core.proposals WHERE id = $1 AND person = $2",
    )
    .bind(id)
    .bind(db.person())
    .fetch_optional(db.core())
    .await
    .context("read where an action stands")?;
    let why = match stands {
        None => format!("There is no row with number {id}."),
        Some((_, _, false)) => format!("Row {id} has no time."),
        Some((status, running, true)) => match ProposalStatus::from_db(&status)? {
            ProposalStatus::Scheduled if running => runs_now(id),
            ProposalStatus::Withdrawn => format!("Row {id} was already withdrawn."),
            _ => format!("Row {id} is no longer waiting for its time."),
        },
    };
    Ok(DecisionOutcome {
        outcome: Outcome::Failed(why),
        tell: vec![person],
    })
}
