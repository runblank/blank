//! The functions of WhatsApp that wait for a yes on Today. The server runs them: here the row
//! is kept, taken while its function runs, and told how it went.

use std::future::Future;

use anyhow::Context;
use blank_core::PLAIN_REFUSAL_PREFIX;

use crate::{Database, DecisionOutcome, audit};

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

impl Database {
    /// Puts a function on the person's Today. `card` is what the row says and `function` what
    /// approving runs, both as JSON text (objects). Gives the row's number.
    pub fn add_whatsapp_waiting(
        &self,
        actor: impl Into<String>,
        card: String,
        function: String,
    ) -> impl Future<Output = anyhow::Result<i64>> + Send + 'static {
        let (db, actor) = (self.clone(), actor.into());
        self.run(async move {
            let mut tx = db.core().begin().await.context("begin a row on Today")?;
            let id: i64 = sqlx::query_scalar(
                "INSERT INTO blank_core.proposals (card, function, status, person) \
                 VALUES ($1::jsonb, $2::jsonb, 'waiting', $3) RETURNING id",
            )
            .bind(&card)
            .bind(&function)
            .bind(db.person())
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
            // What the row keeps is marked, so that Today shows the words as they are.
            let (why, kept) = match refused {
                None => (None, None),
                Some(WhatsAppRefused::Because(why)) => {
                    let kept = format!("{PLAIN_REFUSAL_PREFIX}{why}");
                    (Some(why), Some(kept))
                }
                Some(WhatsAppRefused::OutOfDate) => {
                    let why = "what the row says has changed since".to_string();
                    (Some(why.clone()), Some(why))
                }
            };
            let person = db.person().to_string();
            let mut tx = db.core().begin().await.context("begin a decision")?;
            sqlx::query(
                "UPDATE blank_core.proposals \
                    SET status = $2, error = $3, token = NULL, token_actor = NULL, \
                        withdrawn_at = NULL, \
                        decided_at = CASE $2 WHEN 'waiting' THEN NULL ELSE now() END \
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
                  WHERE function IS NOT NULL AND token IS NOT NULL",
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
