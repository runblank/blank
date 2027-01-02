//! The functions of WhatsApp that wait for a yes on Today. The server runs them: here the row
//! is kept, taken while its function runs, and told how it went.

use std::future::Future;

use anyhow::Context;
use blank_core::PLAIN_REFUSAL_PREFIX;

use crate::{ActionTime, Database, DecisionOutcome, audit};

/// What a person decides about a row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WhatsAppDecision {
    Approve,
    Undo,
}

/// What is there when a person decides about a row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WhatsAppWaiting {
    /// The row stands for no function of WhatsApp.
    Other,
    /// It was decided before, or its function runs just now.
    Decided,
    /// The function, as JSON text. Nobody else gets it until
    /// [`Database::whatsapp_decided`] is told how it went.
    Taken(String),
}

/// Why a function that waited was not carried out.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WhatsAppRefused {
    /// In the words of the function.
    Because(String),
    /// What the row says is no longer how things are.
    OutOfDate,
}

impl WhatsAppRefused {
    fn why(&self) -> &str {
        match self {
            Self::Because(why) => why,
            Self::OutOfDate => "what the row says has changed since",
        }
    }

    /// The reason as a row keeps it. The function's own words are marked, so that they are
    /// shown as they are.
    pub fn kept(&self) -> String {
        match self {
            Self::Because(why) => format!("{PLAIN_REFUSAL_PREFIX}{why}"),
            Self::OutOfDate => self.why().to_string(),
        }
    }
}

impl Database {
    /// Puts a function on the person's Today. `card` is what the row says and `function` what
    /// approving runs, both as JSON text (objects). With a time it waits for that once it is
    /// approved. Gives the row's number.
    pub fn add_whatsapp_waiting(
        &self,
        actor: impl Into<String>,
        card: String,
        function: String,
        time: Option<ActionTime>,
    ) -> impl Future<Output = anyhow::Result<i64>> + Send + 'static {
        let (db, actor) = (self.clone(), actor.into());
        self.run(async move {
            let mut tx = db.core().begin().await.context("begin a row on Today")?;
            let id: i64 = sqlx::query_scalar(
                "INSERT INTO blank_core.proposals (card, function, status, person, run_at, turn_id) \
                 VALUES ($1::jsonb, $2::jsonb, 'waiting', $3, to_timestamp($4), $5) RETURNING id",
            )
            .bind(&card)
            .bind(&function)
            .bind(db.person())
            .bind(time.map(|time| time.at as f64))
            .bind(time.and_then(|time| time.turn))
            .fetch_one(&mut *tx)
            .await
            .context("put a function of WhatsApp on Today")?;
            audit::record(&mut tx, &actor, "proposal.added", &subject(id), None).await?;
            tx.commit().await.context("keep a row on Today")?;
            Ok(id)
        })
    }

    /// Takes the function of a row that the person decides about, so that it runs only once.
    pub fn take_whatsapp_waiting(
        &self,
        id: i64,
        decision: WhatsAppDecision,
    ) -> impl Future<Output = anyhow::Result<WhatsAppWaiting>> + Send + 'static {
        let db = self.clone();
        self.run(async move {
            let status = match decision {
                WhatsAppDecision::Approve => "waiting",
                WhatsAppDecision::Undo => "approved",
            };
            let taken: Option<String> = sqlx::query_scalar(
                "UPDATE blank_core.proposals \
                    SET token = gen_random_uuid(), token_actor = $2 \
                  WHERE id = $1 AND person = $2 AND status = $3 \
                    AND (run_at IS NULL OR status = 'approved') \
                    AND function IS NOT NULL AND token IS NULL \
                  RETURNING function::text",
            )
            .bind(id)
            .bind(db.person())
            .bind(status)
            .fetch_optional(db.core())
            .await
            .context("take a function of WhatsApp from Today")?;
            if let Some(function) = taken {
                return Ok(WhatsAppWaiting::Taken(function));
            }
            let is_function: Option<bool> = sqlx::query_scalar(
                "SELECT function IS NOT NULL FROM blank_core.proposals \
                  WHERE id = $1 AND person = $2",
            )
            .bind(id)
            .bind(db.person())
            .fetch_optional(db.core())
            .await
            .context("ask what a row on Today stands for")?;
            Ok(match is_function {
                Some(true) => WhatsAppWaiting::Decided,
                _ => WhatsAppWaiting::Other,
            })
        })
    }

    /// Keeps how the function of a taken row went: done, or why not.
    pub fn whatsapp_decided(
        &self,
        id: i64,
        decision: WhatsAppDecision,
        refused: Option<WhatsAppRefused>,
    ) -> impl Future<Output = anyhow::Result<DecisionOutcome>> + Send + 'static {
        let db = self.clone();
        self.run(async move {
            let (status, action) = match (decision, &refused) {
                (WhatsAppDecision::Approve, None) => ("approved", "proposal.approved"),
                (WhatsAppDecision::Approve, Some(_)) => ("failed", "proposal.failed"),
                (WhatsAppDecision::Undo, None) => ("waiting", "proposal.undone"),
                (WhatsAppDecision::Undo, Some(_)) => ("approved", "proposal.undo_failed"),
            };
            let why = refused.as_ref().map(|refused| refused.why().to_string());
            let kept = refused.as_ref().map(WhatsAppRefused::kept);
            let person = db.person().to_string();
            let mut tx = db.core().begin().await.context("begin a decision")?;
            sqlx::query(
                "UPDATE blank_core.proposals \
                    SET status = $2, error = $3, token = NULL, token_actor = NULL, \
                        withdrawn_at = NULL, \
                        started_at = CASE $2 WHEN 'waiting' THEN NULL ELSE started_at END, \
                        decided_at = CASE WHEN $2 = 'waiting' THEN NULL \
                                          WHEN status = 'approved' THEN decided_at ELSE now() END \
                  WHERE id = $1",
            )
            .bind(id)
            .bind(status)
            .bind(&kept)
            .execute(&mut *tx)
            .await
            .context("keep a decision about a function of WhatsApp")?;
            audit::record(&mut tx, &person, action, &subject(id), why.as_deref()).await?;
            tx.commit().await.context("keep a decision")?;
            Ok(match why {
                None => DecisionOutcome::done(vec![person]),
                Some(why) => DecisionOutcome::failed(why, vec![person]),
            })
        })
    }

    /// Lets go of the rows whose function was running when Blank stopped. They are as they
    /// were, and a person decides again: the function looks anew at what there is to do.
    pub fn let_go_of_whatsapp_waiting(
        &self,
    ) -> impl Future<Output = anyhow::Result<u64>> + Send + 'static {
        let db = self.clone();
        self.run(async move {
            let let_go = sqlx::query(
                "UPDATE blank_core.proposals SET token = NULL, token_actor = NULL \
                  WHERE function IS NOT NULL AND token IS NOT NULL AND status <> 'scheduled'",
            )
            .execute(db.core())
            .await
            .context("let go of the functions of WhatsApp on Today")?;
            Ok(let_go.rows_affected())
        })
    }
}

fn subject(id: i64) -> String {
    format!("proposal:{id}")
}
